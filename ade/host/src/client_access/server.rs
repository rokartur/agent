//! A listener of client access. The one that always runs while the owner has client access turned on binds 127.0.0.1:
//! nothing on the network reaches it unless the owner routes something to this port themselves. `network` starts more
//! of them, each on one address of a local network the owner allowed, and never on `0.0.0.0`. Dropping one closes its
//! port. Each connection carries one request and gets one thread; an event stream keeps its thread until it ends.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::address::Door;
use super::api::{self, Context, Outcome};
use super::http::{self, Response};
use super::hub;

/// Requests being answered at once, the event streams among them.
pub const MAX_CONNECTIONS: usize = 64;
/// How long a request's head may take to arrive, in all.
const HEAD_LIMIT: Duration = Duration::from_secs(15);
/// How long a body, or a client reading an answer, may say nothing.
const IDLE_LIMIT: Duration = Duration::from_secs(30);
/// How much of a request that was answered before it was read is still read, and for how long, so that its answer
/// arrives. A larger body ends with the connection closed under it.
const LINGER_BYTES: usize = 8 * 1024 * 1024;
const LINGER: Duration = Duration::from_secs(1);
/// How often the clients past their 30 days and the stale uploads are removed.
const SWEEP_EVERY: Duration = Duration::from_secs(60);

pub struct Server {
    /// Where it is bound, on its port.
    at: SocketAddr,
    /// The accepting thread looks at `stop` by itself every second.
    polled: bool,
    stop: Arc<AtomicBool>,
    /// Dropped to end the sweeping thread.
    sweeping: Option<Sender<()>>,
    accepting: Option<JoinHandle<TcpListener>>,
    swept: Option<JoinHandle<()>>,
}

/// A connection's place among `MAX_CONNECTIONS`, given back when its thread ends however it ends.
struct Slot(Arc<AtomicUsize>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

impl Server {
    /// Binds 127.0.0.1 on `port`, or on a port the system picks when `port` is 0, and starts answering.
    pub fn start(context: Arc<Context>, port: u16) -> Result<Server, String> {
        Server::start_with(context, port, api::PING)
    }

    /// `start` with the interval at which a quiet stream is written to, which a test shortens.
    pub fn start_with(context: Arc<Context>, port: u16, ping: Duration) -> Result<Server, String> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port));
        let mut server = listener.and_then(|listener| Server::listen(context.clone(), Door::Loopback, listener, ping)).map_err(|error| match error.kind() {
            std::io::ErrorKind::AddrInUse => {
                format!("Port {port} on this computer is in use by another program. Choose another port for client access, or stop that program. Client access is not running.")
            }
            _ => format!("Client access cannot listen on this computer ({error}). It is not running."),
        })?;
        let (sweeping, ended) = channel::<()>();
        // Without this thread nothing is swept until the next start; a request still checks its client's 30 days.
        server.swept = std::thread::Builder::new()
            .name("client-access-sweep".into())
            .spawn(move || {
                while ended.recv_timeout(SWEEP_EVERY) == Err(RecvTimeoutError::Timeout) {
                    context.sweep();
                }
            })
            .ok();
        server.sweeping = Some(sweeping);
        Ok(server)
    }

    /// Answers on `listener` as `door`. Each listener has `MAX_CONNECTIONS` places of its own, so connections
    /// from the network take none of those of 127.0.0.1.
    pub fn listen(context: Arc<Context>, door: Door, listener: TcpListener, ping: Duration) -> std::io::Result<Server> {
        let at = listener.local_addr()?;
        let polled = door != Door::Loopback;
        if polled {
            listener.set_nonblocking(true)?;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let open = Arc::new(AtomicUsize::new(0));
        let accepting = {
            let stop = stop.clone();
            std::thread::Builder::new().name("client-access".into()).spawn(move || {
                accept(&listener, &door, &context, &stop, &open, ping);
                listener
            })?
        };
        Ok(Server { at, polled, stop, sweeping: None, accepting: Some(accepting), swept: None })
    }

    pub fn port(&self) -> u16 {
        self.at.port()
    }

    /// Stops answering, and gives the listener for another door to answer on. The requests being answered finish on
    /// their own.
    pub fn stop(&mut self) -> Option<TcpListener> {
        let accepting = self.accepting.take()?;
        self.stop.store(true, Ordering::Release);
        self.sweeping.take();
        if let Some(swept) = self.swept.take() {
            let _ = swept.join();
        }
        // The accepting thread waits in `accept`: a connection of our own wakes it to see the flag. Should that
        // connection fail, the thread is left to end with the next one rather than waited for. An address that left
        // this computer may be another device's by now, so nothing is sent to it: there the thread looks at the flag
        // by itself (`next`), within a second.
        let ours = !self.polled || TcpListener::bind((self.at.ip(), 0)).is_ok();
        let woken = (ours && TcpStream::connect_timeout(&self.at, Duration::from_secs(1)).is_ok()) || self.polled;
        if woken { accepting.join().ok() } else { None }
    }
}

