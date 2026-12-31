//! HTTP/1.1 as client access speaks it: one request per connection, a body only with its length and only up to what
//! its route allows, and an event stream that ends when the connection does. No chunked requests, no keep-alive, no
//! upgrade: less to get wrong on a port other programs on this computer can reach.

use std::io::{Read, Write};

use flate2::Compression;
use flate2::write::GzEncoder;
use serde_json::{Value, json};

pub const MAX_HEAD_BYTES: usize = 16 * 1024;
/// A smaller answer travels in the first packet either way.
const PACK_FROM: usize = 1024;
/// Half the CPU time of the usual 6 for 2% more bytes: a 5 MB transcript takes 46 ms, not 90.
const PACK_LEVEL: Compression = Compression::new(4);

/// A request's line and headers, and the bytes read past them.
#[derive(Debug)]
pub struct Head {
    pub method: String,
    /// The path, percent-encoded as it came, without the query.
    pub path: String,
    pub query: String,
    /// Names in lower case.
    pub headers: Vec<(String, String)>,
    rest: Vec<u8>,
}

impl Head {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
    }

    pub fn all(&self, name: &str) -> Vec<&str> {
        self.headers.iter().filter(|(key, _)| key == name).map(|(_, value)| value.as_str()).collect()
    }

    /// The token of `Authorization: Bearer`.
    pub fn bearer(&self) -> Option<&str> {
        let (scheme, token) = self.header("authorization")?.split_once(' ')?;
        scheme.eq_ignore_ascii_case("bearer").then(|| token.trim())
    }

    /// The value of cookie `name`.
    pub fn cookie(&self, name: &str) -> Option<&str> {
        self.all("cookie").into_iter().flat_map(|header| header.split(';')).filter_map(|pair| pair.trim().split_once('=')).find(|(key, _)| *key == name).map(|(_, value)| value)
    }

    /// Whether the client reads gzip. One that names it only through `*` gets the answer as it is, which is always allowed.
    pub fn takes_gzip(&self) -> bool {
        self.all("accept-encoding").into_iter().flat_map(|header| header.split(',')).any(|entry| {
            let (coding, weight) = entry.split_once(';').unwrap_or((entry, "q=1"));
            let weight = weight.trim().to_ascii_lowercase();
            coding.trim().eq_ignore_ascii_case("gzip") && weight.strip_prefix("q=").and_then(|weight| weight.parse::<f32>().ok()).is_some_and(|weight| weight > 0.0)
        })
    }

    /// The value of `name` in the query, percent-decoded.
    pub fn query_value(&self, name: &str) -> Option<String> {
        self.query.split('&').filter_map(|pair| pair.split_once('=')).find(|(key, _)| *key == name).and_then(|(_, value)| percent_decode(value))
    }

    /// The body's length as the request declares it. A request that sends a body any other way is refused.
    pub fn content_length(&self) -> Result<usize, Response> {
        if self.header("transfer-encoding").is_some() {
            return Err(Response::error(501, "unsupported", "Send the body with a Content-Length."));
        }
        match self.all("content-length").as_slice() {
            [] => Ok(0),
            [length] => length.parse().map_err(|_| Response::error(400, "bad_request", "The Content-Length is not a number.")),
            _ => Err(Response::error(400, "bad_request", "The request has two Content-Length headers.")),
        }
    }

    /// Reads the body, of at most `limit` bytes.
    pub fn body(&mut self, stream: &mut (impl Read + ?Sized), limit: usize) -> Result<Vec<u8>, Response> {
        let length = self.content_length()?;
        if length > limit {
            return Err(Response::error(413, "too_large", &format!("The request body is larger than the {limit} bytes this accepts.")));
        }
        let mut body = std::mem::take(&mut self.rest);
        // Bytes past the declared length would be a second request; none is read.
        body.truncate(length);
        let read = body.len();
        body.resize(length, 0);
        stream.read_exact(&mut body[read..]).map_err(|_| Response::error(400, "bad_request", "The connection closed before the whole body arrived."))?;
        Ok(body)
    }

    /// The body as it arrives, for one too large to hold: what was read past the head, then the connection up to the
    /// declared length, which is at most `limit`.
    pub fn stream<'a>(&mut self, stream: &'a mut dyn Read, limit: u64) -> Result<(u64, impl Read + use<'a>), Response> {
        let length = self.content_length()? as u64;
        if length > limit {
            return Err(Response::error(413, "too_large", &format!("The request body is larger than the {limit} bytes this accepts.")));
        }
        let mut rest = std::mem::take(&mut self.rest);
        rest.truncate(length as usize);
        let left = length - rest.len() as u64;
        Ok((length, std::io::Cursor::new(rest).chain(stream.take(left))))
    }

    /// Reads the body as a JSON object.
    pub fn json(&mut self, stream: &mut (impl Read + ?Sized), limit: usize) -> Result<Value, Response> {
        object(&self.body(stream, limit)?)
    }
}

