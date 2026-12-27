//! HTTP/1.1 to a linked computer's client access listener: one request per connection, as that listener speaks it,
//! TLS by rustls for an `https://` route, and no redirect followed. Nothing here keeps a token: a call carries one
//! when its caller gives it, and the route it goes to was checked first (`peer.rs`).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use super::address::Origin;

/// The most an answer may hold: a long transcript is the largest.
pub const MAX_ANSWER: usize = 32 * 1024 * 1024;
const MAX_HEAD: usize = 64 * 1024;
/// The most one event of a stream may hold.
const MAX_EVENT: usize = 8 * 1024 * 1024;
/// A stream that says nothing for this long is gone: the listener writes to a quiet stream every 15 seconds.
pub const STREAM_SILENCE: Duration = Duration::from_secs(45);

/// A request to a linked computer.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub method: &'static str,
    pub path: String,
    /// The link's token, for a route that proved it is the linked computer.
    pub token: Option<String>,
    pub body: Option<Value>,
    pub(super) deferred: bool,
}

impl Call {
    pub fn get(path: &str) -> Call {
        Call { method: "GET", path: path.into(), token: None, deferred: false, body: None }
    }

    pub fn post(path: &str, body: Value) -> Call {
        Call { method: "POST", path: path.into(), token: None, deferred: false, body: Some(body) }
    }

    pub fn with_token(mut self, token: &str) -> Call {
        self.token = Some(token.to_string());
        self
    }
}

/// What a linked computer answered.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub status: u16,
    pub body: Vec<u8>,
}

impl Answer {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    /// The `result` of a successful answer.
    pub fn result(&self) -> Value {
        self.json().get("result").cloned().unwrap_or(Value::Null)
    }

    /// The error's code and message, as client access writes them.
    pub fn error(&self) -> (String, String) {
        let json = self.json();
        let field = |name: &str| json["error"][name].as_str().unwrap_or_default().to_string();
        (field("code"), field("message"))
    }

    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// Why nothing usable came back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Nothing answered in time, or not as HTTP.
    Unreachable(String),
    /// TLS refused the computer's certificate. Trying again does not help.
    Certificate(String),
}

impl Fault {
    pub fn message(&self) -> &str {
        match self {
            Fault::Unreachable(message) | Fault::Certificate(message) => message,
        }
    }
}

/// How requests reach linked computers; the tests put a computer of their own behind it.
pub trait Transport: Send + Sync {
    /// One request and its answer, which may take `timeout`; the connection opens within the origin's own timeout,
    /// or `timeout` when that is shorter.
    fn send(&self, origin: &Origin, call: &Call, timeout: Duration) -> Result<Answer, Fault>;
    /// Opens an event stream and gives each event to `event`, as its name and data, until `event` returns false or
    /// the stream ends. The status is returned when it is not 200, with no event read.
    fn events(&self, origin: &Origin, call: &Call, event: &mut dyn FnMut(&str, &str) -> bool) -> Result<u16, Fault>;
}

/// `send`, and once more after a second unless the certificate was refused, as T3 Code's routes are tried.
pub fn send_retrying(transport: &dyn Transport, origin: &Origin, call: &Call, timeout: Duration, pause: Duration) -> Result<Answer, Fault> {
    match transport.send(origin, call, timeout) {
        Err(Fault::Unreachable(_)) => {
            std::thread::sleep(pause);
            transport.send(origin, call, timeout)
        }
        other => other,
    }
}

/// The network: TCP, and TLS with the public roots and the system's own, read the first time one is needed: with
/// linked environments off, nothing is read.
pub struct Net {
    tls: std::sync::OnceLock<Arc<rustls::ClientConfig>>,
}

impl Default for Net {
    fn default() -> Self {
        Net::new()
    }
}

impl Net {
    pub fn new() -> Net {
        Net { tls: std::sync::OnceLock::new() }
    }

    fn tls(&self) -> Arc<rustls::ClientConfig> {
        self.tls.get_or_init(Net::config).clone()
    }

    fn config() -> Arc<rustls::ClientConfig> {
        let mut roots = rustls::RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        // A company's own authority, or one the user trusts in the system: Tailscale's certificates need neither.
        let native = rustls_native_certs::load_native_certs();
        roots.add_parsable_certificates(native.certs);
        // rustls's own default, with its post-quantum key exchange first.
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let config =
            rustls::ClientConfig::builder_with_provider(provider).with_safe_default_protocol_versions().expect("aws-lc-rs offers TLS 1.2 and 1.3").with_root_certificates(roots).with_no_client_auth();
        Arc::new(config)
    }

