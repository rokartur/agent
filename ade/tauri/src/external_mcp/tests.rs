//! The endpoint's rules, checked against a stand-in for client access: every request goes through `routes::handle`
//! as the listener would send it, and the stand-in keeps the gate's own rules (a closed table, scopes before the app,
//! one-time codes, revocation with the call) so a test fails when this module leans on something the gate refuses.

mod events;
mod mcp;
mod oauth;
mod tools;
mod webhooks;

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine as _;
use serde_json::{Value, json};

use super::access::{Access, Answer, AppTool, Request, Source, Step};
use super::routes;
use super::state::{Disk, Options, Shared};
use super::webhooks::{Posted, Transport, Unreached};
use crate::client_access::{Client, End, OUTSIDE, Reply, Response, Scope};

pub const NOW: u64 = 1_800_000_000_000;
pub const LOCAL: &str = "http://127.0.0.1:41234";
pub const READ: &[&str] = &["orchestration:read"];
pub const OPERATE: &[&str] = &["orchestration:read", "orchestration:operate"];

/// The methods of the gate's table this module calls, with the scope the gate asks for each.
const TABLE: &[(&str, Scope)] = &[
    ("sessions", Scope::Read),
    ("sidebar", Scope::Read),
    ("theme_read", Scope::Read),
    ("theme_set", Scope::Operate),
    ("projects", Scope::Read),
    ("agents_on_path", Scope::Read),
    ("search_sessions", Scope::Read),
    ("session_records", Scope::Read),
    ("prompt_status", Scope::Read),
    ("start_session", Scope::Operate),
    ("send_prompt", Scope::Operate),
    ("cancel_turn", Scope::Operate),
    ("answer", Scope::Operate),
    ("session_action", Scope::Operate),
    ("set_option", Scope::Operate),
    ("switch_agent", Scope::Operate),
    ("warm_session", Scope::Operate),
    ("rename_session", Scope::Operate),
    ("file_sessions", Scope::Operate),
    ("set_unread", Scope::Operate),
    ("usage_limits", Scope::Diagnostics),
    ("session_files", Scope::Files),
];

/// The scope the gate asks for `method`: of the table above, or of what it adds for outside apps.
fn scope_of(method: &str) -> Option<Scope> {
    TABLE.iter().find(|(name, _)| *name == method).map(|(_, scope)| *scope).or_else(|| OUTSIDE.iter().find(|row| row.name == method).map(|row| row.scope))
}

type Canned = Box<dyn FnMut(&Value) -> Result<Reply, Response> + Send>;

#[derive(Default)]
struct World {
    codes: HashMap<String, Vec<String>>,
    /// Token, client, revoked.
    clients: Vec<(String, Client, bool)>,
    calls: Vec<(String, String, Value)>,
    /// Methods the table gained after this module was written, with the scope the gate asks for each.
    extra: HashMap<String, Scope>,
    withheld: HashSet<String>,
    canned: HashMap<String, Canned>,
    starts: HashMap<(String, String), String>,
    prompts: HashSet<(String, String)>,
    feeds: Vec<(String, Sender<Step>)>,
    signed_out: Vec<String>,
    feedback: Option<AppTool>,
    feedback_refusal: Option<String>,
    /// Client, session, arguments, tools.
    reports: Vec<(String, Option<String>, Value, Vec<String>)>,
    next: u32,
}

/// Client access as this module sees it.
pub struct Fake {
    pub origin: String,
    pub loopback: bool,
    pub encrypted: bool,
    pub clock: Arc<AtomicU64>,
    world: Mutex<World>,
}

struct Feed(Receiver<Step>);

impl Source for Feed {
    fn next(&mut self, wait: Duration) -> Step {
        match self.0.recv_timeout(wait) {
            Ok(step) => step,
            Err(RecvTimeoutError::Timeout) => Step::Idle,
            Err(RecvTimeoutError::Disconnected) => Step::Ended(End::Stopped),
        }
    }
}

fn unauthorized(code: &str) -> Response {
    Response::error(401, code, "This device is not paired with this computer. Pair it from Agent.").with("WWW-Authenticate", "Bearer")
}

impl Fake {
    pub fn new() -> Fake {
        Fake::at(LOCAL, true, false, Arc::new(AtomicU64::new(NOW)))
    }

    pub fn at(origin: &str, loopback: bool, encrypted: bool, clock: Arc<AtomicU64>) -> Fake {
        Fake { origin: origin.into(), loopback, encrypted, clock, world: Mutex::default() }
    }

