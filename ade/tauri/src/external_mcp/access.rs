//! What this module asks of client access, and nothing more: `client_access::Gate` cut to what an MCP endpoint needs.
//! Everything else here is written against this trait, so its rules are checked without the app, and so nothing here
//! can reach past the gate: no session socket, no command of the app outside the gate's closed table, no token store.

use std::cell::RefCell;
use std::io::Write;
use std::time::Duration;

use serde_json::Value;

use crate::client_access::{Client, End, Reply, Response};

/// One step of a client's milestone feed.
pub enum Step {
    /// A record that changes what the session list shows, as the JSON of `{"session": …, "record": …}`.
    Record(String),
    /// Nothing arrived within the wait.
    Idle,
    /// The feed is over: the client was revoked or expired, client access stopped, or the feed fell behind.
    Ended(End),
}

/// The milestone records of every session a client may see, as they happen. A private session's never arrive.
pub trait Source: Send {
    fn next(&mut self, wait: Duration) -> Step;
}

/// A tool of the app's own that this endpoint passes on. The app says what it is called, what it does and what it
/// takes; nothing of it is decided here.
#[derive(Clone, Debug, PartialEq)]
pub struct AppTool {
    pub name: String,
    pub description: String,
    /// The JSON Schema of its arguments: an object that takes nothing it does not name.
    pub schema: Value,
}

pub trait Access {
    /// The address the request used: `http://127.0.0.1:<port>`, or an address the owner declared.
    fn origin(&self) -> &str;
    /// The request came under this computer's own name.
    fn loopback(&self) -> bool;
    /// The request came under a declared `https://` address.
    fn encrypted(&self) -> bool;
    fn now(&self) -> u64;
    /// The paired client `token` belongs to, or the answer that says why there is none.
    fn client_of(&self, token: &str) -> Result<Client, Response>;
    /// Trades the owner's one-time pairing code for a client of kind `agent` and its token.
    fn redeem(&self, code: &str, label: &str) -> Result<(Client, String), Response>;
    /// Whether the gate's closed table has `method`. A tool whose method it lacks is not offered.
    fn offers(&self, method: &str) -> bool;
    /// Calls a method of the gate's closed table as `client`: its scope, then the sessions it names, then the app.
    fn call(&self, client: &Client, method: &str, params: Value) -> Result<Reply, Response>;
    /// Whether `client` may change this computer's projects and Agent's defaults: it has full access, or the most the
    /// managed policy leaves.
    fn full(&self, client: &Client) -> bool;
    fn milestones(&self, client: &Client) -> Result<Box<dyn Source>, Response>;
    /// Revokes `client`, as its own sign-out does.
    fn sign_out(&self, client: &Client) -> Result<(), Response>;
    /// The app's feedback tool, when the app has one to offer an outside client.
    fn feedback_tool(&self) -> Option<AppTool> {
        None
    }
    /// Hands the app a report in the arguments of its feedback tool. `session` is the session it is about, which the
    /// caller has asked the gate about first: the app is never told of a session `client` may not see. `tools` names
    /// what this endpoint offers the client. The app decides what becomes of the report, and refuses in its own words.
    fn feedback(&self, _client: &Client, _session: Option<&str>, _arguments: Value, _tools: &[String]) -> Result<Value, String> {
        Err("This computer takes no feedback from outside.".into())
    }
}

/// Reads the request's body, up to a limit.
pub type Body<'a> = Box<dyn FnOnce(usize) -> Result<Vec<u8>, Response> + 'a>;

/// A request the listener admitted by its `Host` and `Origin`.
pub struct Request<'a> {
    pub method: &'a str,
    /// The path as it came, without the query.
    pub path: &'a str,
    pub query: &'a str,
    /// Names in lower case.
    pub headers: &'a [(String, String)],
    body: RefCell<Option<Body<'a>>>,
}