    /// A connection to `origin`, given `timeout` to open and `quiet` for each read after.
    fn connect(&self, origin: &Origin, timeout: Duration, quiet: Duration) -> Result<Box<dyn ReadWrite>, Fault> {
        let shown = origin.origin();
        let unreachable = |detail: &str| Fault::Unreachable(format!("{shown} did not answer ({detail})."));
        let addresses: Vec<_> = (origin.host.as_str(), origin.port).to_socket_addrs().map_err(|_| unreachable("its name does not resolve"))?.collect();
        let mut last = unreachable("no address");
        for address in addresses {
            match TcpStream::connect_timeout(&address, timeout) {
                Ok(tcp) => {
                    let _ = tcp.set_read_timeout(Some(quiet));
                    let _ = tcp.set_write_timeout(Some(timeout));
                    let _ = tcp.set_nodelay(true);
                    if !origin.https {
                        return Ok(Box::new(tcp));
                    }
                    let name = rustls::pki_types::ServerName::try_from(origin.host.clone()).map_err(|_| unreachable("its name is not one TLS takes"))?;
                    let connection = rustls::ClientConnection::new(self.tls(), name).map_err(|error| unreachable(&error.to_string()))?;
                    return Ok(Box::new(rustls::StreamOwned::new(connection, tcp)));
                }
                Err(error) if error.kind() == std::io::ErrorKind::TimedOut => last = unreachable("timed out"),
                Err(_) => last = unreachable("connection refused"),
            }
        }
        Err(last)
    }
}

trait ReadWrite: Read + Write + Send {}
impl<T: Read + Write + Send> ReadWrite for T {}

/// What went wrong with a connection, as a fault: a refused certificate apart from the rest.
fn fault(origin: &Origin, error: &std::io::Error) -> Fault {
    if let Some(tls) = error.get_ref().and_then(|inner| inner.downcast_ref::<rustls::Error>())
        && matches!(tls, rustls::Error::InvalidCertificate(_) | rustls::Error::NoCertificatesPresented)
    {
        return Fault::Certificate(format!("{} has a certificate this computer does not trust ({tls}). Use its Tailscale or https address with a valid certificate.", origin.origin()));
    }
    let detail = match error.kind() {
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => "timed out".to_string(),
        std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::UnexpectedEof => "the connection closed".to_string(),
        _ => error.to_string(),
    };
    Fault::Unreachable(format!("{} did not answer ({detail}).", origin.origin()))
}

fn request_bytes(origin: &Origin, call: &Call, accept: &str) -> Vec<u8> {
    let mut head = format!("{} {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: Agent-linked-environments/1\r\nAccept: {accept}\r\nConnection: close\r\n", call.method, call.path, origin.authority());
    if call.deferred {
        head.push_str("Agent-Tool-Exposure: deferred-proxy\r\n");
    }
    if let Some(token) = &call.token {
        head.push_str(&format!("Authorization: Bearer {token}\r\n"));
    }
    let body = match (&call.body, call.method) {
        (Some(body), _) => body.to_string().into_bytes(),
        (None, "GET" | "HEAD") => Vec::new(),
        (None, _) => b"{}".to_vec(),
    };
    if !body.is_empty() {
        head.push_str(&format!("Content-Type: application/json\r\nContent-Length: {}\r\n", body.len()));
    }
    head.push_str("\r\n");
    let mut bytes = head.into_bytes();
    bytes.extend_from_slice(&body);
    bytes
}

/// One line of an answer's head, of what is left of `MAX_HEAD`.
fn head_line(reader: &mut dyn BufRead, line: &mut String, total: &mut usize) -> std::io::Result<()> {
    line.clear();
    let read = (&mut *reader).take((MAX_HEAD - (*total).min(MAX_HEAD)) as u64).read_line(line)?;
    *total += read;
    if read == 0 || !line.ends_with('\n') {
        return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "the answer ended early"));
    }
    Ok(())
}

/// The status and headers of an answer, read up to its body.
fn read_head(reader: &mut dyn BufRead) -> std::io::Result<(u16, Vec<(String, String)>)> {
    let invalid = || std::io::Error::new(std::io::ErrorKind::InvalidData, "the answer is not HTTP");
    let (mut line, mut total) = (String::new(), 0);
    head_line(reader, &mut line, &mut total)?;
    let mut parts = line.trim_end().splitn(3, ' ');
    let (version, status) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
    if !version.starts_with("HTTP/1.") {
        return Err(invalid());
    }
    let status: u16 = status.parse().map_err(|_| invalid())?;
    let mut headers = Vec::new();
    loop {
        head_line(reader, &mut line, &mut total)?;
        let trimmed = line.trim_end();
        if trimmed.is_empty() {
            return Ok((status, headers));
        }
        let (name, value) = trimmed.split_once(':').ok_or_else(invalid)?;
        headers.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
    }
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
}

