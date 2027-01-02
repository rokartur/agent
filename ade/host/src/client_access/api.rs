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

use ade_core::event::{ConfigOption, Event};
use base64::Engine as _;
use serde::Deserialize;
use serde_json::{Value, json};

use super::address::{self, Door, Refused, Via};
use super::backend::{Backend, Failure, Reply};
use super::extensions::{Caller, Lost, Methods, Registry};
use super::http::{self, Head, Response};
use super::hub::{self, End, Follow, Hub, Item};
use super::model::{self, Access, AuthRefusal, Client, PairRefusal};
use super::outputs::Outputs;
use super::queue::{Entry, Gone, Queue};
use super::scope::Scope;
use super::sent::Sent;
use super::uploads::{self, Uploads};
use super::{page, secret};
use crate::linked_hosts::access;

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
    method("review_snapshot", Scope::Files, Names::Id),
    method("review_image", Scope::Files, Names::Id),
    method("review_prompt", Scope::Operate, Names::None),
];

/// What an outside app and this computer's own command line may call beside their part of `METHODS`. No paired device
/// and no linked computer has them.
pub const OUTSIDE: &[Method] = &[
    method("project_clones", Scope::Read, Names::None),
    method("worktrees", Scope::Read, Names::None),
    method("preferences_read", Scope::Read, Names::None),
    method("session_relations", Scope::Read, Names::Id),
    method("queue_list", Scope::Read, Names::Id),
    method("queue_add", Scope::Operate, Names::Id),
    method("queue_edit", Scope::Operate, Names::Id),
    method("queue_cancel", Scope::Operate, Names::Id),
    method("queue_move", Scope::Operate, Names::Id),
    method("queue_send", Scope::Operate, Names::Id),
    method("discard_attachment", Scope::Operate, Names::None),
    method("fork_session", Scope::Operate, Names::Id),
    method("force_stop", Scope::Operate, Names::Id),
    method("add_project", Scope::Operate, Names::None),
    method("create_project", Scope::Operate, Names::None),
    method("set_project", Scope::Operate, Names::None),
    method("remove_project", Scope::Operate, Names::None),
    method("project_clone_start", Scope::Operate, Names::None),
    method("preferences_set", Scope::Operate, Names::None),
    method("thread_groups", Scope::Read, Names::None),
    method("group_session", Scope::Operate, Names::Id),
    method("tasks", Scope::Read, Names::None),
    method("task_save", Scope::Operate, Names::None),
    method("task_delete", Scope::Operate, Names::None),
    method("task_run", Scope::Operate, Names::None),
    method("mcp_servers_read", Scope::Read, Names::None),
    method("mcp_server_update", Scope::Operate, Names::None),
];

/// The methods that change this computer's projects or Agent's defaults, past any one session. They are for a client
/// at the loosest level there is: full access, or the managed policy's own limit.
pub const FULL: &[&str] = &["add_project", "create_project", "set_project", "remove_project", "project_clone_start", "preferences_set", "mcp_server_update"];

/// A thread below full access may call this one of `FULL`: the method asks the person in that thread before it acts.
pub fn asks_first(client: &Client, method: &str) -> bool {
    method == "mcp_server_update" && client.id.starts_with(SESSION)
}

/// Whose the messages and sessions of this computer's own command line are. No paired client has such an id.
pub const OWNER: &str = "owner";

/// What the client id of a thread of this computer starts with; the session's id follows. No paired client has one.
const SESSION: &str = "session/";

/// Whether a client is of this computer itself: its command line or one of its threads. Neither is paired, so both
/// work with client access off.
pub fn local(client: &str) -> bool {
    client == OWNER || client.starts_with(SESSION)
}