impl<'a> Request<'a> {
    pub fn new(method: &'a str, path: &'a str, query: &'a str, headers: &'a [(String, String)], body: Body<'a>) -> Request<'a> {
        Request { method, path, query, headers, body: RefCell::new(Some(body)) }
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
    }

    /// The token of `Authorization: Bearer`. A cookie is never read here: nothing a browser sends by itself counts.
    pub fn bearer(&self) -> Option<&str> {
        let value = self.header("authorization")?;
        let (scheme, token) = value.split_once(' ')?;
        (scheme.eq_ignore_ascii_case("bearer") && !token.trim().is_empty()).then(|| token.trim())
    }

    /// A parameter of the query, decoded; None when it is absent or does not decode.
    pub fn param(&self, name: &str) -> Option<String> {
        form(self.query)?.into_iter().find(|(key, _)| key == name).map(|(_, value)| value)
    }

    /// The body, read once. A second read is empty.
    pub fn body(&self, limit: usize) -> Result<Vec<u8>, Response> {
        match self.body.borrow_mut().take() {
            Some(read) => read(limit),
            None => Ok(Vec::new()),
        }
    }
}

/// Writes a body as it is made, to a connection that stays open for it.
pub type Writer = Box<dyn FnOnce(&mut dyn Write) + Send>;

/// What a request gets: an answer, or a body written as it is made.
pub enum Answer {
    Now(Response),
    Stream { content_type: &'static str, headers: Vec<(&'static str, String)>, write: Writer },
}

impl Answer {
    /// The answer, for a test or a caller that knows it is not a stream.
    #[cfg(test)]
    pub fn now(self) -> Response {
        match self {
            Answer::Now(response) => response,
            Answer::Stream { .. } => panic!("the answer is a stream"),
        }
    }
}

impl From<Response> for Answer {
    fn from(response: Response) -> Answer {
        Answer::Now(response)
    }
}

/// The pairs of an `application/x-www-form-urlencoded` text, which a query is too; None when an escape is broken or
/// the bytes are not UTF-8.
pub fn form(text: &str) -> Option<Vec<(String, String)>> {
    text.split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            Some((unescape(key)?, unescape(value)?))
        })
        .collect()
}

fn unescape(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'+' => out.push(b' '),
            b'%' => {
                let pair = text.get(at + 1..at + 3)?;
                out.push(u8::from_str_radix(pair, 16).ok().filter(|_| pair.bytes().all(|byte| byte.is_ascii_hexdigit()))?);
                at += 2;
            }
            byte => out.push(byte),
        }
        at += 1;
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_form_decodes_plus_and_escapes_and_refuses_a_broken_one() {
        assert_eq!(form("a=1&b=two+words&c=%7Bx%7D&d").unwrap(), [("a", "1"), ("b", "two words"), ("c", "{x}"), ("d", "")].map(|(key, value)| (key.to_string(), value.to_string())));
        assert_eq!(form("").unwrap(), Vec::new());
        assert_eq!(form("code=a%2Bb%3D&state=%C5%BC").unwrap()[1].1, "ż");
        // Negative: an escape cut short, one that is not hex, and bytes that are not UTF-8 give no pairs at all.
        assert!(form("a=%4").is_none() && form("a=%zz").is_none() && form("a=%+1").is_none() && form("a=%ff").is_none());
    }

    #[test]
    fn only_a_bearer_token_names_a_client() {
        let headers = |value: &str| vec![("authorization".to_string(), value.to_string()), ("cookie".to_string(), "agent_client_1=tok".to_string())];
        let request = |headers: &[(String, String)]| Request::new("POST", "/mcp", "", headers, Box::new(|_| Ok(Vec::new()))).bearer().map(str::to_string);
        assert_eq!(request(&headers("Bearer abc")).as_deref(), Some("abc"));
        assert_eq!(request(&headers("bearer abc")).as_deref(), Some("abc"));
        // Negative: another scheme, an empty token, and a cookie alone are no credential.
        assert_eq!(request(&headers("Basic abc")), None);
        assert_eq!(request(&headers("Bearer ")), None);
        assert_eq!(request(&[("cookie".to_string(), "agent_client_1=tok".to_string())]), None);
    }
}
