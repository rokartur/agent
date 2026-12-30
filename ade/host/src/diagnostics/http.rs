//! One HTTP request: a JSON body posted to an OTLP receiver (OPS-09). `ade-tauri` has no HTTP client among its
//! dependencies, so a plain `http://` endpoint is spoken to over a `TcpStream` and an `https://` one through the
//! system's `curl`. `curl` gets the address and the headers on its standard input, never among its arguments, where
//! every user of the machine could read them. Neither path follows a redirect.

use std::io::{Read as _, Write as _};
use std::net::{TcpStream, ToSocketAddrs as _};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Headers the request sets itself; one from the environment with the same name is left out.
const OWN_HEADERS: &[&str] = &["host", "content-type", "content-length", "connection", "transfer-encoding", "user-agent", "expect"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Url {
    pub https: bool,
    /// The host without the brackets of an IPv6 address.
    pub host: String,
    pub port: u16,
    /// The host as the address wrote it, with its port when it names one: the `Host` header.
    pub authority: String,
    /// The path and query, `/` when the address has neither.
    pub path: String,
}

/// Reads an `http://` or `https://` address. The error says what to change.
pub fn parse(url: &str) -> Result<Url, String> {
    let rest = url.get(..8).filter(|scheme| scheme.eq_ignore_ascii_case("https://")).map(|_| (true, &url[8..]));
    let rest = rest.or_else(|| url.get(..7).filter(|scheme| scheme.eq_ignore_ascii_case("http://")).map(|_| (false, &url[7..])));
    let Some((https, rest)) = rest else { return Err("Enter an address that starts with http:// or https://.".into()) };
    if url.chars().any(|char| char.is_whitespace() || char.is_control()) {
        return Err("The address holds a space or a control character.".into());
    }
    let rest = rest.split('#').next().unwrap_or_default();
    let end = rest.find(['/', '?']).unwrap_or(rest.len());
    let (authority, path) = rest.split_at(end);
    if authority.contains('@') {
        return Err("The address carries a user name or password. Put credentials in OTEL_EXPORTER_OTLP_HEADERS: a saved address is kept as plain text and sent without headers.".into());
    }
    let (host, port) = match authority.strip_prefix('[') {
        Some(bracketed) => {
            let (host, after) = bracketed.split_once(']').ok_or("The address has an IPv6 host with no closing bracket.")?;
            (host, after.strip_prefix(':'))
        }
        None => match authority.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        },
    };
    if host.is_empty() {
        return Err("The address has no host.".into());
    }
    let port = match port {
        Some(port) => port.parse::<u16>().ok().filter(|port| *port > 0).ok_or("The address has a port that is not a number from 1 to 65535.")?,
        None if https => 443,
        None => 80,
    };
    let path = if path.starts_with('/') { path.to_string() } else { format!("/{path}") };
    Ok(Url { https, host: host.to_string(), port, authority: authority.to_string(), path })
}

pub struct Request<'a> {
    pub url: &'a str,
    /// Sent as given, except the ones the request sets itself.
    pub headers: &'a [(String, String)],
    pub body: &'a [u8],
    pub timeout: Duration,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// No answer within the time allowed.
    TimedOut,
    /// No connection, or an answer that is not HTTP; the text says which.
    Unreachable(String),
    /// The address or a header cannot be sent at all.
    Invalid(String),
}

/// Posts `request.body` as JSON and returns the status the receiver answered with, whatever it is.
pub fn post(request: &Request) -> Result<u16, Failure> {
    let url = parse(request.url).map_err(Failure::Invalid)?;
    let headers = headers(request.headers)?;
    if url.https { post_curl(request, &headers, "=https") } else { post_plain(url, &headers, request.body.to_vec(), request.timeout) }
}

/// The headers that go out: none the request sets itself, none that could end a line early.
fn headers(given: &[(String, String)]) -> Result<Vec<(String, String)>, Failure> {
    let token = |name: &str| !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte));
    let mut headers = Vec::new();
    for (name, value) in given {
        if !token(name) || value.chars().any(|char| char.is_control()) {
            return Err(Failure::Invalid(format!("The header {} cannot be sent: its name or value holds a character HTTP does not allow.", ade_core::log::redact(name))));
        }
        if !OWN_HEADERS.contains(&name.to_ascii_lowercase().as_str()) {
            headers.push((name.clone(), value.trim().to_string()));
        }
    }
    Ok(headers)
}

fn user_agent() -> String {
    format!("Agent/{}", env!("CARGO_PKG_VERSION"))
}

/// The request over a socket. It runs on a thread of its own: a name lookup has no time limit of its own, and the
/// caller must have its answer by `timeout`.
fn post_plain(url: Url, headers: &[(String, String)], body: Vec<u8>, timeout: Duration) -> Result<u16, Failure> {
    let mut head =
        format!("POST {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n", url.path, url.authority, user_agent(), body.len());
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    let deadline = Instant::now() + timeout;
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(exchange(&url, head.as_bytes(), &body, deadline));
    });
    receive.recv_timeout(timeout).unwrap_or(Err(Failure::TimedOut))
}

