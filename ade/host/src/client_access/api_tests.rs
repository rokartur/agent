//! The API against an app that is not there: every request is real HTTP text read by `http::read_head`, the store
//! and the clock are the test's own, and the app is a list of what reached it.

use super::*;
use crate::client_access::backend::Done;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

#[path = "extension_tests.rs"]
mod extensions;

pub(crate) const NOW: u64 = 1_800_000_000_000;
const HOST: &str = "127.0.0.1:4000";
const DAY: u64 = 24 * 60 * 60 * 1000;
const ALL: [Scope; 5] = Scope::ALL;

#[test]
fn a_thread_that_moves_is_asked_again_by_the_clock_and_one_in_a_turn_when_it_ends() {
    let retry = |failure| {
        let response = refused(failure);
        let after = response.headers.iter().find(|(name, _)| *name == "Retry-After").map(|(_, value)| value.clone());
        (response.status, serde_json::from_slice::<Value>(&response.body).unwrap()["error"]["code"].clone(), after)
    };
    assert_eq!(retry(Failure::Moving("It moves.".into())), (409, json!("busy"), Some("5".into())));
    assert_eq!(retry(Failure::Busy("A turn is running.".into())), (409, json!("busy"), None));
}

#[test]
fn the_bundle_keeps_one_compressed_copy_of_each_distinct_body() {
    let lab = Lab::new();
    *lab.context.assets.write().unwrap() = Some(Box::new(|path| {
        let byte = if path == "assets/B.js" { b'b' } else { b'a' };
        Some((vec![byte; 4096], "text/javascript".into()))
    }));
    let get = |path| {
        let (status, _, response) = lab.send(request("GET", path).header("Accept-Encoding", "gzip"));
        assert_eq!(status, 200);
        assert_eq!(response.header("Content-Encoding"), Some("gzip"));
        response.body
    };
    let first = get("/assets/a.js");
    assert_eq!(get("/assets/b.js"), first);
    assert_ne!(get("/assets/B.js"), first);
    assert_eq!(lab.context.packed.lock().unwrap().len(), 2);
}

pub(crate) struct Turn {
    id: String,
    text: String,
    output: Option<String>,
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

    fn send_prompt(&self, id: String, text: String, _attachments: Vec<String>, output: Option<String>, done: Done) -> Result<(), Failure> {
        if let Some(failure) = self.refuse.lock().unwrap().take() {
            return Err(failure);
        }
        self.turns.lock().unwrap().push(Turn { id, text, output, done: Some(done) });
        Ok(())
    }

    fn told(&self, from: &str, text: &str) -> String {
        format!("From {from}: {text}")
    }