/// A body as a JSON object; an empty one is an empty object.
pub fn object(body: &[u8]) -> Result<Value, Response> {
    if body.is_empty() {
        return Ok(json!({}));
    }
    match serde_json::from_slice::<Value>(body) {
        Ok(value) if value.is_object() => Ok(value),
        _ => Err(Response::error(400, "bad_request", "The request body is not a JSON object.")),
    }
}

/// Reads a request's line and headers.
pub fn read_head(stream: &mut (impl Read + ?Sized)) -> Result<Head, Response> {
    let mut bytes = Vec::new();
    let mut buffer = [0u8; 2048];
    let end = loop {
        if let Some(end) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
            break end;
        }
        if bytes.len() > MAX_HEAD_BYTES {
            return Err(Response::error(431, "too_large", "The request headers are too large."));
        }
        match stream.read(&mut buffer) {
            Ok(0) | Err(_) => return Err(Response::error(400, "bad_request", "The request did not arrive whole.")),
            Ok(read) => bytes.extend_from_slice(&buffer[..read]),
        }
    };
    let bad = || Response::error(400, "bad_request", "The request does not read as HTTP/1.1.");
    let text = std::str::from_utf8(&bytes[..end]).map_err(|_| bad())?;
    let mut lines = text.split("\r\n");
    let mut parts = lines.next().unwrap_or_default().split(' ');
    let (Some(method), Some(target), Some(version), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else { return Err(bad()) };
    if !version.starts_with("HTTP/1.") || !target.starts_with('/') || target.bytes().any(|byte| byte.is_ascii_control()) {
        return Err(bad());
    }
    let mut headers = Vec::new();
    for line in lines {
        let (name, value) = line.split_once(':').ok_or_else(bad)?;
        // A space before the colon is how one header is passed off as another to a proxy that reads it differently.
        if name.is_empty() || name.bytes().any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control()) {
            return Err(bad());
        }
        headers.push((name.to_ascii_lowercase(), value.trim().to_string()));
    }
    let target = target.split('#').next().unwrap_or_default();
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    Ok(Head { method: method.to_string(), path: path.to_string(), query: query.to_string(), headers, rest: bytes[end + 4..].to_vec() })
}

/// `text` with its `%xx` decoded; None when it is not UTF-8 or names a control character.
pub fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let hex = text.get(at + 1..at + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).ok().filter(|decoded| !decoded.chars().any(char::is_control))
}

#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}

impl Response {
    pub fn json(status: u16, value: &Value) -> Response {
        Response { status, headers: vec![("Content-Type", "application/json".into()), ("Cache-Control", "no-store".into())], body: value.to_string().into_bytes() }
    }

    /// An error a client reads: its `code` for the program, its `message` for the person.
    pub fn error(status: u16, code: &str, message: &str) -> Response {
        Response::json(status, &json!({"error": {"code": code, "message": message}}))
    }

    /// An error with one more field beside its code and message, such as the scope a call needs.
    pub fn error_with(status: u16, code: &str, message: &str, field: &str, value: Value) -> Response {
        let mut error = json!({"code": code, "message": message});
        error[field] = value;
        Response::json(status, &json!({"error": error}))
    }

    /// What a call returns, as every answer wraps it.
    pub fn result(value: &Value) -> Response {
        Response::json(200, &json!({"result": value}))
    }

    /// Done, with nothing to say.
    pub fn empty() -> Response {
        Response { status: 204, headers: vec![("Cache-Control", "no-store".into())], body: Vec::new() }
    }

    pub fn bytes(mime: &str, body: Vec<u8>) -> Response {
        Response { status: 200, headers: vec![("Content-Type", mime.to_string())], body }
    }

    pub fn with(mut self, name: &'static str, value: impl Into<String>) -> Response {
        self.headers.retain(|(key, _)| *key != name);
        self.headers.push((name, value.into()));
        self
    }

