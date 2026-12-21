//! The listener of client access. It binds 127.0.0.1 and no other address: nothing on the network reaches it unless
//! the owner routes something to this port themselves. It runs only while the owner has client access turned on, and
//! dropping it closes the port. Each connection carries one request and gets one thread; an event stream keeps its
//! thread until it ends.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::api::{self, Context, Outcome};
use super::http::{self, Response};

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
    port: u16,
    stop: Arc<AtomicBool>,
    /// Dropped to end the sweeping thread.
    sweeping: Option<Sender<()>>,
    accepting: Option<JoinHandle<()>>,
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
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).map_err(|error| match error.kind() {
            std::io::ErrorKind::AddrInUse => {
                format!("Port {port} on this computer is in use by another program. Choose another port for client access, or stop that program. Client access is not running.")
            }
            _ => format!("Client access cannot listen on this computer ({error}). It is not running."),
        })?;
        let port = listener.local_addr().map_err(|error| format!("Client access cannot listen on this computer ({error}). It is not running."))?.port();
        let stop = Arc::new(AtomicBool::new(false));
        let open = Arc::new(AtomicUsize::new(0));
        let accepting = {
            let (context, stop) = (context.clone(), stop.clone());
            std::thread::Builder::new()
                .name("client-access".into())
                .spawn(move || accept(&listener, &context, &stop, &open, ping))
                .map_err(|error| format!("Client access cannot start ({error}). It is not running."))?
        };
        let (sweeping, ended) = channel::<()>();
        // Without this thread nothing is swept until the next start; a request still checks its client's 30 days.
        let swept = std::thread::Builder::new()
            .name("client-access-sweep".into())
            .spawn(move || {
                while ended.recv_timeout(SWEEP_EVERY) == Err(RecvTimeoutError::Timeout) {
                    context.sweep();
                }
            })
            .ok();
        Ok(Server { port, stop, sweeping: Some(sweeping), accepting: Some(accepting), swept })
    }

    pub fn port(&self) -> u16 {
        self.port
    }
}

impl Drop for Server {
    /// Closes the port. Returns once nothing listens; the requests being answered finish on their own.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.sweeping.take();
        if let Some(swept) = self.swept.take() {
            let _ = swept.join();
        }
        // The accepting thread waits in `accept`: a connection of our own wakes it to see the flag. Should that
        // connection fail, the thread is left to end with the next one rather than waited for.
        let woken = TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, self.port)), Duration::from_secs(1)).is_ok();
        if let Some(accepting) = self.accepting.take()
            && woken
        {
            let _ = accepting.join();
        }
    }
}

fn accept(listener: &TcpListener, context: &Arc<Context>, stop: &Arc<AtomicBool>, open: &Arc<AtomicUsize>, ping: Duration) {
    for connection in listener.incoming() {
        if stop.load(Ordering::Acquire) {
            return;
        }
        let Ok(stream) = connection else {
            // Out of file descriptors, most likely: wait for some to come back rather than spin.
            std::thread::sleep(Duration::from_millis(50));
            continue;
        };
        // The socket is bound to 127.0.0.1, so nothing else can connect; a peer that is not this computer is
        // dropped all the same.
        if !stream.peer_addr().is_ok_and(|peer| peer.ip().is_loopback()) {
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
        let context = context.clone();
        // A thread that cannot start drops the connection and its slot.
        let _ = std::thread::Builder::new().name("client-access-request".into()).spawn(move || {
            let _slot = slot;
            serve(&context, &stream, ping);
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

fn serve(context: &Arc<Context>, stream: &TcpStream, ping: Duration) {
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
    let mut body: &TcpStream = stream;
    let mut out: &TcpStream = stream;
    match api::handle(context, &mut head, &mut body) {
        Outcome::Answer(response) => {
            let _ = http::write_response(&mut out, &response, head_only);
        }
        Outcome::Events { stream: events, client, hello } => api::run_events(context, events, &client, &hello, &mut out, ping),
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
