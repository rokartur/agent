//! What the listener answers. A request is admitted by its address first (`address::admit`), then by its token, then
//! by the scope its method needs, then by the sessions it names, and only then is the app asked: a client without the
//! scope reaches nothing behind it. The methods are a closed table. There is no way to call a command of the app that
//! is not listed here, and no parameter of a listed one is passed on unread.
//!
//! Under `/client/v1/`:
//! - `GET ping` answers 204 to anyone the address admits, and says nothing.
//! - `POST pair` trades a one-time code for a token: in a cookie no script reads, or in the answer for a client that
//!   is not a browser. It is the only call that changes anything without a token.
//! - `GET me` describes the client and this computer; `POST unpair` signs the client out.
//! - `GET events` is the event stream: every session's records, or with `?sessions=a,b` those of the sessions named.
//! - `POST call/<method>` calls a method of the table with the arguments the app's own page gives its command.
//! - `POST attachments` sends a file whole; `POST uploads`, then `PATCH`, `GET` and `DELETE uploads/<id>`, in pieces.
//! - `x/…` belongs to the modules `mount` added.
//!
//! An answer is `{"result": …}` or `{"error": {"code", "message"}}`.
//!
//! A private session (`agent --no-session`) does not exist here. Its id answers as an unknown one does, its records
//! enter no stream, the lists leave it out, and no upload or draft is kept for it.
//!
//! Another module serves more of the same address through `Routes` and `Gate`: an MCP endpoint, its OAuth pages. It
//! gets the admission, the tokens, the scopes and the private-session rule of this one, and no way around them.

use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use ade_core::event::Event;
use base64::Engine as _;
use serde::Deserialize;
use serde_json::{Value, json};

use super::address::{self, Refused, Via};
use super::backend::{Backend, Failure, Reply};
use super::extensions::{Caller, Lost, Methods, Registry};
use super::http::{self, Head, Response};
use super::hub::{self, End, Follow, Hub, Item};
use super::model::{self, Access, AuthRefusal, Client, PairRefusal};
use super::scope::Scope;
use super::uploads::{self, Uploads};
use super::{page, secret};

/// Where the API is.
pub const PREFIX: &str = "/client/v1/";
/// A cookie that carries a token is sent to nothing outside this.
const COOKIE_PATH: &str = "/client/";
/// A prompt's text may be long; nothing else comes near this.
pub const MAX_JSON_BYTES: usize = 1024 * 1024;
const MAX_SMALL_BYTES: usize = 4 * 1024;
/// How many sent prompts and started sessions are remembered, so one sent twice happens once.
const PROMPTS_KEPT: usize = 512;
const STARTS_KEPT: usize = 256;
/// How many sessions one call may name.
const MAX_NAMED: usize = 200;
/// A quiet stream is written to this often: proxies keep it open, a closed one is found, and the page hears the
/// computer is still there.
pub const PING: Duration = Duration::from_secs(15);
/// Records that arrive within this are written as one event.
const FRAME: Duration = Duration::from_millis(25);
const BATCH: usize = 512;
/// A file sent whole is stored in pieces of this size as it arrives.
const PIECE: usize = 256 * 1024;

/// Where a method's arguments name sessions; each must be one a client may see.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Names {
    None,
    /// `id`.
    Id,
    /// `ids`, a list.
    Ids,
    /// `filed`, a list of entries with an `id`.
    Filed,
    /// `dragged` and `target`.
    Moved,
    /// `scope`: `{"session": id}`, or `{"project": path}` with a project a client may see.
    Scope,
}

#[derive(Clone, Copy)]
pub struct Method {
    pub name: &'static str,
    pub scope: Scope,
    pub names: Names,
}

const fn method(name: &'static str, scope: Scope, names: Names) -> Method {
    Method { name, scope, names }
}

/// Every method a client may call, the scope it needs, and where it names sessions.
pub const METHODS: &[Method] = &[
    method("sessions", Scope::Read, Names::None),
    method("sidebar", Scope::Read, Names::None),
    method("theme_read", Scope::Read, Names::None),
    method("theme_set", Scope::Operate, Names::None),
    method("projects", Scope::Read, Names::None),
    method("agents_on_path", Scope::Read, Names::None),
    method("activity", Scope::Read, Names::None),
    method("search_sessions", Scope::Read, Names::None),
    method("session_records", Scope::Read, Names::Id),
    method("mark_seen", Scope::Read, Names::Id),
    method("attachment_preview", Scope::Read, Names::None),
    method("draft_attachment", Scope::Read, Names::Id),
    method("session_limits", Scope::Read, Names::Id),
    method("prompt_status", Scope::Read, Names::None),
    method("forge_list", Scope::Read, Names::Id),
    method("forge_query", Scope::Read, Names::Scope),
    method("forge_item", Scope::Read, Names::Id),
    method("forge_repo", Scope::Read, Names::Scope),
    method("forge_links", Scope::Read, Names::Id),
    method("forge_ci", Scope::Read, Names::Scope),
    method("forge_issue_templates", Scope::Read, Names::Scope),
    method("forge_act", Scope::SourceControl, Names::Id),
    method("forge_issue_create", Scope::SourceControl, Names::Scope),
    method("start_session", Scope::Operate, Names::None),
    method("send_prompt", Scope::Operate, Names::Id),
    method("cancel_turn", Scope::Operate, Names::Id),
    method("answer", Scope::Operate, Names::Id),
    method("save_draft", Scope::Operate, Names::Id),
    method("session_action", Scope::Operate, Names::Id),
    method("set_option", Scope::Operate, Names::Id),
    method("switch_agent", Scope::Operate, Names::Id),
    method("warm_session", Scope::Operate, Names::Id),
    method("rewind_session", Scope::Operate, Names::Id),
    method("cancel_rewind", Scope::Operate, Names::Id),
    method("continue_after_setup", Scope::Operate, Names::Id),
    method("rename_session", Scope::Operate, Names::Id),
    method("file_sessions", Scope::Operate, Names::Ids),
    method("restore_sessions", Scope::Operate, Names::Filed),
    method("drop_session", Scope::Operate, Names::Moved),
    method("set_unread", Scope::Operate, Names::Ids),
    method("link_session", Scope::Operate, Names::Id),
    method("unlink_session", Scope::Operate, Names::Id),
    method("forge_guide", Scope::Operate, Names::Id),
    method("session_failover", Scope::Operate, Names::Id),
    method("session_switch_account", Scope::Operate, Names::Id),
    method("usage_summary", Scope::Diagnostics, Names::None),
    method("usage_limits", Scope::Diagnostics, Names::None),
    method("session_files", Scope::Files, Names::Id),
];

/// What this computer offers beyond the first contract, for a client that asks before it relies on it.
const FEATURES: &[&str] = &["draft-chunks", "resumable-uploads", "prompt-keys", "followed-sessions"];

/// A prompt a client sent, by the key the client gave it.
#[derive(Clone, Debug, PartialEq)]
struct Prompt {
    client: String,
    key: String,
    session: String,
    /// `running`, `done` or `failed`.
    state: &'static str,
    /// The stop reason of a done turn, or why a failed one failed.
    detail: String,
}

impl Prompt {
    fn json(&self) -> Value {
        let mut value = json!({"key": self.key, "session": self.session, "state": self.state});
        match self.state {
            "done" => value["stop_reason"] = json!(self.detail),
            "failed" => value["message"] = json!(self.detail),
            _ => {}
        }
        value
    }
}

