//! The HTTP/1.1 a custom frontend needs, on std alone: a loopback server that answers one request per connection and
//! a client that fetches one whole response, both with size and time limits. No TLS: the app has no TLS client, so a
//! development server is reached over plain HTTP only.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const MAX_HEAD_BYTES: usize = 16 * 1024;
const MAX_CONNECTIONS: usize = 64;

#[derive(Debug)]
pub struct Request {
    pub method: String,
    /// The request target as sent: a path with its query.
    pub target: String,
    pub headers: Vec<(String, String)>,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        header(&self.headers, name)
    }

    /// The target's path, without its query.
    pub fn path(&self) -> &str {
        self.target.split(['?', '#']).next().unwrap_or("")
    }

    /// Whether the browser asks for a page, not a script, a style or an image.
    pub fn wants_document(&self) -> bool {
        match self.header("sec-fetch-dest") {
            Some(destination) => destination == "document" || destination == "iframe",
            None => self.header("accept").is_some_and(|accept| accept.contains("text/html")),
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct Response {
    pub status: u16,
    /// Names in lower case.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    pub fn status(status: u16) -> Response {
        Response { status, headers: Vec::new(), body: Vec::new() }
    }

    pub fn with(mut self, name: &str, value: impl Into<String>) -> Response {
        self.headers.push((name.to_ascii_lowercase(), value.into()));
        self
    }

    pub fn body(mut self, body: Vec<u8>) -> Response {
        self.body = body;
        self
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        header(&self.headers, name)
    }

    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        304 => "Not Modified",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        431 => "Request Header Fields Too Large",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ => "Error",
    }
}

/// Reads up to the blank line that ends a head; None when the peer sends too much, too slowly or not HTTP.
fn read_head(reader: &mut impl BufRead) -> Option<Vec<String>> {
    let mut lines = Vec::new();
    let mut size = 0;
    loop {
        let mut line = Vec::new();
        let read = reader.by_ref().take((MAX_HEAD_BYTES - size + 1) as u64).read_until(b'\n', &mut line).ok()?;
        size += read;
        if read == 0 || size > MAX_HEAD_BYTES || line.last() != Some(&b'\n') {
            return None;
        }
        let line = String::from_utf8(line).ok()?;
        let line = line.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            return (!lines.is_empty()).then_some(lines);
        }
        lines.push(line.to_string());
    }
}

fn parse_headers(lines: &[String]) -> Option<Vec<(String, String)>> {
    lines.iter().map(|line| line.split_once(':').map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_string()))).collect()
}

fn read_request(stream: &mut TcpStream) -> Result<Request, u16> {
    let lines = read_head(&mut BufReader::new(stream)).ok_or(400u16)?;
    let mut parts = lines[0].split(' ');
    let (Some(method), Some(target), Some(version), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else { return Err(400) };
    if !version.starts_with("HTTP/1.") || !target.starts_with('/') || target.bytes().any(|byte| byte <= b' ' || byte == 0x7f) {
        return Err(400);
    }
    Ok(Request { method: method.to_string(), target: target.to_string(), headers: parse_headers(&lines[1..]).ok_or(400u16)? })
}

fn write_response(stream: &mut TcpStream, response: &Response, head_only: bool) -> std::io::Result<()> {
    let mut head = format!("HTTP/1.1 {} {}\r\n", response.status, reason(response.status));
    for (name, value) in &response.headers {
        // A header value never carries a line break into the head.
        if !value.contains(['\r', '\n']) {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
    }
    head.push_str(&format!("content-length: {}\r\nconnection: close\r\n\r\n", response.body.len()));
    stream.write_all(head.as_bytes())?;
    if !head_only {
        stream.write_all(&response.body)?;
    }
    stream.flush()
}

/// A loopback server on a port of its own. It answers only requests for its own `Host`, so a page on another site
/// cannot reach it through DNS rebinding, and only GET and HEAD.
pub struct Server {
    port: u16,
    stop: Arc<AtomicBool>,
}

impl Server {
    pub fn start(answer: impl Fn(&Request) -> Response + Send + Sync + 'static) -> Result<Server, String> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|error| format!("The frontend server did not start: {error}"))?;
        let port = listener.local_addr().map_err(|error| error.to_string())?.port();
        let stop = Arc::new(AtomicBool::new(false));
        let active = Arc::new(AtomicUsize::new(0));
        let (stopped, answer) = (stop.clone(), Arc::new(answer));
        std::thread::Builder::new()
            .name("ade-frontend-server".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    if stopped.load(Ordering::Relaxed) {
                        break;
                    }
                    let Ok(stream) = stream else { continue };
                    if active.load(Ordering::Relaxed) >= MAX_CONNECTIONS {
                        continue;
                    }
                    active.fetch_add(1, Ordering::Relaxed);
                    let (slot, answer) = (Slot(active.clone()), answer.clone());
                    // A thread that cannot start drops the closure, and with it the slot.
                    let _ = std::thread::Builder::new().name("ade-frontend-request".into()).spawn(move || {
                        let _slot = slot;
                        serve(stream, port, answer.as_ref());
                    });
                }
            })
            .map_err(|error| format!("The frontend server did not start: {error}"))?;
        Ok(Server { port, stop })
    }

    /// The address a frame loads.
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/", self.port)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Wakes the accept loop, which sees the flag and ends.
        let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port));
    }
}

