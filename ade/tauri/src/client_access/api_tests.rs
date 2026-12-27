//! The API against an app that is not there: every request is real HTTP text read by `http::read_head`, the store
//! and the clock are the test's own, and the app is a list of what reached it.

use super::*;
use crate::client_access::backend::Done;
use ade_core::event::Record;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

#[path = "extension_tests.rs"]
mod extensions;

pub(crate) const NOW: u64 = 1_800_000_000_000;
const HOST: &str = "127.0.0.1:4000";
const DAY: u64 = 24 * 60 * 60 * 1000;
const ALL: [Scope; 5] = Scope::ALL;

pub(crate) struct Turn {
    id: String,
    text: String,
    attachments: Vec<String>,
    done: Option<Done>,
}

/// The app as the API sees it: the sessions a client may see, and a list of every call that reached it.
#[derive(Default)]
pub(crate) struct Fake {
    pub(crate) blobs: PathBuf,
    shared: Mutex<HashSet<String>>,
    calls: Mutex<Vec<(String, Value)>>,
    turns: Mutex<Vec<Turn>>,
    /// What `send_prompt` and `call` answer next instead of taking the call.
    refuse: Mutex<Option<Failure>>,
    started: AtomicUsize,
    /// What `modes` answers of a session; one that is not here runs in `ask` without a limit.
    modes: Mutex<HashMap<String, (String, Option<ConfigOption>)>>,
}

/// A mode picker on `current`, with an agent's usual choices.
pub(crate) fn mode_picker(current: &str) -> ConfigOption {
    let choices = ["plan", "ask", "acceptEdits", "auto", "full-access"].map(|value| ade_core::event::Choice { value: value.into(), ..Default::default() });
    ConfigOption { id: "mode".into(), category: "mode".into(), current: current.into(), choices: choices.into(), ..ConfigOption::default() }
}

impl Backend for Fake {
    fn call(&self, method: &str, params: Value) -> Result<Reply, Failure> {
        self.calls.lock().unwrap().push((method.to_string(), params.clone()));
        if let Some(failure) = self.refuse.lock().unwrap().take() {
            return Err(failure);
        }
        match method {
            "start_session" => Ok(Reply::Json(json!(format!("new-{}", self.started.fetch_add(1, Ordering::Relaxed) + 1)))),
            "draft_attachment" => Ok(Reply::Bytes(b"file bytes".to_vec())),
            _ => Ok(Reply::Json(json!({"method": method, "params": params}))),
        }
    }

    fn send_prompt(&self, id: String, text: String, attachments: Vec<String>, done: Done) -> Result<(), Failure> {
        if let Some(failure) = self.refuse.lock().unwrap().take() {
            return Err(failure);
        }
        self.turns.lock().unwrap().push(Turn { id, text, attachments, done: Some(done) });
        Ok(())
    }

    fn private(&self, session: &str) -> bool {
        !self.shared.lock().unwrap().contains(session)
    }

    fn working(&self, session: &str) -> bool {
        self.turns.lock().unwrap().iter().any(|turn| turn.id == session && turn.done.is_some())
    }

    fn modes(&self, session: &str) -> (String, Option<ConfigOption>) {
        self.modes.lock().unwrap().get(session).cloned().unwrap_or_else(|| (String::new(), Some(mode_picker("ask"))))
    }

    fn project(&self, path: &str) -> bool {
        path == "/projects/shared"
    }

    fn blobs(&self) -> PathBuf {
        self.blobs.clone()
    }

    fn name(&self) -> String {
        "Test Mac".into()
    }
}

pub(crate) struct Request {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    /// The `Content-Length` to declare, when it is not the body's own.
    length: Option<usize>,
}

/// A request to `path`; one that does not start with `/` is a path of the API.
pub(crate) fn request(method: &str, path: &str) -> Request {
    let path = if path.starts_with('/') { path.to_string() } else { format!("{PREFIX}{path}") };
    Request { method: method.into(), path, headers: vec![("Host".into(), HOST.into())], body: Vec::new(), length: None }
}

impl Request {
    pub(crate) fn header(mut self, name: &str, value: &str) -> Request {
        self.headers.retain(|(key, _)| !key.eq_ignore_ascii_case(name));
        self.headers.push((name.into(), value.into()));
        self
    }

    pub(crate) fn bearer(self, token: &str) -> Request {
        self.header("Authorization", &format!("Bearer {token}"))
    }

    /// As a paired browser sends it: the cookie, and the header only the page's own script adds.
    pub(crate) fn cookie(self, cookie: &str) -> Request {
        self.header("Cookie", cookie).header("X-Agent-Client", "1")
    }

    pub(crate) fn json(mut self, body: Value) -> Request {
        self.body = body.to_string().into_bytes();
        self.header("Content-Type", "application/json")
    }

    pub(crate) fn bytes(mut self, body: &[u8]) -> Request {
        self.body = body.to_vec();
        self
    }

    pub(crate) fn length(mut self, length: usize) -> Request {
        self.length = Some(length);
        self
    }

    fn head(&self) -> Vec<u8> {
        let mut text = format!("{} {} HTTP/1.1\r\n", self.method, self.path);
        for (name, value) in &self.headers {
            text.push_str(&format!("{name}: {value}\r\n"));
        }
        if self.length.is_some() || !self.body.is_empty() {
            text.push_str(&format!("Content-Length: {}\r\n", self.length.unwrap_or(self.body.len())));
        }
        text.push_str("\r\n");
        text.into_bytes()
    }

    /// The request as it goes over a connection.
    pub(crate) fn wire(&self) -> Vec<u8> {
        let mut bytes = self.head();
        bytes.extend_from_slice(&self.body);
        bytes
    }
}

/// A body that must not be read.
struct Unread;

impl Read for Unread {
    fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
        panic!("the body was read")
    }
}

/// A body whose sender holds it back: `meanwhile` happens once the computer asks for it, and then it comes.
struct HeldBack<'a> {
    meanwhile: Option<Box<dyn FnOnce() + 'a>>,
    body: &'a [u8],
}

impl Read for HeldBack<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if let Some(meanwhile) = self.meanwhile.take() {
            meanwhile();
        }
        self.body.read(buffer)
    }
}

/// What a stream wrote so far, shared with the thread that writes it.
#[derive(Clone, Default)]
struct Wire(Arc<Mutex<Vec<u8>>>);

impl Write for Wire {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Wire {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
    }