/// The files of the bundled mobile client by path, with their MIME type.
pub type Assets = Box<dyn Fn(&str) -> Option<(Vec<u8>, String)> + Send + Sync>;

/// More of the listener's address space, answered by another module with this one's admission, tokens and scopes.
pub trait Routes: Send + Sync + 'static {
    /// The kind fixed by the owner's pairing. Empty means an ordinary device.
    fn kind(&self) -> &'static str {
        ""
    }

    /// Whether `path`, without its query, is this module's. Asked for a path under `/client/v1/x/`, where a paired
    /// browser's cookie is sent, and for any path that is not built in.
    fn owns(&self, path: &str) -> bool;
    /// Answers a request whose `Host` and `Origin` were admitted. `body` is the connection past the request's head:
    /// read it with `head.json(body, limit)` or `head.body(body, limit)`.
    fn handle(&self, gate: &Gate<'_>, head: &mut Head, body: &mut dyn Read) -> Outcome;
}

/// Everything a request needs, shared by the listener's threads and the owner's commands.
pub struct Context {
    pub access: Mutex<Access>,
    pub hub: Arc<Hub>,
    pub uploads: Uploads,
    pub(super) extensions: Registry,
    generation: AtomicU64,
    prompts: Mutex<VecDeque<Prompt>>,
    /// Sessions a client started under a request id: client, request id, session.
    starts: Mutex<VecDeque<(String, String, String)>>,
    /// Whether a session is private, as last asked. A private one stays private.
    privacy: Mutex<HashMap<String, bool>>,
    backend: RwLock<Option<Arc<dyn Backend>>>,
    assets: RwLock<Option<Assets>>,
    routes: RwLock<Vec<Arc<dyn Routes>>>,
    /// Told when what the owner's settings show changed: a device paired, connected, left or expired.
    changed: RwLock<Option<Box<dyn Fn() + Send + Sync>>>,
    /// New with every start of the app: a client that sees it change reads its transcripts again.
    pub boot: String,
    clock: Box<dyn Fn() -> u64 + Send + Sync>,
}

/// Writes an answer's body as it is made, on the connection's own thread.
pub type Writer = Box<dyn FnOnce(&mut dyn Write) + Send>;

/// What a request gets.
pub enum Outcome {
    Answer(Response),
    /// The connection becomes an event stream of `client`, which starts with `hello`.
    Events {
        stream: hub::Stream,
        client: String,
        hello: String,
    },
    /// An answer whose body is written as it is made; the connection closes when `write` returns.
    #[allow(dead_code, reason = "for the modules that mount routes")]
    Stream {
        content_type: &'static str,
        headers: Vec<(&'static str, String)>,
        write: Writer,
    },
}

impl Outcome {
    #[allow(dead_code, reason = "for the modules that mount routes")]
    pub fn stream(content_type: &'static str, headers: Vec<(&'static str, String)>, write: impl FnOnce(&mut dyn Write) + Send + 'static) -> Outcome {
        Outcome::Stream { content_type, headers, write: Box::new(write) }
    }
}

impl Context {
    pub fn new(root: &Path) -> Arc<Context> {
        Context::with_clock(root, Box::new(ade_core::store::now_ms))
    }

    pub fn with_clock(root: &Path, clock: Box<dyn Fn() -> u64 + Send + Sync>) -> Arc<Context> {
        let now = clock();
        Arc::new(Context {
            access: Mutex::new(Access::open(root, now)),
            hub: Arc::default(),
            uploads: Uploads::new(root),
            extensions: Registry::default(),
            generation: AtomicU64::default(),
            prompts: Mutex::default(),
            starts: Mutex::default(),
            privacy: Mutex::default(),
            backend: RwLock::default(),
            assets: RwLock::default(),
            routes: RwLock::default(),
            changed: RwLock::default(),
            // An id needs no secrecy; without random bytes the time still tells one start from the next.
            boot: secret::id().unwrap_or_else(|_| format!("{now:x}")),
            clock,
        })
    }

    /// Connects the app: what answers the methods, the bundled files, and who hears of changes. Once.
    pub fn attach(&self, backend: Arc<dyn Backend>, assets: Assets, changed: Box<dyn Fn() + Send + Sync>) {
        let mut current = self.backend.write().unwrap();
        if current.is_none() {
            *current = Some(backend);
            *self.assets.write().unwrap() = Some(assets);
            *self.changed.write().unwrap() = Some(changed);
        }
    }

    pub fn attached(&self) -> bool {
        self.backend.read().unwrap().is_some()
    }

    pub fn mount(&self, routes: Arc<dyn Routes>) {
        self.routes.write().unwrap().push(routes);
    }

    pub fn now(&self) -> u64 {
        (self.clock)()
    }

    pub fn changed(&self) {
        if let Some(changed) = self.changed.read().unwrap().as_ref() {
            changed();
        }
    }

    fn backend(&self) -> Result<Arc<dyn Backend>, Response> {
        self.backend.read().unwrap().clone().ok_or_else(|| Response::error(503, "unavailable", "Agent is still starting. Try again in a moment."))
    }

    pub fn asset(&self, path: &str) -> Option<(Vec<u8>, String)> {
        self.assets.read().unwrap().as_ref().and_then(|assets| assets(path))
    }

    /// Whether `session` is private, or unknown, which is the same from outside. A private session stays private;
    /// one that was not is asked about again when `again`, as a session turns private when its agent starts.
    fn private(&self, session: &str, again: bool) -> bool {
        if let Some(private) = self.privacy.lock().unwrap().get(session).copied()
            && (private || !again)
        {
            return private;
        }
        // Asked without the map locked: the app's store has a lock of its own.
        let backend = self.backend.read().unwrap().clone();
        let private = backend.is_none_or(|backend| backend.private(session));
        let mut known = self.privacy.lock().unwrap();
        let entry = known.entry(session.to_string()).or_insert(private);
        *entry |= private;
        *entry
    }

    /// Marks `session` private and removes what waited for it.
    fn went_private(&self, session: &str) {
        self.privacy.lock().unwrap().insert(session.to_string(), true);
        self.uploads.drop_session(session);
    }

    /// Refuses a session no client may see, in the app's own words for a session that does not exist.
    pub(super) fn shared(&self, session: &str) -> Result<(), Response> {
        if !is_session_id(session) || self.private(session, true) {
            return Err(Response::error(404, "not_found", &format!("no session {}", model::plain(session, 64))));
        }
        Ok(())
    }

    /// A new record of a session, as the app's windows get it: to the streams that follow the session, and as a
    /// notice to all when it changes what the session list shows. A private session's record goes nowhere.
    pub fn record(&self, update: &crate::ipc::Update) {
        let event = &update.record.event;
        if matches!(event, Event::Started { private: true, .. }) {
            self.went_private(&update.session);
            return;
        }
        if self.hub.is_empty() {
            return;
        }
        let starts = matches!(event, Event::Started { .. } | Event::TurnStart | Event::User { .. } | Event::Replay);
        if self.private(&update.session, starts) {
            return;
        }
        let listed = matches!(
            event,
            Event::User { .. } | Event::TurnStart | Event::TurnEnd { .. } | Event::Title { .. } | Event::Permission { .. } | Event::Question { .. } | Event::Answered { .. } | Event::Error { .. }
        );
        if let Ok(json) = serde_json::to_string(update) {
            self.hub.publish(&update.session, &Arc::from(json), listed);
        }
    }