/// A chunked body, as a proxy in front of the listener may send it.
struct Chunked<R> {
    inner: R,
    left: usize,
    done: bool,
}

impl<R: BufRead> Read for Chunked<R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if self.done || buffer.is_empty() {
            return Ok(0);
        }
        if self.left == 0 {
            let mut line = String::new();
            (&mut self.inner).take(1024).read_line(&mut line)?;
            let size = line.trim().split(';').next().unwrap_or_default();
            self.left = usize::from_str_radix(size, 16).map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "a chunk's size does not read"))?;
            if self.left == 0 {
                self.done = true;
                return Ok(0);
            }
        }
        let wanted = buffer.len().min(self.left);
        let read = self.inner.read(&mut buffer[..wanted])?;
        if read == 0 {
            return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "the answer ended inside a chunk"));
        }
        self.left -= read;
        if self.left == 0 {
            let mut end = [0u8; 2];
            self.inner.read_exact(&mut end)?;
        }
        Ok(read)
    }
}

/// The body that follows a head: by its length, in chunks, or up to the end of the connection.
fn body_reader<'a>(reader: Box<dyn BufRead + 'a>, status: u16, headers: &[(String, String)]) -> std::io::Result<Box<dyn BufRead + 'a>> {
    if matches!(status, 204 | 304) {
        return Ok(Box::new(std::io::empty()));
    }
    if header(headers, "transfer-encoding").is_some_and(|value| value.to_ascii_lowercase().contains("chunked")) {
        return Ok(Box::new(BufReader::new(Chunked { inner: reader, left: 0, done: false })));
    }
    match header(headers, "content-length") {
        Some(length) => {
            let length: u64 = length.parse().map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "the length does not read"))?;
            Ok(Box::new(reader.take(length)))
        }
        None => Ok(reader),
    }
}

fn read_limited(reader: &mut dyn Read, limit: usize) -> std::io::Result<Vec<u8>> {
    let mut body = Vec::new();
    reader.take(limit as u64 + 1).read_to_end(&mut body)?;
    if body.len() > limit {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "the answer is larger than this computer takes"));
    }
    Ok(body)
}

/// Reads an event stream's events into `event` until it returns false or the stream ends.
pub fn read_events(reader: &mut dyn BufRead, event: &mut dyn FnMut(&str, &str) -> bool) -> std::io::Result<()> {
    let (mut name, mut data) = (String::new(), String::new());
    let mut line = String::new();
    loop {
        line.clear();
        if (&mut *reader).take(MAX_EVENT as u64).read_line(&mut line)? == 0 {
            return Ok(());
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            if (!name.is_empty() || !data.is_empty()) && !event(if name.is_empty() { "message" } else { &name }, &data) {
                return Ok(());
            }
            name.clear();
            data.clear();
        } else if let Some(value) = trimmed.strip_prefix("event:") {
            name = value.trim().to_string();
        } else if let Some(value) = trimmed.strip_prefix("data:") {
            if !data.is_empty() {
                data.push('\n');
            }
            data.push_str(value.strip_prefix(' ').unwrap_or(value));
            if data.len() > MAX_EVENT {
                return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "an event is larger than this computer takes"));
            }
        }
    }
}

impl Transport for Net {
    fn send(&self, origin: &Origin, call: &Call, timeout: Duration) -> Result<Answer, Fault> {
        // A computer that is there connects within its own timeout; the answer may take as long as the call allows.
        let mut connection = self.connect(origin, origin.timeout().min(timeout), timeout)?;
        connection.write_all(&request_bytes(origin, call, "application/json")).and_then(|()| connection.flush()).map_err(|error| fault(origin, &error))?;
        let mut reader: Box<dyn BufRead> = Box::new(BufReader::new(connection));
        let (status, headers) = read_head(&mut reader).map_err(|error| fault(origin, &error))?;
        if (300..400).contains(&status) {
            return Err(Fault::Unreachable(format!("{} answered with a redirect, which a link does not follow. Use the address it redirects to.", origin.origin())));
        }
        let mut body = body_reader(reader, status, &headers).map_err(|error| fault(origin, &error))?;
        let body = read_limited(&mut body, MAX_ANSWER).map_err(|error| fault(origin, &error))?;
        Ok(Answer { status, body })
    }