fn exchange(url: &Url, head: &[u8], body: &[u8], deadline: Instant) -> Result<u16, Failure> {
    let left = || deadline.checked_duration_since(Instant::now()).filter(|left| !left.is_zero()).ok_or(Failure::TimedOut);
    let failed = |error: std::io::Error| match error.kind() {
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => Failure::TimedOut,
        _ => Failure::Unreachable(error.to_string()),
    };
    let addresses = (url.host.as_str(), url.port).to_socket_addrs().map_err(|error| Failure::Unreachable(format!("Cannot find {}: {error}", url.host)))?;
    let mut last = Failure::Unreachable(format!("{} has no address.", url.host));
    for address in addresses {
        let mut stream = match TcpStream::connect_timeout(&address, left()?) {
            Ok(stream) => stream,
            Err(error) => {
                last = failed(error);
                continue;
            }
        };
        stream.set_write_timeout(Some(left()?)).map_err(failed)?;
        stream.write_all(head).and_then(|()| stream.write_all(body)).map_err(failed)?;
        // The status line is all that is read: the receiver's answer to an export has nothing else the caller uses.
        let mut answer = Vec::new();
        let mut chunk = [0u8; 512];
        while !answer.contains(&b'\n') && answer.len() < 4096 {
            stream.set_read_timeout(Some(left()?)).map_err(failed)?;
            match stream.read(&mut chunk).map_err(failed)? {
                0 => break,
                read => answer.extend_from_slice(&chunk[..read]),
            }
        }
        return status_line(&answer).ok_or_else(|| Failure::Unreachable("The receiver did not answer with HTTP.".into()));
    }
    Err(last)
}

/// The status of `HTTP/1.1 200 OK`.
fn status_line(answer: &[u8]) -> Option<u16> {
    let line = String::from_utf8_lossy(answer.split(|byte| *byte == b'\n').next()?).into_owned();
    let mut words = line.split_whitespace();
    words.next().filter(|version| version.starts_with("HTTP/"))?;
    words.next()?.parse::<u16>().ok().filter(|status| (100..600).contains(status))
}