    /// The owner makes a pairing code with `scopes`, as Settings does.
    pub fn code(&self, scopes: &[&str]) -> String {
        let mut world = self.world.lock().unwrap();
        world.next += 1;
        let code = format!("ABCD-EFGH-{:04}", world.next + 2000).replace('0', "Z").replace('1', "Y");
        world.codes.insert(code.replace('-', ""), scopes.iter().map(|scope| scope.to_string()).collect());
        code
    }

    /// A client paired outside OAuth, as the host CLI pairs: its token.
    pub fn paired(&self, scopes: &[&str]) -> String {
        let code = self.code(scopes);
        self.redeem(&code, "cli").unwrap().1
    }

    /// A client the owner gave full access: its token.
    pub fn paired_full(&self) -> String {
        let token = self.paired(OPERATE);
        self.world.lock().unwrap().clients.iter_mut().filter(|(known, _, _)| *known == token).for_each(|(_, client, _)| client.max_mode = "full-access".into());
        token
    }

    pub fn advance(&self, ms: u64) {
        self.clock.fetch_add(ms, Ordering::SeqCst);
    }

    /// The owner revokes the client of `token` in Settings: it stops working with this call.
    pub fn revoke(&self, token: &str) {
        let mut world = self.world.lock().unwrap();
        let Some(id) = world.clients.iter_mut().find(|(known, _, _)| known == token).map(|entry| {
            entry.2 = true;
            entry.1.id.clone()
        }) else {
            return;
        };
        world.feeds.retain(|(client, feed)| {
            if *client == id {
                let _ = feed.send(Step::Ended(End::Revoked));
            }
            *client != id
        });
    }

    pub fn can(&self, method: &str, reply: impl FnMut(&Value) -> Result<Reply, Response> + Send + 'static) {
        self.world.lock().unwrap().canned.insert(method.into(), Box::new(reply));
    }

    pub fn answers(&self, method: &str, value: Value) {
        self.can(method, move |_| Ok(Reply::Json(value.clone())));
    }

    /// `method` answers as the gate would by itself again.
    pub fn forget(&self, method: &str) {
        self.world.lock().unwrap().canned.remove(method);
    }

    /// The table gains `method`, as a later version of client access may. It asks for the permission to operate.
    pub fn offer(&self, method: &str) {
        self.offer_as(method, Scope::Operate);
    }

    /// The table gains `method` for a client that holds `scope`, as another module's rows add one.
    pub fn offer_as(&self, method: &str, scope: Scope) {
        self.world.lock().unwrap().extra.insert(method.into(), scope);
    }

    /// The table keeps `method` from clients of this kind, as client access narrows what an outside app may call.
    pub fn withhold(&self, method: &str) {
        self.world.lock().unwrap().withheld.insert(method.into());
    }

    pub fn calls(&self) -> Vec<(String, Value)> {
        self.world.lock().unwrap().calls.iter().map(|(_, method, params)| (method.clone(), params.clone())).collect()
    }

    pub fn calls_of(&self, method: &str) -> Vec<Value> {
        self.calls().into_iter().filter(|(name, _)| name == method).map(|(_, params)| params).collect()
    }

    pub fn clients(&self) -> Vec<Client> {
        self.world.lock().unwrap().clients.iter().filter(|(_, _, revoked)| !revoked).map(|(_, client, _)| client.clone()).collect()
    }

    pub fn signed_out(&self) -> Vec<String> {
        self.world.lock().unwrap().signed_out.clone()
    }

    pub fn feeds(&self) -> usize {
        self.world.lock().unwrap().feeds.len()
    }

    /// A record of `session` that changes the list, as the hub sends it to a milestone stream.
    pub fn publish(&self, session: &str, seq: u64, event: Value) {
        let record = json!({"session": session, "record": {"seq": seq, "at": self.now(), "event": event}}).to_string();
        self.world.lock().unwrap().feeds.retain(|(_, feed)| feed.send(Step::Record(record.clone())).is_ok());
    }

    /// The app has a feedback tool to pass on, as it does when its diagnostics run.
    pub fn offer_feedback(&self, tool: AppTool) {
        self.world.lock().unwrap().feedback = Some(tool);
    }

    /// The app refuses the next reports in its own words: feedback is off, or the session is private.
    pub fn refuse_feedback(&self, reason: &str) {
        self.world.lock().unwrap().feedback_refusal = Some(reason.into());
    }

