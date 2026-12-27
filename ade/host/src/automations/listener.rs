//! The webhook listener: HTTP/1.1 on this computer's loopback address and nowhere else, started only when the user
//! turns webhooks on. It takes `POST /hooks/<token>` with a body of at most 1 MiB and hands it to the engine; the
//! token in the path is the only credential, so nothing here says whether a path exists. A request with an `Origin`
//! header comes from a web page and is refused. Reaching it from another computer is the user's own doing, with a
//! tunnel or proxy of their choice; this module opens no other socket (ADR 0002).

use std::io::{Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use super::engine::{MAX_BODY, Response};
use super::webhook::Request;

const MAX_HEAD: usize = 16 * 1024;
const MAX_CONNECTIONS: usize = 16;
const TIMEOUT: Duration = Duration::from_secs(10);

/// What a request to `/hooks/<token>` becomes.
pub type Handler = Arc<dyn Fn(&str, Request) -> Response + Send + Sync>;

pub struct Listener {
    port: u16,
    stop: Arc<AtomicBool>,
    /// The accept loop, which owns the socket: the port is closed when it has ended.
    accepting: Option<std::thread::JoinHandle<()>>,
}

impl Listener {
    /// Listens on `127.0.0.1:port`; 0 takes a free port. A port in use is an error: another one would change every
    /// address the user already gave out.
    pub fn start(port: u16, handler: Handler) -> Result<Listener, String> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).map_err(|error| {
            if port == 0 {
                format!("The webhook listener did not start: {error}")
            } else {
                format!("The webhook listener did not start on port {port}: {error}. Close what uses the port, then turn webhooks on again.")
            }
        })?;
        let port = listener.local_addr().map_err(|error| error.to_string())?.port();
        let stop = Arc::new(AtomicBool::new(false));
        let active = Arc::new(AtomicUsize::new(0));
        let stopped = stop.clone();
        let accepting = std::thread::Builder::new()
            .name("ade-webhooks".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    if stopped.load(Ordering::SeqCst) {
                        break;
                    }
                    let Ok(stream) = stream else { continue };
                    if active.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
                        active.fetch_sub(1, Ordering::SeqCst);
                        respond(&stream, &plain(503, "busy"));
                        continue;
                    }
                    let (handler, slot, freed) = (handler.clone(), active.clone(), active.clone());
                    let served = std::thread::Builder::new().name("ade-webhook".into()).spawn(move || {
                        serve(stream, &handler);
                        slot.fetch_sub(1, Ordering::SeqCst);
                    });
                    if served.is_err() {
                        freed.fetch_sub(1, Ordering::SeqCst);
                    }
                }
            })
            .map_err(|error| format!("The webhook listener did not start: {error}"))?;
        Ok(Listener { port, stop, accepting: Some(accepting) })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn origin(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // The accept loop reads the flag when a connection arrives, so one is made. Once the loop has ended the port
        // is closed: nothing answers after webhooks are turned off. A loop that could not be woken is not waited for.
        let woken = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, self.port).into(), Duration::from_secs(1)).is_ok();
        if let Some(accepting) = self.accepting.take()
            && woken
        {
            let _ = accepting.join();
        }
    }
}

fn plain(status: u16, word: &str) -> Response {
    Response { status, body: format!("{{\"error\":\"{word}\"}}"), retry_after: None }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        411 => "Length Required",
        413 => "Content Too Large",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        _ => "Service Unavailable",
    }
}

fn respond(mut stream: &TcpStream, response: &Response) {
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n",
        response.status,
        reason(response.status),
        response.body.len()
    );
    if response.status == 405 {
        head.push_str("Allow: POST\r\n");
    }
    if let Some(seconds) = response.retry_after {
        head.push_str(&format!("Retry-After: {seconds}\r\n"));
    }
    let _ = stream.write_all(format!("{head}\r\n{}", response.body).as_bytes());
    let _ = stream.flush();
    let _ = stream.shutdown(Shutdown::Write);
}

/// Reads what the sender still writes, for a moment. Closing with unread input resets the connection, and a sender
/// whose request was refused by its head would get the reset in place of the answer.
fn drain(mut stream: &TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_millis(300)));
    let mut rest = [0u8; 8192];
    let mut drained = 0;
    while drained <= 2 * MAX_BODY {
        match stream.read(&mut rest) {
            Ok(0) | Err(_) => break,
            Ok(count) => drained += count,
        }
    }
}