/// A value inside the double quotes of a `curl --config` line.
fn quoted(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

/// What `curl` reads from its standard input: the address, the headers and where the body is.
fn curl_config(url: &str, headers: &[(String, String)], body: &std::path::Path) -> String {
    let mut config = format!("url = \"{}\"\nrequest = \"POST\"\nuser-agent = \"{}\"\nheader = \"Content-Type: application/json\"\n", quoted(url), quoted(&user_agent()));
    for (name, value) in headers {
        config.push_str(&format!("header = \"{}: {}\"\n", quoted(name), quoted(value)));
    }
    config.push_str(&format!("data-binary = \"@{}\"\n", quoted(&body.to_string_lossy())));
    config
}

/// What `curl`'s exit code and its error line mean. 28 is its time limit.
fn curl_failure(code: Option<i32>, stderr: &str) -> Failure {
    if code == Some(28) {
        return Failure::TimedOut;
    }
    let line = stderr.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or("curl stopped without saying why");
    let line = line.strip_prefix("curl: ").unwrap_or(line);
    Failure::Unreachable(ade_core::log::redact(line))
}

/// The request through `curl`, which may speak only `protocols` (its `--proto` list).
fn post_curl(request: &Request, headers: &[(String, String)], protocols: &str) -> Result<u16, Failure> {
    let cannot = |what: &str, error: std::io::Error| Failure::Unreachable(format!("Cannot {what}: {error}."));
    let mut body = tempfile::NamedTempFile::new().map_err(|error| cannot("keep the export for curl in a temporary file", error))?;
    body.write_all(request.body).and_then(|()| body.flush()).map_err(|error| cannot("keep the export for curl in a temporary file", error))?;
    let seconds = request.timeout.as_secs_f64().max(0.001);
    let mut child = Command::new("curl")
        // First, so no `.curlrc` adds a proxy, a header or `--location` to the request.
        .arg("--disable")
        .args(["--silent", "--show-error", "--config", "-", "--proto", protocols, "--max-redirs", "0"])
        .args(["--max-time", &format!("{seconds:.3}"), "--output", if cfg!(windows) { "NUL" } else { "/dev/null" }, "--write-out", "%{http_code}"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| cannot("run curl, which Agent uses for https:// receivers", error))?;
    let config = curl_config(request.url, headers, body.path());
    if let Some(mut stdin) = child.stdin.take() {
        // A curl that died early closes the pipe; its exit code below says why.
        let _ = stdin.write_all(config.as_bytes());
    }
    let output = child.wait_with_output().map_err(|error| cannot("wait for curl", error))?;
    if !output.status.success() {
        return Err(curl_failure(output.status.code(), &String::from_utf8_lossy(&output.stderr)));
    }
    let status = String::from_utf8_lossy(&output.stdout).trim().parse::<u16>().ok().filter(|status| (100..600).contains(status));
    status.ok_or_else(|| Failure::Unreachable("The receiver did not answer with HTTP.".into()))
}

/// A receiver on this machine for tests: it keeps what it was sent and answers as told. No test talks to any other.
#[cfg(test)]
pub mod test_support {
    use std::io::{BufRead as _, BufReader, Read as _, Write as _};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct Received {
        pub method: String,
        pub path: String,
        /// Names in lower case.
        pub headers: Vec<(String, String)>,
        pub body: String,
    }

    impl Received {
        pub fn header(&self, name: &str) -> Option<&str> {
            self.headers.iter().find(|(header, _)| header == name).map(|(_, value)| value.as_str())
        }
    }

    /// How the receiver answers each request.
    #[derive(Clone, Copy)]
    pub enum Answer {
        Status(u16),
        /// `302` to an address on this receiver.
        Redirect,
    }

    pub struct Receiver {
        pub port: u16,
        received: Arc<Mutex<Vec<Received>>>,
    }

    impl Receiver {
        pub fn start(answer: Answer) -> Receiver {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            let received = Arc::new(Mutex::new(Vec::new()));
            let seen = received.clone();
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let Ok(mut stream) = stream else { break };
                    let seen = seen.clone();
                    std::thread::spawn(move || {
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
                        let mut reader = BufReader::new(stream.try_clone().unwrap());
                        let mut request = Received::default();
                        let mut line = String::new();
                        if reader.read_line(&mut line).unwrap_or(0) == 0 {
                            return;
                        }
                        let mut words = line.split_whitespace();
                        request.method = words.next().unwrap_or_default().to_string();
                        request.path = words.next().unwrap_or_default().to_string();
                        loop {
                            line.clear();
                            if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                                break;
                            }
                            if let Some((name, value)) = line.split_once(':') {
                                request.headers.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
                            }
                        }
                        let length = request.header("content-length").and_then(|length| length.parse::<usize>().ok()).unwrap_or(0);
                        let mut body = vec![0u8; length];
                        let _ = reader.read_exact(&mut body);
                        request.body = String::from_utf8_lossy(&body).into_owned();
                        seen.lock().unwrap().push(request);
                        let answer = match answer {
                            Answer::Status(status) => format!("HTTP/1.1 {status} Answer\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"),
                            Answer::Redirect => format!("HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{port}/elsewhere\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"),
                        };
                        let _ = stream.write_all(answer.as_bytes());
                    });
                }
            });
            Receiver { port, received }
        }

        pub fn url(&self, path: &str) -> String {
            format!("http://127.0.0.1:{}{path}", self.port)
        }

        pub fn received(&self) -> Vec<Received> {
            self.received.lock().unwrap().clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::{Answer, Receiver};
    use super::*;

    fn request<'a>(url: &'a str, headers: &'a [(String, String)], body: &'a [u8]) -> Request<'a> {
        Request { url, headers, body, timeout: Duration::from_secs(5) }
    }

    fn header(name: &str, value: &str) -> (String, String) {
        (name.to_string(), value.to_string())
    }

    #[test]
    fn a_header_cannot_replace_the_requests_own_or_smuggle_a_line() {
        let receiver = Receiver::start(Answer::Status(200));
        let headers = [header("Host", "evil.invalid"), header("Content-Length", "0"), header("content-type", "text/plain"), header("X-Kept", "yes")];
        assert_eq!(post(&request(&receiver.url("/"), &headers, b"{}")), Ok(200));
        let received = &receiver.received()[0];
        assert_eq!(received.headers.iter().filter(|(name, _)| name == "host" || name == "content-length" || name == "content-type").count(), 3, "each of the request's own headers once");
        assert_eq!((received.header("content-type"), received.header("x-kept"), received.body.as_str()), (Some("application/json"), Some("yes"), "{}"));
        for (name, value) in [("X-Bad\r\nX-Injected", "1"), ("X-Bad", "1\r\nX-Injected: 1"), ("", "1"), ("X Bad", "1")] {
            let refused = post(&request(&receiver.url("/"), &[header(name, value)], b"{}"));
            assert!(matches!(refused, Err(Failure::Invalid(_))), "{name:?}: {refused:?}");
        }
        assert_eq!(receiver.received().len(), 1, "a refused header sends nothing");
    }

    #[test]
    fn a_redirect_is_an_answer_and_is_not_followed() {
        let receiver = Receiver::start(Answer::Redirect);
        assert_eq!(post(&request(&receiver.url("/v1/traces"), &[header("Authorization", "Bearer fake-header-value")], b"{}")), Ok(302));
        assert_eq!(receiver.received().iter().map(|request| request.path.as_str()).collect::<Vec<_>>(), ["/v1/traces"], "nothing went to the other address");
    }
}