    /// Compressed with `pack` for a client that takes it, when that saves something. Only for an answer without a token,
    /// a pairing code or a cookie: next to text an attacker chose, its size would tell about them (BREACH).
    pub fn packed(mut self, head: &Head, pack: impl FnOnce(&[u8]) -> Vec<u8>) -> Response {
        if self.body.len() < PACK_FROM || !self.headers.iter().any(|(name, value)| *name == "Content-Type" && packs(value)) {
            return self;
        }
        self = self.with("Vary", "Accept-Encoding");
        if !head.takes_gzip() {
            return self;
        }
        self.body = pack(&self.body);
        self.with("Content-Encoding", "gzip")
    }

    pub fn status(mut self, status: u16) -> Response {
        self.status = status;
        self
    }

    #[cfg(test)]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
    }
}

/// Whether a type is text or code. Images, fonts and a file's plain bytes are compressed already, or may be.
fn packs(mime: &str) -> bool {
    mime.starts_with("text/") || matches!(mime, "application/json" | "image/svg+xml")
}

pub fn gzip(body: &[u8]) -> Vec<u8> {
    let mut out = GzEncoder::new(Vec::new(), PACK_LEVEL);
    out.write_all(body).and_then(|()| out.finish()).expect("a Vec takes every write")
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        204 => "No Content",
        302 => "Found",
        303 => "See Other",
        304 => "Not Modified",
        307 => "Temporary Redirect",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        406 => "Not Acceptable",
        409 => "Conflict",
        410 => "Gone",
        413 => "Content Too Large",
        415 => "Unsupported Media Type",
        421 => "Misdirected Request",
        422 => "Unprocessable Content",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ => "Error",
    }
}

/// The headers every answer carries: nothing sniffs it, frames it, caches it past its own rule or learns where the
/// reader came from.
const ALWAYS: [(&str, &str); 5] = [
    ("X-Content-Type-Options", "nosniff"),
    ("X-Frame-Options", "DENY"),
    ("Referrer-Policy", "no-referrer"),
    ("Cross-Origin-Resource-Policy", "same-origin"),
    ("Cross-Origin-Opener-Policy", "same-origin"),
];