    /// Everything a client had open or waiting goes with it.
    pub fn drop_client(&self, id: &str, end: End) {
        self.hub.kick(id, end);
        self.extensions.lost(Lost::Client { id });
        self.uploads.drop_client(id);
        self.prompts.lock().unwrap().retain(|prompt| prompt.client != id);
        self.starts.lock().unwrap().retain(|(client, _, _)| client != id);
    }

    /// The routine work of a running listener: clients past their 30 days and uploads past their day go.
    pub fn sweep(&self) {
        let now = self.now();
        let expired = self.access.lock().unwrap().prune(now);
        for id in &expired {
            self.drop_client(id, End::Expired);
        }
        self.uploads.sweep(now);
        if !expired.is_empty() {
            self.changed();
        }
    }

    /// The listener stopped: nothing stays open, and what was learned about sessions is asked again next time.
    pub fn stopped(&self) {
        self.reconfigured();
        self.privacy.lock().unwrap().clear();
        self.access.lock().unwrap().flush();
    }

    pub fn reconfigured(&self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.hub.kick_all(End::Stopped);
        self.extensions.lost(Lost::Access);
    }

    pub fn set_terminals(&self, enabled: bool, confirmed: bool) -> Result<(), String> {
        let gone = self.access.lock().unwrap().set_terminals(enabled, confirmed, self.now())?;
        if !enabled {
            self.extensions.lost(Lost::Scope(Scope::Terminal));
            for id in gone {
                self.drop_client(&id, End::Revoked);
            }
        }
        Ok(())
    }

    /// Invalidation only. No user or widget content may enter the stream.
    pub fn emit(&self, name: &str, data: Value) {
        let Some((name, scope)) = self.extensions.event(name) else { return };
        if !data.as_object().is_some_and(serde_json::Map::is_empty) {
            return;
        }
        let now = self.now();
        let access = self.access.lock().unwrap();
        if access.enabled() {
            let clients = access.clients().iter().filter(|client| client.kind.is_empty() && client.allows(scope) && now < client.expires()).map(|client| client.id.as_str()).collect();
            self.hub.changed(&clients, name);
        }
    }

    pub fn offers_as(&self, kind: &str, name: &str) -> bool {
        self.method(kind, name).is_some()
    }

    fn method(&self, kind: &str, name: &str) -> Option<(Method, Option<Arc<dyn Methods>>)> {
        if let Some(method) = METHODS.iter().find(|row| row.name == name) {
            // Every non-device kind uses a closed subset. A new device method grants nothing to it.
            let allowed = match kind {
                "" => true,
                "agent" => matches!(
                    name,
                    "agents_on_path"
                        | "answer"
                        | "cancel_turn"
                        | "file_sessions"
                        | "projects"
                        | "prompt_status"
                        | "rename_session"
                        | "search_sessions"
                        | "send_prompt"
                        | "session_action"
                        | "session_records"
                        | "set_option"
                        | "set_unread"
                        | "sidebar"
                        | "theme_read"
                        | "theme_set"
                        | "start_session"
                ),
                "link" => matches!(
                    name,
                    "sessions"
                        | "projects"
                        | "session_records"
                        | "cancel_turn"
                        | "start_session"
                        | "send_prompt"
                        | "warm_session"
                        | "set_option"
                        | "forge_list"
                        | "forge_query"
                        | "forge_item"
                        | "forge_repo"
                        | "forge_links"
                        | "forge_ci"
                ),
                _ => false,
            };
            return allowed.then_some((*method, None));
        }
        self.extensions.offered(kind, name).map(|(row, module)| (method(row.name, row.scope, row.names), Some(module)))
    }

    /// The cookie a paired browser keeps its token in. It is named after this installation, so two of them on one
    /// computer, which share a host name and differ in their port alone, do not take each other's.
    fn cookie(&self) -> String {
        let access = self.access.lock().unwrap();
        format!("agent_client_{}", access.environment().get(..8).unwrap_or("0"))
    }

    /// The client and this computer, as `me`, `pair` and the stream's `hello` say them.
    fn me(&self, client: &Client) -> Result<Value, Response> {
        let name = self.backend()?.name();
        let mut methods: Vec<&str> = METHODS.iter().filter(|method| client.allows(method.scope)).map(|method| method.name).collect();
        methods.extend(self.extensions.methods(client));
        let access = self.access.lock().unwrap();
        Ok(json!({
            "client": client_json(client),
            "host": {"id": access.environment(), "name": name, "version": env!("CARGO_PKG_VERSION"), "features": FEATURES},
            "methods": methods,
            "limits": {"json_bytes": MAX_JSON_BYTES, "upload_bytes": uploads::MAX_FILE_BYTES, "chunk_bytes": uploads::MAX_CHUNK_BYTES, "idle_ms": model::IDLE_LIFE_MS},
            "now": self.now(),
        }))
    }
}

fn client_json(client: &Client) -> Value {
    json!({
        "id": client.id,
        "label": client.label,
        "scopes": client.scopes().iter().map(|scope| scope.name()).collect::<Vec<_>>(),
        "created": client.created,
        "last_seen": client.last_seen,
        "expires": client.expires(),
    })
}

fn answer(response: Response) -> Outcome {
    Outcome::Answer(response)
}

fn not_allowed(allow: &'static str) -> Outcome {
    answer(Response::error(405, "method_not_allowed", "This address does not take that kind of request.").with("Allow", allow))
}

fn not_found() -> Response {
    Response::error(404, "not_found", "There is nothing at this address.")
}

fn other_site() -> Response {
    Response::error(403, "origin", "A page of another site sent this request. It was refused.")
}

fn mounted(context: &Context, path: &str) -> Option<Arc<dyn Routes>> {
    context.routes.read().unwrap().iter().find(|routes| routes.owns(path)).cloned()
}

/// The origin a request used, for the links a mounted module writes.
fn origin_of(via: &Via, head: &Head) -> String {
    match via {
        Via::Declared(origin) => origin.clone(),
        Via::Loopback => format!("http://{}", head.header("host").unwrap_or_default().to_ascii_lowercase()),
    }
}