impl Drop for Server {
    /// Closes the port. Returns once nothing listens.
    fn drop(&mut self) {
        self.stop();
    }
}

/// The next connection. On a network address it is waited for a second at a time: `WouldBlock` when none came.
fn next(listener: &TcpListener, door: &Door) -> std::io::Result<TcpStream> {
    if *door == Door::Loopback {
        return listener.accept().map(|(stream, _)| stream);
    }
    wait(listener);
    let (stream, _) = listener.accept()?;
    stream.set_nonblocking(false)?;
    Ok(stream)
}

/// Returns when a connection is there to be accepted, or after a second.
fn wait(listener: &TcpListener) {
    #[cfg(unix)]
    let failed = {
        use std::os::fd::AsRawFd;
        let mut ready = libc::pollfd { fd: listener.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        // SAFETY: one `pollfd` on this stack, and a listener that outlives the call.
        let found = unsafe { libc::poll(&mut ready, 1, 1000) };
        found < 0 || (found > 0 && ready.revents & libc::POLLIN == 0)
    };
    #[cfg(windows)]
    let failed = {
        use std::os::windows::io::AsRawSocket;
        use windows_sys::Win32::Networking::WinSock::{POLLRDNORM, WSAPOLLFD, WSAPoll};
        let mut ready = WSAPOLLFD { fd: listener.as_raw_socket() as _, events: POLLRDNORM, revents: 0 };
        // SAFETY: one `WSAPOLLFD` on this stack, and a listener that outlives the call.
        let found = unsafe { WSAPoll(&mut ready, 1, 1000) };
        found < 0 || (found > 0 && ready.revents & POLLRDNORM == 0)
    };
    if failed {
        // Such as a socket whose address left the computer: it is asked again, but not in a tight loop.
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn accept(listener: &TcpListener, door: &Door, context: &Arc<Context>, stop: &Arc<AtomicBool>, open: &Arc<AtomicUsize>, ping: Duration) {
    loop {
        let connection = next(listener, door);
        if stop.load(Ordering::Acquire) {
            return;
        }
        if connection.as_ref().is_err_and(|error| error.kind() == std::io::ErrorKind::WouldBlock) {
            continue;
        }
        let Ok(stream) = connection else {
            // Out of file descriptors, most likely: wait for some to come back rather than spin.
            std::thread::sleep(Duration::from_millis(50));
            continue;
        };
        // A socket bound to 127.0.0.1 takes nothing else; a peer that is not this computer is dropped all the same.
        // One on a local network takes the devices of that network. What a router forwards from elsewhere is dropped,
        // unless the router puts its own address in place of the sender's.
        let known = |peer: SocketAddr| match door {
            Door::Loopback => peer.ip().is_loopback(),
            Door::Network { lan, .. } => lan.holds(peer.ip()),
        };
        if !stream.peer_addr().is_ok_and(known) {
            continue;
        }
        let slot = Slot(open.clone());
        if open.fetch_add(1, Ordering::AcqRel) >= MAX_CONNECTIONS {
            let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
            let _ = http::write_response(
                &mut &stream,
                &Response::error(503, "unavailable", "This computer is answering as many requests as it takes at once. Try again in a moment.").with("Retry-After", "2"),
                false,
            );
            // On this thread, so briefly: the request is read past for long enough that the answer is not reset.
            finish(&stream, 64 * 1024, Duration::from_millis(200));
            continue;
        }
        let (context, stop, door) = (context.clone(), stop.clone(), door.clone());
        // A thread that cannot start drops the connection and its slot.
        let _ = std::thread::Builder::new().name("client-access-request".into()).spawn(move || {
            let _slot = slot;
            serve(&context, &door, &stream, &stop, ping);
            finish(&stream, LINGER_BYTES, LINGER);
        });
    }
}

/// Ends a connection so its answer arrives: the writing side closes first, and what the client still sends is read
/// and dropped, up to `most` bytes and for `limit` at most. Closing with unread bytes would reset the connection
/// under an answer on its way: a request refused before its body was read is the usual case.
fn finish(stream: &TcpStream, most: usize, limit: Duration) {
    let _ = stream.shutdown(Shutdown::Write);
    let deadline = Instant::now() + limit;
    let (mut reader, mut dropped, mut buffer) = (stream, 0usize, [0u8; 16 * 1024]);
    while dropped < most {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() || stream.set_read_timeout(Some(left.min(Duration::from_millis(250)))).is_err() {
            break;
        }
        match reader.read(&mut buffer) {
            Ok(read) if read > 0 => dropped += read,
            _ => break,
        }
    }
    let _ = stream.shutdown(Shutdown::Both);
}

/// Reads from a connection until a deadline: a sender that trickles its request does not hold a thread for long.
struct Until<'a> {
    stream: &'a TcpStream,
    deadline: Instant,
}

impl Read for Until<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        self.stream.set_read_timeout(Some(left))?;
        let mut stream = self.stream;
        stream.read(buffer)
    }
}