    fn takes_tools(&self, session: &str) -> bool {
        session != "other"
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

    pub(crate) fn call(&self, token: &str, method: &str, params: Value) -> (u16, Value) {
        let (status, body, _) = self.send(request("POST", &format!("call/{method}")).bearer(token).json(params));
        (status, body)
    }

    /// The methods that reached the app, in order.
    fn reached(&self) -> Vec<String> {
        self.app.calls.lock().unwrap().iter().map(|(method, _)| method.clone()).collect()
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

/// Compressed, an answer's size tells how much of it repeats: one with a token, a cookie or a code goes as it is.
#[test]
fn a_methods_answer_is_compressed_and_one_that_carries_a_token_is_not() {
    let lab = Lab::new();
    let scopes = [Scope::Read, Scope::Operate, Scope::SourceControl, Scope::Diagnostics, Scope::Files];
    let gzip = |request: Request| lab.send(request.header("Accept-Encoding", "gzip")).2;
    for bearer in [true, false] {
        let paired = gzip(request("POST", "pair").json(json!({"code": lab.code(&scopes), "label": "Phone", "bearer": bearer})));
        assert_eq!((paired.status, paired.header("Content-Encoding")), (200, None));
        assert!(paired.body.len() > 1024, "large enough to be compressed otherwise");
    }
    let cookie = lab.browser(&scopes);
    let me = gzip(request("GET", "me").cookie(&cookie));
    assert!(me.header("Set-Cookie").is_some() && me.header("Content-Encoding").is_none() && me.body.len() > 1024);

    let records = || request("POST", "call/session_records").cookie(&cookie).json(json!({"id": "open", "text": "a word ".repeat(1000)}));
    let (_, plain, response) = lab.send(records());
    assert_eq!((response.header("Content-Encoding"), response.header("Vary")), (None, Some("Accept-Encoding")));
    let packed = gzip(records());
    assert_eq!((packed.header("Content-Encoding"), packed.header("Vary"), packed.header("Cache-Control")), (Some("gzip"), Some("Accept-Encoding"), Some("no-store")));
    assert!(packed.body.len() * 10 < response.body.len());
    assert_eq!(serde_json::from_reader::<_, Value>(flate2::read::GzDecoder::new(&packed.body[..])).unwrap(), plain);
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

/// A thread on the screen of a phone is not put to sleep.
#[test]
fn a_device_shows_the_thread_it_read_until_it_leaves_or_disconnects() {
    let lab = Lab::new();
    let token = lab.paired(&ALL);
    let client = lab.context.access.lock().unwrap().clients()[0].id.clone();
    let hub = &lab.context.hub;
    let read = |id: &str| assert_eq!(lab.call(&token, "session_records", json!({"id": id})).0, 200);
    read("open");
    assert!(!hub.is_viewed("open"), "no stream, no screen");
    let stream = hub.open(&client, hub::Follow::All, true).unwrap();
    read("open");
    assert!(hub.is_viewed("open") && !hub.is_viewed("other"));
    hub.view(&client, "other", true);
    lab.call(&token, "mark_seen", json!({"id": "open", "seq": 1}));
    assert!(hub.is_viewed("other"), "the thread it left is not the one it shows now");
    read("open");
    lab.call(&token, "mark_seen", json!({"id": "open", "seq": 1}));
    assert!(!hub.is_viewed("open"));
    read("open");
    drop(stream);
    assert!(!hub.is_viewed("open"));
    let _named = hub.open(&client, hub::Follow::Sessions(HashSet::from(["open".to_string()])), false).unwrap();
    assert!(hub.is_viewed("open"));
}

/// The page reads its list again only on this word, so streamed text must not say it and a changed row must.
#[test]
fn a_record_tells_the_list_changed_only_when_a_row_did() {
    let lab = Lab::new();
    let stream = lab.context.hub.open("phone", hub::Follow::Sessions(HashSet::new()), true).unwrap();
    let hears = |session: &str, event: Event| {
        lab.context.record(&crate::ipc::Update { session: session.into(), record: ade_core::event::Record { seq: 1, at: NOW, event } });
        let items: Vec<hub::Item> = stream.items.try_iter().collect();
        stream.listed();
        items.iter().map(|item| if matches!(item, hub::Item::Sessions) { "list" } else { "record" }).collect::<Vec<_>>()
    };
    assert!(hears("open", Event::AgentText { text: "word".into() }).is_empty());
    assert!(hears("open", Event::Thought { text: "word".into() }).is_empty());
    for event in [Event::TurnStart, Event::TurnEnd { stop_reason: "end_turn".into(), tokens: None }, Event::Title { title: "Named".into() }] {
        assert_eq!(hears("open", event), ["record", "list"]);
    }
    // The list, and not the record, which this stream does not follow.
    let gate = Event::Gate { question: "Which?".into(), options: Vec::new() };
    for event in [gate.clone(), Event::Decided, Event::Link { up: false }, Event::Notice { text: "Installing".into() }] {
        assert_eq!(hears("open", event), ["list"]);
    }
    assert!(hears("secret", gate).is_empty());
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
        assert_eq!(secret["error"]["message"], "no thread secret", "{}", method.name);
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
fn a_device_paired_while_the_permission_named_files_alone_reads_no_changes() {
    let lab = Lab::new();
    let token = lab.paired(&[Scope::Read, Scope::Files]);
    let changes = ["review_snapshot", "review_image"];
    let offered = || {
        let (_, me, _) = lab.send(request("GET", "me").bearer(&token));
        let methods = me["result"]["methods"].as_array().unwrap().clone();
        ["session_files", changes[0], changes[1]].map(|name| methods.contains(&json!(name)))
    };
    let call = |method: &str| lab.call(&token, method, json!({"id": "open", "scope": {"kind": "uncommitted"}, "path": "a.png"})).0;
    assert_eq!(offered(), [true, true, true]);
    assert_eq!(changes.map(call), [200, 200]);

    let path = lab.root.path().join(super::super::model::FILE);
    let mut saved: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(saved["clients"][0].as_object_mut().unwrap().remove("changes_grant"), Some(json!(true)));
    std::fs::write(&path, saved.to_string()).unwrap();
    *lab.context.access.lock().unwrap() = Access::open(lab.root.path(), lab.context.now());
    assert_eq!(offered(), [true, false, false]);
    assert_eq!(changes.map(call), [403, 403]);
}