    /// The reports the app was handed: the session, the arguments, and the tools named.
    pub fn reports(&self) -> Vec<(Option<String>, Value, Vec<String>)> {
        self.world.lock().unwrap().reports.iter().map(|(_, session, arguments, tools)| (session.clone(), arguments.clone(), tools.clone())).collect()
    }

    /// The hub ends every stream that fell behind.
    pub fn lag(&self) {
        for (_, feed) in self.world.lock().unwrap().feeds.drain(..) {
            let _ = feed.send(Step::Ended(End::Lagged));
        }
    }
}

impl Access for Fake {
    fn origin(&self) -> &str {
        &self.origin
    }

    fn loopback(&self) -> bool {
        self.loopback
    }

    fn encrypted(&self) -> bool {
        self.encrypted
    }

    fn now(&self) -> u64 {
        self.clock.load(Ordering::SeqCst)
    }

    fn client_of(&self, token: &str) -> Result<Client, Response> {
        let world = self.world.lock().unwrap();
        match world.clients.iter().find(|(known, _, _)| known == token) {
            Some((_, _, true)) => Err(unauthorized("revoked")),
            Some((_, client, false)) => Ok(client.clone()),
            None => Err(unauthorized("unpaired")),
        }
    }

    fn redeem(&self, code: &str, label: &str) -> Result<(Client, String), Response> {
        let typed: String = code.chars().filter(|c| !c.is_whitespace() && *c != '-').map(|c| c.to_ascii_uppercase()).collect();
        let mut world = self.world.lock().unwrap();
        let Some(scopes) = world.codes.remove(&typed) else {
            return Err(Response::error(403, "invalid_code", "This code does not work. A code pairs one device, once, within five minutes. Create a new one in Agent."));
        };
        world.next += 1;
        let (id, token) = (format!("client-{}", world.next), format!("token-{}-{}", world.next, "x".repeat(32)));
        let client = Client { id, label: label.into(), scopes, created: self.now(), last_seen: self.now(), kind: "agent".into(), ..Client::default() };
        world.clients.push((token.clone(), client.clone(), false));
        Ok((client, token))
    }

    fn offers(&self, method: &str) -> bool {
        let world = self.world.lock().unwrap();
        !world.withheld.contains(method) && (scope_of(method).is_some() || world.extra.contains_key(method))
    }

    fn call(&self, client: &Client, method: &str, params: Value) -> Result<Reply, Response> {
        let mut world = self.world.lock().unwrap();
        let scope = match scope_of(method) {
            Some(_) if world.withheld.contains(method) => return Err(Response::error(403, "kind", "This computer does not let an outside app do that.")),
            Some(scope) => scope,
            None => match world.extra.get(method) {
                Some(_) if world.withheld.contains(method) => return Err(Response::error(403, "kind", "This computer does not let an outside app do that.")),
                Some(scope) => *scope,
                None => return Err(Response::error(404, "unknown_method", "This computer does not offer this. Update Agent on the computer, or do it there.")),
            },
        };
        if !client.allows(scope) {
            return Err(Response::error_with(403, "scope", "This device was paired without that permission.", "scope", json!(scope.name())));
        }
        if !params.is_object() {
            return Err(Response::error(400, "invalid", "The parameters are a JSON object."));
        }
        world.calls.push((client.id.clone(), method.into(), params.clone()));
        // The gate's own two rules of "the same thing sent twice happens once".
        if method == "start_session"
            && let Some(request) = params.get("requestId").and_then(Value::as_str)
        {
            let key = (client.id.clone(), request.to_string());
            if let Some(session) = world.starts.get(&key) {
                return Ok(Reply::Json(json!(session)));
            }
            let session = format!("session-{}", world.starts.len() + 1);
            world.starts.insert(key, session.clone());
            return Ok(Reply::Json(json!(session)));
        }
        if method == "send_prompt"
            && let Some(key) = params.get("key").and_then(Value::as_str)
            && !world.prompts.insert((client.id.clone(), key.to_string()))
        {
            return Ok(Reply::Json(Value::Null));
        }
        // What it remembers of a name, also after Agent restarted.
        if method == "prompt_status" && !world.canned.contains_key(method) {
            let key = (client.id.clone(), params["key"].as_str().unwrap_or_default().to_string());
            let state = if world.prompts.contains(&key) {
                "sent"
            } else if world.starts.contains_key(&key) {
                "started"
            } else {
                "unknown"
            };
            return Ok(Reply::Json(json!({"key": key.1, "session": world.starts.get(&key), "state": state})));
        }
        match world.canned.get_mut(method) {
            Some(reply) => reply(&params),
            None => Ok(Reply::Json(Value::Null)),
        }
    }