/// One connection's place under `MAX_CONNECTIONS`, given back when the connection ends.
struct Slot(Arc<AtomicUsize>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

fn serve(mut stream: TcpStream, port: u16, answer: &(dyn Fn(&Request) -> Response + Send + Sync)) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let (response, head_only) = match read_request(&mut stream) {
        Ok(request) if request.header("host") != Some(format!("127.0.0.1:{port}").as_str()) => (Response::status(404), request.method == "HEAD"),
        Ok(request) if request.method != "GET" && request.method != "HEAD" => (Response::status(405), false),
        Ok(request) => (answer(&request), request.method == "HEAD"),
        Err(status) => (Response::status(status), false),
    };
    let _ = write_response(&mut stream, &response, head_only);
}

/// Where a development server listens: the host as a URL writes it and its port.
#[derive(Clone, Debug, PartialEq)]
pub struct Authority {
    pub host: String,
    pub port: u16,
}

impl Authority {
    fn connect(&self, timeout: Duration) -> Result<TcpStream, String> {
        let host = self.host.trim_start_matches('[').trim_end_matches(']');
        let addresses = (host, self.port).to_socket_addrs().map_err(|error| error.to_string())?;
        let mut last = "no address".to_string();
        for address in addresses {
            match TcpStream::connect_timeout(&address, timeout) {
                Ok(stream) => return Ok(stream),
                Err(error) => last = error.to_string(),
            }
        }
        Err(last)
    }

    fn host_header(&self) -> String {
        if self.port == 80 { self.host.clone() } else { format!("{}:{}", self.host, self.port) }
    }
}

/// An open response whose body is still on the wire.
pub struct Stream {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    reader: BufReader<TcpStream>,
}

impl Stream {
    pub fn header(&self, name: &str) -> Option<&str> {
        header(&self.headers, name)
    }

    /// Waits for more of the body; false when the server closed the connection or sent nothing within `silence`.
    pub fn wait(&mut self, silence: Duration) -> bool {
        let _ = self.reader.get_ref().set_read_timeout(Some(silence));
        let mut chunk = [0u8; 1024];
        matches!(self.reader.read(&mut chunk), Ok(read) if read > 0)
    }

    /// Ends the connection, which also wakes a thread blocked in `wait`.
    pub fn closer(&self) -> Option<TcpStream> {
        self.reader.get_ref().try_clone().ok()
    }
}

/// Sends a GET and reads the response's head, within `timeout`. The body stays unread.
pub fn open(authority: &Authority, target: &str, headers: &[(&str, &str)], timeout: Duration) -> Result<Stream, String> {
    let deadline = Instant::now() + timeout;
    let mut stream = authority.connect(timeout)?;
    let left = deadline.checked_duration_since(Instant::now()).filter(|left| !left.is_zero()).ok_or("Timed out")?;
    // Both limits go on before the request, while the server's end is certainly open: macOS refuses one on a
    // connection that has ended.
    stream.set_write_timeout(Some(left)).and_then(|_| stream.set_read_timeout(Some(left))).map_err(|error| error.to_string())?;
    let mut head = format!("GET {target} HTTP/1.1\r\nhost: {}\r\naccept-encoding: identity\r\nconnection: close\r\n", authority.host_header());
    for (name, value) in headers {
        if name.contains(['\r', '\n', ':']) || value.contains(['\r', '\n']) {
            return Err("A header cannot hold a line break.".into());
        }
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).map_err(|error| error.to_string())?;
    let mut reader = BufReader::new(stream);
    let lines = read_head(&mut reader).ok_or("The server did not answer with HTTP.")?;
    let status = lines[0].strip_prefix("HTTP/1.").and_then(|rest| rest.split(' ').nth(1)).and_then(|status| status.parse().ok()).ok_or("The server did not answer with HTTP.")?;
    Ok(Stream { status, headers: parse_headers(&lines[1..]).ok_or("The server sent a malformed header.")?, reader })
}