fn serve(stream: TcpStream, handler: &Handler) {
    let _ = stream.set_read_timeout(Some(TIMEOUT));
    let _ = stream.set_write_timeout(Some(TIMEOUT));
    let response = match read(&stream) {
        Ok((token, request)) => handler(&token, request),
        Err(response) => response,
    };
    respond(&stream, &response);
    drain(&stream);
}

/// Reads one request. The error is the answer to send instead.
fn read(mut stream: &TcpStream) -> Result<(String, Request), Response> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        if let Some(at) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            break at;
        }
        if buffer.len() > MAX_HEAD {
            return Err(plain(431, "headers_too_large"));
        }
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return Err(plain(400, "bad_request")),
            Ok(count) => buffer.extend_from_slice(&chunk[..count]),
        }
    };
    let head = String::from_utf8_lossy(&buffer[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let (method, target, version) = (first.next().unwrap_or(""), first.next().unwrap_or(""), first.next().unwrap_or(""));
    if !version.starts_with("HTTP/1.") || first.next().is_some() {
        return Err(plain(400, "bad_request"));
    }
    let headers: Vec<(String, String)> = lines.filter_map(|line| line.split_once(':')).map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_string())).collect();
    let header = |name: &str| headers.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str());
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    // Before anything that depends on the token: every unknown path answers alike.
    let Some(token) = path.strip_prefix("/hooks/").filter(|token| !token.is_empty() && token.bytes().all(|byte| byte.is_ascii_alphanumeric())) else { return Err(plain(404, "not_found")) };
    if method != "POST" {
        return Err(plain(405, "method_not_allowed"));
    }
    if header("origin").is_some() {
        return Err(plain(403, "forbidden"));
    }
    let Some(length) = header("content-length").and_then(|length| length.parse::<usize>().ok()).filter(|_| header("transfer-encoding").is_none()) else { return Err(plain(411, "length_required")) };
    if length > MAX_BODY {
        return Err(plain(413, "too_large"));
    }
    if header("expect").is_some_and(|expect| expect.eq_ignore_ascii_case("100-continue")) {
        let _ = stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n");
    }
    let mut body = buffer[head_end + 4..].to_vec();
    body.truncate(length);
    while body.len() < length {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return Err(plain(400, "bad_request")),
            Ok(count) => body.extend_from_slice(&chunk[..count.min(length - body.len())]),
        }
    }
    Ok((token.to_string(), Request { method: method.to_string(), path: path.to_string(), query: query.to_string(), headers, body }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn send(port: u16, raw: &[u8]) -> String {
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        // A request refused by its head is answered before all of it is written.
        let _ = stream.write_all(raw);
        let mut answer = String::new();
        let _ = stream.read_to_string(&mut answer);
        answer
    }

    fn post(path: &str, extra: &str, body: &str) -> Vec<u8> {
        format!("POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\n\r\n{body}", body.len()).into_bytes()
    }

    #[test]
    fn it_listens_on_loopback_only_and_hands_a_post_to_the_handler() {
        let seen: Arc<Mutex<Vec<(String, Request)>>> = Arc::default();
        let record = seen.clone();
        let listener = Listener::start(
            0,
            Arc::new(move |token, request| {
                record.lock().unwrap().push((token.to_string(), request));
                Response { status: 429, body: "{\"status\":\"rate_limited\"}".into(), retry_after: Some(60) }
            }),
        )
        .unwrap();
        assert_eq!(listener.origin(), format!("http://127.0.0.1:{}", listener.port()));
        let answer = send(listener.port(), &post("/hooks/abc123?ref=main&x=1", "X-GitHub-Event: push\r\n", "{\"a\":1}"));
        assert!(answer.starts_with("HTTP/1.1 429 Too Many Requests\r\n"), "{answer}");
        assert!(answer.contains("Retry-After: 60\r\n") && answer.contains("Cache-Control: no-store\r\n") && answer.ends_with("{\"status\":\"rate_limited\"}"));
        let (token, request) = seen.lock().unwrap().pop().unwrap();
        assert_eq!(
            (token.as_str(), request.method.as_str(), request.path.as_str(), request.query.as_str(), request.body_text().as_str()),
            ("abc123", "POST", "/hooks/abc123", "ref=main&x=1", "{\"a\":1}")
        );
        assert_eq!(request.header("x-github-event"), Some("push"), "header names arrive in lower case");
        // Not reachable on another address of this computer.
        let other = std::net::UdpSocket::bind("0.0.0.0:0").and_then(|socket| socket.connect("192.0.2.1:9").and_then(|_| socket.local_addr())).map(|address| address.ip());
        if let Some(address) = other.ok().filter(|address| !address.is_loopback() && !address.is_unspecified()) {
            assert!(TcpStream::connect_timeout(&(address, listener.port()).into(), Duration::from_millis(500)).is_err(), "{address} must not answer");
        }
    }

    #[test]
    fn what_is_not_a_plain_post_to_a_hook_never_reaches_the_handler() {
        let calls = Arc::new(AtomicUsize::new(0));
        let counted = calls.clone();
        let listener = Listener::start(
            0,
            Arc::new(move |_, _| {
                counted.fetch_add(1, Ordering::SeqCst);
                Response { status: 202, body: "{}".into(), retry_after: None }
            }),
        )
        .unwrap();
        let port = listener.port();
        let status = |raw: &[u8]| send(port, raw).split("\r\n").next().unwrap_or("").to_string();
        assert_eq!(status(b"GET /hooks/abc HTTP/1.1\r\nHost: x\r\n\r\n"), "HTTP/1.1 405 Method Not Allowed");
        assert_eq!(status(&post("/", "", "{}")), "HTTP/1.1 404 Not Found");
        assert_eq!(status(&post("/hooks/", "", "{}")), "HTTP/1.1 404 Not Found");
        assert_eq!(status(&post("/hooks/../secrets.json", "", "{}")), "HTTP/1.1 404 Not Found");
        assert_eq!(status(&post("/hooks/abc", "Origin: https://evil.example\r\n", "{}")), "HTTP/1.1 403 Forbidden", "a web page cannot post here");
        assert_eq!(status(b"POST /hooks/abc HTTP/1.1\r\nHost: x\r\n\r\n"), "HTTP/1.1 411 Length Required");
        assert_eq!(status(b"POST /hooks/abc HTTP/1.1\r\nTransfer-Encoding: chunked\r\nContent-Length: 2\r\n\r\n{}"), "HTTP/1.1 411 Length Required");
        assert_eq!(status(format!("POST /hooks/abc HTTP/1.1\r\nContent-Length: {}\r\n\r\n", MAX_BODY + 1).as_bytes()), "HTTP/1.1 413 Content Too Large", "refused before the body is read");
        assert_eq!(status(format!("POST /hooks/abc HTTP/1.1\r\nX-Pad: {}\r\n\r\n", "a".repeat(MAX_HEAD + 8192)).as_bytes()), "HTTP/1.1 431 Request Header Fields Too Large");
        assert_eq!(status(b"nonsense\r\n\r\n"), "HTTP/1.1 400 Bad Request");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let exact = post("/hooks/abc", "", &"b".repeat(MAX_BODY));
        assert_eq!(status(&exact), "HTTP/1.1 202 Accepted", "1 MiB is taken");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn it_stops_listening_when_dropped_and_refuses_a_port_in_use() {
        let handler: Handler = Arc::new(|_, _| Response { status: 202, body: "{}".into(), retry_after: None });
        let listener = Listener::start(0, handler.clone()).unwrap();
        let port = listener.port();
        let error = Listener::start(port, handler.clone()).err().unwrap();
        assert!(error.starts_with(&format!("The webhook listener did not start on port {port}:")) && error.ends_with("then turn webhooks on again."), "{error}");
        drop(listener);
        let free = (0..50).any(|_| {
            std::thread::sleep(Duration::from_millis(20));
            TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), Duration::from_millis(200)).is_err()
        });
        assert!(free, "the port is closed after the listener is dropped");
        assert_eq!(Listener::start(port, handler).unwrap().port(), port, "the same address again after a restart");
    }
}