    fn full(&self, client: &Client) -> bool {
        client.max_mode == "full-access"
    }

    fn milestones(&self, client: &Client) -> Result<Box<dyn Source>, Response> {
        if !client.allows(Scope::Read) {
            return Err(Response::error_with(403, "scope", "This device was paired without that permission.", "scope", json!(Scope::Read.name())));
        }
        let mut world = self.world.lock().unwrap();
        if world.feeds.iter().filter(|(known, _)| *known == client.id).count() >= 4 {
            return Err(Response::error(429, "rate_limited", "This device has too many live connections open. Close one, then try again.").with("Retry-After", "5"));
        }
        let (send, receive) = channel();
        world.feeds.push((client.id.clone(), send));
        Ok(Box::new(Feed(receive)))
    }

    fn sign_out(&self, client: &Client) -> Result<(), Response> {
        let token = self.world.lock().unwrap().clients.iter().find(|(_, known, _)| known.id == client.id).map(|(token, _, _)| token.clone());
        if let Some(token) = token {
            self.revoke(&token);
        }
        self.world.lock().unwrap().signed_out.push(client.id.clone());
        Ok(())
    }

    fn feedback_tool(&self) -> Option<AppTool> {
        self.world.lock().unwrap().feedback.clone()
    }

    fn feedback(&self, client: &Client, session: Option<&str>, arguments: Value, tools: &[String]) -> Result<Value, String> {
        let mut world = self.world.lock().unwrap();
        if let Some(reason) = &world.feedback_refusal {
            return Err(reason.clone());
        }
        world.reports.push((client.id.clone(), session.map(str::to_string), arguments, tools.to_vec()));
        Ok(json!({"status": "awaiting_approval", "note": "The person at the computer decides whether this is sent."}))
    }
}

/// One request a webhook endpoint would get: its address, its headers and its body.
pub type Post<Body = String> = (String, Vec<(String, String)>, Body);

/// What a webhook endpoint would get, kept for the test to read, and what it answers.
#[derive(Default)]
pub struct Wire {
    pub posts: Mutex<Vec<Post>>,
    /// Answers in order; when they run out, a verification is echoed and anything else gets 200.
    pub scripted: Mutex<Vec<Result<Posted, Unreached>>>,
}

impl Wire {
    pub fn posts(&self) -> Vec<Post<Value>> {
        self.posts.lock().unwrap().iter().map(|(url, headers, body)| (url.clone(), headers.clone(), serde_json::from_str(body).unwrap_or(Value::Null))).collect()
    }

    pub fn bodies(&self) -> Vec<Value> {
        self.posts().into_iter().map(|(_, _, body)| body).collect()
    }

    pub fn script(&self, answers: Vec<Result<Posted, Unreached>>) {
        *self.scripted.lock().unwrap() = answers;
    }
}

impl Transport for Wire {
    fn post(&self, url: &str, headers: &[(String, String)], body: &str, _limit: Duration) -> Result<Posted, Unreached> {
        self.posts.lock().unwrap().push((url.into(), headers.to_vec(), body.into()));
        let mut scripted = self.scripted.lock().unwrap();
        if !scripted.is_empty() {
            return scripted.remove(0);
        }
        let sent: Value = serde_json::from_str(body).unwrap_or(Value::Null);
        let echo = if sent["type"] == "verification" { json!({"challenge": sent["challenge"]}).to_string() } else { String::new() };
        Ok(Posted { status: 200, body: echo.into_bytes() })
    }
}

pub struct Bench {
    pub shared: Arc<Shared>,
    pub fake: Fake,
    pub wire: Arc<Wire>,
    _root: tempfile::TempDir,
}

pub fn bench() -> Bench {
    bench_with(Fake::new())
}

pub fn bench_with(fake: Fake) -> Bench {
    let root = tempfile::tempdir().unwrap();
    let wire = Arc::new(Wire::default());
    let shared = open(root.path(), &fake, &wire);
    Bench { shared, fake, wire, _root: root }
}

pub fn open(root: &Path, fake: &Fake, wire: &Arc<Wire>) -> Arc<Shared> {
    let clock = fake.clock.clone();
    Shared::open(
        root,
        Options { disk: Disk::plain(), clock: Arc::new(move || clock.load(Ordering::SeqCst)), transport: wire.clone(), tick: Duration::from_millis(2), wait_step: Duration::from_millis(2) },
    )
}