/// Answers one request. `body` is the connection past the request's head.
pub fn handle(context: &Arc<Context>, head: &mut Head, body: &mut dyn Read) -> Outcome {
    let generation = context.generation.load(Ordering::Acquire);
    let declared = context.access.lock().unwrap().addresses();
    let via = match address::admit(&head.all("host"), head.header("origin"), &declared) {
        Ok(via) => via,
        Err(Refused::Host) => return answer(Response::error(421, "misdirected", "Agent does not answer under this address. Add it to the addresses in Agent's client access settings.")),
        Err(Refused::Origin) => return answer(other_site()),
    };
    if context.access.lock().unwrap().denies(&via) {
        return answer(Response::error(403, "policy", "The policy of this computer does not allow clients on this address."));
    }
    let path = head.path.clone();
    let Some(rest) = path.strip_prefix(PREFIX) else {
        if !page::is_built_in(&path)
            && let Some(routes) = mounted(context, &path)
        {
            let origin = origin_of(&via, head);
            return routes.handle(&Gate { context, via: &via, origin, kind: routes.kind(), generation }, head, body);
        }
        return answer(page::serve(context, head));
    };
    // A browser says where a request came from; anything but this page itself or the user's own navigation is refused.
    if head.header("sec-fetch-site").is_some_and(|site| site != "same-origin" && site != "none") {
        return answer(other_site());
    }
    if rest.starts_with("x/") {
        let Some(routes) = mounted(context, &path) else { return answer(not_found()) };
        let origin = origin_of(&via, head);
        return routes.handle(&Gate { context, via: &via, origin, kind: routes.kind(), generation }, head, body);
    }
    let method = head.method.clone();
    match (method.as_str(), rest) {
        ("GET" | "HEAD", "ping") => return answer(Response::empty()),
        (_, "ping") => return not_allowed("GET"),
        ("POST", "pair") => return answer(pair(context, head, body, &via)),
        (_, "pair") => return not_allowed("POST"),
        _ => {}
    }
    // Outside apps send attachments directly with their bearer token. No other device endpoint accepts it.
    let attachment_upload = method == "POST" && rest == "attachments";
    let gate = Gate { context, via: &via, origin: origin_of(&via, head), kind: "", generation };
    let (client, by_cookie) = match gate.credential(head, attachment_upload) {
        Ok(found) => found,
        Err(refused) => return answer(refused),
    };
    match (method.as_str(), rest) {
        ("GET", "me") => answer(me(context, head, &client, by_cookie, &via)),
        (_, "me") => not_allowed("GET"),
        ("POST", "unpair") => answer(unpair(context, &client, &via)),
        (_, "unpair") => not_allowed("POST"),
        ("GET", "events") => events(context, head, &client),
        (_, "events") => not_allowed("GET"),
        ("POST", "attachments") => answer(attach(context, head, body, &client)),
        (_, "attachments") => not_allowed("POST"),
        ("POST", "uploads") => answer(upload_start(context, head, body, &client, &via)),
        (_, "uploads") => not_allowed("POST"),
        _ => {
            if let Some(name) = rest.strip_prefix("call/") {
                return if method == "POST" { answer(rpc(&gate, head, body, &client, name)) } else { not_allowed("POST") };
            }
            if let Some(id) = rest.strip_prefix("uploads/") {
                return answer(upload(context, head, body, &client, id, &via));
            }
            answer(not_found())
        }
    }
}

fn unauthorized(code: &str, message: &str) -> Response {
    Response::error(401, code, message).with("WWW-Authenticate", "Bearer")
}

fn unpaired() -> Response {
    unauthorized("unpaired", "This device is not paired with this computer. Pair it from Agent.")
}

/// The client `token` belongs to.
fn authenticate(context: &Context, token: &str, accepts: impl FnOnce(&Client) -> bool) -> Result<Client, Response> {
    let authenticated = context.access.lock().unwrap().authenticate_for(token, context.now(), accepts);
    match authenticated {
        Ok(client) => Ok(client),
        Err(AuthRefusal::Unknown) => Err(unpaired()),
        Err(AuthRefusal::WrongRoute) => Err(wrong_route()),
        Err(AuthRefusal::Revoked) => Err(unauthorized("revoked", "This device's access was removed on the computer. Pair it again from Agent.")),
        Err(AuthRefusal::Expired(id)) => {
            if !id.is_empty() {
                context.drop_client(&id, End::Expired);
                context.changed();
            }
            Err(unauthorized("expired", "This device was not used for 30 days, so its pairing ended. Pair it again from Agent."))
        }
    }
}

fn wrong_route() -> Response {
    Response::error(403, "forbidden", "This pairing does not allow access through this connection.")
}

/// Whether the client's cookie is kept for encrypted connections alone: it reached this computer through an
/// `https://` address now, or paired through one, so a browser never sends it in the clear to the same name.
fn encrypted(via: &Via, client: &Client) -> bool {
    matches!(via, Via::Declared(origin) if origin.starts_with("https://")) || client.via.starts_with("https://")
}