fn write_head(out: &mut (impl Write + ?Sized), status: u16, headers: &[(&'static str, String)]) -> std::io::Result<()> {
    write!(out, "HTTP/1.1 {status} {}\r\nConnection: close\r\n", reason(status))?;
    for (name, value) in ALWAYS {
        write!(out, "{name}: {value}\r\n")?;
    }
    for (name, value) in headers {
        // A header value never carries a line break, whatever it was built from.
        let value: String = value.chars().filter(|c| !c.is_control()).collect();
        write!(out, "{name}: {value}\r\n")?;
    }
    Ok(())
}

/// Writes `response`; a HEAD request gets its headers, the length included, without the body.
pub fn write_response(stream: &mut (impl Write + ?Sized), response: &Response, head_only: bool) -> std::io::Result<()> {
    let mut out = std::io::BufWriter::new(stream);
    write_head(&mut out, response.status, &response.headers)?;
    // An answer that has no body by its status says no length either.
    if matches!(response.status, 204 | 304) {
        out.write_all(b"\r\n")?;
        return out.flush();
    }
    write!(out, "Content-Length: {}\r\n\r\n", response.body.len())?;
    if !head_only {
        out.write_all(&response.body)?;
    }
    out.flush()
}

/// Starts an answer whose body follows until the connection closes.
pub fn start_stream(stream: &mut (impl Write + ?Sized), content_type: &str, headers: &[(&'static str, String)]) -> std::io::Result<()> {
    let mut all = vec![("Content-Type", content_type.to_string()), ("Cache-Control", "no-store".to_string()), ("X-Accel-Buffering", "no".to_string())];
    all.extend(headers.iter().cloned());
    write_head(stream, 200, &all)?;
    stream.write_all(b"\r\n")?;
    stream.flush()
}

/// Starts an event stream: the events follow until the connection closes.
pub fn start_events(stream: &mut (impl Write + ?Sized)) -> std::io::Result<()> {
    start_stream(stream, "text/event-stream", &[])
}

/// One event, whose data is a single line of JSON.
pub fn write_event(stream: &mut (impl Write + ?Sized), name: &str, data: &str) -> std::io::Result<()> {
    debug_assert!(!data.contains(['\n', '\r']));
    stream.write_all(format!("event: {name}\ndata: {data}\n\n").as_bytes())?;
    stream.flush()
}

/// An event that says nothing: it keeps a quiet stream open through proxies, finds a closed one, and tells the page
/// the computer is still there, which a comment line would not.
pub fn write_ping(stream: &mut (impl Write + ?Sized)) -> std::io::Result<()> {
    write_event(stream, "ping", "{}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head(text: &str) -> Result<Head, Response> {
        read_head(&mut text.as_bytes())
    }

    #[test]
    fn a_request_that_could_be_read_two_ways_is_refused() {
        for (text, status) in [
            ("POST /api/pair HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\n\r\n", 501),
            ("POST /api/pair HTTP/1.1\r\nHost: x\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\n", 400),
            ("POST /api/pair HTTP/1.1\r\nHost: x\r\nContent-Length: 2\r\nContent-Length: 2\r\n\r\n", 400),
            ("POST /api/pair HTTP/1.1\r\nHost: x\r\nContent-Length: -1\r\n\r\n", 400),
            ("POST /api/pair HTTP/1.1\r\nHost: x\r\nContent-Length: 1, 1\r\n\r\n", 400),
        ] {
            // The connection holds a body for either reading, so only the head refuses it, and nothing of it is read.
            for limit in [10usize, 1] {
                let mut request = head(text).unwrap();
                let mut sent = "ab".as_bytes();
                assert_eq!(request.body(&mut sent, limit).unwrap_err().status, status, "{text}");
                assert_eq!(sent, b"ab", "{text}");
                let mut request = head(text).unwrap();
                let mut sent = "ab".as_bytes();
                assert_eq!(request.stream(&mut sent, limit as u64).map(|_| ()).unwrap_err().status, status, "{text}");
            }
        }
        for text in [
            "GET /a b HTTP/1.1\r\nHost: x\r\n\r\n",
            "GET /a HTTP/2\r\nHost: x\r\n\r\n",
            "GET http://evil.example/a HTTP/1.1\r\nHost: x\r\n\r\n",
            "GET /a HTTP/1.1\r\nHost : x\r\n\r\n",
            "GET /a HTTP/1.1\r\nno colon\r\n\r\n",
            "GET /a HTTP/1.1\r\n: empty\r\n\r\n",
            "GET /a\x01 HTTP/1.1\r\nHost: x\r\n\r\n",
            "GET /a HTTP/1.1\r\nHost: x\r\n",
            "",
        ] {
            assert_eq!(head(text).unwrap_err().status, 400, "{text:?}");
        }
        let long = format!("GET /a HTTP/1.1\r\nHost: x\r\nX-Long: {}\r\n\r\n", "a".repeat(MAX_HEAD_BYTES * 2));
        assert_eq!(head(&long).unwrap_err().status, 431);
    }

    #[test]
    fn gzip_is_for_a_client_that_names_it_and_does_not_refuse_it() {
        for (accepts, takes) in [
            ("gzip", true),
            ("gzip, deflate, br, zstd", true),
            ("br;q=1.0, GZIP ; Q=0.5", true),
            ("deflate\r\nAccept-Encoding: gzip", true),
            ("gzip;q=0", false),
            ("br, gzip; q=0.000", false),
            ("gzip;q=much", false),
            ("br, x-notgzip", false),
            ("identity", false),
            ("*", false),
            ("", false),
        ] {
            assert_eq!(head(&format!("GET /a HTTP/1.1\r\nHost: x\r\nAccept-Encoding: {accepts}\r\n\r\n")).unwrap().takes_gzip(), takes, "{accepts:?}");
        }
        assert!(!head("GET /a HTTP/1.1\r\nHost: x\r\n\r\n").unwrap().takes_gzip());
    }

    #[test]
    fn only_a_text_large_enough_to_gain_is_compressed() {
        let asks = head("GET /a HTTP/1.1\r\nHost: x\r\nAccept-Encoding: gzip\r\n\r\n").unwrap();
        for (mime, length, packed) in [
            ("application/json", 1024, true),
            ("text/css; charset=utf-8", 1024, true),
            ("application/json", 1023, false),
            ("image/png", 4096, false),
            ("font/woff2", 4096, false),
            ("application/octet-stream", 4096, false),
        ] {
            let response = Response::bytes(mime, vec![b'a'; length]).packed(&asks, gzip);
            assert_eq!((response.header("Content-Encoding"), response.header("Vary")), if packed { (Some("gzip"), Some("Accept-Encoding")) } else { (None, None) }, "{mime} {length}");
            assert_eq!(response.body.len() < length, packed, "{mime} {length}");
        }
    }
}