    /// Waits until the stream wrote `needle`, and returns everything written by then.
    fn until(&self, needle: &str) -> String {
        let started = std::time::Instant::now();
        loop {
            let text = self.text();
            if text.contains(needle) {
                return text;
            }
            assert!(started.elapsed() < Duration::from_secs(10), "the stream never wrote {needle:?}: {text}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// Waits for the thread that writes a stream, which ends once its stream is over. A stream that goes on fails the test
/// here instead of holding it.
fn joined(thread: std::thread::JoinHandle<()>) {
    let started = std::time::Instant::now();
    while !thread.is_finished() {
        assert!(started.elapsed() < Duration::from_secs(10), "the stream did not end");
        std::thread::sleep(Duration::from_millis(5));
    }
    thread.join().unwrap();
}

/// The events of a stream's text, as (name, data).
pub(crate) fn events_of(text: &str) -> Vec<(String, Value)> {
    let body = text.split_once("\r\n\r\n").map_or("", |(_, body)| body);
    body.split("\n\n")
        .filter(|block| !block.trim().is_empty())
        .map(|block| {
            let field = |name: &str| block.lines().find_map(|line| line.strip_prefix(name)).unwrap_or_default().trim().to_string();
            (field("event:"), serde_json::from_str(&field("data:")).unwrap_or(Value::Null))
        })
        .collect()
}

fn names_of(text: &str) -> Vec<String> {
    events_of(text).into_iter().map(|(name, _)| name).collect()
}

pub(crate) fn update(session: &str, seq: u64, event: Event) -> crate::ipc::Update {
    crate::ipc::Update { session: session.into(), record: Record { seq, at: NOW, event } }
}

pub(crate) fn said(text: &str) -> Event {
    Event::AgentText { text: text.into() }
}

pub(crate) struct Lab {
    pub(crate) root: tempfile::TempDir,
    clock: Arc<AtomicU64>,
    pub(crate) context: Arc<Context>,
    pub(crate) app: Arc<Fake>,
}

impl Lab {
    /// Client access turned on over an app with the sessions `open` and `other`; `secret` is private there.
    pub(crate) fn new() -> Lab {
        let root = tempfile::tempdir().unwrap();
        let clock = Arc::new(AtomicU64::new(NOW));
        let time = clock.clone();
        let context = Context::with_clock(root.path(), Box::new(move || time.load(Ordering::Relaxed)));
        let app = Arc::new(Fake { blobs: root.path().join("blobs"), shared: Mutex::new(["open", "other"].into_iter().map(String::from).collect()), ..Fake::default() });
        context.attach(app.clone(), Box::new(|_| None), Box::new(|| {}));
        context.access.lock().unwrap().set_enabled(true, Some(4000)).unwrap();
        Lab { root, clock, context, app }
    }

    pub(crate) fn advance(&self, ms: u64) {
        self.clock.fetch_add(ms, Ordering::Relaxed);
    }

    /// A pairing code for `scopes`, as the owner's window gets it.
    pub(crate) fn code(&self, scopes: &[Scope]) -> String {
        self.code_as("", scopes)
    }

    fn code_as(&self, kind: &str, scopes: &[Scope]) -> String {
        let now = self.context.now();
        self.context.access.lock().unwrap().pair_as(kind, "", scopes.to_vec(), None, now).unwrap().code().expose().to_string()
    }

    /// Pairs a client that is not a browser, over HTTP; its token.
    pub(crate) fn paired(&self, scopes: &[Scope]) -> String {
        let (status, body, _) = self.send(request("POST", "pair").json(json!({"code": self.code(scopes), "label": "Test device", "bearer": true})));
        assert_eq!(status, 200, "{body}");
        body["result"]["token"].as_str().unwrap().to_string()
    }

    /// Pairs a browser, over HTTP; its `Cookie` header.
    pub(crate) fn browser(&self, scopes: &[Scope]) -> String {
        let (status, body, response) = self.send(request("POST", "pair").json(json!({"code": self.code(scopes), "label": "Phone"})));
        assert_eq!(status, 200, "{body}");
        response.header("Set-Cookie").unwrap().split(';').next().unwrap().to_string()
    }

    /// Lets `routes` answer its paths, as `client_access::mount` does in the app.
    pub(crate) fn mount(&self, routes: Arc<dyn Routes>) {
        self.context.mount(routes);
    }

    /// What a request gets: an answer, or a stream to write.
    pub(crate) fn outcome(&self, request: Request) -> Outcome {
        self.outcome_at(&Door::Loopback, request)
    }

    pub(crate) fn outcome_at(&self, door: &Door, request: Request) -> Outcome {
        let mut wire = std::io::Cursor::new(request.wire());
        match http::read_head(&mut wire) {
            Ok(mut head) => handle(&self.context, door, &mut head, &mut wire),
            Err(refused) => Outcome::Answer(refused),
        }
    }

    /// The answer to a request: its status, its body as JSON (null when it is none), and the whole of it.
    pub(crate) fn send(&self, request: Request) -> (u16, Value, Response) {
        match self.outcome(request) {
            Outcome::Answer(response) => (response.status, serde_json::from_slice(&response.body).unwrap_or(Value::Null), response),
            _ => panic!("the request opened a stream"),
        }
    }

    /// Sends a request whose body must not be read: its head says a body follows, and reading it panics.
    fn unread(&self, request: Request) -> (u16, Value) {
        let head = request.length(64).head();
        let mut head = http::read_head(&mut &head[..]).unwrap();
        match handle(&self.context, &Door::Loopback, &mut head, &mut Unread) {
            Outcome::Answer(response) => (response.status, serde_json::from_slice(&response.body).unwrap_or(Value::Null)),
            _ => panic!("the request opened a stream"),
        }
    }

    /// Sends a request whose body comes only after `meanwhile`, when its head was already let in.
    pub(crate) fn held_back(&self, request: Request, meanwhile: impl FnOnce()) -> (u16, Value) {
        let mut head = http::read_head(&mut &request.head()[..]).unwrap();
        match handle(&self.context, &Door::Loopback, &mut head, &mut HeldBack { meanwhile: Some(Box::new(meanwhile)), body: &request.body }) {
            Outcome::Answer(response) => (response.status, serde_json::from_slice(&response.body).unwrap_or(Value::Null)),
            _ => panic!("the request opened a stream"),
        }
    }

    pub(crate) fn call(&self, token: &str, method: &str, params: Value) -> (u16, Value) {
        let (status, body, _) = self.send(request("POST", &format!("call/{method}")).bearer(token).json(params));
        (status, body)
    }

    /// The methods that reached the app, in order.
    fn reached(&self) -> Vec<String> {
        self.app.calls.lock().unwrap().iter().map(|(method, _)| method.clone()).collect()
    }

    /// Opens an event stream and writes it on a thread of its own.
    fn stream(&self, request: Request, ping: Duration) -> (Wire, std::thread::JoinHandle<()>) {
        let Outcome::Events { stream, client, hello } = self.outcome(request) else { panic!("the request opened no stream") };
        let wire = Wire::default();
        let (context, mut out) = (self.context.clone(), wire.clone());
        let thread = std::thread::spawn(move || run_events(&context, stream, &client, &hello, &mut out, ping));
        (wire, thread)
    }

    pub(crate) fn client_id(&self, token: &str) -> String {
        let (_, body, _) = self.send(request("GET", "me").bearer(token));
        body["result"]["client"]["id"].as_str().unwrap().to_string()
    }

    pub(crate) fn revoke(&self, id: &str) {
        let now = self.context.now();
        assert!(self.context.access.lock().unwrap().revoke(id, now).unwrap());
        self.context.drop_client(id, End::Revoked);
    }

    /// Every file under the test's folder, for "nothing was written".
    pub(crate) fn files(&self) -> Vec<String> {
        fn walk(dir: &Path, found: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                if entry.path().is_dir() {
                    walk(&entry.path(), found);
                } else {
                    found.push(entry.path().to_string_lossy().into_owned());
                }
            }
        }
        let mut found = Vec::new();
        walk(self.root.path(), &mut found);
        found.sort();
        found
    }
}

/// The least a method's parameters must say to name the session `session`.
fn params_for(method: &Method, session: &str) -> Value {
    match (method.name, method.names) {
        ("send_prompt", _) => json!({"id": session, "text": "hi"}),
        ("prompt_status", _) => json!({"key": "key-12345678"}),
        (_, Names::None) => json!({}),
        (_, Names::Id) => json!({"id": session}),
        (_, Names::Ids) => json!({"ids": ["open", session]}),
        (_, Names::Filed) => json!({"filed": [{"id": "open", "section": null, "archived": false}, {"id": session, "section": null, "archived": false}]}),
        (_, Names::Moved) => json!({"dragged": "open", "target": session, "from": "active"}),
        (_, Names::Scope) => json!({"scope": {"session": session}}),
    }
}

fn code_of(body: &Value) -> &str {
    body["error"]["code"].as_str().unwrap_or_default()
}

/// Both ways in are refused before a page, a mounted module or a token is looked at, and the answer names nobody.
#[test]
fn a_policy_refuses_every_request_of_the_kind_of_client_it_denies() {
    const NAME: &str = "orchard.ts.net";
    for (local, remote) in [(true, false), (false, true)] {
        let lab = Lab::new();
        {
            let mut access = lab.context.access.lock().unwrap();
            access.add_address("https://orchard.ts.net").unwrap();
            access.restrict(NOW, local, remote, "Orchard").unwrap();
        }
        for path in ["ping", "me", "/", "/pair"] {
            for (host, allowed) in [(HOST, local), (NAME, remote)] {
                let (status, body, _) = lab.send(request("GET", path).header("Host", host));
                assert_eq!((status, code_of(&body)) == (403, "policy"), !allowed, "{host} {path}: {status} {body}");
                assert!(!body.to_string().contains("Orchard"), "{body}");
            }
        }
    }
}

#[test]
fn a_request_under_an_undeclared_name_or_from_another_sites_page_is_refused() {
    let lab = Lab::new();
    let token = lab.paired(&ALL);
    // A page that points its own name at 127.0.0.1 sends that name as Host: nothing answers it, not even a page.
    for path in ["ping", "me", "/", "/pair"] {
        let (status, body, _) = lab.send(request("GET", path).header("Host", "evil.example").bearer(&token));
        assert_eq!((status, code_of(&body)), (421, "misdirected"), "{path}");
    }
    let (status, ..) = lab.send(Request { headers: Vec::new(), ..request("GET", "ping") });
    assert_eq!(status, 421, "a request without Host");
    // Another site's page says where it is from, and no browser lets it lie about that.
    for origin in ["https://evil.example", "http://127.0.0.1:9999", "null"] {
        let (status, body, _) = lab.send(request("POST", "call/sessions").header("Origin", origin).bearer(&token).json(json!({})));
        assert_eq!((status, code_of(&body)), (403, "origin"), "{origin}");
    }
    for site in ["cross-site", "same-site"] {
        let (status, body, _) = lab.send(request("POST", "call/sessions").header("Sec-Fetch-Site", site).bearer(&token).json(json!({})));
        assert_eq!((status, code_of(&body)), (403, "origin"), "{site}");
    }
    assert!(lab.reached().is_empty(), "none of them reached the app");
    // The page itself, and a request no page sent, are answered.
    for site in ["same-origin", "none"] {
        let (status, ..) = lab.send(request("POST", "call/sessions").header("Sec-Fetch-Site", site).header("Origin", &format!("http://{HOST}")).bearer(&token).json(json!({})));
        assert_eq!(status, 200, "{site}");
    }
    // An address the owner declared is answered under its own name, and under no other.
    lab.context.access.lock().unwrap().add_address("https://studio.example.ts.net").unwrap();
    let (status, _, response) = lab.send(request("GET", "me").header("Host", "studio.example.ts.net").header("Origin", "https://studio.example.ts.net").bearer(&token));
    assert_eq!(status, 200);
    assert!(response.headers.iter().all(|(name, _)| !name.to_ascii_lowercase().starts_with("access-control-")), "no answer invites another site's page in");
    let (status, ..) = lab.send(request("GET", "me").header("Host", "studio.example.ts.net.evil.example").bearer(&token));
    assert_eq!(status, 421);
    lab.context.access.lock().unwrap().remove_address("https://studio.example.ts.net").unwrap();
    let (status, ..) = lab.send(request("GET", "me").header("Host", "studio.example.ts.net").bearer(&token));
    assert_eq!(status, 421, "a removed address is refused with the call that removed it");
}

#[test]
fn ping_needs_no_token_and_says_nothing() {
    let lab = Lab::new();
    let (status, body, response) = lab.send(request("GET", "ping"));
    assert_eq!((status, body, response.body.len()), (204, Value::Null, 0));
    let (status, _, response) = lab.send(request("POST", "ping"));
    assert_eq!((status, response.header("Allow")), (405, Some("GET")));
    // Everything else needs one.
    for (method, path) in [("GET", "me"), ("GET", "events"), ("POST", "call/sessions"), ("POST", "unpair"), ("POST", "attachments"), ("POST", "uploads"), ("GET", "uploads/abc"), ("GET", "nothing")] {
        let (status, body, response) = lab.send(request(method, path));
        assert_eq!((status, code_of(&body)), (401, "unpaired"), "{method} {path}");
        assert_eq!(response.header("WWW-Authenticate"), Some("Bearer"));
    }
    let (status, body, _) = lab.send(request("GET", "me").bearer("not-a-token"));
    assert_eq!((status, code_of(&body)), (401, "unpaired"));
    assert!(lab.reached().is_empty());
}

#[test]
fn a_code_pairs_one_browser_once_and_its_token_is_a_cookie_no_script_reads() {
    let lab = Lab::new();
    let code = lab.code(&[Scope::Read, Scope::Operate]);
    let (status, body, response) = lab.send(request("POST", "pair").json(json!({"code": code, "label": "iPhone · Safari"})));
    assert_eq!(status, 200, "{body}");
    let me = &body["result"];
    assert_eq!(me["client"]["label"], "iPhone · Safari");
    assert_eq!(me["client"]["scopes"], json!(["orchestration:read", "orchestration:operate"]));
    assert_eq!(me["client"]["expires"], json!(NOW + 30 * DAY));
    assert_eq!(me["host"]["name"], "Test Mac");
    assert_eq!(me["host"]["id"].as_str().unwrap().len(), 32, "a random id of this installation, not the computer's name");
    assert!(me.get("token").is_none() && !body.to_string().contains("token"), "a browser never sees its token: {body}");
    let cookie = response.header("Set-Cookie").unwrap();
    let (name, token) = cookie.split(';').next().unwrap().split_once('=').unwrap();
    assert_eq!(name, format!("agent_client_{}", &me["host"]["id"].as_str().unwrap()[..8]));
    assert_eq!(token.len(), 43, "256 bits");
    for attribute in ["HttpOnly", "SameSite=Strict", "Path=/client/", "Max-Age=2592000"] {
        assert!(cookie.split("; ").any(|part| part == attribute), "{attribute} in {cookie}");
    }
    assert!(!cookie.contains("Secure"), "plain http on this computer itself: {cookie}");
    assert_eq!(response.header("Cache-Control"), Some("no-store"));
    // The code is spent, whoever tries it next.
    let (status, body, response) = lab.send(request("POST", "pair").json(json!({"code": code})));
    assert_eq!((status, code_of(&body)), (403, "invalid_code"));
    assert!(response.header("Set-Cookie").is_none());
    // The file knows the client by the SHA-256 of its token and holds neither the token nor the code.
    let file = std::fs::read_to_string(lab.root.path().join(model::FILE)).unwrap();
    assert!(file.contains(&secret::digest(token)) && !file.contains(token) && !file.contains(&code), "{file}");
    let clients = lab.context.access.lock().unwrap().clients().to_vec();
    assert_eq!((clients.len(), clients[0].via.as_str(), clients[0].device.as_str()), (1, "this computer", "iPhone · Safari"));

    // Through an https address the owner declared, the cookie is for encrypted connections alone, and stays so.
    lab.context.access.lock().unwrap().add_address("https://studio.example.ts.net").unwrap();
    let remote = |request: Request| request.header("Host", "studio.example.ts.net").header("Origin", "https://studio.example.ts.net");
    let (status, _, response) = lab.send(remote(request("POST", "pair").json(json!({"code": lab.code(&[Scope::Read]), "label": "Tablet"}))));
    assert_eq!(status, 200);
    let cookie = response.header("Set-Cookie").unwrap().to_string();
    assert!(cookie.ends_with("; Secure"), "{cookie}");
    // A proxy that rewrites Host, and a browser that sends no Origin with a read, do not make it a plain cookie.
    let (status, _, response) = lab.send(request("GET", "me").header("Cookie", cookie.split(';').next().unwrap()));
    assert_eq!(status, 200);
    assert!(response.header("Set-Cookie").unwrap().ends_with("; Secure"));
}

#[test]
fn a_pairing_request_reads_strictly_and_wrong_codes_run_out() {
    let lab = Lab::new();
    for body in [json!({}), json!({"code": 12}), json!({"code": "x", "scopes": ["orchestration:operate"]}), json!({"code": "x", "label": 1})] {
        let (status, answer, _) = lab.send(request("POST", "pair").json(body.clone()));
        assert_eq!((status, code_of(&answer)), (400, "invalid"), "{body}");
    }
    let (status, ..) = lab.send(request("POST", "pair").bytes(b"not json"));
    assert_eq!(status, 400);
    let (status, body, _) = lab.send(request("POST", "pair").bytes(&vec![b' '; 5000]));
    assert_eq!((status, code_of(&body)), (413, "too_large"));
    let (status, _, response) = lab.send(request("GET", "pair"));
    assert_eq!((status, response.header("Allow")), (405, Some("POST")));
    let code = lab.code(&[Scope::Read]);
    for attempt in 0..8 {
        let (status, body, _) = lab.send(request("POST", "pair").json(json!({"code": "2222-2222-2222"})));
        assert_eq!((status, code_of(&body)), (403, "invalid_code"), "attempt {attempt}");
    }
    // With none left a guess learns nothing: the right code is refused as well, until a try comes back.
    let (status, body, response) = lab.send(request("POST", "pair").json(json!({"code": code})));
    assert_eq!((status, code_of(&body)), (429, "rate_limited"));
    assert_eq!(response.header("Retry-After"), Some("5"));
    lab.advance(5_000);
    let (status, ..) = lab.send(request("POST", "pair").json(json!({"code": code})));
    assert_eq!(status, 200, "the code itself was not spent by the refusals");
    assert_eq!(lab.context.access.lock().unwrap().clients().len(), 1);
}

#[test]
fn a_client_that_is_no_browser_gets_its_token_in_the_answer_and_no_cookie() {
    let lab = Lab::new();
    let (status, body, response) = lab.send(request("POST", "pair").json(json!({"code": lab.code(&[Scope::Read]), "label": "Script", "bearer": true})));
    assert_eq!(status, 200);
    assert!(response.header("Set-Cookie").is_none());
    let token = body["result"]["token"].as_str().unwrap();
    let (status, body, response) = lab.send(request("GET", "me").bearer(token));
    assert_eq!((status, &body["result"]["client"]["label"]), (200, &json!("Script")));
    assert!(response.header("Set-Cookie").is_none(), "a bearer client keeps its own token");
    assert!(body["result"].get("token").is_none(), "the token is said once");
}

#[test]
fn me_describes_the_client_and_the_computer_and_moves_the_cookie_forward() {
    let lab = Lab::new();
    let cookie = lab.browser(&[Scope::Read, Scope::Diagnostics]);
    lab.advance(3 * DAY);
    let (status, body, response) = lab.send(request("GET", "me").header("Cookie", &cookie));
    assert_eq!(status, 200, "{body}");
    let me = &body["result"];
    assert_eq!((me["client"]["last_seen"].as_u64(), me["client"]["expires"].as_u64()), (Some(NOW + 3 * DAY), Some(NOW + 33 * DAY)), "use moves the 30 days");
    let renewed = response.header("Set-Cookie").unwrap();
    assert!(renewed.starts_with(&cookie) && renewed.contains("Max-Age=2592000") && renewed.contains("HttpOnly"), "{renewed}");
    let methods: Vec<&str> = me["methods"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    assert!(methods.contains(&"session_records") && methods.contains(&"usage_limits"));
    assert!(!methods.contains(&"send_prompt") && !methods.contains(&"session_files"), "only what its scopes cover: {methods:?}");
    assert_eq!(me["host"]["features"], json!(FEATURES));
    assert_eq!(me["limits"]["upload_bytes"], json!(uploads::MAX_FILE_BYTES));
    assert_eq!(me["now"], json!(NOW + 3 * DAY));
    let (status, _, response) = lab.send(request("POST", "me").cookie(&cookie));
    assert_eq!((status, response.header("Allow")), (405, Some("GET")));
}

#[test]
fn a_cookie_alone_changes_nothing_without_the_pages_own_header() {
    let lab = Lab::new();
    let cookie = lab.browser(&ALL);
    // What a form or a link on another page can make a browser send: the cookie, and no header of its choosing.
    for (path, body) in
        [("call/send_prompt", json!({"id": "open", "text": "do it"})), ("call/sessions", json!({})), ("unpair", json!({})), ("uploads", json!({"name": "a.txt", "size": 1, "session": "open"}))]
    {
        let (status, answer, _) = lab.send(request("POST", path).header("Cookie", &cookie).json(body));
        assert_eq!((status, code_of(&answer)), (403, "origin"), "{path}");
    }
    let (status, ..) = lab.send(request("POST", "attachments").header("Cookie", &cookie).header("X-Agent-Session", "open").bytes(b"x"));
    assert_eq!(status, 403);
    assert!(lab.reached().is_empty() && lab.app.turns.lock().unwrap().is_empty());
    assert_eq!(lab.context.access.lock().unwrap().clients().len(), 1, "still paired");
    // The page's own script adds the header; a read needs none.
    let (status, ..) = lab.send(request("POST", "call/sessions").cookie(&cookie).json(json!({})));
    assert_eq!(status, 200);
    let (status, ..) = lab.send(request("GET", "me").header("Cookie", &cookie));
    assert_eq!(status, 200);
    // A cookie of another name, or of another installation on this computer, is nobody's.
    let (name, token) = cookie.split_once('=').unwrap();
    for other in [format!("agent_client={token}"), format!("{name}x={token}"), format!("agent_client_00000000={token}")] {
        let (status, body, _) = lab.send(request("GET", "me").header("Cookie", &other));
        assert_eq!((status, code_of(&body)), (401, "unpaired"), "{other}");
    }
}

#[test]
fn every_method_needs_its_scope_before_its_body_is_read_or_the_app_is_asked() {
    let lab = Lab::new();
    let reader = lab.paired(&[Scope::Read]);
    // A client record that lost reading, as an edited file could make one.
    let files_only = lab.paired(&[Scope::Files]);
    for method in METHODS {
        let token = if method.scope == Scope::Read { &files_only } else { &reader };
        let (status, body) = lab.unread(request("POST", &format!("call/{}", method.name)).bearer(token));
        assert_eq!((status, code_of(&body)), (403, "scope"), "{}", method.name);
        assert_eq!(body["error"]["scope"], json!(method.scope.name()), "{}", method.name);
        assert!(body["error"]["message"].as_str().unwrap().contains(method.scope.title()), "the refusal says which permission a new pairing needs");
    }
    assert!(lab.reached().is_empty() && lab.app.turns.lock().unwrap().is_empty(), "no refused call reached the app");
    // The other paths that change something need the scope to operate, too.
    let (status, body) = lab.unread(request("POST", "attachments").header("X-Agent-Session", "open").bearer(&reader));
    assert_eq!((status, &body["error"]["scope"]), (403, &json!("orchestration:operate")));
    let (status, _) = lab.unread(request("POST", "uploads").bearer(&reader));
    assert_eq!(status, 403);
    for method in ["GET", "PATCH", "DELETE"] {
        let (status, _) = lab.unread(request(method, "uploads/0123456789abcdef0123456789abcdef").bearer(&reader));
        assert_eq!(status, 403, "{method}");
    }
    let (status, body, _) = lab.send(request("GET", "events").bearer(&files_only));
    assert_eq!((status, &body["error"]["scope"]), (403, &json!("orchestration:read")));
    assert!(lab.files().iter().all(|path| path.ends_with(model::FILE)), "nothing was stored: {:?}", lab.files());

    // With every scope, every method of the table is answered.
    let all = lab.paired(&ALL);
    for method in METHODS {
        let (status, body) = lab.call(&all, method.name, params_for(method, "open"));
        assert_eq!(status, 200, "{}: {body}", method.name);
    }
    let reached: HashSet<String> = lab.reached().into_iter().collect();
    for method in METHODS.iter().filter(|method| !matches!(method.name, "send_prompt" | "prompt_status")) {
        assert!(reached.contains(method.name), "{} reached the app", method.name);
    }
    assert_eq!(lab.app.turns.lock().unwrap().len(), 1);
}

#[test]
fn a_method_outside_the_table_does_not_exist() {
    let lab = Lab::new();
    let token = lab.paired(&ALL);
    // Commands of the app's own window that stay at the computer, whatever a client was paired with.
    for name in [
        "providers_view",
        "provider_sessions",
        "provider_change",
        "worktree_jobs",
        "worktree_remove",
        "worktree_finish",
        "forge_answer_link",
        "forge_github_app",
        "session_save_memory",
        "session_shell",
        "restart_provider",
        "widgets_list",
        "widget_apply_edits",
        "term_open",
        "term_write",
        "close_session",
        "open_cli_session",
        "start_in_worktree",
        "set_setting",
        "settings_view",
        "add_project",
        "add_mcp_server",
        "environment_run",
        "update_install",
        "secure_pasted_key",
        "secure_secret_reference",
        "forget_pasted_key",
        "save_attachment",
        "browser_open",
        "stop_browser_server",
        "quit",
        "subscribe",
        "client_access_pair",
        "client_access_revoke",
        "",
        "sessions/",
        "../me",
        "SESSIONS",
    ] {
        let (status, body) = lab.unread(request("POST", &format!("call/{name}")).bearer(&token));
        assert_eq!((status, code_of(&body)), (404, "unknown_method"), "{name:?}");
    }
    let (status, _, response) = lab.send(request("GET", "call/sessions").bearer(&token));
    assert_eq!((status, response.header("Allow")), (405, Some("POST")));
    let (status, body, _) = lab.send(request("GET", "nothing").bearer(&token));
    assert_eq!((status, code_of(&body)), (404, "not_found"));
    assert!(lab.reached().is_empty());
}

#[test]
fn the_table_and_the_apps_commands_name_the_same_methods() {
    // `backend::App::call` cannot run without the app, so its arms are read: each method of the table has one, and it
    // has none the table does not list.
    let source = include_str!("backend.rs");
    let arms: HashSet<&str> = source
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with('"') && line.contains("=>"))
        .flat_map(|line| line.split("=>").next().unwrap_or_default().split('|'))
        .map(|name| name.trim().trim_matches('"'))
        .collect();
    let table: HashSet<&str> = METHODS.iter().map(|method| method.name).filter(|name| !matches!(*name, "send_prompt" | "prompt_status")).collect();
    assert_eq!(arms.difference(&table).collect::<Vec<_>>(), Vec::<&&str>::new(), "the app answers a method the table does not list");
    assert_eq!(table.difference(&arms).collect::<Vec<_>>(), Vec::<&&str>::new(), "the table lists a method the app does not answer");
    let names: HashSet<&str> = METHODS.iter().map(|method| method.name).collect();
    assert_eq!(names.len(), METHODS.len(), "each method once");
}

#[test]
fn a_private_session_does_not_exist_for_a_client() {
    let lab = Lab::new();
    let token = lab.paired(&ALL);
    for method in METHODS.iter().filter(|method| method.names != Names::None) {
        // A private session and one that never was get the same answer, word for word but for the id.
        let (status, secret) = lab.call(&token, method.name, params_for(method, "secret"));
        let (_, missing) = lab.call(&token, method.name, params_for(method, "nosuch"));
        assert_eq!((status, code_of(&secret)), (404, "not_found"), "{}", method.name);
        assert_eq!(secret["error"]["message"], "no session secret", "{}", method.name);
        assert_eq!(secret.to_string().replace("secret", "nosuch"), missing.to_string(), "{}", method.name);
    }
    for id in ["", "../open", "open/../secret", "o pen", &"a".repeat(65), "open\u{0}"] {
        let (status, body) = lab.call(&token, "session_records", json!({"id": id}));
        assert_eq!((status, code_of(&body)), (404, "not_found"), "{id:?}");
    }
    for params in [json!({}), json!({"id": 7}), json!({"id": ["open"]}), json!({"id": null})] {
        let (status, body) = lab.call(&token, "session_records", params.clone());
        assert_eq!((status, code_of(&body)), (400, "invalid"), "{params}");
    }
    for params in [json!({"ids": "open"}), json!({"ids": [1]}), json!({}), json!({"ids": vec!["open"; 201]})] {
        let (status, body) = lab.call(&token, "set_unread", params.clone());
        assert_eq!((status, code_of(&body)), (400, "invalid"), "{}", params.to_string().chars().take(60).collect::<String>());
    }
    for params in [json!({"filed": [{"section": null}]}), json!({"filed": {"id": "open"}})] {
        let (status, _) = lab.call(&token, "restore_sessions", params);
        assert_eq!(status, 400);
    }
    for (dragged, target, expected) in [("secret", "open", 404), ("open", "nosuch", 404)] {
        let (status, _) = lab.call(&token, "drop_session", json!({"dragged": dragged, "target": target, "from": "pinned"}));
        assert_eq!(status, expected);
    }
    assert_eq!(lab.call(&token, "drop_session", json!({"dragged": "open", "from": "pinned"})).0, 400);
    // A pull request list is asked for a session or for a project, and only for one a client may see.
    for (scope, expected) in [
        (json!({"session": "secret"}), 404),
        (json!({"project": "/projects/private"}), 404),
        (json!({"project": "/"}), 404),
        (json!({"session": "open", "project": "/projects/private"}), 400),
        (json!({}), 400),
        (json!("open"), 400),
        (json!({"session": 1}), 400),
    ] {
        let (status, _) = lab.call(&token, "forge_repo", json!({"scope": scope}));
        assert_eq!(status, expected, "{scope}");
    }
    assert!(lab.reached().is_empty(), "none of them reached the app: {:?}", lab.reached());
    let (status, _) = lab.call(&token, "forge_repo", json!({"scope": {"project": "/projects/shared"}}));
    assert_eq!(status, 200);
    let (status, _) = lab.call(&token, "forge_repo", json!({"scope": {"session": "open"}}));
    assert_eq!(status, 200);
    assert_eq!(lab.reached(), ["forge_repo", "forge_repo"]);
    // No file is taken for it either, in one piece or in several.
    let (status, body, _) = lab.send(request("POST", "attachments").bearer(&token).header("X-Agent-Session", "secret").bytes(b"private draft"));
    assert_eq!((status, code_of(&body)), (404, "not_found"));
    let (status, body, _) = lab.send(request("POST", "uploads").bearer(&token).json(json!({"name": "a.txt", "size": 4, "session": "secret"})));
    assert_eq!((status, code_of(&body)), (404, "not_found"));
    assert!(lab.files().iter().all(|path| path.ends_with(model::FILE)), "nothing of it was stored: {:?}", lab.files());
}

#[test]
fn a_session_that_turns_private_is_gone_at_once_with_what_waited_for_it() {
    let lab = Lab::new();
    let token = lab.paired(&ALL);
    let (status, body, _) = lab.send(request("POST", "uploads").bearer(&token).json(json!({"name": "notes.txt", "size": 8, "session": "open"})));
    assert_eq!(status, 200);
    let id = body["result"]["id"].as_str().unwrap().to_string();
    let (status, ..) = lab.send(request("PATCH", &format!("uploads/{id}")).bearer(&token).header("Upload-Offset", "0").bytes(b"half"));
    assert_eq!(status, 200);
    assert!(lab.files().iter().any(|path| path.contains(uploads::DIR)));
    let (wire, thread) = lab.stream(request("GET", "events").bearer(&token), Duration::from_secs(30));
    wire.until("event: hello");
    // Its agent says so as it starts, before the app's own index may have caught up.
    lab.context.record(&update("open", 1, Event::Started { agent_session: "agent-session-zz".into(), private: true, resumed: false, version: String::new() }));
    lab.context.record(&update("open", 2, said("a private answer")));
    lab.context.record(&update("other", 1, said("an open answer")));
    let text = wire.until("an open answer");
    assert!(!text.contains("a private answer") && !text.contains("agent-session-zz"), "{text}");
    assert!(lab.files().iter().all(|path| !path.contains(uploads::DIR)), "the half file is gone: {:?}", lab.files());
    let (status, body, _) = lab.send(request("PATCH", &format!("uploads/{id}")).bearer(&token).header("Upload-Offset", "4").bytes(b"rest"));
    assert_eq!((status, code_of(&body)), (404, "not_found"));
    let (status, body) = lab.call(&token, "session_records", json!({"id": "open"}));
    assert_eq!((status, code_of(&body)), (404, "not_found"), "though the app's index still lists it as before");
    let (status, _) = lab.call(&token, "send_prompt", json!({"id": "open", "text": "hello"}));
    assert_eq!(status, 404);
    assert!(lab.reached().is_empty() && lab.app.turns.lock().unwrap().is_empty());
    lab.revoke(&lab.client_id(&token));
    joined(thread);
}

#[test]
fn a_stream_starts_with_hello_carries_records_in_order_and_ends_with_the_revocation() {
    let lab = Lab::new();
    let token = lab.paired(&[Scope::Read]);
    let other = lab.paired(&[Scope::Read]);
    let (wire, thread) = lab.stream(request("GET", "events").bearer(&token), Duration::from_secs(30));
    let (bystander, bystanding) = lab.stream(request("GET", "events").bearer(&other), Duration::from_secs(30));
    let text = wire.until("event: hello");
    assert!(text.starts_with("HTTP/1.1 200 OK\r\n") && text.contains("Content-Type: text/event-stream\r\n") && text.contains("Cache-Control: no-store\r\n"), "{text}");
    let (name, hello) = events_of(&text).remove(0);
    assert_eq!(name, "hello");
    assert_eq!((&hello["host"]["name"], &hello["client"]["label"], &hello["sessions"]), (&json!("Test Mac"), &json!("Test device"), &json!("all")));
    assert_eq!(hello["epoch"], json!(lab.context.boot), "a client that sees it change reads its transcripts again");
    // Without `sessions`, the records of every session a client may see, as the app's own window gets them.
    lab.context.record(&update("open", 1, Event::User { text: "fix it".into(), attachments: Vec::new() }));
    lab.context.record(&update("open", 2, said("on it")));
    lab.context.record(&update("secret", 1, said("nobody's business")));
    lab.context.record(&update("other", 1, said("elsewhere")));
    lab.context.record(&update("open", 3, Event::TurnEnd { stop_reason: "end_turn".into(), tokens: None }));
    let text = wire.until("end_turn");
    let records: Vec<(String, u64)> = events_of(&text)
        .into_iter()
        .filter(|(name, _)| name == "updates")
        .flat_map(|(_, data)| data.as_array().cloned().unwrap_or_default())
        .map(|update| (update["session"].as_str().unwrap().to_string(), update["record"]["seq"].as_u64().unwrap()))
        .collect();
    assert_eq!(records, [("open".to_string(), 1), ("open".to_string(), 2), ("other".to_string(), 1), ("open".to_string(), 3)]);
    assert!(!text.contains("nobody's business") && !text.contains("secret"), "{text}");
    assert!(names_of(&wire.until("event: sessions")).contains(&"sessions".to_string()), "a prompt and a turn's end change the list");
    assert_eq!(lab.context.hub.connected().values().sum::<u32>(), 2);

    // Revoked: the stream hears why and gets nothing after it, though more was said meanwhile.
    let id = lab.client_id(&token);
    lab.context.record(&update("open", 4, said("written as the owner revokes")));
    lab.revoke(&id);
    lab.context.record(&update("open", 5, said("after the revocation")));
    joined(thread);
    let text = wire.text();
    let names = names_of(&text);
    assert_eq!(&names[names.len() - 2..], ["revoked", "bye"], "{names:?}");
    assert_eq!(events_of(&text).last().unwrap().1, json!({"reason": "revoked"}));
    assert!(!text.contains("after the revocation"), "{text}");
    let (status, body, _) = lab.send(request("GET", "me").bearer(&token));
    assert_eq!((status, code_of(&body)), (401, "revoked"), "the next request hears it too");
    let (status, body, _) = lab.send(request("GET", "events").bearer(&token));
    assert_eq!((status, code_of(&body)), (401, "revoked"));
    // The other device is untouched.
    assert!(bystander.until("after the revocation").contains("written as the owner revokes"));
    assert_eq!(lab.context.hub.connected().values().sum::<u32>(), 1);
    lab.revoke(&lab.client_id(&other));
    joined(bystanding);
    assert!(lab.context.hub.is_empty());
}

#[test]
fn a_stream_of_named_sessions_gets_those_and_the_milestones_it_asked_for() {
    let lab = Lab::new();
    let token = lab.paired(&[Scope::Read]);
    let (named, naming) = lab.stream(request("GET", "events?sessions=open,secret").bearer(&token), Duration::from_secs(30));
    let (wide, widening) = lab.stream(request("GET", "events?sessions=open&milestones=1").bearer(&token), Duration::from_secs(30));
    assert_eq!(events_of(&named.until("event: hello"))[0].1["sessions"], json!(["open", "secret"]), "a private session may be named like any other");
    assert_eq!(events_of(&wide.until("event: hello"))[0].1["milestones"], json!(true));
    lab.context.record(&update("other", 1, said("a line of another session")));
    lab.context.record(&update("other", 2, Event::Title { title: "Other got a title".into() }));
    lab.context.record(&update("secret", 1, Event::Title { title: "A private title".into() }));
    lab.context.record(&update("open", 1, said("the last line")));
    let (narrow, broad) = (named.until("the last line"), wide.until("the last line"));
    assert!(!narrow.contains("another session") && !narrow.contains("Other got a title") && !narrow.contains("private"), "{narrow}");
    assert!(broad.contains("Other got a title") && !broad.contains("a line of another session") && !broad.contains("private"), "{broad}");
    assert!(names_of(&narrow).contains(&"sessions".to_string()), "it still hears that the list changed");
    let many = format!("sessions={}", (0..33).map(|n| format!("s{n}")).collect::<Vec<_>>().join(","));
    for (query, status) in [("sessions=", 200), ("sessions=a/b", 400), ("sessions=%zz", 400), ("sessions", 400), (many.as_str(), 400)] {
        match lab.outcome(request("GET", &format!("events?{query}")).bearer(&token)) {
            Outcome::Answer(response) => assert_eq!(response.status, status, "{query}"),
            _ => assert_eq!(status, 200, "{query}"),
        }
    }
    // Four streams a device, and no more.
    let kept: Vec<_> = (0..2).map(|_| lab.stream(request("GET", "events").bearer(&token), Duration::from_secs(30))).collect();
    let (status, body, response) = lab.send(request("GET", "events").bearer(&token));
    assert_eq!((status, code_of(&body), response.header("Retry-After")), (429, "rate_limited", Some("5")));
    lab.revoke(&lab.client_id(&token));
    for thread in [naming, widening].into_iter().chain(kept.into_iter().map(|(_, thread)| thread)) {
        joined(thread);
    }
}

#[test]
fn a_quiet_stream_says_it_is_there_and_ends_when_its_client_is_unused_for_thirty_days() {
    let lab = Lab::new();
    let token = lab.paired(&[Scope::Read]);
    let (wire, thread) = lab.stream(request("GET", "events").bearer(&token), Duration::from_millis(20));
    let text = wire.until("event: ping");
    assert!(text.contains("event: ping\ndata: {}\n\n"), "an event a page's EventSource hears, not a comment: {text}");
    // An open stream is use: it keeps the pairing alive for as long as it stays open.
    let seen = || lab.context.access.lock().unwrap().clients()[0].last_seen;
    for days in [29, 58] {
        lab.advance(29 * DAY);
        let started = std::time::Instant::now();
        while seen() < NOW + days * DAY {
            assert!(started.elapsed() < Duration::from_secs(10), "the open stream did not count as use");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    assert!(lab.context.hub.connected().values().sum::<u32>() == 1, "58 days open, never 30 days unused");
    // The clock jumps past its 30 days between two pings, as after a long sleep of the computer.
    lab.advance(31 * DAY);
    joined(thread);
    assert_eq!(events_of(&wire.text()).last().unwrap(), &("bye".to_string(), json!({"reason": "expired"})));
    let (status, body, _) = lab.send(request("GET", "me").bearer(&token));
    assert_eq!((status, code_of(&body)), (401, "expired"));
    assert!(lab.context.access.lock().unwrap().clients().is_empty(), "it pairs again");
    let (status, body, _) = lab.send(request("GET", "me").bearer(&token));
    assert_eq!((status, code_of(&body)), (401, "expired"), "and hears why each time");
}

#[test]
fn a_prompt_is_taken_once_per_key_and_its_end_reaches_the_device_that_sent_it() {
    let lab = Lab::new();
    let token = lab.paired(&ALL);
    let other = lab.paired(&ALL);
    let (wire, thread) = lab.stream(request("GET", "events").bearer(&token), Duration::from_secs(30));
    let (elsewhere, waiting) = lab.stream(request("GET", "events").bearer(&other), Duration::from_secs(30));
    wire.until("event: hello");
    elsewhere.until("event: hello");
    let prompt = json!({"id": "open", "text": "ship it", "attachments": [], "key": "prompt-0001"});
    assert_eq!(lab.call(&token, "send_prompt", prompt.clone()), (200, json!({"result": null})), "answered once taken, not when the turn ends");
    // The answer was lost on the way and the device sends it again: one turn.
    assert_eq!(lab.call(&token, "send_prompt", prompt.clone()), (200, json!({"result": null})));
    assert_eq!(lab.app.turns.lock().unwrap().len(), 1);
    assert_eq!(lab.call(&token, "prompt_status", json!({"key": "prompt-0001"})).1["result"], json!({"key": "prompt-0001", "session": "open", "state": "running"}));
    // The same key of another device is another prompt.
    assert_eq!(lab.call(&other, "send_prompt", prompt.clone()).0, 200);
    assert_eq!(lab.app.turns.lock().unwrap().len(), 2);
    let done = lab.app.turns.lock().unwrap()[0].done.take().unwrap();
    done(Ok("end_turn".into()));
    let text = wire.until("event: prompt");
    let ended = events_of(&text).into_iter().find(|(name, _)| name == "prompt").unwrap().1;
    assert_eq!(ended, json!({"key": "prompt-0001", "session": "open", "state": "done", "stop_reason": "end_turn"}));
    assert_eq!(lab.call(&token, "prompt_status", json!({"key": "prompt-0001"})).1["result"], ended);
    assert_eq!(lab.call(&other, "prompt_status", json!({"key": "prompt-0001"})).1["result"]["state"], "running", "each device sees its own");
    assert_eq!(lab.call(&token, "prompt_status", json!({"key": "prompt-9999"})).1["result"]["state"], "unknown");
    let failed = lab.app.turns.lock().unwrap()[1].done.take().unwrap();
    failed(Err("The agent stopped answering.".into()));
    assert_eq!(
        lab.call(&other, "prompt_status", json!({"key": "prompt-0001"})).1["result"],
        json!({"key": "prompt-0001", "session": "open", "state": "failed", "message": "The agent stopped answering."})
    );
    assert!(!wire.text().contains("stopped answering"), "the other device's prompt is not this one's news");

    // A turn is running: said apart, and the key stays free for the retry once it ends.
    *lab.app.refuse.lock().unwrap() = Some(Failure::Busy("A turn is running. Your draft is unchanged.".into()));
    let (status, body) = lab.call(&token, "send_prompt", json!({"id": "open", "text": "next", "key": "prompt-0002"}));
    assert_eq!((status, code_of(&body), body["error"]["message"].as_str()), (409, "busy", Some("A turn is running. Your draft is unchanged.")));
    assert_eq!(lab.call(&token, "prompt_status", json!({"key": "prompt-0002"})).1["result"]["state"], "unknown");
    assert_eq!(lab.call(&token, "send_prompt", json!({"id": "open", "text": "next", "key": "prompt-0002"})).0, 200);
    assert_eq!(lab.app.turns.lock().unwrap().len(), 3);
    assert_eq!(lab.app.turns.lock().unwrap()[2].text, "next");
    // Any other refusal keeps the app's words.
    *lab.app.refuse.lock().unwrap() = Some(Failure::Refused("An attachment is missing or outside Agent storage. Your draft is unchanged. Attach the file again.".into()));
    let (status, body) = lab.call(&token, "send_prompt", json!({"id": "open", "text": "with a file", "attachments": ["/etc/passwd"]}));
    assert_eq!((status, code_of(&body)), (409, "conflict"));
    assert!(body["error"]["message"].as_str().unwrap().contains("outside Agent storage"));
    // Without a key every send is its own prompt.
    for _ in 0..2 {
        assert_eq!(lab.call(&token, "send_prompt", json!({"id": "open", "text": "again"})).0, 200);
    }
    assert_eq!(lab.app.turns.lock().unwrap().len(), 5);
    for params in [
        json!({"id": "open", "text": "x", "key": "short"}),
        json!({"id": "open", "text": "x", "key": "has space in it"}),
        json!({"id": "open"}),
        json!({"id": "open", "text": "x", "uploads": []}),
        json!({"id": "open", "text": 5}),
    ] {
        let (status, body) = lab.call(&token, "send_prompt", params.clone());
        assert_eq!((status, code_of(&body)), (400, "invalid"), "{params}");
    }
    assert_eq!(lab.app.turns.lock().unwrap().len(), 5);
    for token in [&token, &other] {
        lab.revoke(&lab.client_id(token));
    }
    joined(thread);
    joined(waiting);
}

#[test]
fn a_session_asked_for_twice_under_one_request_id_starts_once() {
    let lab = Lab::new();
    let token = lab.paired(&ALL);
    let other = lab.paired(&ALL);
    let ask = json!({"command": [], "cwd": "/projects/shared", "requestId": "start-0001"});
    assert_eq!(lab.call(&token, "start_session", ask.clone()), (200, json!({"result": "new-1"})));
    assert_eq!(lab.call(&token, "start_session", ask.clone()), (200, json!({"result": "new-1"})), "the retry gets the session the first try made");
    assert_eq!(lab.call(&other, "start_session", ask.clone()), (200, json!({"result": "new-2"})), "another device's request is its own");
    assert_eq!(lab.call(&token, "start_session", json!({})), (200, json!({"result": "new-3"})));
    assert_eq!(lab.call(&token, "start_session", json!({})), (200, json!({"result": "new-4"})));
    let calls = lab.app.calls.lock().unwrap().clone();
    assert_eq!(calls.len(), 4);
    let request = format!("{}/start-0001", lab.client_id(&token));
    assert_eq!(calls[0], ("start_session".to_string(), json!({"command": [], "cwd": "/projects/shared", "request": request})), "the session keeps who asked for it and under which id");
    drop(calls);
    for id in [json!("short"), json!(7), json!("has space in it")] {
        let (status, body) = lab.call(&token, "start_session", json!({"requestId": id}));
        assert_eq!((status, code_of(&body)), (400, "invalid"), "{id}");
    }
    // A refused start is not remembered: the same request may be tried again.
    *lab.app.refuse.lock().unwrap() = Some(Failure::Refused("That folder is not a project in Agent on this computer. No session was started.".into()));
    let (status, body) = lab.call(&token, "start_session", json!({"cwd": "/etc", "requestId": "start-0002"}));
    assert_eq!((status, code_of(&body)), (409, "conflict"));
    assert_eq!(lab.call(&token, "start_session", json!({"requestId": "start-0002"})).1["result"], "new-5");
}

#[test]
fn what_the_app_refuses_keeps_its_words_and_its_kind() {
    let lab = Lab::new();
    let token = lab.paired(&ALL);
    for (failure, status, code) in [
        (Failure::Params("The parameters do not read: missing field `seq`.".into()), 400, "invalid"),
        (Failure::Refused("no session open".into()), 404, "not_found"),
        (Failure::Refused("A turn is running".into()), 409, "conflict"),
        (Failure::Busy("A turn is running. Your draft is unchanged.".into()), 409, "busy"),
    ] {
        *lab.app.refuse.lock().unwrap() = Some(failure.clone());
        let (answered, body) = lab.call(&token, "mark_seen", json!({"id": "open", "seq": 3}));
        assert_eq!((answered, code_of(&body)), (status, code), "{failure:?}");
    }
    // A file's bytes come as bytes, and are kept by no cache on the way.
    let (status, _, response) = lab.send(request("POST", "call/draft_attachment").bearer(&token).json(json!({"id": "open", "path": "/blobs/1/a.txt"})));
    assert_eq!((status, response.body.as_slice(), response.header("Content-Type"), response.header("Cache-Control")), (200, &b"file bytes"[..], Some("application/octet-stream"), Some("no-store")));
    for body in [&b"[1, 2]"[..], b"\"text\"", b"{not json"] {
        let (status, answer, _) = lab.send(request("POST", "call/sessions").bearer(&token).bytes(body));
        assert_eq!(status, 400, "{answer}");
    }
    let (status, body, _) = lab.send(request("POST", "call/send_prompt").bearer(&token).bytes(&vec![b' '; MAX_JSON_BYTES + 1]));
    assert_eq!((status, code_of(&body)), (413, "too_large"));
    let (status, _, _) = lab.send(request("POST", "call/sessions").bearer(&token).header("Transfer-Encoding", "chunked").bytes(b"2\r\n{}\r\n0\r\n\r\n"));
    assert_eq!(status, 501, "a body comes with its length or not at all");
}

#[test]
fn before_the_app_is_attached_and_after_access_is_turned_off_nothing_is_answered() {
    let root = tempfile::tempdir().unwrap();
    let context = Context::with_clock(root.path(), Box::new(|| NOW));
    context.access.lock().unwrap().set_enabled(true, Some(4000)).unwrap();
    let code = context.access.lock().unwrap().pair("", vec![Scope::Read], None, NOW).unwrap().code().expose().to_string();
    let send = |context: &Arc<Context>, request: Request| {
        let mut wire = std::io::Cursor::new(request.wire());
        let mut head = http::read_head(&mut wire).unwrap();
        match handle(context, &Door::Loopback, &mut head, &mut wire) {
            Outcome::Answer(response) => (response.status, serde_json::from_slice::<Value>(&response.body).unwrap_or(Value::Null)),
            _ => panic!("a stream"),
        }
    };
    let (status, body) = send(&context, request("POST", "pair").json(json!({"code": code})));
    assert_eq!((status, code_of(&body)), (503, "unavailable"));
    assert!(context.access.lock().unwrap().clients().is_empty(), "and the code is not spent");

    let lab = Lab::new();
    let token = lab.paired(&ALL);
    let waiting = lab.code(&[Scope::Read]);
    lab.context.access.lock().unwrap().set_enabled(false, None).unwrap();
    let (status, body, _) = lab.send(request("GET", "me").bearer(&token));
    assert_eq!((status, code_of(&body)), (401, "unpaired"), "a connection still open when it is turned off gets nothing more");
    let (status, ..) = lab.send(request("POST", "pair").json(json!({"code": waiting})));
    assert_eq!(status, 403);
    assert_eq!(lab.call(&token, "sessions", json!({})).0, 401);
    // Turned on again, the devices are still paired; the codes that waited are not.
    lab.context.access.lock().unwrap().set_enabled(true, None).unwrap();
    assert_eq!(lab.call(&token, "sessions", json!({})).0, 200);
    let (status, ..) = lab.send(request("POST", "pair").json(json!({"code": waiting})));
    assert_eq!(status, 403);
}

#[test]
fn a_file_sent_whole_lands_in_the_blobs_for_its_session() {
    let lab = Lab::new();
    let token = lab.paired(&ALL);
    let name = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, "zrzut ekranu ż.png");
    let bytes: Vec<u8> = (0..700_000u32).map(|n| (n % 251) as u8).collect();
    let (status, body, _) = lab.send(request("POST", "attachments").bearer(&token).header("X-Agent-Session", "open").header("X-Name-Base64", &name).header("Content-Type", "image/png").bytes(&bytes));
    assert_eq!(status, 200, "{body}");
    let path = PathBuf::from(body["result"].as_str().unwrap());
    assert!(path.starts_with(&lab.app.blobs) && path.ends_with("zrzut ekranu ż.png"), "{}", path.display());
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert!(lab.files().iter().all(|file| !file.contains(uploads::DIR)), "nothing waits once the file is whole");
    // A prompt names it by that path, as the app's own window names a pasted file.
    let attached = json!([path.to_string_lossy()]);
    assert_eq!(lab.call(&token, "send_prompt", json!({"id": "open", "text": "see this", "attachments": attached})).0, 200);
    assert_eq!(lab.app.turns.lock().unwrap()[0].attachments, [path.to_string_lossy().into_owned()]);
    assert_eq!(lab.app.turns.lock().unwrap()[0].id, "open");
    // Its device is revoked: the file stays, as the session's record names it.
    lab.revoke(&lab.client_id(&token));
    assert!(path.exists());

    let token = lab.paired(&ALL);
    let send = |request: Request| lab.send(request.bearer(&token));
    let (status, body, _) = send(request("POST", "attachments").bytes(b"x"));
    assert_eq!((status, code_of(&body)), (400, "invalid"), "a file is for a session");
    assert!(body["error"]["message"].as_str().unwrap().contains("X-Agent-Session"));
    for (name, status) in [("../../etc/passwd", 200), (".env", 400), ("a:b", 400), ("", 400)] {
        let (answered, body, _) = send(request("POST", "attachments").header("X-Agent-Session", "open").header("X-Name", name).bytes(b"data"));
        assert_eq!(answered, status, "{name:?}: {body}");
        if status == 200 {
            let stored = PathBuf::from(body["result"].as_str().unwrap());
            assert!(
                stored.starts_with(&lab.app.blobs) && stored.ends_with("passwd") && stored.parent().unwrap().parent().unwrap() == lab.app.blobs,
                "only the name is taken from a path: {}",
                stored.display()
            );
        }
    }
    let (status, ..) = send(request("POST", "attachments").header("X-Agent-Session", "open").header("X-Name-Base64", "not base64!").bytes(b"data"));
    assert_eq!(status, 400);
    let (status, body, _) = send(request("POST", "attachments").header("X-Agent-Session", "open").length(uploads::MAX_FILE_BYTES as usize + 1));
    assert_eq!((status, code_of(&body)), (413, "too_large"));
    let (status, body, _) = send(request("POST", "attachments").header("X-Agent-Session", "open"));
    assert_eq!((status, code_of(&body)), (413, "too_large"), "an empty file: {body}");
    // The connection drops before the end: nothing of the file is left.
    let before = lab.files();
    let (status, body, _) = send(request("POST", "attachments").header("X-Agent-Session", "open").header("X-Name", "cut.bin").bytes(b"only the start").length(4096));
    assert_eq!((status, code_of(&body)), (400, "invalid"));
    assert_eq!(lab.files(), before);
    let (status, _, response) = send(request("GET", "attachments"));
    assert_eq!((status, response.header("Allow")), (405, Some("POST")));
}

#[test]
fn a_file_sent_in_pieces_resumes_where_it_stopped_and_only_for_its_own_device() {
    let lab = Lab::new();
    let token = lab.paired(&ALL);
    let other = lab.paired(&ALL);
    let (status, body, _) = lab.send(request("POST", "uploads").bearer(&token).json(json!({"name": "log.txt", "size": 10, "session": "open"})));
    assert_eq!(status, 200, "{body}");
    let started = &body["result"];
    assert_eq!((&started["offset"], &started["complete"], &started["path"], &started["session"]), (&json!(0), &json!(false), &Value::Null, &json!("open")));
    let at = format!("uploads/{}", started["id"].as_str().unwrap());
    let piece = |token: &str, offset: &str, bytes: &[u8]| {
        let (status, body, _) = lab.send(request("PATCH", &at).bearer(token).header("Upload-Offset", offset).bytes(bytes));
        (status, body)
    };
    assert_eq!(piece(&token, "0", b"01234").1["result"]["offset"], 5);
    // The answer was lost and the piece is sent again: it is refused with where the file ends, and nothing doubles.
    let (status, body) = piece(&token, "0", b"01234");
    assert_eq!((status, code_of(&body), &body["error"]["offset"]), (409, "offset", &json!(5)));
    let (status, body, _) = lab.send(request("GET", &at).bearer(&token));
    assert_eq!((status, &body["result"]["offset"]), (200, &json!(5)));
    for (offset, bytes, expected) in [("", &b"x"[..], 400), ("five", b"x", 400), ("5", b"567890", 413)] {
        assert_eq!(piece(&token, offset, bytes).0, expected, "{offset:?}");
    }
    // Another device does not reach it, by any verb.
    assert_eq!(piece(&other, "5", b"56789").0, 404);
    for method in ["GET", "DELETE"] {
        let (status, body, _) = lab.send(request(method, &at).bearer(&other));
        assert_eq!((status, code_of(&body)), (404, "not_found"), "{method}");
    }
    let (status, body) = piece(&token, "5", b"56789");
    assert_eq!(status, 200, "{body}");
    let path = PathBuf::from(body["result"]["path"].as_str().unwrap());
    assert_eq!((&body["result"]["complete"], std::fs::read(&path).unwrap()), (&json!(true), b"0123456789".to_vec()));
    assert!(path.starts_with(&lab.app.blobs) && path.ends_with("log.txt"));
    // A draft that names the file keeps it; the upload itself is done with.
    assert_eq!(lab.call(&token, "save_draft", json!({"id": "open", "draft": "see the log", "attachments": [path.to_string_lossy()]})).0, 200);
    let (status, ..) = lab.send(request("GET", &at).bearer(&token));
    assert_eq!(status, 404);
    assert!(path.exists());

    // What a device started and never finished goes when it is revoked, and a removed upload leaves nothing.
    let start = |name: &str| lab.send(request("POST", "uploads").bearer(&token).json(json!({"name": name, "size": 10, "session": "open"}))).1["result"]["id"].as_str().unwrap().to_string();
    let (removed, left) = (start("a.txt"), start("b.txt"));
    let (status, _, response) = lab.send(request("DELETE", &format!("uploads/{removed}")).bearer(&token));
    assert_eq!((status, response.body.len()), (204, 0));
    assert!(lab.files().iter().any(|file| file.contains(&left)) && lab.files().iter().all(|file| !file.contains(&removed)));
    lab.revoke(&lab.client_id(&token));
    assert!(lab.files().iter().all(|file| !file.contains(uploads::DIR)), "{:?}", lab.files());
    for body in [json!({"name": "a.txt", "size": 10}), json!({"name": "a.txt", "size": "10", "session": "open"}), json!({"name": "a.txt", "size": 10, "session": "open", "client": "x"})] {
        let (status, answer, _) = lab.send(request("POST", "uploads").bearer(&other).json(body.clone()));
        assert_eq!((status, code_of(&answer)), (400, "invalid"), "{body}");
    }
    let (status, _, response) = lab.send(request("PUT", &at).bearer(&other));
    assert_eq!((status, response.header("Allow")), (405, Some("GET, PATCH, DELETE")));
}

#[test]
fn resumable_upload_limits_follow_the_paired_route_and_image_type() {
    let lab = Lab::new();
    let token = lab.paired(&ALL);
    let start = |name: &str, size: u64| lab.send(request("POST", "uploads").bearer(&token).json(json!({"name":name,"size":size,"session":"open"}))).0;
    assert_eq!(start("large.bin", uploads::LOCAL_FILE_BYTES + 1), 413);
    assert_eq!(start("photo.JPG", (10 << 20) + 1), 413);
    assert_eq!(start("large.bin", uploads::LOCAL_FILE_BYTES), 200);
    assert!(Via::Declared("https://mac.example.ts.net".into()).large_uploads());
    assert!(Via::Declared("https://100.64.0.1".into()).large_uploads());
    assert!(!Via::Declared("https://100.128.0.1".into()).large_uploads());
    assert!(!Via::Declared("https://mac.example.ts.net.invalid".into()).large_uploads());
}

#[test]
fn the_pairing_and_upload_must_agree_on_the_large_file_route() {
    for (host, limit) in [("studio.example.ts.net", uploads::LOCAL_FILE_BYTES), ("studio.example.org", uploads::REMOTE_FILE_BYTES)] {
        let lab = Lab::new();
        let origin = format!("https://{host}");
        lab.context.access.lock().unwrap().add_address(&origin).unwrap();
        let remote = |call: Request| call.header("Host", host).header("Origin", &origin);
        let (status, body, _) = lab.send(remote(request("POST", "pair").json(json!({"code": lab.code(&ALL),"label":"Test device","bearer":true}))));
        assert_eq!(status, 200, "{body}");
        let token = body["result"]["token"].as_str().unwrap();
        let start = |size: u64| request("POST", "uploads").bearer(token).json(json!({"name":"archive.zip","size":size,"session":"open"}));
        assert_eq!(lab.send(start(uploads::REMOTE_FILE_BYTES + 1)).0, 413, "different route");
        assert_eq!(lab.send(remote(start(limit + 1))).0, 413);
        assert_eq!(lab.send(remote(start(limit))).0, 200);
    }
}

#[test]
fn unpairing_signs_the_device_out_and_clears_its_cookie() {
    let lab = Lab::new();
    let cookie = lab.browser(&ALL);
    let (wire, thread) = lab.stream(request("GET", "events").header("Cookie", &cookie), Duration::from_secs(30));
    wire.until("event: hello");
    let (status, _, response) = lab.send(request("POST", "unpair").cookie(&cookie).json(json!({})));
    assert_eq!((status, response.body.len()), (204, 0));
    let cleared = response.header("Set-Cookie").unwrap();
    assert!(cleared.starts_with(&format!("{}=;", cookie.split('=').next().unwrap())) && cleared.contains("Max-Age=0") && cleared.contains("Path=/client/"), "{cleared}");
    joined(thread);
    assert!(wire.text().contains("event: revoked"));
    let (status, body, _) = lab.send(request("GET", "me").header("Cookie", &cookie));
    assert_eq!((status, code_of(&body)), (401, "revoked"));
    assert!(lab.context.access.lock().unwrap().clients().is_empty());
}

/// A module that serves `/mcp` and a page under `/client/v1/x/`, written against `Gate` alone.
struct Mounted;

impl Routes for Mounted {
    fn owns(&self, path: &str) -> bool {
        // It claims built-in paths too; they stay this module's.
        matches!(path, "/mcp" | "/client/v1/x/approve" | "/pair" | "/client/v1/me" | "/client/v1/call/sessions" | "/assets/app.js")
    }

    fn handle(&self, gate: &Gate<'_>, head: &mut Head, body: &mut dyn Read) -> Outcome {
        let client = match gate.client(head) {
            Ok(client) => client,
            Err(refused) => return Outcome::Answer(refused),
        };
        if head.path == "/client/v1/x/approve" {
            return Outcome::Answer(Response::result(&json!({"origin": gate.origin(), "loopback": gate.loopback(), "encrypted": gate.encrypted(), "client": client.label})));
        }
        let asked = match head.json(body, 4096) {
            Ok(asked) => asked,
            Err(refused) => return Outcome::Answer(refused),
        };
        let method = asked["method"].as_str().unwrap_or_default().to_string();
        match gate.require(&client, Scope::Read).and_then(|()| gate.shared(asked["session"].as_str().unwrap_or("open"))).and_then(|()| gate.call(&client, &method, asked["params"].clone())) {
            Ok(Reply::Json(value)) => Outcome::stream("application/json", Vec::new(), move |out| {
                let _ = out.write_all(value.to_string().as_bytes());
            }),
            Ok(Reply::Bytes(bytes)) => Outcome::Answer(Response::bytes("application/octet-stream", bytes)),
            Err(refused) => Outcome::Answer(refused),
        }
    }
}

#[test]
fn a_mounted_module_answers_its_own_paths_by_this_modules_rules() {
    let lab = Lab::new();
    lab.mount(Arc::new(Mounted));
    let reader = lab.paired(&[Scope::Read]);
    let written = |outcome: Outcome| match outcome {
        Outcome::Stream { content_type, write, .. } => {
            let mut out = Vec::new();
            write(&mut out);
            (content_type, serde_json::from_slice::<Value>(&out).unwrap())
        }
        Outcome::Answer(response) => panic!("{} {}", response.status, String::from_utf8_lossy(&response.body)),
        Outcome::Events { .. } => panic!("an event stream"),
    };
    let ask = |token: &str, body: Value| lab.outcome(request("POST", "/mcp").bearer(token).json(body));
    let (kind, answer) = written(ask(&reader, json!({"method": "session_records", "params": {"id": "open"}})));
    assert_eq!((kind, &answer["method"]), ("application/json", &json!("session_records")));
    // The same closed table, scopes and private-session rule as a device's own calls.
    for (body, status, code) in [
        (json!({"method": "send_prompt", "params": {"id": "open", "text": "x"}}), 403, "scope"),
        (json!({"method": "providers_view", "params": {}}), 404, "unknown_method"),
        (json!({"method": "session_records", "params": {"id": "secret"}}), 404, "not_found"),
        (json!({"method": "sessions", "params": {}, "session": "secret"}), 404, "not_found"),
        (json!({"method": "sessions", "params": []}), 400, "invalid"),
    ] {
        let Outcome::Answer(response) = ask(&reader, body.clone()) else { panic!("{body} was answered") };
        assert_eq!((response.status, code_of(&serde_json::from_slice(&response.body).unwrap())), (status, code), "{body}");
    }
    let Outcome::Answer(response) = lab.outcome(request("POST", "/mcp").json(json!({}))) else { panic!() };
    assert_eq!(response.status, 401, "it has no way to a client but a token");
    assert_eq!(lab.reached(), ["session_records"]);
    // Admission comes first, for its paths as for any.
    let (status, ..) = lab.send(request("POST", "/mcp").header("Host", "evil.example").bearer(&reader).json(json!({})));
    assert_eq!(status, 421);
    let (status, ..) = lab.send(request("POST", "/mcp").header("Origin", "https://evil.example").bearer(&reader).json(json!({})));
    assert_eq!(status, 403);
    // Under /client/v1/x/ a paired browser's cookie arrives, so a page of another site is kept out there as well.
    let cookie = lab.browser(&[Scope::Read]);
    let (status, body, _) = lab.send(request("GET", "x/approve").header("Cookie", &cookie).header("Sec-Fetch-Site", "same-origin"));
    assert_eq!((status, &body["result"]), (200, &json!({"origin": format!("http://{HOST}"), "loopback": true, "encrypted": false, "client": "Phone"})));
    let (status, ..) = lab.send(request("GET", "x/approve").header("Cookie", &cookie).header("Sec-Fetch-Site", "cross-site"));
    assert_eq!(status, 403);
    let (status, body, _) = lab.send(request("POST", "x/approve").header("Cookie", &cookie).json(json!({})));
    assert_eq!((status, code_of(&body)), (403, "origin"), "a cookie changes nothing without the page's own header there either");
    let (status, body, _) = lab.send(request("GET", "x/other").header("Cookie", &cookie));
    assert_eq!((status, code_of(&body)), (404, "not_found"));
    // What is built in stays built in, whatever a module claims.
    let (status, body, _) = lab.send(request("GET", "me").bearer(&reader));
    assert_eq!((status, &body["result"]["host"]["name"]), (200, &json!("Test Mac")));
    let (status, _, response) = lab.send(request("GET", "/pair"));
    assert!(status == 200 && String::from_utf8_lossy(&response.body).contains("Pair with Agent"));
    let (status, ..) = lab.send(request("GET", "/assets/app.js"));
    assert_eq!(status, 404);
    // A module pairs and signs out through the same code and the same list.
    struct Pairing;
    impl Routes for Pairing {
        fn kind(&self) -> &'static str {
            "agent"
        }
        fn owns(&self, path: &str) -> bool {
            matches!(path, "/oauth/token" | "/oauth/events")
        }
        fn handle(&self, gate: &Gate<'_>, head: &mut Head, body: &mut dyn Read) -> Outcome {
            if head.path == "/oauth/events" {
                return gate
                    .client(head)
                    .and_then(|client| {
                        let stream = gate.follow(&client, Follow::All, false)?;
                        Ok(Outcome::Events { stream, hello: "{}".into(), client: client.id })
                    })
                    .unwrap_or_else(Outcome::Answer);
            }
            let asked = head.json(body, 4096).unwrap_or_default();
            if let Some(token) = asked["revoke"].as_str() {
                return Outcome::Answer(match gate.client_of(token).and_then(|client| gate.sign_out(&client)) {
                    Ok(()) => Response::empty(),
                    Err(refused) => refused,
                });
            }
            Outcome::Answer(match gate.redeem(asked["code"].as_str().unwrap_or_default(), "Outside agent", "agent") {
                Ok((client, token)) => Response::result(&json!({"token": token, "kind": client.kind, "now": gate.now()})),
                Err(refused) => refused,
            })
        }
    }
    lab.mount(Arc::new(Pairing));
    let device = lab.code(&[Scope::Read]);
    assert_eq!(lab.send(request("POST", "/oauth/token").json(json!({"code": device}))).0, 403);
    let device = lab.send(request("POST", "pair").json(json!({"code": device, "bearer": true}))).1["result"]["token"].as_str().unwrap().to_string();
    assert_eq!(lab.send(request("GET", "/oauth/events").bearer(&device)).0, 403);
    let code = lab.code_as("agent", &[Scope::Read]);
    assert_eq!(lab.send(request("POST", "pair").json(json!({"code": code}))).0, 403);
    let (status, body, response) = lab.send(request("POST", "/oauth/token").json(json!({"code": code})));
    assert_eq!((status, &body["result"]["kind"], &body["result"]["now"]), (200, &json!("agent"), &json!(NOW)));
    assert!(response.header("Set-Cookie").is_none());
    let token = body["result"]["token"].as_str().unwrap().to_string();
    assert_eq!(lab.context.access.lock().unwrap().clients().last().unwrap().kind, "agent", "the owner's list says what paired");
    let (status, ..) = lab.send(request("POST", "/oauth/token").json(json!({"code": code})));
    assert_eq!(status, 403, "one code, one client");
    assert_eq!(lab.send(request("GET", "events").bearer(&token)).0, 403);
    let (wire, thread) = lab.stream(request("GET", "/oauth/events").bearer(&token), Duration::from_secs(30));
    wire.until("event: hello");
    let (status, ..) = lab.send(request("POST", "/oauth/token").json(json!({"revoke": token})));
    assert_eq!(status, 204);
    joined(thread);
    assert_eq!(lab.call(&token, "sessions", json!({})).0, 401);
}

#[test]
fn a_module_follows_sessions_through_the_gate() {
    struct Feed(Mutex<Option<hub::Stream>>);
    impl Routes for Feed {
        fn owns(&self, path: &str) -> bool {
            path == "/feed"
        }
        fn handle(&self, gate: &Gate<'_>, head: &mut Head, _: &mut dyn Read) -> Outcome {
            let opened = gate.client(head).and_then(|client| gate.follow(&client, Follow::Sessions(["open".to_string()].into_iter().collect()), true));
            match opened {
                Ok(stream) => {
                    *self.0.lock().unwrap() = Some(stream);
                    Outcome::Answer(Response::empty())
                }
                Err(refused) => Outcome::Answer(refused),
            }
        }
    }
    let lab = Lab::new();
    let feed = Arc::new(Feed(Mutex::default()));
    lab.mount(feed.clone());
    let (status, ..) = lab.send(request("GET", "/feed").bearer(&lab.paired(&[Scope::Files])));
    assert_eq!(status, 403, "following needs reading");
    let token = lab.paired(&[Scope::Read]);
    assert_eq!(lab.send(request("GET", "/feed").bearer(&token)).0, 204);
    let stream = feed.0.lock().unwrap().take().unwrap();
    lab.context.record(&update("open", 1, said("for the module")));
    lab.context.record(&update("secret", 1, Event::Title { title: "never".into() }));
    lab.context.record(&update("other", 1, Event::Title { title: "a milestone".into() }));
    let got: Vec<Item> = stream.items.try_iter().collect();
    let texts: Vec<String> = got.iter().filter_map(|item| if let Item::Record(record) = item { Some(record.to_string()) } else { None }).collect();
    assert_eq!(texts.len(), 2, "{texts:?}");
    assert!(texts[0].contains("for the module") && texts[1].contains("a milestone"));
    assert!(got.contains(&Item::Sessions));
    lab.revoke(&lab.client_id(&token));
    assert_eq!(stream.ended(), Some(End::Revoked));
}