    fn events(&self, origin: &Origin, call: &Call, event: &mut dyn FnMut(&str, &str) -> bool) -> Result<u16, Fault> {
        let mut connection = self.connect(origin, origin.timeout(), STREAM_SILENCE)?;
        connection.write_all(&request_bytes(origin, call, "text/event-stream")).and_then(|()| connection.flush()).map_err(|error| fault(origin, &error))?;
        let mut reader: Box<dyn BufRead> = Box::new(BufReader::new(connection));
        let (status, headers) = read_head(&mut reader).map_err(|error| fault(origin, &error))?;
        if status != 200 {
            return Ok(status);
        }
        let mut body = body_reader(reader, status, &headers).map_err(|error| fault(origin, &error))?;
        read_events(&mut body, event).map_err(|error| fault(origin, &error))?;
        Ok(status)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// An answer as the listener writes it: its length, then its body.
    fn answer(status: &str, body: &str) -> Vec<u8> {
        format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).into_bytes()
    }

    /// A computer that answers each connection with `answer` after reading the request's head, and hands the
    /// request it read to the test.
    fn serve(answers: Vec<Vec<u8>>) -> (Origin, std::sync::mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (heard, requests) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for answer in answers {
                let Ok((mut stream, _)) = listener.accept() else { return };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request = String::new();
                let mut length = 0usize;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap_or(0);
                    }
                    request.push_str(&line);
                }
                let mut body = vec![0u8; length];
                let _ = reader.read_exact(&mut body);
                request.push_str(&String::from_utf8_lossy(&body));
                let _ = heard.send(request);
                let _ = stream.write_all(&answer);
            }
        });
        (super::super::address::parse(&format!("http://127.0.0.1:{port}")).unwrap(), requests)
    }

    #[test]
    fn tls_is_set_up_only_when_first_needed_and_offers_the_post_quantum_key_exchange_first() {
        let net = Net::new();
        assert!(net.tls.get().is_none(), "nothing is loaded while no link uses https");
        let groups: Vec<_> = net.tls().crypto_provider().kx_groups.iter().map(|group| group.name()).collect();
        assert_eq!(groups.first(), Some(&rustls::NamedGroup::X25519MLKEM768), "{groups:?}");
        assert!(groups.contains(&rustls::NamedGroup::X25519), "a computer without it still connects: {groups:?}");
        assert!(net.tls.get().is_some());
    }

    #[test]
    fn a_call_is_one_request_with_its_host_token_and_body_and_the_answer_is_read_by_its_length() {
        let mut first = answer("200 OK", r#"{"result":"ok"}"#);
        first.extend_from_slice(b"EXTRA");
        let (origin, requests) = serve(vec![first]);
        let answer = Net::new().send(&origin, &Call::post("/client/v1/x/links/me", serde_json::json!({"a": 1})).with_token("t0k3n"), Duration::from_secs(3)).unwrap();
        assert_eq!((answer.status, answer.result()), (200, serde_json::json!("ok")));
        let request = requests.recv().unwrap();
        assert!(request.starts_with("POST /client/v1/x/links/me HTTP/1.1\r\n"), "{request}");
        assert!(request.contains(&format!("Host: {}\r\n", origin.authority())) && request.contains("Authorization: Bearer t0k3n\r\n") && request.contains("Content-Length: 7\r\n"));
        assert!(request.ends_with("{\"a\":1}"));
    }

    #[test]
    fn a_chunked_answer_and_an_error_answer_read_too() {
        let (origin, _requests) = serve(vec![
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\n{\"res\r\na\r\nult\":true}\r\n0\r\n\r\n".to_vec(),
            answer("401 Unauthorized", r#"{"error":{"code":"revoked","message":"It was gone."}}"#),
        ]);
        let net = Net::new();
        assert_eq!(net.send(&origin, &Call::get("/x"), Duration::from_secs(3)).unwrap().result(), serde_json::json!(true));
        let refused = net.send(&origin, &Call::get("/x"), Duration::from_secs(3)).unwrap();
        assert_eq!((refused.status, refused.error()), (401, ("revoked".to_string(), "It was gone.".to_string())));
    }

    #[test]
    fn a_redirect_is_not_followed_and_what_is_not_http_is_unreachable() {
        let (origin, _requests) = serve(vec![b"HTTP/1.1 302 Found\r\nLocation: https://elsewhere.example\r\nContent-Length: 0\r\n\r\n".to_vec(), b"SSH-2.0-OpenSSH_9.9\r\n".to_vec()]);
        let net = Net::new();
        let Err(Fault::Unreachable(message)) = net.send(&origin, &Call::get("/x"), Duration::from_secs(3)) else { panic!("followed a redirect") };
        assert!(message.contains("redirect") && !message.contains("elsewhere"), "{message}");
        assert!(matches!(net.send(&origin, &Call::get("/x"), Duration::from_secs(3)), Err(Fault::Unreachable(_))));
    }

    #[test]
    fn nothing_listening_is_unreachable_and_a_silent_computer_times_out() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let closed = super::super::address::parse(&format!("http://127.0.0.1:{port}")).unwrap();
        let Err(Fault::Unreachable(message)) = Net::new().send(&closed, &Call::get("/x"), Duration::from_secs(1)) else { panic!() };
        assert!(message.starts_with(&format!("http://127.0.0.1:{port} did not answer")), "{message}");
        let silent = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = super::super::address::parse(&format!("http://127.0.0.1:{}", silent.local_addr().unwrap().port())).unwrap();
        let started = std::time::Instant::now();
        let Err(Fault::Unreachable(message)) = Net::new().send(&origin, &Call::get("/x"), Duration::from_millis(300)) else { panic!() };
        assert!(message.contains("timed out") && started.elapsed() < Duration::from_secs(3), "{message}");
        drop(silent);
    }

    #[test]
    fn tls_to_a_computer_that_does_not_speak_it_fails_without_a_certificate_fault() {
        let (origin, _requests) = serve(vec![answer("400 Bad Request", "")]);
        let tls = Origin { https: true, ..origin };
        assert!(matches!(Net::new().send(&tls, &Call::get("/x"), Duration::from_secs(2)), Err(Fault::Unreachable(_))));
    }

    #[test]
    fn events_are_read_until_the_reader_has_enough() {
        let (origin, _requests) = serve(vec![
            b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\nevent: hello\ndata: {\"a\":1}\n\n: comment\nevent: updates\ndata: [1]\n\nevent: updates\ndata: [2]\n\n".to_vec(),
            b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n".to_vec(),
        ]);
        let net = Net::new();
        let mut seen = Vec::new();
        let status = net.events(&origin, &Call::get("/events"), &mut |name, data| {
            seen.push(format!("{name}={data}"));
            seen.len() < 2
        });
        assert_eq!((status, seen), (Ok(200), vec!["hello={\"a\":1}".to_string(), "updates=[1]".to_string()]));
        assert_eq!(net.events(&origin, &Call::get("/events"), &mut |_, _| panic!("no event")), Ok(403));
    }

    #[test]
    fn one_retry_after_a_pause_and_none_for_a_refused_certificate() {
        struct Flaky(std::sync::Mutex<Vec<Result<Answer, Fault>>>);
        impl Transport for Flaky {
            fn send(&self, _: &Origin, _: &Call, _: Duration) -> Result<Answer, Fault> {
                self.0.lock().unwrap().remove(0)
            }
            fn events(&self, _: &Origin, _: &Call, _: &mut dyn FnMut(&str, &str) -> bool) -> Result<u16, Fault> {
                unreachable!()
            }
        }
        let origin = super::super::address::parse("https://box.example.ts.net").unwrap();
        let ok = || Ok(Answer { status: 204, body: Vec::new() });
        let flaky = Flaky(std::sync::Mutex::new(vec![Err(Fault::Unreachable("x".into())), ok()]));
        assert!(send_retrying(&flaky, &origin, &Call::get("/"), Duration::ZERO, Duration::ZERO).is_ok());
        let refused = Flaky(std::sync::Mutex::new(vec![Err(Fault::Certificate("bad".into())), ok()]));
        assert_eq!(send_retrying(&refused, &origin, &Call::get("/"), Duration::ZERO, Duration::ZERO), Err(Fault::Certificate("bad".into())));
        assert_eq!(refused.0.lock().unwrap().len(), 1, "not tried again");
    }

    #[test]
    fn an_answer_too_large_is_refused() {
        let mut big = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", MAX_ANSWER + 1).into_bytes();
        big.extend(std::iter::repeat_n(b'a', MAX_ANSWER + 1));
        let (origin, _requests) = serve(vec![big]);
        assert!(matches!(Net::new().send(&origin, &Call::get("/x"), Duration::from_secs(5)), Err(Fault::Unreachable(_))));
    }
}