impl Bench {
    pub fn send(&self, method: &str, target: &str, headers: &[(&str, &str)], body: &[u8]) -> Answer {
        send(&self.shared, &self.fake, method, target, headers, body)
    }

    pub fn get(&self, target: &str) -> Response {
        self.send("GET", target, &[], b"").now()
    }

    pub fn post_json(&self, target: &str, headers: &[(&str, &str)], body: &Value) -> Response {
        let mut all = vec![("content-type", "application/json")];
        all.extend_from_slice(headers);
        self.send("POST", target, &all, body.to_string().as_bytes()).now()
    }

    pub fn post_form(&self, target: &str, pairs: &[(&str, &str)]) -> Response {
        let body = pairs.iter().map(|(key, value)| format!("{key}={}", escape(value))).collect::<Vec<_>>().join("&");
        self.send("POST", target, &[("content-type", "application/x-www-form-urlencoded")], body.as_bytes()).now()
    }

    /// One JSON-RPC request to `/mcp` as the client of `token`: the HTTP answer.
    pub fn rpc_raw(&self, token: &str, headers: &[(&str, &str)], message: &Value) -> Response {
        let bearer = format!("Bearer {token}");
        let mut all = vec![("authorization", bearer.as_str()), ("content-type", "application/json"), ("accept", "application/json, text/event-stream")];
        all.extend_from_slice(headers);
        self.send("POST", "/mcp", &all, message.to_string().as_bytes()).now()
    }

    /// The JSON-RPC answer to `method`.
    pub fn rpc(&self, token: &str, method: &str, params: Value) -> Value {
        let response = self.rpc_raw(token, &[], &json!({"jsonrpc": "2.0", "id": 7, "method": method, "params": params}));
        assert_eq!(response.status, 200, "{}", text(&response));
        json_of(&response)
    }

    /// A tool's result: `structuredContent` and whether it is an error.
    pub fn tool(&self, token: &str, name: &str, arguments: Value) -> (Value, bool) {
        let answer = self.rpc(token, "tools/call", json!({"name": name, "arguments": arguments}));
        assert!(answer.get("error").is_none(), "{answer}");
        let result = &answer["result"];
        assert_eq!(serde_json::from_str::<Value>(result["content"][0]["text"].as_str().unwrap()).unwrap(), result["structuredContent"], "the text is the same JSON");
        (result["structuredContent"].clone(), result["isError"] == true)
    }

    /// A client signed in through OAuth with a code of `scopes`: its access token.
    pub fn signed_in(&self, scopes: &[&str]) -> String {
        let flow = oauth::Flow::start(self, "Test app", "http://127.0.0.1:53123/callback");
        let code = self.fake.code(scopes);
        let redirect = flow.approve(self, &code);
        flow.exchange(self, &redirect)["access_token"].as_str().unwrap().to_string()
    }
}

pub fn send(shared: &Arc<Shared>, fake: &Fake, method: &str, target: &str, headers: &[(&str, &str)], body: &[u8]) -> Answer {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    assert!(routes::owns(path), "{path} is not this module's");
    let headers: Vec<(String, String)> = headers.iter().map(|(name, value)| (name.to_ascii_lowercase(), value.to_string())).collect();
    let body = body.to_vec();
    let request = Request::new(method, path, query, &headers, Box::new(move |limit| if body.len() > limit { Err(Response::error(413, "too_large", "The request is too large.")) } else { Ok(body) }));
    routes::handle(shared, fake, &request)
}

pub fn text(response: &Response) -> String {
    String::from_utf8_lossy(&response.body).into_owned()
}

pub fn json_of(response: &Response) -> Value {
    serde_json::from_slice(&response.body).unwrap_or_else(|error| panic!("not JSON ({error}): {}", text(response)))
}

pub fn header<'a>(response: &'a Response, name: &str) -> Option<&'a str> {
    response.headers.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
}

pub fn escape(text: &str) -> String {
    text.bytes().map(|byte| if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') { (byte as char).to_string() } else { format!("%{byte:02X}") }).collect()
}

pub fn base64url(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

pub fn sha256(text: &str) -> Vec<u8> {
    ring::digest::digest(&ring::digest::SHA256, text.as_bytes()).as_ref().to_vec()
}

/// Waits for what a worker thread does, a few milliseconds at a time.
pub fn eventually<T>(what: &str, mut check: impl FnMut() -> Option<T>) -> T {
    for _ in 0..2000 {
        if let Some(found) = check() {
            return found;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("never happened: {what}");
}