/// What this computer offers beyond the first contract, for a client that asks before it relies on it.
const FEATURES: &[&str] = &["draft-chunks", "resumable-uploads", "prompt-keys", "followed-sessions", "known-records", "last-turns"];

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
    pub(super) queue: Queue,
    pub(super) extensions: Registry,
    generation: AtomicU64,
    prompts: Mutex<VecDeque<Prompt>>,
    /// The names of the messages taken, kept over a restart of the app.
    sent: Sent,
    /// The results asked of turns as data.
    pub(super) outputs: Outputs,
    /// Sessions a client started under a request id: client, request id, session.
    starts: Mutex<VecDeque<(String, String, String)>>,
    /// Whether a session is private, as last asked. A private one stays private.
    privacy: Mutex<HashMap<String, bool>>,
    backend: RwLock<Option<Arc<dyn Backend>>>,
    assets: RwLock<Option<Assets>>,
    /// One compressed copy per distinct file body in the bundle.
    packed: Mutex<HashMap<[u8; 32], Vec<u8>>>,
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
            queue: Queue::open(root),
            extensions: Registry::default(),
            generation: AtomicU64::default(),
            prompts: Mutex::default(),
            sent: Sent::open(root),
            outputs: Outputs::open(root),
            starts: Mutex::default(),
            privacy: Mutex::default(),
            backend: RwLock::default(),
            assets: RwLock::default(),
            packed: Mutex::default(),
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

    /// The filesystem may accept several names for one file. Only the bytes the bundle supplied matter here.
    pub fn packed(&self, body: &[u8]) -> Vec<u8> {
        let digest = ring::digest::digest(&ring::digest::SHA256, body);
        let key = digest.as_ref().try_into().expect("SHA-256 has 32 bytes");
        self.packed.lock().unwrap().entry(key).or_insert_with(|| http::gzip(body)).clone()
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
        self.queue.retain(|entry| entry.session != session);
        self.sent.retain(|taken| taken.session != session);
        self.outputs.retain(|_, _, asked| asked != session);
    }

    /// Refuses a session no client may see, in the app's own words for a session that does not exist.
    pub(super) fn shared(&self, session: &str) -> Result<(), Response> {
        if !is_session_id(session) || self.private(session, true) {
            return Err(Response::error(404, "not_found", &format!("no thread {}", model::plain(session, 64))));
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
        // These change a row's status or a setup notice, but no saved session, so the store says nothing of them.
        if matches!(event, Event::Gate { .. } | Event::Decided | Event::Link { .. } | Event::Notice { .. }) {
            self.hub.sessions_changed();
        }
    }

    /// Everything a client had open or waiting goes with it.
    pub fn drop_client(&self, id: &str, end: End) {
        self.hub.kick(id, end);
        self.extensions.lost(Lost::Client { id });
        self.uploads.drop_client(id);
        self.queue.retain(|entry| entry.client != id);
        self.prompts.lock().unwrap().retain(|prompt| prompt.client != id);
        self.sent.retain(|taken| taken.client != id);
        self.outputs.retain(|client, _, _| client != id);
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

    /// The listener stopped: nothing stays open, and what was learned about sessions is asked again next time. With
    /// client access turned off, what outside apps left to wait stays where it is.
    pub fn stopped(&self) {
        self.reconfigured();
        if !self.apps() {
            self.queue.hold_apps().iter().for_each(|session| self.queued(session));
        }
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
                        | "switch_agent"
                        | "warm_session"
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
        if let Some(method) = OUTSIDE.iter().find(|row| row.name == name) {
            return (kind == "agent").then_some((*method, None));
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
        let mut methods: Vec<&str> = METHODS.iter().filter(|method| granted(client, method)).map(|method| method.name).collect();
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
        Via::Declared(origin) | Via::Network { origin, .. } => origin.clone(),
        Via::Loopback => format!("http://{}", head.header("host").unwrap_or_default().to_ascii_lowercase()),
    }
}

/// Answers one request that arrived at `door`. `body` is the connection past the request's head.
pub fn handle(context: &Arc<Context>, door: &Door, head: &mut Head, body: &mut dyn Read) -> Outcome {
    let generation = context.generation.load(Ordering::Acquire);
    let declared = context.access.lock().unwrap().addresses();
    let via = match address::admit_at(door, &head.all("host"), head.header("origin"), &declared) {
        // A request read while its listener closed, or while the owner turned network access off, is not answered.
        Ok(Via::Network { origin, .. }) if !context.access.lock().unwrap().open_at(&origin) => return answer(misdirected("Network access is off on this computer.")),
        Ok(via) => via,
        Err(Refused::Host) if *door != Door::Loopback => return answer(misdirected("Open this computer under the address Agent shows for this network.")),
        Err(Refused::Host) => return answer(misdirected("Agent does not answer under this address. Add it to the addresses in Agent's client access settings.")),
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
            return to_module(context, &via, generation, &*routes, head, body);
        }
        return answer(page::serve(context, head));
    };
    // A browser says where a request came from; anything but this page itself or the user's own navigation is refused.
    if head.header("sec-fetch-site").is_some_and(|site| site != "same-origin" && site != "none") {
        return answer(other_site());
    }
    if rest.starts_with("x/") {
        let Some(routes) = mounted(context, &path) else { return answer(not_found()) };
        return to_module(context, &via, generation, &*routes, head, body);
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
    let gate = Gate { context, via: &via, origin: origin_of(&via, head), kind: "", generation, owner: false };
    let (client, by_cookie) = match gate.credential(head, attachment_upload) {
        Ok(found) => found,
        Err(refused) => return answer(refused),
    };
    match (method.as_str(), rest) {
        ("GET", "me") => answer(me(context, head, &client, by_cookie, &via)),
        (_, "me") => not_allowed("GET"),
        ("POST", "unpair") => answer(unpair(context, &client, &via)),
        (_, "unpair") => not_allowed("POST"),
        ("GET", "events") => {
            let stream = events(context, head, &client);
            // Network access turned off since the request was admitted ended the streams there were, not this one.
            match &via {
                Via::Network { origin, .. } if !context.access.lock().unwrap().open_at(origin) => answer(misdirected("Network access is off on this computer.")),
                _ => stream,
            }
        }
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

fn misdirected(message: &str) -> Response {
    Response::error(421, "misdirected", message)
}

/// Hands a request to the module that owns its path. Outside apps and linked computers hold tokens that would cross a
/// local network in the clear, so their modules answer nothing there.
fn to_module(context: &Arc<Context>, via: &Via, generation: u64, routes: &dyn Routes, head: &mut Head, body: &mut dyn Read) -> Outcome {
    if via.network().is_some() && !routes.kind().is_empty() {
        return answer(Response::error(403, "insecure_transport", "This answers over https://, or on the computer itself. A token is not accepted over plain http on a network."));
    }
    let origin = origin_of(via, head);
    routes.handle(&Gate { context, via, origin, kind: routes.kind(), generation, owner: false }, head, body)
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
        return Err(Response::error(400, "invalid", &format!("A stream follows up to {} threads, named by their ids, or all of them when it names none.", hub::MAX_SESSIONS_PER_STREAM)));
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
        None if head.query.split('&').any(|pair| pair == "sessions" || pair.starts_with("sessions=")) => return answer(Response::error(400, "invalid", "The thread ids do not read.")),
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
    // A slow forwarder can read the first two pings before closing. Even the next write can succeed.
    // Fit two more checks inside the usual heartbeat so a later reset is still found on time.
    let step = Duration::from_millis(400);
    let after_close = [ping.min(Duration::from_millis(100)), step, step, ping.saturating_sub(step * 2)];
    let mut checks: &[Duration] = &[];
    loop {
        if let Some(end) = stream.ended() {
            return bye(out, end);
        }
        let timeout = checks.first().copied().unwrap_or(ping);
        let first = match stream.items.recv_timeout(timeout) {
            Ok(item) => item,
            Err(RecvTimeoutError::Timeout) => {
                // An update before the timeout can beat the close too. Only a quiet interval counts.
                checks.split_off_first();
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
                        if name == "ping" {
                            checks = if ping > step * 2 { &after_close } else { &after_close[..1] };
                        }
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

fn granted(client: &Client, method: &Method) -> bool {
    client.allows(method.scope) && (client.changes_grant || !matches!(method.name, "review_snapshot" | "review_image"))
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
        Failure::Moving(reason) => Response::error(409, "busy", &ade_core::log::redact(&reason)).with("Retry-After", "5"),
        Failure::Forbidden(reason) => Response::error(403, "forbidden", &ade_core::log::redact(&reason)),
        Failure::Missing(reason) => Response::error(404, "not_found", &ade_core::log::redact(&reason)),
        Failure::Limit(reason) => Response::error(429, "rate_limited", &ade_core::log::redact(&reason)),
        Failure::Unavailable(reason) => Response::error(503, "unavailable", &ade_core::log::redact(&reason)),
        // The app's own words for a session that is not there.
        Failure::Refused(reason) if reason.starts_with("no thread ") => Response::error(404, "not_found", &ade_core::log::redact(&reason)),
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
    if !granted(client, &method) {
        return lacking(method.scope);
    }
    match head.json(body, MAX_JSON_BYTES).and_then(|params| gate.call(client, name, params)) {
        Ok(reply) => replied(reply).packed(head, http::gzip),
        Err(refused) => refused,
    }
}

/// Refuses a call that names a session, or a project, no client may see.
fn named(context: &Context, names: Names, params: &Value) -> Result<(), Response> {
    let invalid = |what: &str| Response::error(400, "invalid", &format!("The parameters do not read: {what}."));
    let listed = |key: &str| match params.get(key).and_then(Value::as_array) {
        Some(items) if items.len() <= MAX_NAMED => Ok(items),
        Some(_) => Err(invalid(&format!("`{key}` names at most {MAX_NAMED} threads"))),
        None => Err(invalid(&format!("`{key}` lists the threads"))),
    };
    match names {
        Names::None => Ok(()),
        Names::Id => context.shared(params.get("id").and_then(Value::as_str).ok_or_else(|| invalid("`id` names the thread"))?),
        Names::Ids => listed("ids")?.iter().try_for_each(|id| context.shared(id.as_str().ok_or_else(|| invalid("`ids` lists the threads"))?)),
        Names::Filed => listed("filed")?.iter().try_for_each(|entry| context.shared(entry.get("id").and_then(Value::as_str).ok_or_else(|| invalid("each of `filed` has the `id` of its thread"))?)),
        Names::Moved => {
            ["dragged", "target"].into_iter().try_for_each(|key| context.shared(params.get(key).and_then(Value::as_str).ok_or_else(|| invalid("`dragged` and `target` name the threads"))?))
        }
        Names::Scope => {
            let scope = params.get("scope").and_then(Value::as_object).filter(|scope| scope.len() == 1).ok_or_else(|| invalid("`scope` is a thread or a project"))?;
            if let Some(session) = scope.get("session").and_then(Value::as_str) {
                return context.shared(session);
            }
            let project = scope.get("project").and_then(Value::as_str).ok_or_else(|| invalid("`scope` is a thread or a project"))?;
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
    if !granted(client, &method) {
        return Err(lacking(method.scope));
    }
    if !params.is_object() {
        return Err(Response::error(400, "invalid", "The parameters are a JSON object."));
    }
    named(context, method.names, &params)?;
    if let Some(module) = module {
        let reply = module.call(&Caller { context, client, via: gate.via }, name, params).map_err(refused)?;
        gate.require(client, method.scope)?;
        return Ok(reply);
    }
    let params = if gate.kind == "agent" {
        let params = outside_params(client, method.name, params)?;
        within_level(context, client, &method, &params)?;
        params
    } else {
        params
    };
    if let ("session_records" | "mark_seen", Some(session)) = (method.name, params["id"].as_str()) {
        context.hub.view(&client.id, session, method.name == "session_records");
    }
    match method.name {
        "send_prompt" => send_prompt(context, client, params).map(Reply::Json),
        "prompt_status" => prompt_status(context, client, params).map(Reply::Json),
        "start_session" => start_session(context, client, params).map(Reply::Json),
        "session_action" => session_action(context, client, params),
        "discard_attachment" => {
            let path = params["path"].as_str().ok_or_else(|| Response::error(400, "invalid", "The parameters do not read: `path` names the file."))?;
            context.uploads.discard(&client.id, path).map(|()| Reply::Json(Value::Null)).map_err(upload_refused)
        }
        name if name.starts_with("queue_") => queue_call(context, client, name, params).map(Reply::Json),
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
fn outside_params(client: &Client, method: &str, mut params: Value) -> Result<Value, Response> {
    match method {
        // The session itself keeps the limit: it holds for every later prompt and mode change, whoever makes it.
        "start_session" | "fork_session" => params["max_mode"] = json!(client.ceiling().filter(|ceiling| *ceiling != "full-access").unwrap_or_default()),
        "tasks" | "task_save" | "task_delete" | "task_run" | "mcp_server_update" => {
            let limit = client.ceiling().unwrap_or("plan");
            params["asker"] = json!({"thread": client.id.strip_prefix(SESSION).unwrap_or_default(), "max_mode": if limit == "full-access" { "" } else { limit }});
        }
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

/// Below full access an outside app acts only on sessions that run within its level, as T3 Code's outside clients do:
/// one the owner lets run looser is refused whoever started it. The mode counts as it is now, so an app that messaged a
/// session loses it when the owner raises its mode.
fn within_level(context: &Context, client: &Client, method: &Method, params: &Value) -> Result<(), Response> {
    let Some(level) = client.level() else { return Ok(()) };
    if FULL.contains(&method.name) && !unlimited(context, client)? && !asks_first(client, method.name) {
        return Err(Response::error(
            403,
            "mode",
            &format!("Only an app with Full access changes projects or Agent's defaults. This app was given {}. The person at the computer can connect it again with more access.", level.title()),
        ));
    }
    let Some(ceiling) = level.mode().filter(|ceiling| method.scope == Scope::Operate && *ceiling != "full-access") else { return Ok(()) };
    let refused_mode = |message: String| Response::error(403, "mode", &message);
    if matches!(method.name, "send_prompt" | "session_action" | "queue_add" | "queue_edit") && params["text"].as_str().is_some_and(access::is_command) {
        return Err(refused_mode(format!("Below full access an app sends the agent text, not a command (a message that starts with /name or !). This app was given {}.", level.title())));
    }
    let named: Vec<&str> = match method.names {
        Names::Id => params["id"].as_str().into_iter().collect(),
        Names::Ids => params["ids"].as_array().into_iter().flatten().filter_map(Value::as_str).collect(),
        _ => return Ok(()),
    };
    let backend = context.backend()?;
    for session in named {
        let (limit, mut option) = backend.modes(session);
        let limited = !limit.is_empty() && ade_core::event::mode_within(&limit, ceiling);
        let above = |option: &Option<ConfigOption>| option.as_ref().is_some_and(|option| !ade_core::event::mode_within(&option.current, ceiling));
        // An agent says its modes, and may come back in another one, once it runs.
        if method.name == "send_prompt" && (limited || !above(&option)) {
            backend.call("warm_session", json!({"id": session})).map_err(refused)?;
            option = backend.modes(session).1;
        }
        if limited {
            if method.name == "send_prompt"
                && let Some(option) = option
            {
                comply(&*backend, session, option, &limit)?;
            }
            continue;
        }
        // Filing a session its agent never ran in is no way around a mode; making one act is.
        let acts = matches!(method.name, "send_prompt" | "session_action" | "queue_send" | "set_option" | "answer");
        if above(&option) || (option.is_none() && acts) {
            let mode = option.map_or_else(|| "a mode its agent does not report".to_string(), |option| option.current);
            return Err(refused_mode(format!(
                "That thread runs in {mode}, above {}, which this app was given. The person at the computer can lower its mode in Agent, or connect the app again with more access.",
                level.title()
            )));
        }
    }
    Ok(())
}

/// Whether an app's level is the loosest this computer has: full access, or whatever the managed policy leaves of it.
pub(super) fn unlimited(context: &Context, client: &Client) -> Result<bool, Response> {
    let Some(ceiling) = client.ceiling() else { return Ok(false) };
    let policy = context.backend()?.modes("").0;
    Ok(ceiling == "full-access" || (!policy.is_empty() && ade_core::event::mode_within(&policy, ceiling)))
}

/// Refuses a session that is not known to run within `limit`.
pub(super) fn within_limit(backend: &dyn Backend, session: &str, limit: &str) -> Result<(), String> {
    if limit.is_empty() || backend.modes(session).1.is_some_and(|option| ade_core::event::mode_within(&option.current, limit)) {
        return Ok(());
    }
    Err(format!("The task may run no looser than {limit}, the mode of the thread that made it, and its thread runs looser or does not say. Nothing was sent."))
}

/// Brings a limited session's mode within its limit before a prompt from outside. An agent may start in a looser mode,
/// and the app then refuses the prompt; an outside app picks no mode, so the session gets the loosest allowed one.
fn comply(backend: &dyn Backend, session: &str, option: ConfigOption, limit: &str) -> Result<(), Response> {
    if ade_core::event::mode_within(&option.current, limit) {
        return Ok(());
    }
    let choices: Vec<&str> = option.choices.iter().map(|choice| choice.value.as_str()).collect();
    let Some(choice) = access::loosest(&choices, limit).map(str::to_string) else {
        return Err(Response::error(403, "mode", &format!("That thread's agent offers no mode within {limit}, which is its limit. Nothing was sent.")));
    };
    backend.call("set_option", json!({"id": session, "option": option, "value": choice})).map_err(refused)?;
    Ok(())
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
            Reply::Bytes(_) => Err(Response::error(500, "failed", "The thread did not start.")),
        }
    };
    if let Some(fields) = params.as_object_mut() {
        // Written below for the client that asks. One a client wrote itself would name another client's session.
        fields.remove("request");
    }
    let request = match params.as_object_mut().and_then(|fields| fields.remove("requestId")) {
        None | Some(Value::Null) => return started(params),
        Some(Value::String(request)) if is_key(&request) => request,
        Some(_) => return Err(Response::error(400, "invalid", "requestId is 8 to 64 letters, digits, - or _, and new for each thread.")),
    };
    // The app keeps it with the session, so the request is known again after a restart.
    params["request"] = json!(format!("{}/{request}", client.id));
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

/// Steers or queues in the agent, under a name of the client's own when it gives one: the same one twice is one
/// message, as a prompt's is.
fn session_action(context: &Context, client: &Client, mut params: Value) -> Result<Reply, Response> {
    let key = match params.as_object_mut().and_then(|fields| fields.remove("key")) {
        None | Some(Value::Null) => None,
        Some(Value::String(key)) if is_key(&key) => Some(key),
        Some(_) => return Err(Response::error(400, "invalid", "key is 8 to 64 letters, digits, - or _, and new for each message.")),
    };
    let backend = context.backend()?;
    if let Some(key) = &key
        && !context.sent.claim(&client.id, key, params["id"].as_str().unwrap_or_default())
    {
        return Ok(Reply::Json(Value::Null));
    }
    if let Some(text) = params["text"].as_str() {
        params["text"] = json!(told(&*backend, &client.id, text));
    }
    backend.call("session_action", params).map_err(|failure| {
        if let Some(key) = &key {
            context.forget_sent(&client.id, key);
        }
        refused(failure)
    })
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
    /// The JSON Schema of a result the turn hands in as data, for `prompt_status` to tell under `key`.
    #[serde(rename = "outputSchema")]
    output_schema: Option<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OfPrompt {
    key: String,
}

/// `text` as the agent gets it: a thread's message says which thread sent it. A command stays as it is, as the agent
/// knows one by its start.
fn told(backend: &dyn Backend, client: &str, text: &str) -> String {
    match client.strip_prefix(SESSION) {
        Some(from) if !access::is_command(text) => backend.told(from, text),
        _ => text.to_string(),
    }
}

/// Refuses a result no turn of `session` could hand in, before its message is taken.
fn askable(backend: &dyn Backend, session: &str, text: &str, schema: &Value) -> Result<(), Response> {
    let invalid = |message: &str| Err(Response::error(400, "invalid", message));
    if let Some(problem) = ade_core::json_schema::problem(schema) {
        return invalid(&problem);
    }
    if access::is_command(text) {
        return invalid("A command cannot be asked for a result. Ask for it in a message.");
    }
    if !backend.takes_tools(session) {
        return invalid("That thread's agent gets none of Agent's tools, so it cannot return a result as data: its project is not trusted, or it runs on another computer.");
    }
    Ok(())
}

fn forget_prompt(context: &Context, prompt: &Prompt) {
    context.prompts.lock().unwrap().retain(|known| !(known.client == prompt.client && known.key == prompt.key));
    context.forget_sent(&prompt.client, &prompt.key);
}

/// Sends a prompt. It answers once the app took the prompt, not when the turn ends: the stream says how it goes.
fn send_prompt(context: &Arc<Context>, client: &Client, params: Value) -> Result<Value, Response> {
    let request: SendPrompt = serde_json::from_value(params).map_err(unreadable)?;
    if request.key.as_deref().is_some_and(|key| !is_key(key)) {
        return Err(Response::error(400, "invalid", "key is 8 to 64 letters, digits, - or _, and new for each prompt."));
    }
    let backend = context.backend()?;
    if let Some(schema) = &request.output_schema {
        if request.key.is_none() {
            return Err(Response::error(400, "invalid", "outputSchema needs a key to read the result under."));
        }
        askable(&*backend, &request.id, &request.text, schema)?;
    }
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
        // Taken before Agent restarted, or into a turn that ran.
        if !context.sent.claim(&prompt.client, &prompt.key, &prompt.session) {
            return Ok(Value::Null);
        }
        prompts.push_back(prompt.clone());
    }
    let output = prompt.as_ref().and_then(|prompt| {
        if let Some(schema) = request.output_schema {
            context.outputs.ask(&prompt.client, &prompt.key, &prompt.session, schema);
        }
        context.outputs.begin(&prompt.client, &prompt.key)
    });
    let (ended, sent, session) = (context.clone(), prompt.clone(), request.id.clone());
    let done = Box::new(move |result: Result<String, String>| {
        if let Some(sent) = &sent {
            ended.outputs.ended(&sent.client, &sent.key, result.as_ref().is_ok_and(|reason| !stopped(reason)));
        }
        let outcome = sent.as_ref().and_then(|sent| {
            let mut prompts = ended.prompts.lock().unwrap();
            let known = prompts.iter_mut().find(|known| known.client == sent.client && known.key == sent.key)?;
            (known.state, known.detail) = match &result {
                Ok(reason) => ("done", reason.clone()),
                Err(reason) => ("failed", ade_core::log::redact(reason)),
            };
            Some((sent.client.clone(), known.json().to_string()))
        });
        if result.is_err() {
            // It ended without a turn: what waits behind it is not sent into the same failure.
            ended.queue.hold(&session);
        }
        // A session that turned private while the turn ran says nothing of how it ended.
        if let Some((client, outcome)) = outcome
            && !ended.private(&session, true)
        {
            ended.hub.prompt(&client, &Arc::from(outcome));
        }
        ended.hub.sessions_changed();
    });
    let attachments = request.attachments.clone();
    let text = told(&*backend, &client.id, &request.text);
    match backend.send_prompt(request.id, text, request.attachments, output, done) {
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
                context.outputs.back(&prompt.client, &prompt.key);
            }
            Err(refused(failure))
        }
    }
}

/// Whether a turn that ended for `reason` did not run to its end.
fn stopped(reason: &str) -> bool {
    matches!(reason, "cancelled" | "canceled" | "aborted" | "error" | "interrupted")
}

fn prompt_status(context: &Context, client: &Client, params: Value) -> Result<Value, Response> {
    let request: OfPrompt = serde_json::from_value(params).map_err(unreadable)?;
    let mut status = status_of(context, client, &request)?;
    if status["state"] != "unknown" {
        context.outputs.report(&client.id, &request.key, &mut status);
    }
    Ok(status)
}

fn status_of(context: &Context, client: &Client, request: &OfPrompt) -> Result<Value, Response> {
    if let Some(known) = context.prompts.lock().unwrap().iter().find(|known| known.client == client.id && known.key == request.key) {
        return Ok(known.json());
    }
    if let Some(entry) = context.queue.find(&client.id, &request.key) {
        return Ok(json!({"key": entry.id, "session": entry.session, "state": "queued", "held": entry.held}));
    }
    // Known by its name alone: how the turn ended, only the session says.
    if let Some(session) = context.sent.find(&client.id, &request.key) {
        return Ok(json!({"key": request.key, "session": session, "state": "sent"}));
    }
    // The name of a session's start is that of its first message too.
    let started = context.backend()?.started(&format!("{}/{}", client.id, request.key)).filter(|session| !context.private(session, true));
    Ok(match started {
        Some(session) => json!({"key": request.key, "session": session, "state": "started"}),
        None => json!({"key": request.key, "state": "unknown"}),
    })
}

/// How long a session's own window has to send a message of its composer before one that waits here goes.
const WINDOW_FIRST: Duration = Duration::from_millis(400);
/// A turn is written down as ended a little before its session takes the next message.
const SETTLE_STEP: Duration = Duration::from_millis(100);
const SETTLE_STEPS: u32 = 100;
/// How often a message is tried again, each second, that found its session between a message and its turn: an agent
/// may take minutes to start.
const RETRIES: u32 = 180;

impl Context {
    /// The client a waiting message belongs to, while it is still paired.
    fn sender(&self, id: &str) -> Option<Client> {
        if id == OWNER {
            return Some(owner());
        }
        if let Some(session) = id.strip_prefix(SESSION) {
            return thread(self, session).ok();
        }
        self.access.lock().unwrap().clients().iter().find(|client| client.id == id).cloned()
    }

    fn queued(&self, session: &str) {
        if let Ok(backend) = self.backend() {
            backend.queued(session);
        }
    }

    /// The messages that wait in `session`, for its own window.
    pub fn waiting(&self, session: &str) -> Vec<super::QueuedMessage> {
        let label = |id: &str| {
            if id.starts_with(SESSION) { ANOTHER_THREAD.into() } else { self.sender(id).map(|client| client.label).filter(|label| !label.is_empty()).unwrap_or_else(|| "An outside app".into()) }
        };
        self.queue.of(session).into_iter().map(|entry| super::QueuedMessage { from: label(&entry.client), id: entry.id, text: entry.text, held: entry.held, error: entry.error }).collect()
    }

    pub fn cancel_waiting(&self, session: &str, id: &str) -> Result<(), String> {
        let taken = self.queue.take(session, id).map(|entry| self.forget_output(&entry)).map_err(gone);
        self.queued(session);
        taken
    }

    pub fn send_waiting(self: &Arc<Self>, session: &str, id: &str) -> Result<(), String> {
        let sent = send_waiting(self, session, id);
        self.queued(session);
        sent.map(drop).map_err(|refused| said(&refused))
    }

    /// Whether outside apps may reach this computer.
    fn apps(&self) -> bool {
        self.access.lock().unwrap().enabled()
    }

    fn forget_output(&self, entry: &Entry) {
        self.outputs.retain(|client, key, _| !(client == entry.client && key == entry.id));
    }

    fn forget_sent(&self, client: &str, key: &str) {
        self.sent.retain(|taken| !(taken.client == client && taken.key == key));
    }

    /// A turn of `session` ended. After one that ran to its end the next message goes; after one that was stopped or
    /// failed the messages wait, as the composer's own do.
    pub fn turn_over(self: &Arc<Self>, session: &str, stop_reason: &str) {
        if self.queue.of(session).is_empty() {
            return;
        }
        if stopped(stop_reason) {
            self.queue.hold(session);
            self.queued(session);
            return;
        }
        self.keep_sending(session, None, WINDOW_FIRST);
    }

    /// Sends the next waiting message of `session`, or the `chosen` one, after `first`, and tries again while the
    /// session is neither free nor in a turn: no turn's end then says when to.
    fn keep_sending(self: &Arc<Self>, session: &str, chosen: Option<&str>, first: Duration) {
        let (context, session, chosen) = (self.clone(), session.to_string(), chosen.map(str::to_string));
        let _ = std::thread::Builder::new().name("queued-messages".into()).spawn(move || {
            std::thread::sleep(first);
            for _ in 0..RETRIES {
                if !context.send_next(&session, SETTLE_STEPS, chosen.as_deref()) {
                    break;
                }
                std::thread::sleep(SETTLE_STEP * 10);
            }
        });
    }

    /// Sends the next waiting message of `session`, or the `chosen` one, once no turn runs in it, for `steps` looks at
    /// most. Whether it has to be tried again, as another message was on its way into the session.
    fn send_next(self: &Arc<Self>, session: &str, steps: u32, chosen: Option<&str>) -> bool {
        if !self.queue.begin(session) {
            return true;
        }
        let (mut again, mut chosen) = (false, chosen);
        if let Ok(backend) = self.backend() {
            for _ in 0..steps {
                if !backend.working(session) {
                    break;
                }
                std::thread::sleep(SETTLE_STEP);
            }
            while !backend.working(session) {
                let entry = match chosen.take() {
                    Some(id) => self.queue.take(session, id).ok(),
                    None => self.queue.next(session, self.apps()),
                };
                let Some(entry) = entry else { break };
                // A message of a client that was revoked meanwhile goes nowhere, and the one behind it is next.
                let Some(client) = self.sender(&entry.client) else { continue };
                if let Err((busy, reason)) = self.send_queued(&client, &entry) {
                    again = busy;
                    let waits = busy && (local(&entry.client) || self.apps());
                    self.queue.back(Entry { held: !waits, error: if busy { String::new() } else { reason }, ..entry });
                }
                break;
            }
        }
        self.queue.sent(session);
        self.queued(session);
        again
    }

    /// Sends a waiting message as its client would send it now: what the client may do is asked again. The refusal says
    /// whether the session was busy.
    fn send_queued(self: &Arc<Self>, client: &Client, entry: &Entry) -> Result<(), (bool, String)> {
        let params = json!({"id": entry.session, "text": entry.text, "key": entry.id});
        let send = method("send_prompt", Scope::Operate, Names::Id);
        let sent = self.shared(&entry.session).and_then(|()| within_level(self, client, &send, &params)).and_then(|()| send_prompt(self, client, params));
        sent.map(drop).map_err(|refused| {
            let body: Value = serde_json::from_slice(&refused.body).unwrap_or_default();
            (body["error"]["code"] == "busy", said(&refused))
        })
    }
}

/// This computer's own command line as a client: the person at the computer, held to no level of an app. A private
/// session is not there for it either, as its output may go anywhere.
fn owner() -> Client {
    let scopes = [Scope::Read, Scope::Operate].map(|scope| scope.name().to_string()).to_vec();
    Client { id: OWNER.into(), label: "This computer".into(), kind: "agent".into(), scopes, max_mode: "full-access".into(), ..Client::default() }
}

const ANOTHER_THREAD: &str = "Another thread";

/// A thread of this computer as a client: it starts and acts on nothing looser than the mode it runs in now, and in
/// plan mode only reads.
fn thread(context: &Context, session: &str) -> Result<Client, Response> {
    let mode = context.backend()?.modes(session).1.map(|option| option.current).unwrap_or_default();
    let max_mode = access::ceiling(access::Access::Full, &mode).unwrap_or("plan");
    let scopes: &[Scope] = if max_mode == "plan" { &[Scope::Read] } else { &[Scope::Read, Scope::Operate] };
    Ok(Client {
        id: format!("{SESSION}{session}"),
        label: ANOTHER_THREAD.into(),
        kind: "agent".into(),
        scopes: scopes.iter().map(|scope| scope.name().to_string()).collect(),
        max_mode: max_mode.into(),
        ..Client::default()
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct QueueCall {
    /// The session.
    id: String,
    /// The message, by the key it was sent under.
    message: Option<String>,
    text: Option<String>,
    before: Option<String>,
    /// For `queue_add`, as in `SendPrompt`.
    #[serde(rename = "outputSchema")]
    output_schema: Option<Value>,
}

fn gone(gone: Gone) -> String {
    match gone {
        Gone::Entry => "That message is no longer in this thread's queue.".into(),
        Gone::Failed(reason) => ade_core::log::redact(&reason),
    }
}

fn queue_refused(why: Gone) -> Response {
    Response::error(409, "conflict", &gone(why))
}

/// The words of a refusal.
fn said(refused: &Response) -> String {
    let body: Value = serde_json::from_slice(&refused.body).unwrap_or_default();
    body["error"]["message"].as_str().unwrap_or("The message was not sent.").to_string()
}

fn queue_call(context: &Arc<Context>, client: &Client, name: &str, params: Value) -> Result<Value, Response> {
    let QueueCall { id: session, message, text, before, output_schema } = serde_json::from_value(params).map_err(unreadable)?;
    let invalid = |what: &str| Response::error(400, "invalid", &format!("The parameters do not read: {what}."));
    let said = |text: Option<String>| text.filter(|text| !text.trim().is_empty()).ok_or_else(|| invalid("`text` is the message"));
    let queue = &context.queue;
    if name == "queue_list" {
        let entries = queue.of(&session).into_iter().map(|entry| json!({"id": entry.id, "text": entry.text, "at": entry.at, "held": entry.held, "error": entry.error}));
        return Ok(json!(entries.collect::<Vec<_>>()));
    }
    let message = message.filter(|key| is_key(key)).ok_or_else(|| invalid("`message` is 8 to 64 letters, digits, - or _"))?;
    match name {
        "queue_add" => {
            let text = said(text)?;
            if let Some(schema) = &output_schema {
                askable(&*context.backend()?, &session, &text, schema)?;
            }
            // One that was sent already is not queued again.
            if context.sent.find(&client.id, &message).is_none() {
                if let Some(schema) = output_schema.filter(|_| queue.find(&client.id, &message).is_none()) {
                    context.outputs.ask(&client.id, &message, &session, schema);
                }
                queue.add(Entry { id: message.clone(), session: session.clone(), client: client.id.clone(), text, at: context.now(), ..Entry::default() }, context.apps()).map_err(queue_refused)?;
                if context.send_next(&session, 0, None) {
                    context.keep_sending(&session, None, SETTLE_STEP);
                }
            }
            return prompt_status(context, client, json!({"key": message}));
        }
        "queue_edit" => {
            let text = said(text)?;
            let asks = |entry: &Entry| entry.id == message && context.outputs.wanted(&entry.client, &entry.id);
            if access::is_command(&text) && queue.of(&session).iter().any(asks) {
                return Err(Response::error(400, "invalid", "A command cannot be asked for a result. Ask for it in a message."));
            }
            queue.edit(&session, &message, &text).map_err(queue_refused)?;
        }
        "queue_cancel" => queue.take(&session, &message).map(|entry| context.forget_output(&entry)).map_err(queue_refused)?,
        "queue_move" => queue.reorder(&session, &message, before.as_deref()).map_err(queue_refused)?,
        "queue_send" => {
            let sent = send_waiting(context, &session, &message);
            context.queued(&session);
            return sent.map(|steered| json!({"steered": steered}));
        }
        _ => return Err(unknown_method()),
    }
    context.queued(&session);
    Ok(Value::Null)
}

/// Sends a waiting message now: into the turn that runs, or as the session's next. Whether it went into a turn. A
/// message the session does not take stays where it was.
fn send_waiting(context: &Arc<Context>, session: &str, message: &str) -> Result<bool, Response> {
    let queue = &context.queue;
    let backend = context.backend()?;
    if !backend.working(session) {
        let first = queue.of(session).first().map(|entry| entry.id.clone());
        queue.reorder(session, message, first.as_deref()).map_err(queue_refused)?;
        queue.release(session, context.apps());
        if context.send_next(session, 0, Some(message)) {
            context.keep_sending(session, Some(message), SETTLE_STEP);
        }
        // Still there: the session refused it, and the entry says why.
        return match queue.of(session).into_iter().find(|entry| entry.id == message) {
            Some(entry) if !entry.error.is_empty() => Err(Response::error(409, "conflict", &entry.error)),
            _ => Ok(false),
        };
    }
    let entries = queue.of(session);
    if entries.iter().any(|entry| entry.id == message && context.outputs.wanted(&entry.client, &entry.id)) {
        return Err(Response::error(409, "conflict", "A message that asks for a result cannot go into the turn that runs. It goes when that turn ends."));
    }
    let after = entries.into_iter().skip_while(|entry| entry.id != message).nth(1).map(|entry| entry.id);
    let entry = queue.take(session, message).map_err(queue_refused)?;
    match backend.call("session_action", json!({"id": session, "action": "steer", "text": told(&*backend, &entry.client, &entry.text)})) {
        Ok(_) => {
            context.sent.claim(&entry.client, &entry.id, session);
            Ok(true)
        }
        Err(failure) => {
            queue.back(entry);
            let _ = queue.reorder(session, message, after.as_deref());
            Err(refused(failure))
        }
    }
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
    let Some(session) = head.header("x-agent-session").map(str::to_string) else { return Response::error(400, "invalid", "A file is sent for a thread: name it in the X-Agent-Session header.") };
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
    let misread = |_| Response::error(400, "invalid", "An upload starts with the file's name, its size and the thread it is for.");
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
    /// This computer's own command line or thread asks, over a socket only its user can reach. It holds no token.
    owner: bool,
}

/// The gate of this computer's own command line, which passes with client access off, and the client it is there.
pub fn owner_gate(context: &Arc<Context>) -> (Gate<'_>, Client) {
    (Gate { context, via: &Via::Loopback, origin: String::new(), kind: "agent", generation: 0, owner: true }, owner())
}

/// The gate of a thread of this computer, which passes with client access off, and the client it is there.
pub fn thread_gate<'a>(context: &'a Arc<Context>, session: &str) -> Result<(Gate<'a>, Client), Response> {
    Ok((owner_gate(context).0, thread(context, session)?))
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
            // A token that crossed a local network in the clear works on that network and nowhere else, not even on
            // another one the owner allowed, and none that was given out elsewhere works there.
            && client.network.as_deref() == self.via.network()
            && match self.kind {
                "" => !client.terminal_grant || (cookie && self.via.sealed()),
                "agent" => !cookie && self.via.sealed(),
                "link" => !cookie,
                _ => false,
            }
    }

    fn credential(&self, head: &Head, upload: bool) -> Result<(Client, bool), Response> {
        if let Some(token) = head.bearer() {
            return authenticate(self.context, token, |client| self.accepts(client, false) || (upload && client.kind == "agent" && self.via.sealed() && client.network.is_none()))
                .map(|client| (client, false));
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
        if self.owner && local(&client.id) {
            return Ok(());
        }
        if client.kind != self.kind || ((client.terminal_grant || self.kind == "agent") && !self.via.sealed()) {
            return Err(wrong_route());
        }
        if !current(self.context, client, scope, self.generation) {
            return Err(unpaired());
        }
        Ok(())
    }

    /// Whether `client` may change this computer's projects and Agent's defaults.
    pub fn unlimited(&self, client: &Client) -> bool {
        unlimited(self.context, client).unwrap_or(false)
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