/// Fetches one whole response of at most `limit` bytes within `timeout`. A redirect is an answer, never followed.
pub fn get(authority: &Authority, target: &str, headers: &[(&str, &str)], limit: usize, timeout: Duration) -> Result<Response, String> {
    let deadline = Instant::now() + timeout;
    let Stream { status, headers, mut reader } = open(authority, target, headers, timeout)?;
    let chunked = header(&headers, "transfer-encoding").is_some_and(|encoding| encoding.to_ascii_lowercase().contains("chunked"));
    let length = header(&headers, "content-length").map(|length| length.parse::<usize>().map_err(|_| "The server sent a malformed length.")).transpose()?;
    let mut limited = Limited { reader: &mut reader, deadline, left: limit };
    let body = if status == 204 || status == 304 {
        Vec::new()
    } else if chunked {
        read_chunked(&mut limited)?
    } else if let Some(length) = length {
        limited.exact(length)?
    } else {
        limited.rest()?
    };
    Ok(Response { status, headers, body })
}

/// A body reader that stops at the deadline and at the size limit.
struct Limited<'a> {
    reader: &'a mut BufReader<TcpStream>,
    deadline: Instant,
    left: usize,
}

impl Limited<'_> {
    fn arm(&mut self) -> Result<(), String> {
        let left = self.deadline.checked_duration_since(Instant::now()).filter(|left| !left.is_zero()).ok_or("Timed out")?;
        // A refusal (macOS, once the connection has ended) leaves the limit `open` set, which is no shorter.
        let _ = self.reader.get_ref().set_read_timeout(Some(left));
        Ok(())
    }

    fn exact(&mut self, length: usize) -> Result<Vec<u8>, String> {
        if length > self.left {
            return Err("The response is too large.".into());
        }
        self.left -= length;
        let mut body = vec![0u8; length];
        let mut filled = 0;
        while filled < length {
            self.arm()?;
            match self.reader.read(&mut body[filled..]).map_err(|error| error.to_string())? {
                0 => return Err("The server closed the connection early.".into()),
                read => filled += read,
            }
        }
        Ok(body)
    }

    fn rest(&mut self) -> Result<Vec<u8>, String> {
        let mut body = Vec::new();
        let mut chunk = [0u8; 16 * 1024];
        loop {
            self.arm()?;
            match self.reader.read(&mut chunk).map_err(|error| error.to_string())? {
                0 => return Ok(body),
                read if read > self.left => return Err("The response is too large.".into()),
                read => {
                    self.left -= read;
                    body.extend_from_slice(&chunk[..read]);
                }
            }
        }
    }

    fn line(&mut self) -> Result<String, String> {
        self.arm()?;
        let mut line = Vec::new();
        self.reader.by_ref().take(1024).read_until(b'\n', &mut line).map_err(|error| error.to_string())?;
        if line.last() != Some(&b'\n') {
            return Err("The server sent a malformed chunk.".into());
        }
        Ok(String::from_utf8_lossy(&line).trim().to_string())
    }
}

fn read_chunked(limited: &mut Limited) -> Result<Vec<u8>, String> {
    let mut body = Vec::new();
    loop {
        let line = limited.line()?;
        let size = usize::from_str_radix(line.split(';').next().unwrap_or("").trim(), 16).map_err(|_| "The server sent a malformed chunk.")?;
        if size == 0 {
            // Trailers, if any, end with a blank line; nothing reads them.
            return Ok(body);
        }
        body.extend(limited.exact(size)?);
        if !limited.line()?.is_empty() {
            return Err("The server sent a malformed chunk.".into());
        }
    }
}

/// The MIME type a file's extension says, as a browser needs it to run or draw the file.
pub fn mime(path: &std::path::Path) -> &'static str {
    match path.extension().and_then(|extension| extension.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("html" | "htm") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json" | "map") => "application/json",
        Some("webmanifest") => "application/manifest+json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("avif") => "image/avif",
        Some("ico") => "image/x-icon",
        Some("woff") => "font/woff",
        Some("woff2") => "font/woff2",
        Some("ttf") => "font/ttf",
        Some("otf") => "font/otf",
        Some("wasm") => "application/wasm",
        Some("txt") => "text/plain; charset=utf-8",
        Some("xml") => "application/xml",
        Some("mp3") => "audio/mpeg",
        Some("wav") => "audio/wav",
        Some("mp4") => "video/mp4",
        Some("webm") => "video/webm",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A one-shot upstream: answers each connection with `respond(request head)` as raw bytes.
    pub fn upstream(respond: impl Fn(&str) -> Vec<u8> + Send + 'static) -> (Authority, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let thread = std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let Some(lines) = read_head(&mut BufReader::new(&mut stream)) else { continue };
                if lines[0].starts_with("GET /stop ") {
                    break;
                }
                let _ = stream.write_all(&respond(&lines.join("\n")));
            }
        });
        (Authority { host: "127.0.0.1".into(), port }, thread)
    }

    pub fn stop(authority: &Authority, thread: std::thread::JoinHandle<()>) {
        let _ = open(authority, "/stop", &[], Duration::from_secs(1));
        thread.join().unwrap();
    }
}