/// A request's body, until the listener on a local network that took it closes: nothing is stored from there after
/// the owner turned network access off. The listener on 127.0.0.1 lets what it began finish.
struct Body<'a> {
    stream: &'a TcpStream,
    door: &'a Door,
    stop: &'a AtomicBool,
}

impl Read for Body<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let mut stream = self.stream;
        let read = stream.read(buffer)?;
        if *self.door != Door::Loopback && self.stop.load(Ordering::Acquire) { Err(std::io::ErrorKind::ConnectionAborted.into()) } else { Ok(read) }
    }
}

/// A client closing its end after the GET makes the socket readable. It may still be reading the answer, so
/// let the writer check. Wait just once since a half-closed socket stays readable. The usual heartbeat still
/// covers a missed signal or a socket we could not watch.
fn watch_close<'a>(socket: &'a TcpStream, events: &hub::Stream) -> std::io::Result<smol::Async<&'a TcpStream>> {
    // Register for readiness without changing the writer's blocking mode or timeout.
    let watch = smol::Async::new_nonblocking(socket)?;
    let ping = events.ping_waker();
    if let std::task::Poll::Ready(result) = watch.poll_readable(&mut std::task::Context::from_waker(&ping)) {
        result?;
        ping.wake();
    }
    Ok(watch)
}

fn serve(context: &Arc<Context>, door: &Door, stream: &TcpStream, stop: &AtomicBool, ping: Duration) {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_write_timeout(Some(IDLE_LIMIT));
    let mut head = match http::read_head(&mut Until { stream, deadline: Instant::now() + HEAD_LIMIT }) {
        Ok(head) => head,
        Err(refused) => {
            let _ = http::write_response(&mut &*stream, &refused, false);
            return;
        }
    };
    let _ = stream.set_read_timeout(Some(IDLE_LIMIT));
    let head_only = head.method == "HEAD";
    let mut body = Body { stream, door, stop };
    let mut out: &TcpStream = stream;
    match api::handle(context, door, &mut head, &mut body) {
        Outcome::Answer(response) => {
            let _ = http::write_response(&mut out, &response, head_only);
        }
        Outcome::Events { stream: events, client, hello } => {
            let _watch = watch_close(stream, &events).ok();
            api::run_events(context, events, &client, &hello, &mut out, ping);
        }
        Outcome::Stream { content_type, headers, write } => {
            if http::start_stream(&mut out, content_type, &headers).is_ok() {
                write(&mut out);
                let _ = out.flush();
            }
        }
    }
}

#[cfg(test)]
#[path = "server_tests.rs"]
mod tests;