fn set_cookie(context: &Context, token: &str, secure: bool, life_seconds: u64) -> String {
    format!("{}={token}; Max-Age={life_seconds}; Path={COOKIE_PATH}; HttpOnly; SameSite=Strict{}", context.cookie(), if secure { "; Secure" } else { "" })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pair {
    code: String,
    /// What the device calls itself, for its row in the owner's list.
    #[serde(default)]
    label: String,
    /// The token comes back in the answer, for a client that is not a browser, and no cookie is set.
    #[serde(default)]
    bearer: bool,
}

/// Trades a pairing code for a client and its token.
fn redeem(context: &Context, code: &str, label: &str, kind: &str, via: &Via, browser: bool) -> Result<(Client, String), Response> {
    context.backend()?;
    let redeemed = {
        let mut access = context.access.lock().unwrap();
        if browser { access.redeem_browser(code, label, via, context.now()) } else { access.redeem(code, label, kind, via, context.now()) }
    };
    let result = match redeemed {
        Ok((client, token)) => Ok((client, token.expose().to_string())),
        Err(PairRefusal::Invalid) => Err(Response::error(403, "invalid_code", "This code does not work. A code pairs one device, once, within five minutes. Create a new one in Agent.")),
        Err(PairRefusal::Slow(seconds)) => Err(Response::error(429, "rate_limited", "Too many wrong codes. Wait a moment, then try again.").with("Retry-After", seconds.to_string())),
        Err(PairRefusal::Full) => Err(Response::error(409, "conflict", "This computer has as many paired devices as it keeps. Remove one in Agent, then try the code again.")),
        Err(PairRefusal::Failed(reason)) => Err(Response::error(500, "failed", &ade_core::log::redact(&reason))),
    };
    if result.is_ok() {
        context.changed();
    }
    result
}

fn pair(context: &Context, head: &mut Head, body: &mut dyn Read, via: &Via) -> Response {
    let misread = |_| Response::error(400, "invalid", "A pairing request is a code and, if you like, a name for the device.");
    let request = match head.json(body, MAX_SMALL_BYTES).and_then(|value| serde_json::from_value::<Pair>(value).map_err(misread)) {
        Ok(request) => request,
        Err(refused) => return refused,
    };
    let (client, token) = match redeem(context, &request.code, &request.label, "", via, !request.bearer) {
        Ok(paired) => paired,
        Err(refused) => return refused,
    };
    let mut me = match context.me(&client) {
        Ok(me) => me,
        Err(refused) => return refused,
    };
    // The token leaves in this answer, in one place, and is kept nowhere else in the clear.
    if request.bearer {
        me["token"] = json!(token);
        return Response::result(&me);
    }
    Response::result(&me).with("Set-Cookie", set_cookie(context, &token, encrypted(via, &client), model::IDLE_LIFE_MS / 1000))
}

fn me(context: &Context, head: &Head, client: &Client, by_cookie: bool, via: &Via) -> Response {
    let response = match context.me(client) {
        Ok(me) => Response::result(&me),
        Err(refused) => return refused,
    };
    // The browser drops a cookie when its time is up; use moves that forward as it moves the pairing's own 30 days.
    match head.cookie(&context.cookie()) {
        Some(token) if by_cookie => response.with("Set-Cookie", set_cookie(context, token, encrypted(via, client), model::IDLE_LIFE_MS / 1000)),
        _ => response,
    }
}

fn sign_out(context: &Context, client: &Client) -> Result<(), Response> {
    let revoked = context.access.lock().unwrap().revoke(&client.id, context.now());
    match revoked {
        Ok(_) => {
            context.drop_client(&client.id, End::Revoked);
            context.changed();
            Ok(())
        }
        Err(reason) => Err(Response::error(500, "failed", &ade_core::log::redact(&reason))),
    }
}

fn unpair(context: &Context, client: &Client, via: &Via) -> Response {
    match sign_out(context, client) {
        Ok(()) => Response::empty().with("Set-Cookie", set_cookie(context, "", encrypted(via, client), 0)),
        Err(refused) => refused,
    }
}

/// A session id as the app makes them; nothing else names a session.
fn is_session_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// Opens a stream of `client`. A private session may be named like any other: nothing of it ever arrives.
fn follow(context: &Arc<Context>, client: &Client, follow: Follow, milestones: bool) -> Result<hub::Stream, Response> {
    if !client.allows(Scope::Read) {
        return Err(lacking(Scope::Read));
    }
    if let Follow::Sessions(sessions) = &follow
        && (sessions.len() > hub::MAX_SESSIONS_PER_STREAM || !sessions.iter().all(|id| is_session_id(id)))
    {
        return Err(Response::error(400, "invalid", &format!("A stream follows up to {} sessions, named by their ids, or all of them when it names none.", hub::MAX_SESSIONS_PER_STREAM)));
    }
    let stream = context
        .hub
        .open(&client.id, follow, milestones)
        .ok_or_else(|| Response::error(429, "rate_limited", "This device has too many live connections open. Close one, then try again.").with("Retry-After", "5"))?;
    context.changed();
    Ok(stream)
}

fn events(context: &Arc<Context>, head: &Head, client: &Client) -> Outcome {
    // Without `sessions` a stream is the one the app's own window has: every session's records.
    let (followed, named) = match head.query_value("sessions") {
        None if head.query.split('&').any(|pair| pair == "sessions" || pair.starts_with("sessions=")) => return answer(Response::error(400, "invalid", "The session ids do not read.")),
        None => (Follow::All, json!("all")),
        Some(listed) => {
            let mut ids: Vec<String> = listed.split(',').filter(|id| !id.is_empty()).map(str::to_string).collect();
            ids.sort();
            ids.dedup();
            (Follow::Sessions(ids.iter().cloned().collect()), json!(ids))
        }
    };
    let milestones = head.query_value("milestones").is_some_and(|value| value == "1");
    let mut hello = match context.me(client) {
        Ok(me) => me,
        Err(refused) => return answer(refused),
    };
    hello["epoch"] = json!(context.boot);
    hello["sessions"] = named;
    hello["milestones"] = json!(milestones);
    match follow(context, client, followed, milestones) {
        Ok(stream) => Outcome::Events { stream, client: client.id.clone(), hello: hello.to_string() },
        Err(refused) => answer(refused),
    }
}

/// Writes an event stream until the client leaves, is revoked, or falls behind. `ping` is how long a quiet stream
/// waits before it says it is still there and checks the client is still paired.
pub fn run_events(context: &Arc<Context>, stream: hub::Stream, client: &str, hello: &str, out: &mut dyn Write, ping: Duration) {
    let _ = write_events(context, &stream, client, hello, out, ping);
    drop(stream);
    context.changed();
}

/// The last events of a stream: why it ends. A revoked client hears it under a name of its own too, which the page
/// takes as the end of its pairing.
fn bye(out: &mut dyn Write, end: End) -> std::io::Result<()> {
    if end == End::Revoked {
        http::write_event(out, "revoked", "{}")?;
    }
    http::write_event(out, "bye", &json!({"reason": end.name()}).to_string())
}

fn write_records(out: &mut dyn Write, records: &mut Vec<Arc<str>>) -> std::io::Result<()> {
    if records.is_empty() {
        return Ok(());
    }
    let data = format!("[{}]", records.join(","));
    records.clear();
    http::write_event(out, "updates", &data)
}

fn write_events(context: &Arc<Context>, stream: &hub::Stream, client: &str, hello: &str, out: &mut dyn Write, ping: Duration) -> std::io::Result<()> {
    http::start_events(out)?;
    http::write_event(out, "hello", hello)?;
    loop {
        if let Some(end) = stream.ended() {
            return bye(out, end);
        }
        let first = match stream.items.recv_timeout(ping) {
            Ok(item) => item,
            Err(RecvTimeoutError::Timeout) => {
                // An open stream is use, and a client that is gone from the list gets no further byte.
                let touched = context.access.lock().unwrap().touch(client, context.now());
                match touched {
                    Ok(()) => http::write_ping(out)?,
                    Err(AuthRefusal::Expired(_)) => return bye(out, End::Expired),
                    Err(_) => return bye(out, stream.ended().unwrap_or(End::Revoked)),
                }
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return bye(out, stream.ended().unwrap_or(End::Stopped)),
        };
        // A burst of records goes out as one event per frame.
        std::thread::sleep(FRAME);
        let mut records = Vec::new();
        for item in std::iter::once(first).chain(stream.items.try_iter()).take(BATCH) {
            // Looked at before each write: nothing queued before a revocation is sent after it.
            if let Some(end) = stream.ended() {
                return bye(out, end);
            }
            match item {
                Item::Record(record) => records.push(record),
                Item::Sessions => {
                    write_records(out, &mut records)?;
                    for name in stream.changes() {
                        if let Some(end) = stream.ended() {
                            return bye(out, end);
                        }
                        http::write_event(out, name, "{}")?;
                    }
                }
                Item::Prompt(outcome) => {
                    write_records(out, &mut records)?;
                    http::write_event(out, "prompt", &outcome)?;
                }
            }
        }
        if let Some(end) = stream.ended() {
            return bye(out, end);
        }
        write_records(out, &mut records)?;
    }
}

/// The refusal of a method the client's scopes do not cover: it says which permission a new pairing needs.
fn lacking(scope: Scope) -> Response {
    let message = format!("This device was paired without the permission \"{}\". Pair it again from Agent with that permission.", scope.title());
    Response::error_with(403, "scope", &message, "scope", json!(scope.name()))
}

fn refused(failure: Failure) -> Response {
    match failure {
        Failure::Params(reason) => Response::error(400, "invalid", &ade_core::log::redact(&reason)),
        Failure::Busy(reason) => Response::error(409, "busy", &ade_core::log::redact(&reason)),
        Failure::Forbidden(reason) => Response::error(403, "forbidden", &ade_core::log::redact(&reason)),
        Failure::Missing(reason) => Response::error(404, "not_found", &ade_core::log::redact(&reason)),
        Failure::Limit(reason) => Response::error(429, "rate_limited", &ade_core::log::redact(&reason)),
        Failure::Unavailable(reason) => Response::error(503, "unavailable", &ade_core::log::redact(&reason)),
        // The app's own words for a session that is not there.
        Failure::Refused(reason) if reason.starts_with("no session ") => Response::error(404, "not_found", &ade_core::log::redact(&reason)),
        Failure::Refused(reason) => Response::error(409, "conflict", &ade_core::log::redact(&reason)),
    }
}

fn unreadable(error: serde_json::Error) -> Response {
    Response::error(400, "invalid", &format!("The parameters do not read: {error}."))
}

fn unknown_method() -> Response {
    Response::error(404, "unknown_method", "This computer does not offer this. Update Agent on the computer, or do it there.")
}

fn replied(reply: Reply) -> Response {
    match reply {
        Reply::Json(value) => Response::result(&value),
        Reply::Bytes(bytes) => Response::bytes("application/octet-stream", bytes).with("Cache-Control", "no-store"),
    }
}

fn rpc(gate: &Gate<'_>, head: &mut Head, body: &mut dyn Read, client: &Client, name: &str) -> Response {
    let Some((method, _)) = gate.context.method(gate.kind, name) else { return unknown_method() };
    // Before the body is read and before the app hears of the call.
    if !client.allows(method.scope) {
        return lacking(method.scope);
    }
    match head.json(body, MAX_JSON_BYTES).and_then(|params| gate.call(client, name, params)) {
        Ok(reply) => replied(reply),
        Err(refused) => refused,
    }
}

/// Refuses a call that names a session, or a project, no client may see.
fn named(context: &Context, names: Names, params: &Value) -> Result<(), Response> {
    let invalid = |what: &str| Response::error(400, "invalid", &format!("The parameters do not read: {what}."));
    let listed = |key: &str| match params.get(key).and_then(Value::as_array) {
        Some(items) if items.len() <= MAX_NAMED => Ok(items),
        Some(_) => Err(invalid(&format!("`{key}` names at most {MAX_NAMED} sessions"))),
        None => Err(invalid(&format!("`{key}` lists the sessions"))),
    };
    match names {
        Names::None => Ok(()),
        Names::Id => context.shared(params.get("id").and_then(Value::as_str).ok_or_else(|| invalid("`id` names the session"))?),
        Names::Ids => listed("ids")?.iter().try_for_each(|id| context.shared(id.as_str().ok_or_else(|| invalid("`ids` lists the sessions"))?)),
        Names::Filed => listed("filed")?.iter().try_for_each(|entry| context.shared(entry.get("id").and_then(Value::as_str).ok_or_else(|| invalid("each of `filed` has the `id` of its session"))?)),
        Names::Moved => {
            ["dragged", "target"].into_iter().try_for_each(|key| context.shared(params.get(key).and_then(Value::as_str).ok_or_else(|| invalid("`dragged` and `target` name the sessions"))?))
        }
        Names::Scope => {
            let scope = params.get("scope").and_then(Value::as_object).filter(|scope| scope.len() == 1).ok_or_else(|| invalid("`scope` is a session or a project"))?;
            if let Some(session) = scope.get("session").and_then(Value::as_str) {
                return context.shared(session);
            }
            let project = scope.get("project").and_then(Value::as_str).ok_or_else(|| invalid("`scope` is a session or a project"))?;
            if context.backend()?.project(project) { Ok(()) } else { Err(Response::error(404, "not_found", "That project is not in Agent's list on this computer.")) }
        }
    }
}

/// Calls a method of the table as `client`: its scope, then the sessions it names, then the app.
fn call(gate: &Gate<'_>, client: &Client, name: &str, params: Value) -> Result<Reply, Response> {
    let context = gate.context;
    let (method, module) = context.method(gate.kind, name).ok_or_else(unknown_method)?;
    let _operation = (method.scope == Scope::Terminal).then(|| context.extensions.operations.read().unwrap());
    gate.require(client, method.scope)?;
    if !params.is_object() {
        return Err(Response::error(400, "invalid", "The parameters are a JSON object."));
    }
    named(context, method.names, &params)?;
    if let Some(module) = module {
        let reply = module.call(&Caller { context, client, via: gate.via }, name, params).map_err(refused)?;
        gate.require(client, method.scope)?;
        return Ok(reply);
    }
    let params = if gate.kind == "agent" { outside_params(method.name, params)? } else { params };
    match method.name {
        "send_prompt" => send_prompt(context, client, params).map(Reply::Json),
        "prompt_status" => prompt_status(context, client, params).map(Reply::Json),
        "start_session" => start_session(context, client, params).map(Reply::Json),
        "save_draft" => {
            let attached = attachments_of(&params);
            let reply = context.backend()?.call(name, params).map_err(refused)?;
            // The draft names the files now: they are the session's, no longer an upload that may be swept.
            context.uploads.taken(&attached);
            Ok(reply)
        }
        name => context.backend()?.call(name, params).map_err(refused),
    }
}

/// Outside apps answer only questions. The entire map is content, even a field named
/// `outcome`: an approval envelope can never be constructed by a tool's arguments.
fn outside_params(method: &str, mut params: Value) -> Result<Value, Response> {
    match method {
        "answer" if params["answer"].is_object() => {
            let content = params["answer"].take();
            params["answer"] = json!({"action":"accept","content":content});
        }
        "answer" => return Err(wrong_route()),
        "session_action" if !matches!(params["action"].as_str(), Some("steer" | "queue")) => return Err(wrong_route()),
        "set_option" => {
            let option = &params["option"];
            if params.get("confirmed").is_some() || !option.is_object() || option["id"] == "mode" || option["category"] == "mode" || option["via_mode"] == true {
                return Err(wrong_route());
            }
        }
        _ => {}
    }
    Ok(params)
}

fn attachments_of(params: &Value) -> Vec<String> {
    params.get("attachments").and_then(Value::as_array).map(|paths| paths.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default()
}

/// A name a client gives a prompt or a new session, so the same one sent twice happens once.
fn is_key(key: &str) -> bool {
    (8..=64).contains(&key.len()) && key.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

fn start_session(context: &Context, client: &Client, mut params: Value) -> Result<Value, Response> {
    let started = |params: Value| -> Result<Value, Response> {
        match context.backend()?.call("start_session", params).map_err(refused)? {
            Reply::Json(value) => Ok(value),
            Reply::Bytes(_) => Err(Response::error(500, "failed", "The session did not start.")),
        }
    };
    let request = match params.as_object_mut().and_then(|fields| fields.remove("requestId")) {
        None | Some(Value::Null) => return started(params),
        Some(Value::String(request)) if is_key(&request) => request,
        Some(_) => return Err(Response::error(400, "invalid", "requestId is 8 to 64 letters, digits, - or _, and new for each session.")),
    };
    // Held over the call, so the same request arriving twice at once starts one session.
    let mut starts = context.starts.lock().unwrap();
    if let Some((_, _, session)) = starts.iter().find(|(owner, known, _)| *owner == client.id && *known == request) {
        return Ok(json!(session));
    }
    let session = started(params)?;
    if let Some(id) = session.as_str() {
        if starts.len() >= STARTS_KEPT {
            starts.pop_front();
        }
        starts.push_back((client.id.clone(), request, id.to_string()));
    }
    Ok(session)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SendPrompt {
    id: String,
    text: String,
    /// Files of the store's blobs, as an upload or a draft names them.
    #[serde(default)]
    attachments: Vec<String>,
    /// The client's own name for this prompt: a prompt sent twice under one key runs once.
    key: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OfPrompt {
    key: String,
}

fn forget_prompt(context: &Context, prompt: &Prompt) {
    context.prompts.lock().unwrap().retain(|known| !(known.client == prompt.client && known.key == prompt.key));
}

/// Sends a prompt. It answers once the app took the prompt, not when the turn ends: the stream says how it goes.
fn send_prompt(context: &Arc<Context>, client: &Client, params: Value) -> Result<Value, Response> {
    let request: SendPrompt = serde_json::from_value(params).map_err(unreadable)?;
    if request.key.as_deref().is_some_and(|key| !is_key(key)) {
        return Err(Response::error(400, "invalid", "key is 8 to 64 letters, digits, - or _, and new for each prompt."));
    }
    let backend = context.backend()?;
    let prompt = request.key.clone().map(|key| Prompt { client: client.id.clone(), key, session: request.id.clone(), state: "running", detail: String::new() });
    if let Some(prompt) = &prompt {
        // Held from the lookup to the insert, so the same prompt arriving twice at once is taken once.
        let mut prompts = context.prompts.lock().unwrap();
        if prompts.iter().any(|known| known.client == prompt.client && known.key == prompt.key) {
            return Ok(Value::Null);
        }
        if prompts.len() >= PROMPTS_KEPT {
            // The oldest finished one makes room; a running one is never forgotten.
            let Some(done) = prompts.iter().position(|known| known.state != "running") else {
                return Err(Response::error(429, "rate_limited", "Too many prompts are running. Wait for one to end.").with("Retry-After", "30"));
            };
            prompts.remove(done);
        }
        prompts.push_back(prompt.clone());
    }
    let (ended, sent, session) = (context.clone(), prompt.clone(), request.id.clone());
    let done = Box::new(move |result: Result<String, String>| {
        let outcome = sent.as_ref().and_then(|sent| {
            let mut prompts = ended.prompts.lock().unwrap();
            let known = prompts.iter_mut().find(|known| known.client == sent.client && known.key == sent.key)?;
            (known.state, known.detail) = match &result {
                Ok(reason) => ("done", reason.clone()),
                Err(reason) => ("failed", ade_core::log::redact(reason)),
            };
            Some((sent.client.clone(), known.json().to_string()))
        });
        // A session that turned private while the turn ran says nothing of how it ended.
        if let Some((client, outcome)) = outcome
            && !ended.private(&session, true)
        {
            ended.hub.prompt(&client, &Arc::from(outcome));
        }
        ended.hub.sessions_changed();
    });
    let attachments = request.attachments.clone();
    match backend.send_prompt(request.id, request.text, request.attachments, done) {
        Ok(()) => {
            // The prompt's record names the files now: they are the session's, no longer an upload that may be swept.
            context.uploads.taken(&attachments);
            context.hub.sessions_changed();
            Ok(Value::Null)
        }
        Err(failure) => {
            // Not taken, so the same key may be tried again; the files wait for it.
            if let Some(prompt) = &prompt {
                forget_prompt(context, prompt);
            }
            Err(refused(failure))
        }
    }
}

fn prompt_status(context: &Context, client: &Client, params: Value) -> Result<Value, Response> {
    let request: OfPrompt = serde_json::from_value(params).map_err(unreadable)?;
    let prompts = context.prompts.lock().unwrap();
    Ok(prompts.iter().find(|known| known.client == client.id && known.key == request.key).map_or_else(|| json!({"key": request.key, "state": "unknown"}), Prompt::json))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewUpload {
    name: String,
    size: u64,
    /// The session whose prompt the file is for.
    session: String,
}

fn upload_refused(refusal: uploads::Refusal) -> Response {
    match refusal {
        uploads::Refusal::Missing => Response::error(404, "not_found", "This upload is not on this computer. Start the file again."),
        uploads::Refusal::Offset(offset) => Response::error_with(409, "offset", "The piece does not start where the file ends.", "offset", json!(offset)),
        uploads::Refusal::TooLarge(reason) => Response::error(413, "too_large", &reason),
        uploads::Refusal::TooMany(reason) => Response::error(429, "rate_limited", &reason),
        uploads::Refusal::Name => Response::error(400, "invalid", "A file needs a plain name: no path, no colon, not hidden."),
        uploads::Refusal::Failed(reason) => Response::error(500, "failed", &ade_core::log::redact(&reason)),
    }
}

/// The name a file is sent under: UTF-8 in base64, as the app's own page sends it to `save_attachment`.
fn sent_name(head: &Head) -> Option<String> {
    let Some(encoded) = head.header("x-name-base64") else { return Some(head.header("x-name").unwrap_or("file").to_string()) };
    String::from_utf8(base64::engine::general_purpose::STANDARD.decode(encoded).ok()?).ok()
}

/// Takes a file whole, in one request, and answers with the path a prompt or a draft names it by.
fn attach(context: &Context, head: &mut Head, body: &mut dyn Read, client: &Client) -> Response {
    if !client.allows(Scope::Operate) {
        return lacking(Scope::Operate);
    }
    let Some(session) = head.header("x-agent-session").map(str::to_string) else { return Response::error(400, "invalid", "A file is sent for a session: name it in the X-Agent-Session header.") };
    // Before anything is stored: a file for a session no client may see is not taken at all.
    if let Err(refused) = context.shared(&session) {
        return refused;
    }
    let Some(name) = sent_name(head) else { return Response::error(400, "invalid", "The file's name does not read.") };
    let blobs = match context.backend() {
        Ok(backend) => backend.blobs(),
        Err(refused) => return refused,
    };
    let (size, mut bytes) = match head.stream(body, uploads::MAX_FILE_BYTES) {
        Ok(stream) => stream,
        Err(refused) => return refused,
    };
    let started = match context.uploads.create(&client.id, &session, &name, size, context.now()) {
        Ok(started) => started,
        Err(refusal) => return upload_refused(refusal),
    };
    let mut piece = vec![0u8; PIECE];
    let (mut offset, mut stored) = (0u64, None);
    while offset < size {
        let read = match bytes.read(&mut piece) {
            Ok(read) if read > 0 => read,
            _ => break,
        };
        match context.uploads.append(&client.id, &started.id, offset, &piece[..read], &blobs, context.now()) {
            Ok(status) => (offset, stored) = (status.offset, status.path),
            Err(refusal) => {
                let _ = context.uploads.remove(&client.id, &started.id);
                return upload_refused(refusal);
            }
        }
    }
    match stored {
        Some(path) => Response::result(&json!(path)),
        None => {
            // The connection closed early. What came is dropped: a file sent this way starts again.
            let _ = context.uploads.remove(&client.id, &started.id);
            Response::error(400, "invalid", "The connection closed before the whole file arrived.")
        }
    }
}

fn upload_limit(client: &Client, via: &Via) -> u64 {
    // Pairing on another route cannot be upgraded just by addressing the listener as localhost.
    if client.kind.is_empty() && client.via == via.shown() && via.large_uploads() { uploads::LOCAL_FILE_BYTES } else { uploads::REMOTE_FILE_BYTES }
}

fn upload_start(context: &Context, head: &mut Head, body: &mut dyn Read, client: &Client, via: &Via) -> Response {
    if !client.allows(Scope::Operate) {
        return lacking(Scope::Operate);
    }
    let misread = |_| Response::error(400, "invalid", "An upload starts with the file's name, its size and the session it is for.");
    let request = match head.json(body, MAX_SMALL_BYTES).and_then(|value| serde_json::from_value::<NewUpload>(value).map_err(misread)) {
        Ok(request) => request,
        Err(refused) => return refused,
    };
    // Before anything is stored: a file for a session no client may see is not taken at all.
    if let Err(refused) = context.shared(&request.session) {
        return refused;
    }
    match context.uploads.create_bounded(&client.id, &request.session, &request.name, request.size, context.now(), upload_limit(client, via)) {
        Ok(status) => Response::result(&status.json()),
        Err(refusal) => upload_refused(refusal),
    }
}

fn upload(context: &Context, head: &mut Head, body: &mut dyn Read, client: &Client, id: &str, via: &Via) -> Response {
    if !client.allows(Scope::Operate) {
        return lacking(Scope::Operate);
    }
    let method = head.method.clone();
    let result = match method.as_str() {
        "GET" => context.uploads.status(&client.id, id),
        "DELETE" => {
            return match context.uploads.remove(&client.id, id) {
                Ok(()) => Response::empty(),
                Err(refusal) => upload_refused(refusal),
            };
        }
        "PATCH" => {
            // Known to be this client's, and still for a session it may see, before a byte of the piece is read.
            let known = match context.uploads.status(&client.id, id) {
                Ok(known) => known,
                Err(refusal) => return upload_refused(refusal),
            };
            if known.size > upload_limit(client, via) {
                return Response::error(413, "too_large", "Resume this upload on the original local or Tailscale connection.");
            }
            if context.shared(&known.session).is_err() {
                context.uploads.drop_session(&known.session);
                return upload_refused(uploads::Refusal::Missing);
            }
            let Some(offset) = head.header("upload-offset").and_then(|offset| offset.parse::<u64>().ok()) else {
                return Response::error(400, "invalid", "A piece says where it starts in the Upload-Offset header.");
            };
            let bytes = match head.body(body, uploads::MAX_CHUNK_BYTES) {
                Ok(bytes) => bytes,
                Err(refused) => return refused,
            };
            let blobs = match context.backend() {
                Ok(backend) => backend.blobs(),
                Err(refused) => return refused,
            };
            context.uploads.append(&client.id, id, offset, &bytes, &blobs, context.now())
        }
        _ => return Response::error(405, "method_not_allowed", "This address does not take that kind of request.").with("Allow", "GET, PATCH, DELETE"),
    };
    match result {
        Ok(status) => Response::result(&status.json()),
        Err(refusal) => upload_refused(refusal),
    }
}

/// What a module that serves more of the listener may do: everything a paired client may, by the same rules.
#[allow(dead_code, reason = "for the modules that mount routes")]
pub struct Gate<'a> {
    context: &'a Arc<Context>,
    via: &'a Via,
    origin: String,
    kind: &'static str,
    generation: u64,
}

impl Gate<'_> {
    /// The address this request used: `http://127.0.0.1:<port>` or a declared origin. Absolute links start with it.
    pub fn origin(&self) -> &str {
        &self.origin
    }

    /// The request came under this computer's own name.
    pub fn loopback(&self) -> bool {
        *self.via == Via::Loopback
    }

    /// The request came under a declared `https://` address.
    pub fn encrypted(&self) -> bool {
        matches!(self.via, Via::Declared(origin) if origin.starts_with("https://"))
    }

    pub fn now(&self) -> u64 {
        self.context.now()
    }

    fn accepts(&self, client: &Client, cookie: bool) -> bool {
        client.kind == self.kind
            && match self.kind {
                "" => !client.terminal_grant || (cookie && self.via.sealed()),
                "agent" => !cookie && self.via.sealed(),
                "link" => !cookie,
                _ => false,
            }
    }

    fn credential(&self, head: &Head, upload: bool) -> Result<(Client, bool), Response> {
        if let Some(token) = head.bearer() {
            return authenticate(self.context, token, |client| self.accepts(client, false) || (upload && client.kind == "agent" && self.via.sealed())).map(|client| (client, false));
        }
        let name = self.context.cookie();
        let Some(token) = head.cookie(&name) else { return Err(unpaired()) };
        // A cookie is sent by the browser. A form or link on another page cannot add this header.
        if !matches!(head.method.as_str(), "GET" | "HEAD") && head.header("x-agent-client") != Some("1") {
            return Err(Response::error(403, "origin", "This request does not say it comes from Agent's own page. It was refused."));
        }
        authenticate(self.context, token, |client| self.accepts(client, true)).map(|client| (client, true))
    }

    /// The paired client of the request: its `Authorization: Bearer` token, or the cookie of a paired browser, which
    /// arrives under `/client/` alone and counts by the rule the built-in calls keep for it.
    pub fn client(&self, head: &Head) -> Result<Client, Response> {
        self.credential(head, false).map(|(client, _)| client)
    }

    /// The paired client `token` belongs to.
    pub fn client_of(&self, token: &str) -> Result<Client, Response> {
        authenticate(self.context, token, |client| self.accepts(client, false))
    }

    /// Trades the owner's one-time pairing code for a client and its token, as `POST pair` does. `kind` says what
    /// paired, for the owner's list. The token is returned here and kept nowhere else.
    pub fn redeem(&self, code: &str, label: &str, kind: &str) -> Result<(Client, String), Response> {
        if kind != self.kind {
            return Err(wrong_route());
        }
        redeem(self.context, code, label, kind, self.via, false)
    }

    pub fn offers_as(&self, kind: &str, method: &str) -> bool {
        kind == self.kind && self.context.offers_as(kind, method)
    }

    pub fn require(&self, client: &Client, scope: Scope) -> Result<(), Response> {
        if !client.allows(scope) {
            return Err(lacking(scope));
        }
        if client.kind != self.kind || ((client.terminal_grant || self.kind == "agent") && !self.via.sealed()) {
            return Err(wrong_route());
        }
        if !current(self.context, client, scope, self.generation) {
            return Err(unpaired());
        }
        Ok(())
    }

    /// Refuses a session no client may see: a private one, or one that does not exist.
    pub fn shared(&self, session: &str) -> Result<(), Response> {
        self.context.shared(session)
    }

    /// Calls a method of `METHODS` as `client`.
    pub fn call(&self, client: &Client, method: &str, params: Value) -> Result<Reply, Response> {
        call(self, client, method, params)
    }

    /// Follows sessions live, and with `milestones` the turns, questions and titles of every session.
    pub fn follow(&self, client: &Client, sessions: Follow, milestones: bool) -> Result<hub::Stream, Response> {
        self.require(client, Scope::Read)?;
        let stream = follow(self.context, client, sessions, milestones)?;
        self.require(client, Scope::Read)?;
        Ok(stream)
    }

    /// Revokes `client`, as its own sign-out does.
    pub fn sign_out(&self, client: &Client) -> Result<(), Response> {
        self.require(client, Scope::Read)?;
        sign_out(self.context, client)
    }

    /// Recheck the live grant before every write, including a stream opened just before revocation.
    pub fn stream(
        &self,
        client: &Client,
        scope: Scope,
        content_type: &'static str,
        headers: Vec<(&'static str, String)>,
        write: impl FnOnce(&mut dyn Write) + Send + 'static,
    ) -> Result<Outcome, Response> {
        self.require(client, scope)?;
        let context = self.context.clone();
        let client = client.clone();
        let generation = self.generation;
        Ok(Outcome::stream(content_type, headers, move |out| {
            let authorized = || current(&context, &client, scope, generation);
            if authorized() {
                write(&mut CheckedWriter { out, authorized: &authorized });
            }
        }))
    }
}

fn current(context: &Context, client: &Client, scope: Scope, generation: u64) -> bool {
    let access = context.access.lock().unwrap();
    if generation != context.generation.load(Ordering::Acquire) || !access.enabled() || (client.terminal_grant && !access.terminals()) {
        return false;
    }
    let now = context.now();
    access.clients().iter().any(|stored| {
        stored.id == client.id && stored.kind == client.kind && secret::same(&stored.token_sha256, &client.token_sha256)
            && now < stored.expires()
            // A linked host lends operate to just the call approved by its inbound policy.
            && (stored.allows(scope) || (scope == Scope::Operate && stored.kind == "link" && client.allows(scope)))
    })
}

struct CheckedWriter<'a> {
    out: &'a mut dyn Write,
    authorized: &'a dyn Fn() -> bool,
}

impl Write for CheckedWriter<'_> {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        if !(self.authorized)() {
            return Err(std::io::ErrorKind::PermissionDenied.into());
        }
        self.out.write(data)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        if !(self.authorized)() {
            return Err(std::io::ErrorKind::PermissionDenied.into());
        }
        self.out.flush()
    }
}

#[cfg(test)]
#[path = "api_tests.rs"]
pub(crate) mod tests;
