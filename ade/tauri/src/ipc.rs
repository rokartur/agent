//! The one seam between ade-core and the web: plain commands, and each session's records as one Channel message per
//! frame to every window. The TypeScript side of every type here is generated into `ade/web/src/bindings.ts`.

mod antigravity;
pub(crate) mod app_approval;
mod approvals;
mod secret_request;
pub use approvals::ChildApproval;
mod branch_naming;
pub(crate) mod children;
mod command_wake;
pub(crate) use command_wake::wake_up;
pub(crate) mod hibernate;
mod memory;
pub(crate) mod peers;
pub(crate) mod plugin_status;
mod portable;
pub(crate) mod previous;
pub(crate) mod pull_requests;
pub(crate) mod question_file;
pub(crate) mod transfer;
pub use transfer::HandoffOptions;
mod state;
pub(crate) mod tui;
pub(crate) mod visual;

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::client_access::uploads;
use crate::worktrees::Checkout;
use ade_core::agents::{self, Agent, Launch};
use ade_core::event::{self, ConfigOption, Event, Record};
use ade_core::prompt::prompt_blocks;
use ade_core::sidebar::Status;
use ade_core::store::{self, Log, SessionMeta, Store};
use ade_core::turn::Effect;
use ade_core::workspace::job::{Event as JobEvent, Outcome};
use ade_core::workspace::plan::Pick;
use ade_core::workspace::{self, Script};
use base64::Engine as _;
use serde::Serialize;
use serde_json::{Value, json};
use state::SessionState;
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Manager, State, Window};

/// One frame at 120 Hz: a burst of records reaches the page at most this often (mechanic 1 in `plans/ade.md`).
const FRAME: Duration = Duration::from_millis(8);

#[derive(Clone, Debug, Serialize, specta::Type)]
pub struct Update {
    pub session: String,
    pub record: Record,
}

#[derive(Default)]
pub struct Sessions {
    pull_requests: std::sync::OnceLock<bool>,
    pub(crate) recovery: crate::providers::recovery::Queue,
    pub(crate) fresh: Mutex<previous::Confirmations>,
    large: std::sync::OnceLock<uploads::Uploads>,
    /// Private files are never written to the blob store.
    pub(crate) uploads: memory::Files,
    /// The sessions whose agent ran in this app, by store id.
    live: Mutex<HashMap<String, Arc<Live>>>,
    /// Progress of worktree setup jobs, including those running in background tabs.
    pub(crate) setup_steps: Mutex<HashMap<String, String>>,
    /// Each window's coalescer, by window label. A page that reloads subscribes again and replaces its own.
    windows: Mutex<HashMap<String, async_channel::Sender<Update>>>,
    /// The sessions a window shows: a turn that ends there is seen, elsewhere it is unread.
    shown: Mutex<HashMap<(String, String), String>>,
}

/// The prompt this app sends to a session, until its turn ends.
struct ActiveTurn {
    goal: bool,
    id: String,
    stop: async_channel::Sender<()>,
    /// The bot's job or the scheduled run it is of; empty for the user's own.
    work: String,
}

/// Who sends a prompt, when it is not the user from the composer.
#[derive(Default)]
struct Sender {
    /// The live session a message of another thread was addressed to.
    peer: Option<Arc<Live>>,
    /// The retry of a prompt that met a usage limit.
    ticket: Option<String>,
    goal: Option<NativeGoal>,
    /// The bot that wrote it.
    author: Option<crate::bots::Author>,
    /// The scheduled run it is of.
    run: String,
}

/// A session's agent and its intake: everything the agent and the app say goes through `events`, and one thread
/// stores it as records, so each record's seq follows the last.
struct Live {
    pull_request_token: std::sync::OnceLock<Option<crate::linked_hosts::secret::Token>>,
    parent: String,
    /// A device preference for a new conversation only. Never change a resumed conversation.
    starting_mode: Mutex<Option<String>>,
    starting_model: Mutex<Option<String>>,
    tui_watcher: std::sync::Once,
    last_active: Mutex<std::time::Instant>,
    root: std::path::PathBuf,
    events: async_channel::Sender<Event>,
    ends: Ends,
    agent: Mutex<Option<Arc<Agent>>>,
    cancel: Mutex<Option<ActiveTurn>>,
    /// The user stopped the last turn. Its agent may still have a call on the way; the next prompt clears this.
    halted: std::sync::atomic::AtomicBool,
    /// Closed once the agent being started is up or failed: a second caller waits on it rather than starting another.
    starting: Mutex<Option<async_channel::Receiver<()>>>,
    /// The CLI permits a single background job per client. Opening a linked
    /// document and its tree can start both reads in the same frame.
    file_requests: tauri::async_runtime::Mutex<()>,
    /// Why the agent must not start: its worktree was not made.
    refused: Mutex<Option<String>>,
    state: Mutex<SessionState>,
    inbox: Mutex<peers::Inbox>,
    config_ready: std::sync::Condvar,
    plugins: Mutex<Vec<event::PluginStatus>>,
    /// The connection to a session server whose history `join` saw to its end.
    joined: Mutex<std::sync::Weak<Agent>>,
}

impl Live {
    fn new(root: &Path, meta: &SessionMeta, events: async_channel::Sender<Event>, state: SessionState, inbox: peers::Inbox) -> Self {
        Self {
            pull_request_token: Default::default(),
            parent: meta.parent.clone(),
            starting_mode: Mutex::default(),
            starting_model: Mutex::default(),
            tui_watcher: std::sync::Once::new(),
            last_active: Mutex::new(std::time::Instant::now()),
            root: root.to_path_buf(),
            events,
            ends: Ends::default(),
            agent: Mutex::new(None),
            cancel: Mutex::new(None),
            halted: Default::default(),
            starting: Mutex::new(None),
            file_requests: tauri::async_runtime::Mutex::new(()),
            refused: Mutex::new(setup_refusal(meta.extra.get("setup_status").and_then(Value::as_str))),
            state: Mutex::new(state),
            inbox: Mutex::new(inbox),
            config_ready: std::sync::Condvar::new(),
            plugins: Mutex::new(Vec::new()),
            joined: Default::default(),
        }
    }
}

/// The turn ends that were sent and are not in the log yet. The recorder may have taken one from the channel already.
#[derive(Default)]
struct Ends(std::sync::atomic::AtomicUsize);

impl Ends {
    /// Called before the end goes into the channel.
    fn sent(&self) {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    /// Writes a batch the recorder took from the channel, and waits for the disk with `confirm`. An end that was not
    /// saved is still waited for: its session stays where it is, with what the window shows of it.
    fn save(&self, log: &Log, records: &[Record], confirm: bool) -> Result<(), String> {
        log.append_queued(records)?;
        if confirm {
            log.sync()?;
        }
        let ended = records.iter().filter(|record| matches!(record.event, Event::TurnEnd { .. })).count();
        self.0.fetch_sub(ended, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }

    fn waiting(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::SeqCst) > 0
    }
}

/// A known agent whose program is on `PATH`, as the agent picker offers it.
#[derive(Debug, Serialize, specta::Type)]
pub struct AgentChoice {
    pub name: String,
    pub command: Vec<String>,
}

/// A setup script the user approves before a new worktree runs it, and the file that asks for it.
#[derive(Debug, Serialize, specta::Type)]
pub struct SetupAsk {
    pub script: String,
    pub file: String,
}

impl Sessions {
    pub(crate) fn save_private_draft(&self, id: &str, paths: &[String]) -> Result<(), String> {
        let sending = self.live.lock().unwrap().get(id).is_some_and(|session| session.cancel.lock().unwrap().is_some());
        self.uploads.retain(id, paths, sending)
    }

    pub fn forget_window(&self, label: &str) {
        self.windows.lock().unwrap().remove(label);
        self.shown.lock().unwrap().retain(|(owner, _), _| owner != label);
    }

    pub(crate) fn is_shown(&self, id: &str) -> bool {
        self.shown.lock().unwrap().values().any(|session| session == id)
    }

    pub(crate) fn rewind_acp_files(&self, id: &str, root: &std::path::Path, paths: &[&str], commit: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        let agent = self.live.lock().unwrap().get(id).and_then(|live| live.agent.lock().unwrap().clone());
        let Some(Agent::Acp(acp)) = agent.as_deref() else {
            return Err("This adapter has no active file checkpoint. Revert and keep changes instead.".into());
        };
        acp.rewind_files(root, paths, commit)
    }

    pub(crate) fn has_live_agent(&self, id: &str) -> bool {
        self.live.lock().unwrap().get(id).is_some_and(|live| live.agent.lock().unwrap().is_some())
    }

    /// The status of each session whose turn runs here: Needs you while its agent waits on an answer.
    pub fn statuses(&self, running: &HashSet<String>) -> HashMap<String, Status> {
        let live = self.live.lock().unwrap();
        let status = |id: &String| {
            let waits = live.get(id).is_some_and(|live| !live.state.lock().unwrap().turn.requests().is_empty());
            if waits { Status::NeedsYou } else { Status::Working }
        };
        let mut statuses: HashMap<_, _> = running.iter().map(|id| (id.clone(), status(id))).collect();
        for (id, session) in live.iter() {
            if session.state.lock().unwrap().turn.gate().is_some() {
                statuses.insert(id.clone(), Status::NeedsYou);
            } else if session.agent.lock().unwrap().as_deref().is_some_and(|agent| agent.tui_working() == Some(true)) {
                statuses.insert(id.clone(), Status::Working);
            } else if !running.contains(id) && matches!(session.agent.lock().unwrap().as_deref(), Some(Agent::Attach(agent)) if agent.waiting_on_background()) {
                statuses.insert(id.clone(), Status::Waiting);
            }
        }
        statuses
    }

    /// End only local SDK transports for this instance. Never close another
    /// provider, another account, or an attached host. Keep transcript files.
    pub(crate) fn stop_grok(&self, store: &Store, account: &str) -> Result<(), String> {
        self.stop_grok_scope(store, account, None)
    }

    pub(crate) fn stop_grok_scope(&self, store: &Store, account: &str, only: Option<&str>) -> Result<(), String> {
        let sessions = self.live.lock().unwrap();
        let affected: Vec<_> = store
            .sessions()
            .iter()
            .filter(|s| s.command == crate::providers::grok::COMMAND && s.account == account && only.is_none_or(|id| id == s.id))
            .filter_map(|s| sessions.get(&s.id).map(|live| (s.id.clone(), live.clone())))
            .collect();
        drop(sessions);
        if affected.iter().any(|(_, live)| live.starting.lock().unwrap().is_some()) {
            return Err("Wait for Grok Build to finish starting before changing the account.".into());
        }
        for (id, live) in affected {
            self.recovery.cancel(&id);
            if let Some(active) = live.cancel.lock().unwrap().as_ref() {
                active.stop.close();
            }
            if let Some(agent) = live.agent.lock().unwrap().take()
                && let Agent::Acp(acp) = agent.as_ref()
            {
                let _reaper = acp.force_stop();
            }
        }
        Ok(())
    }

    /// Only the exact local ACP command shares this login. Keep history and remote clients.
    pub(crate) fn stop_local_acp(&self, store: &Store, command: &[String]) -> Result<(), String> {
        let sessions = self.live.lock().unwrap();
        let affected: Vec<_> =
            store.sessions().iter().filter(|s| s.remote_host().is_none() && s.command == command).filter_map(|s| sessions.get(&s.id).map(|live| (s.id.clone(), live.clone()))).collect();
        drop(sessions);
        if affected.iter().any(|(_, live)| live.starting.lock().unwrap().is_some()) {
            return Err("Wait for the agent to start before signing in.".into());
        }
        for (id, live) in affected {
            self.recovery.cancel(&id);
            if let Some(active) = live.cancel.lock().unwrap().as_ref() {
                active.stop.close();
            }
            if let Some(agent) = live.agent.lock().unwrap().take()
                && let Agent::Acp(acp) = agent.as_ref()
            {
                let _reaper = acp.force_stop();
            }
        }
        Ok(())
    }

    /// Drops the session's agent, which closes its process: a rewind or a close.
    pub fn forget(&self, id: &str) {
        self.recovery.cancel(id);
        if let Some(live) = self.live.lock().unwrap().remove(id) {
            *live.refused.lock().unwrap() = Some("This session has been closed or handed to another agent.".into());
            live.events.close();
        }
    }

    /// `forget`, and waits until the agent's process is gone.
    #[cfg(windows)]
    pub fn end(&self, id: &str) {
        let agent = self.live.lock().unwrap().get(id).and_then(|live| live.agent.lock().unwrap().clone());
        self.forget(id);
        if let Some(agent) = agent {
            let _ = agent.close().join();
        }
    }

    /// Whether something the session's agent said, such as the end of its turn, may not be in the log yet.
    pub fn writes(&self, id: &str) -> bool {
        self.live.lock().unwrap().get(id).is_some_and(|live| live.ends.waiting() || !live.events.is_empty() || live.state.lock().unwrap().turn.open)
    }

    /// The session `meta` after a turn that ended, with the batch its recorder took from the channel and did not save.
    #[cfg(test)]
    pub fn with_a_turn_in_the_recorders_hand(root: &Path, meta: &SessionMeta) -> (Self, Vec<Record>) {
        let (events, received) = async_channel::unbounded();
        let live = Live::new(root, meta, events, SessionState::new(Vec::new(), false, String::new()), peers::Inbox::new(meta, &[]));
        for event in [Event::User { text: "Go".into(), attachments: Vec::new() }, Event::TurnStart, Event::AgentText { text: "Done".into() }] {
            live.events.send_blocking(event).unwrap();
        }
        live.ends.sent();
        live.events.send_blocking(Event::TurnEnd { stop_reason: "end_turn".into(), tokens: None }).unwrap();
        let batch = (0..).zip(std::iter::from_fn(|| received.try_recv().ok())).map(|(seq, event)| Record { seq, at: 0, event }).collect();
        // Kept open, as the recorder keeps it.
        std::mem::forget(received);
        let sessions = Self::default();
        sessions.live.lock().unwrap().insert(meta.id.clone(), Arc::new(live));
        (sessions, batch)
    }

    /// Saves the batch as the recorder does.
    #[cfg(test)]
    pub fn save_batch(&self, id: &str, log: &Log, batch: &[Record]) -> Result<(), String> {
        self.live.lock().unwrap()[id].ends.save(log, batch, true)
    }

    /// Keep a CLI transcript in its live mirror. The bell needs only its most recent reply.
    pub(crate) fn activity_summary(&self, id: &str) -> Option<ade_core::activity::Summary> {
        let live = self.live.lock().unwrap().get(id)?.clone();
        let state = live.state.lock().unwrap();
        state.mirror.as_deref().map(ade_core::activity::summary)
    }

    /// Receives new records for all sessions until this listener is forgotten.
    pub(crate) fn tap(&self, label: &str) -> async_channel::Receiver<Update> {
        let (updates, received) = async_channel::unbounded();
        self.windows.lock().unwrap().insert(label.to_owned(), updates);
        received
    }

    /// Hands new records of the session to every window.
    pub(crate) fn announce(&self, id: &str, records: &[Record]) {
        let windows: Vec<_> = self.windows.lock().unwrap().values().cloned().collect();
        for window in windows {
            for record in records {
                if window.send_blocking(Update { session: id.to_string(), record: record.clone() }).is_err() {
                    break;
                }
            }
        }
    }

    /// Only inspect the requested session. Opening the sidebar must not load every transcript.
    pub fn can_mark_unread(&self, store: &Store, meta: &SessionMeta) -> bool {
        if store.running().contains(&meta.id) || meta.working {
            return false;
        }
        if let Some(live) = self.live.lock().unwrap().get(&meta.id) {
            return live.state.lock().unwrap().latest.readable;
        }
        if agents::attaches(&command_of(meta)) {
            return meta.extra.get("latest_run_readable").and_then(Value::as_bool).unwrap_or(false);
        }
        local_records(store, meta).is_ok_and(|records| state::LatestRun::from_records(&records).readable)
    }

    pub fn records(&self, store: &Store, meta: &SessionMeta) -> Result<Vec<Record>, String> {
        if let Some(live) = self.live.lock().unwrap().get(&meta.id)
            && let Some(history) = &live.state.lock().unwrap().mirror
        {
            return Ok(history.clone());
        }
        local_records(store, meta)
    }
}

#[tauri::command]
pub fn subscribe(window: Window, sessions: State<Sessions>, channel: Channel<Vec<Update>>) {
    let received = sessions.tap(window.label());
    std::thread::spawn(move || coalesce(&received, &channel));
}

/// Capture the agent's default at creation. Reopening an older thread must
/// keep its pinned account, including an explicit choice of the normal home.
fn initial_account(store: &Store, project: &str, command: &[String]) -> String {
    agents::known(command).and_then(|known| store.settings(Some(project)).agents.remove(known.name)).map(|own| own.account).unwrap_or_default()
}

/// Makes a new session for `command` in `cwd`; its agent starts with the first prompt.
#[tauri::command]
pub fn start_session(store: State<Mutex<Store>>, command: Vec<String>, cwd: String) -> Result<String, String> {
    create_session(&store, command, cwd, String::new())
}

fn create_session(store: &Mutex<Store>, command: Vec<String>, cwd: String, max_mode: String) -> Result<String, String> {
    let id = new_id();
    let mut store = store.lock().unwrap();
    let scratch = ade_core::workspace::scratch_root(&store.root);
    // The historic empty command means ACP. Persist the choice on new sessions instead of changing old ones.
    let command = if command.is_empty() { crate::cli_sessions::default_command() } else { command };
    if agents::attaches(&command) && agents::attach::host(&command).is_none() {
        crate::environments::require_local_host(&store.root)?;
    }
    crate::providers::require_enabled(&store, &command, &cwd)?;
    let mut meta = SessionMeta { id: id.clone(), cwd, command, max_mode, updated: store::now_ms(), ..SessionMeta::default() };
    if meta.cwd.is_empty() || Path::new(&meta.cwd) == scratch {
        // Git's ceiling protects child processes. Also refuse to allocate a folder
        // inside a checkout, where the parent repository could track its files.
        let root = ade_core::workspace::canonicalize(&store.root).map_err(|error| error.to_string())?;
        if root.ancestors().any(|dir| dir.join(".git").exists()) || scratch.join(".git").exists() {
            return Err("Cannot start without a project because the data folder is inside a Git repository. Choose a project instead.".into());
        }
        let dir = scratch.join(&id);
        std::fs::create_dir_all(&dir).map_err(|error| format!("Cannot create {}: {error}", dir.display()))?;
        meta.cwd = dir.to_string_lossy().into_owned();
        meta.project = scratch.to_string_lossy().into_owned();
    }
    if agents::attaches(&meta.command) && agents::attach::host(&meta.command).is_some() && meta.project.is_empty() {
        // A project explicitly chosen in the window is a local root. A path
        // learned from relay discovery or a later worktree event is not.
        meta.project.clone_from(&meta.cwd);
    }
    // Explicit workspace_session picks and existing conversations never inherit this deferred choice.
    if meta.project.is_empty()
        && agents::attach::host(&meta.command).is_none()
        && !agents::attach::private_command(&meta.command)
        && workspace::plan::default_mode(Path::new(&meta.cwd), &store.layers(&meta.cwd)) == workspace::plan::Mode::New
    {
        meta.extra.insert("worktree_on_prompt".into(), json!(true));
    }
    meta.account = initial_account(&store, meta.project(), &meta.command);
    store.save_session(meta)?;
    Ok(id)
}

/// A detached HEAD has no branch name. Only a linked worktree may use that
/// option: a missing checkout or a failed Git command must never qualify.
fn thread_checkout(cwd: &Path) -> Option<String> {
    if !workspace::checkout_available(cwd) {
        return None;
    }
    let branch = workspace::git(cwd, &["branch", "--show-current"]).ok()?;
    if branch.is_empty() {
        let dirs = workspace::git(cwd, &["rev-parse", "--path-format=absolute", "--git-dir", "--git-common-dir"]).ok()?;
        let (git, common) = dirs.split_once('\n')?;
        if git == common {
            return None;
        }
    }
    Some(branch)
}

fn can_reuse_checkout(meta: &SessionMeta) -> bool {
    !meta.archived && meta.remote_host().is_none() && transfer::stored(meta).is_none() && setup_refusal(meta.extra.get("setup_status").and_then(Value::as_str)).is_none()
}

#[tauri::command]
pub async fn can_start_session_on_branch(app: AppHandle, source: String, branch: String) -> bool {
    if crate::environments::require_local_host(&app.state::<Mutex<Store>>().lock().unwrap().root).is_err() {
        return false;
    }
    let Some(meta) = app.state::<Mutex<Store>>().lock().unwrap().session(&source) else { return false };
    if !can_reuse_checkout(&meta) {
        return false;
    }
    tauri::async_runtime::spawn_blocking(move || thread_checkout(Path::new(&meta.cwd)).as_ref() == Some(&branch)).await.unwrap_or(false)
}

/// A new conversation in the existing checkout. It never switches branches, moves a
/// draft, shares the parent log or reuses the server's session ID.
#[tauri::command]
pub async fn start_session_on_branch(app: AppHandle, source: String, branch: String) -> Result<String, String> {
    crate::environments::require_local_host(&app.state::<Mutex<Store>>().lock().unwrap().root)?;
    let store = app.state::<Mutex<Store>>();
    let missing = "The original thread is no longer available. Open a different thread.";
    let cwd = {
        let from = store.lock().unwrap().session(&source).ok_or(missing)?;
        if from.remote_host().is_some() || from.archived {
            return Err(missing.into());
        }
        from.cwd
    };
    let folder = cwd.clone();
    let actual = tauri::async_runtime::spawn_blocking(move || thread_checkout(Path::new(&folder))).await.map_err(|_| "Could not read the branch. Check the project and try again.")?;
    let mut store = store.lock().unwrap();
    let from = store.session(&source).ok_or(missing)?;
    if !workspace::checkout_available(Path::new(&cwd)) {
        return Err("This checkout is missing or being removed. Choose another checkout.".into());
    }
    let next = thread_on_branch(&from, &cwd, actual.as_deref(), &branch)?;
    require_cloned(&store.root, next.project())?;
    let id = next.id.clone();
    store.save_session(next)?;
    Ok(id)
}

fn thread_on_branch(from: &SessionMeta, cwd: &str, actual: Option<&str>, expected: &str) -> Result<SessionMeta, String> {
    if from.archived || from.remote_host().is_some() || transfer::stored(from).is_some() || from.cwd != cwd || actual != Some(expected) {
        return Err("The branch or workspace changed. Your thread is unchanged. Check the project before starting another thread.".into());
    }
    if let Some(reason) = setup_refusal(from.extra.get("setup_status").and_then(Value::as_str)) {
        return Err(reason);
    }
    let private = from.private || agents::attach::private_command(&from.command);
    let mut command = crate::cli_sessions::default_command();
    if private {
        agents::attach::require_private(&mut command);
    }
    Ok(SessionMeta { id: new_id(), cwd: from.cwd.clone(), project: from.project.clone(), command, private, max_mode: from.max_mode.clone(), updated: store::now_ms(), ..SessionMeta::default() })
}

/// Return a session-scoped memory handle for private attachments, a blob path otherwise.
#[tauri::command]
pub fn save_attachment(store: State<Mutex<Store>>, sessions: State<Sessions>, diagnostics: State<crate::diagnostics::Diagnostics>, request: tauri::ipc::Request) -> Result<String, String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else { return Err("The file comes as raw bytes.".into()) };
    let headers = request.headers();
    let unicode = headers.get("name-base64").and_then(|name| base64::engine::general_purpose::STANDARD.decode(name).ok()).and_then(|bytes| String::from_utf8(bytes).ok());
    let name = unicode.as_deref().or_else(|| headers.get("name").and_then(|name| name.to_str().ok())).unwrap_or("file");
    let name = name.rsplit(['/', '\\']).next().and_then(|name| Path::new(name).file_name()).and_then(|name| name.to_str()).unwrap_or("file");
    if name.contains(':') || name.chars().any(char::is_control) {
        return Err("The file name contains unsupported characters. Rename the file and attach it again.".into());
    }
    // A message of the bots' group conversation belongs to no session yet; it is never private.
    let room = headers.contains_key("agent-room");
    let id = match headers.get("agent-session").and_then(|value| value.to_str().ok()) {
        _ if room => "bots",
        Some(id) => id,
        None => return Err("Choose a conversation before attaching a file.".into()),
    };
    let chunks = headers.contains_key("upload-size");
    if bytes.len()
        > if chunks {
            uploads::MAX_CHUNK_BYTES
        } else if ade_core::prompt::is_image(name) {
            10 << 20
        } else {
            50 << 20
        }
    {
        return Err("Attachment exceeds the upload limit.".into());
    }
    let (root, blobs) = {
        let store = store.lock().unwrap();
        if !room && store.session(id).ok_or("The session is closed. Reopen it and attach the file again.")?.private {
            if chunks {
                return Err("Private conversations keep files in memory. Choose a file up to 50 MB.".into());
            }
            return sessions.uploads.add(id, name, bytes);
        }
        (store.root.clone(), store.blobs())
    };
    if chunks {
        let header = |key: &str| headers.get(key).and_then(|value| value.to_str().ok());
        let size = header("upload-size").and_then(|v| v.parse::<u64>().ok()).ok_or("Invalid attachment size.")?;
        let offset = header("upload-offset").and_then(|v| v.parse::<u64>().ok()).ok_or("Invalid attachment offset.")?;
        let files = sessions.large.get_or_init(|| {
            let files = uploads::Uploads::new(&root.join("desktop-uploads"));
            files.load(store::now_ms());
            files
        });
        let refused = |e| match e {
            uploads::Refusal::TooLarge(reason) | uploads::Refusal::TooMany(reason) | uploads::Refusal::Failed(reason) => reason,
            uploads::Refusal::Name => "Rename this file and try again.".to_string(),
            _ => "The upload was interrupted. Attach this file again.".to_string(),
        };
        let owner = "desktop";
        let ticket = if let Some(token) = header("upload-id") {
            let ticket = files.status(owner, token).map_err(refused)?;
            if ticket.session != id || ticket.size != size || ticket.name != name || ticket.complete {
                return Err("This upload is not part of this draft.".into());
            }
            if headers.contains_key("upload-cancel") {
                files.remove(owner, token).map_err(refused)?;
                return Ok(String::new());
            }
            ticket
        } else {
            if offset != 0 || bytes.is_empty() || size < bytes.len() as u64 {
                return Err("Invalid first attachment chunk.".into());
            }
            files.sweep(store::now_ms());
            files.create_bounded(owner, id, name, size, store::now_ms(), uploads::LOCAL_FILE_BYTES).map_err(refused)?
        };
        match files.append(owner, &ticket.id, offset, bytes, &blobs, store::now_ms()) {
            Ok(status) => {
                if let Some(path) = status.path {
                    files.taken(std::slice::from_ref(&path));
                    return Ok(path);
                } else {
                    return Ok(status.id);
                }
            }
            Err(error) => {
                let _ = files.remove(owner, &ticket.id);
                return Err(refused(error));
            }
        }
    }
    let dir = blobs.join(new_id());
    let started = std::time::Instant::now();
    std::fs::create_dir_all(&dir).map_err(|error| format!("Cannot create {}: {error}", dir.display()))?;
    let path = dir.join(name);
    std::fs::write(&path, bytes).map_err(|error| format!("Cannot write {}: {error}", path.display()))?;
    diagnostics.io("attachments", "save", 0, bytes.len() as u64, started.elapsed());
    Ok(path.to_string_lossy().into_owned())
}

/// The known agents on `PATH`, for the composer's agent picker.
#[tauri::command]
pub async fn agents_on_path(store: State<'_, Mutex<Store>>) -> Result<Vec<AgentChoice>, String> {
    let mut list = agents::on_path();
    list.retain(|known| known.name != "Grok Build");
    if crate::providers::grok::installed(&store.lock().unwrap())
        && let Some(known) = agents::KNOWN.iter().find(|k| k.name == "Grok Build")
    {
        list.push(known);
    }
    if !list.iter().any(|k| k.name == "OpenCode")
        && crate::providers::opencode::external(&store.lock().unwrap())
        && let Some(known) = agents::KNOWN.iter().find(|k| k.name == "OpenCode")
    {
        list.push(known);
    }
    Ok(list.into_iter().map(|known| AgentChoice { name: known.name.into(), command: known.command_line() }).collect())
}

/// Runs session `id` on `command` from its next start, under that agent's account. After a prompt no agent session
/// carries over, so the next prompt carries the history (mechanic 16).
#[tauri::command]
pub fn switch_agent(app: AppHandle, id: String, command: Vec<String>) -> Result<(), String> {
    change_agent(app, id, Some(command), false)
}

/// Restart a local ACP or Codex session without asking for native resume.
#[tauri::command]
pub fn restart_provider(app: AppHandle, id: String, terminal: Option<String>, fresh: Option<bool>) -> Result<(), String> {
    if let Some(action) = terminal {
        return tui::restart(&app, &id, &action);
    }
    change_agent(app, id, None, fresh == Some(true))
}

/// Ends the session's agent; the next one is `replacement`, or the same agent again. It gets the conversation so far
/// with the next prompt, unless `fresh`, which is `/clear`: the thread stays and its agent starts with nothing.
fn change_agent(app: AppHandle, id: String, replacement: Option<Vec<String>>, fresh: bool) -> Result<(), String> {
    let store = app.state::<Mutex<Store>>().inner();
    let mut store = store.lock().unwrap();
    let mut meta = store.session(&id).ok_or_else(|| format!("no session {id}"))?;
    let old = command_of(&meta);
    let restart = replacement.is_none();
    let command = replacement.unwrap_or_else(|| old.clone());
    crate::providers::require_enabled(&store, &command, meta.project())?;
    if restart && (meta.private || meta.archived || agents::attaches(&old) || old.first().is_some_and(|s| s == "terminal") || transfer::stored(&meta).is_some()) {
        return Err("Portable restart requires an active local ACP or Codex session.".into());
    }
    if store.running().contains(&id) {
        return Err("A turn is running".into());
    }
    if meta.private && old != command {
        return Err("This private session cannot be copied to another agent. Use /model here or start a separate conversation. The current session is unchanged.".into());
    }
    if old != command && transfer::stored(&meta).is_some() {
        return Err("Open the destination or finish the transfer before switching agents. A limited thread must first be reviewed on its host.".into());
    }
    if !restart && old == command {
        return Ok(());
    }
    let sessions = app.state::<Sessions>();
    let history = sessions.records(&store, &meta)?;
    let prompted = history.iter().any(|record| matches!(record.event, Event::User { .. }));
    if agents::attaches(&old) && !meta.agent_session.is_empty() && !history.iter().any(|record| matches!(record.event, Event::Started { .. })) {
        return Err("The session is still connecting. Wait for its history, then switch agents.".into());
    }
    // A handoff is a deliberate, one-time copy of the conversation up to this point. It is
    // independent of further work in the previous CLI session.
    if prompted {
        let (mut log, stored) = store.open_session(&id)?;
        let mut next = stored.last().map_or(0, |record| record.seq + 1);
        let mut snapshot = Vec::new();
        if agents::attaches(&old) {
            for item in &history {
                if matches!(item.event, Event::Started { .. } | Event::Config { .. } | Event::Commands { .. } | Event::Link { .. } | Event::Mode { .. }) {
                    continue;
                }
                snapshot.push(Record { seq: next, ..item.clone() });
                next += 1;
            }
        }
        let (from, to) = (agents::name(&old).to_string(), agents::name(&command).to_string());
        snapshot.push(Record { seq: next, at: store::now_ms(), event: Event::Handoff { from, to, fresh } });
        log.append(&snapshot)?;
        log.sync()?;
    }
    if !restart {
        crate::providers::remember_prior_limit(&mut meta, &history);
        meta.account = initial_account(&store, meta.project(), &command);
    }
    meta.command = command.clone();
    meta.agent_session.clear();
    meta.handoff = !fresh && (meta.handoff || prompted);
    crate::bots::account_chosen(&mut meta);
    store.save_session(meta)?;
    sessions.forget(&id);
    Ok(())
}

pub fn new_id() -> String {
    static MADE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    // The count keeps two sessions made in one millisecond apart.
    let made = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("{:x}{:x}{made:x}", store::now_ms(), std::process::id())
}

/// The setup script of `project`'s repository when the user has not approved it in this text.
#[tauri::command]
pub fn setup_to_ask(store: State<Mutex<Store>>, project: String) -> Result<Option<SetupAsk>, String> {
    let store = store.lock().unwrap();
    let repo = workspace::repo_of(Path::new(&project))?;
    let ask = workspace::to_ask(&store.root, &repo, &store.layers(&project), Script::Setup)?;
    Ok(ask.map(|ask| SetupAsk { script: ask.script, file: ask.file.into() }))
}

/// The project menu uses the configured default base and prefix.
#[tauri::command]
pub async fn start_in_worktree(app: AppHandle, project: String, consent: Option<String>, pr_head: Option<String>, pr_branch: Option<String>) -> Result<String, String> {
    crate::environments::require_local_host(&app.state::<Mutex<Store>>().lock().unwrap().root)?;
    let checkout = if pr_head.is_some() { Checkout::PullRequest } else { Checkout::Project };
    let start_from = match pr_head {
        Some(head) => crate::forge::prepare_pr_head(&app.state::<Mutex<Store>>(), &project, head, pr_branch.unwrap_or_default()).await?,
        None => String::new(),
    };
    let pick = Pick::New { start_from, prefix: None, repositories: Vec::new() };
    new_workspace(&app, None, project, new_id(), pick, consent, checkout).await
}

/// A new thread starts in the selected checkout. Its transcript is independent,
/// and the original draft and attachments remain accessible on Back.
#[tauri::command]
pub async fn workspace_session(app: AppHandle, source: String, id: String, pick: Pick, consent: Option<String>) -> Result<String, String> {
    let (project, checkout) = {
        let store = app.state::<Mutex<Store>>().inner().lock().unwrap();
        let meta = store.session(&source).ok_or("The source conversation was closed. Reopen it and try again.")?;
        if agents::attach::host(&meta.command).is_some() {
            return Err("Choose a local conversation to create a worktree on this computer.".into());
        }
        (meta.project().to_owned(), Checkout::after(Path::new(&meta.cwd)))
    };
    new_workspace(&app, Some(WorkspaceSource::Draft(source)), project, id, pick, consent, checkout).await
}

/// Remote clients and the scheduler cannot approve a project's commands. Respect a
/// project configured for new worktrees instead of silently running in its main checkout.
pub(crate) fn unattended_mode(store: &Store, project: &str) -> Result<bool, String> {
    if project.is_empty() {
        return Ok(false);
    }
    let dir = Path::new(project);
    let layers = store.layers(project);
    if workspace::plan::default_mode(dir, &layers) != workspace::plan::Mode::New {
        return Ok(false);
    }
    workspace::custom::checked(&store.root, dir, &layers, workspace::custom::CREATE)?;
    Ok(true)
}

/// A session nobody at the computer starts. `max_mode`, empty for none, is in place before a worktree's setup and before
/// its agent.
///
/// `workspace` is where it works when the caller chose; otherwise `worktree` says whether the project's default is a new
/// one.
pub(crate) async fn start_unattended(app: AppHandle, command: Vec<String>, project: String, worktree: bool, workspace: Option<Pick>, max_mode: String) -> Result<String, String> {
    let pick = match workspace {
        // The project's own choice, for what the caller left open: the branch, and the repositories of a folder of several.
        Some(Pick::New { start_from, .. }) => {
            let mut pick = default_worktree(&app, &project).await?;
            if let Pick::New { start_from: from, .. } = &mut pick
                && !start_from.is_empty()
            {
                *from = start_from;
            }
            pick
        }
        Some(pick) => pick,
        None if worktree => default_worktree(&app, &project).await?,
        None => return create_session(app.state::<Mutex<Store>>().inner(), command, project, max_mode),
    };
    new_workspace(&app, Some(WorkspaceSource::Unattended(command, max_mode)), project, new_id(), pick, None, Checkout::Project).await
}

async fn default_worktree(app: &AppHandle, project: &str) -> Result<Pick, String> {
    let options = crate::worktrees::worktree_options(app.clone(), project.to_owned()).await?;
    if let Some(reason) = options.blocked {
        return Err(reason);
    }
    let repositories = options.repositories.into_iter().filter(|repo| repo.selected && !repo.unborn).map(|repo| repo.path).collect();
    Ok(Pick::New { start_from: options.start_from, prefix: None, repositories })
}

fn pending_worktree(meta: &SessionMeta) -> bool {
    meta.extra.get("worktree_on_prompt").and_then(Value::as_bool) == Some(true) && meta.project.is_empty() && !meta.private && agents::attach::host(&meta.command).is_none()
}

async fn place_first_prompt(app: &AppHandle, id: &str, attachments: &[String]) -> Result<(), String> {
    let (project, command) = {
        let store = app.state::<Mutex<Store>>().inner().lock().unwrap();
        let Some(meta) = store.session(id).filter(pending_worktree) else {
            return Ok(());
        };
        require_unarchived(&meta)?;
        require_cloned(&store.root, meta.project())?;
        crate::providers::require_enabled(&store, &command_of(&meta), meta.project())?;
        validate_attachments(&store, attachments)?;
        (meta.cwd, meta.command)
    };
    let pick = default_worktree(app, &project).await?;
    new_workspace(app, Some(WorkspaceSource::FirstPrompt(command)), project, id.to_owned(), pick, None, Checkout::Project).await.map(drop)
}

/// A model chosen for a parallel first turn. Never take a command or a working
/// directory from the renderer: they belong to the still-empty source session.
struct ParallelModel {
    source: String,
    command: Vec<String>,
    account: String,
    mode: Option<String>,
}

fn check_parallel(store: &Store, app: &AppHandle, meta: &SessionMeta) -> Result<(), String> {
    require_unarchived(meta)?;
    require_cloned(&store.root, meta.project())?;
    if meta.private
        || meta.remote_host().is_some()
        || meta.coordinator
        || transfer::stored(meta).is_some()
        || store.running().contains(&meta.id)
        || app.state::<Sessions>().records(store, meta)?.iter().any(|record| matches!(record.event, Event::User { .. }))
    {
        return Err("Choose multiple models in a new local Git thread.".into());
    }
    crate::providers::require_enabled(store, &command_of(meta), meta.project())
}

#[tauri::command]
pub async fn send_to_model(app: AppHandle, id: String, option: ConfigOption, value: String, text: String, attachments: Vec<String>) -> Result<String, String> {
    if text.trim().is_empty() && attachments.is_empty() {
        return Err("Enter a prompt before starting a worktree.".into());
    }
    let (project, source) = {
        let store = app.state::<Mutex<Store>>().inner().lock().unwrap();
        let meta = store.session(&id).ok_or("The source thread was closed.")?;
        check_parallel(&store, &app, &meta)?;
        validate_attachments(&store, &attachments)?;
        let live = live(&app, &store, &id)?;
        let state = live.state.lock().unwrap();
        if option.category != "model" || state.select_shown(&option, &value, false)?.category != "model" {
            return Err("Choose one of the current models.".into());
        }
        let mode = state.options.iter().find(|item| item.category == "mode").map(|item| item.current.clone());
        (meta.project().to_owned(), ParallelModel { source: id, command: meta.command, account: meta.account, mode })
    };
    let pick = default_worktree(&app, &project).await?;
    let target = new_workspace(&app, Some(WorkspaceSource::Parallel(source)), project, new_id(), pick, None, Checkout::Project).await?;
    let _ = app.emit("session-progress", &target);
    let (meta, launch, live) = prepare(&app, &target)?;
    let adapter = agent(&live, &meta, &launch).await?;
    // The recorder folds Config on another thread. Never race that first
    // update, or send with an implicit default after a model disappeared.
    let ready = live.clone();
    let shown = tauri::async_runtime::spawn_blocking(move || {
        let state = ready.state.lock().unwrap();
        let (state, _) = ready.config_ready.wait_timeout_while(state, Duration::from_secs(8), |s| !s.options.iter().any(|item| item.category == "model")).unwrap();
        state.options.iter().find(|item| item.category == "model" && item.id == option.id).cloned()
    })
    .await
    .map_err(|error| error.to_string())?
    .ok_or("The new worktree did not offer this model. No prompt was sent.")?;
    let shown = live.state.lock().unwrap().select_shown(&shown, &value, false)?;
    if shown.category != "model" {
        return Err("The model selection changed. No prompt was sent.".into());
    }
    if shown.current != value {
        let options = adapter.set_option(&shown, &value).await?;
        if !options.is_empty() {
            live.events.send(Event::Config { options }).await.map_err(|_| "The new thread closed.")?;
        }
        let ready = live.clone();
        let selected = tauri::async_runtime::spawn_blocking(move || {
            let state = ready.state.lock().unwrap();
            let (_guard, timeout) = ready
                .config_ready
                .wait_timeout_while(state, Duration::from_secs(8), |s| !s.options.iter().any(|item| item.id == shown.id && item.category == "model" && item.current == value))
                .unwrap();
            !timeout.timed_out()
        })
        .await
        .map_err(|error| error.to_string())?;
        if !selected {
            return Err("The agent did not confirm this model. No prompt was sent.".into());
        }
    }
    if live.events.is_closed() {
        return Err("The agent was closed. No prompt was sent.".into());
    }
    send_prompt(app, target.clone(), text, attachments).await?;
    Ok(target)
}

enum WorkspaceSource {
    Child(Box<SessionMeta>),
    Parallel(ParallelModel),
    Draft(String),
    /// The agent and `SessionMeta::max_mode`.
    Unattended(Vec<String>, String),
    FirstPrompt(Vec<String>),
}

/// A new session of `command` for `project` in a worktree of its own, under an id the caller chose. The command is set
/// from the start: preparing the worktree opens the session, and one opened for a session server keeps no log here.
pub(crate) async fn worktree_session(app: &AppHandle, project: String, id: String, command: Vec<String>) -> Result<String, String> {
    let pick = Pick::New { start_from: String::new(), prefix: None, repositories: Vec::new() };
    new_workspace(app, Some(WorkspaceSource::Unattended(command, String::new())), project, id, pick, None, Checkout::Project).await
}

async fn new_workspace(app: &AppHandle, source: Option<WorkspaceSource>, project: String, id: String, pick: Pick, consent: Option<String>, checkout: Checkout) -> Result<String, String> {
    if !matches!(&source, Some(WorkspaceSource::FirstPrompt(_))) {
        crate::environments::require_local_host(&app.state::<Mutex<Store>>().lock().unwrap().root)?;
    }
    require_cloned(&app.state::<Mutex<Store>>().lock().unwrap().root, &project)?;
    let mut prepared = crate::worktrees::prepare(app, &project, pick, &id, consent, checkout).await?;
    let mut store = app.state::<Mutex<Store>>().inner().lock().unwrap();
    let first = matches!(&source, Some(WorkspaceSource::FirstPrompt(_)));
    let mut meta = if let Some(WorkspaceSource::FirstPrompt(command)) = &source {
        let mut current = store
            .session(&id)
            .filter(pending_worktree)
            .filter(|m| !m.archived && m.cwd == project && &m.command == command)
            .ok_or("The session changed while reading the project. Review it before sending.")?;
        crate::providers::require_enabled(&store, &command_of(&current), current.project())?;
        if store.running().contains(&id) || app.state::<Sessions>().records(&store, &current)?.iter().any(|record| matches!(record.event, Event::User { .. })) {
            return Err("The session has already been used. Review it before sending.".into());
        }
        current.project = project.clone();
        current.cwd = prepared.path.clone();
        current.agent_session.clear();
        current.extra.insert("worktree_on_prompt".into(), json!(false));
        current
    } else {
        if store.session(&id).is_some() {
            return Err("That session already exists. Open the saved session instead of creating it again.".into());
        }
        SessionMeta { id: id.clone(), cwd: prepared.path.clone(), project: project.clone(), command: crate::cli_sessions::default_command(), updated: store::now_ms(), ..SessionMeta::default() }
    };
    if let Some(WorkspaceSource::Child(child)) = &source {
        children::check_workspace(app, &store, child)?;
        meta = SessionMeta { cwd: prepared.path.clone(), project: project.clone(), ..(**child).clone() };
    }
    if let Some(WorkspaceSource::Unattended(command, max_mode)) = &source {
        meta.max_mode.clone_from(max_mode);
        if !command.is_empty() {
            meta.command = command.clone()
        }
        crate::providers::require_enabled(&store, &meta.command, meta.project())?;
        if agents::attach::host(&meta.command).is_some() {
            return Err("Choose a local agent to start a worktree.".into());
        }
        meta.account = initial_account(&store, &project, &meta.command);
    }
    if let Some(WorkspaceSource::Parallel(choice)) = &source {
        let from = store
            .session(&choice.source)
            .filter(|m| m.project() == project && m.command == choice.command && m.account == choice.account)
            .ok_or("The source agent changed. Review the selected models.")?;
        check_parallel(&store, app, &from)?;
        allow_as(&from, &mut meta);
        meta.command = from.command;
        meta.account = from.account;
        meta.max_mode = ade_core::policy::tighter(&from.max_mode, choice.mode.as_deref().unwrap_or_default());
    }
    if let Some(WorkspaceSource::Draft(source)) = source {
        let from = store
            .session(&source)
            .filter(|m| !m.archived && m.project() == project && agents::attach::host(&m.command).is_none())
            .ok_or("The source conversation changed. Reopen it and review the workspace.")?;
        if store.running().contains(&source) {
            return Err("Wait for the current turn to finish before starting from its draft.".into());
        }
        if from.private {
            app.state::<Sessions>().uploads.copy(&source, &id, &from.draft_attachments)?;
        }
        allow_as(&from, &mut meta);
        meta.private = from.private;
        meta.max_mode = from.max_mode;
        meta.command = from.command;
        meta.account = from.account;
        meta.draft = from.draft;
        meta.draft_attachments = from.draft_attachments;
    }
    if !prepared.creates() {
        store.save_session(meta)?;
        return Ok(id);
    }
    let limit = ade_core::policy::tighter(&meta.max_mode, &store.policy.max_mode);
    let agent_mode = agents::known(&command_of(&meta)).and_then(|known| store.settings(None).agents.remove(known.name)).map(|own| own.mode).unwrap_or_default();
    if meta.private || !event::mode_within("full-access", &agent_mode) || (!limit.is_empty() && !event::mode_within("full-access", &limit)) {
        if prepared.custom_layout {
            return Err("This project requires Full access to run its worktree layout command.".into());
        }
        prepared.restrict_automatic_setup();
    }
    let multi = prepared.multi;
    meta.extra.insert("setup_status".into(), json!("preparing"));
    if multi {
        meta.extra.insert("setup_layout".into(), json!(true));
    }
    store.save_session(meta)?;
    if first {
        // Detach both an already warmed process and a late handshake in the original checkout.
        app.state::<Sessions>().forget(&id);
    }
    let live = live(app, &store, &id)?;
    if first {
        let _ = live.events.try_send(Event::WorkspaceChanged { cwd: prepared.path.clone() });
    }
    // The agent waits here until the actual workspace exists. A layout is
    // usable only when every selected repository and link is ready.
    let (done, gate) = async_channel::bounded::<()>(1);
    *live.starting.lock().unwrap() = Some(gate);
    *live.refused.lock().unwrap() = None;
    drop(store);
    let (forward, steps) = async_channel::unbounded();
    prepared.start(app, &project, &id, Some(forward))?;
    let session = id.clone();
    let handle = app.clone();
    std::thread::spawn(move || {
        let mut lines = std::collections::VecDeque::new();
        let mut bytes = 0;
        let mut omitted = false;
        let mut status = "interrupted";
        let mut gate = Some(done);
        let sessions = handle.state::<Sessions>();
        while let Ok(progress) = steps.recv_blocking() {
            let is_step = matches!(progress, JobEvent::Step { .. });
            let line = match progress {
                JobEvent::Output { line } => line,
                JobEvent::Step { text } | JobEvent::Warning { text, .. } => {
                    let text = ade_core::log::redact(&text);
                    if is_step {
                        sessions.setup_steps.lock().unwrap().insert(session.clone(), text.clone());
                    }
                    let _ = live.events.send_blocking(Event::Notice { text: text.clone() });
                    text
                }
                JobEvent::Ready { wait_for_setup, .. } => {
                    if !multi && !wait_for_setup {
                        *live.starting.lock().unwrap() = None;
                        gate.take();
                    }
                    continue;
                }
                // Output already arrived as separate events. The failure message repeats its tail,
                // which can be long enough to push the exit status out of the saved log.
                JobEvent::SetupFailed { failure } => match (failure.exit_code, failure.signal) {
                    _ if failure.cancelled || failure.timed_out => failure.message,
                    (Some(code), _) => format!("Setup script failed with exit code {code}."),
                    (_, Some(signal)) => format!("Setup script ended with signal {signal}."),
                    _ => failure.message,
                },
                JobEvent::Done { outcome: Outcome::Created { worktree, setup_failure, .. } } => {
                    status = if setup_failure.is_some() { "failed" } else { "ready" };
                    format!("Worktree ready on {}", worktree.branch)
                }
                JobEvent::Done { outcome: Outcome::Failed { failure } } => {
                    status = "missing";
                    failure.message
                }
                JobEvent::Done { outcome: Outcome::Cancelled { cancelled, .. } } => {
                    status = if cancelled.rolled_back { "missing" } else { "interrupted" };
                    cancelled.note
                }
                JobEvent::Done { outcome: Outcome::Layout { layout, .. } } => {
                    let failed = layout.repos.iter().filter(|repo| repo.setup_failure.is_some()).count();
                    status = if failed == 0 { "ready" } else { "failed" };
                    format!("{} repositories prepared. {failed} setup scripts failed.", layout.repos.len())
                }
            };
            // Keep the tail including the exit status, even on an unbounded line of output.
            let at = line.ceil_char_boundary(line.len().saturating_sub(8192));
            omitted |= at > 0;
            let line = ade_core::log::redact(&line[at..]);
            bytes += line.len();
            lines.push_back(line);
            while lines.len() > 500 || bytes > 128 * 1024 {
                bytes -= lines.pop_front().unwrap().len();
                omitted = true;
            }
        }
        if omitted {
            lines.push_front("Earlier setup output omitted.".to_owned());
        }
        let mut message = lines.back().cloned().unwrap_or_else(|| "Worktree setup was interrupted.".into());
        let saved = (|| -> Result<(), String> {
            let mut store = handle.state::<Mutex<Store>>().inner().lock().unwrap();
            let mut meta = store.session(&session).ok_or("The session was closed during setup.")?;
            meta.worktree_setup = lines.into();
            meta.extra.insert("setup_status".into(), json!(status));
            store.save_session(meta)
        })();
        if let Err(error) = saved {
            message = format!("Cannot save setup output: {error}. Your worktree has not been removed.");
            status = "interrupted";
        }
        let refused = setup_refusal(Some(status));
        let event = if let Some(error) = &refused { Event::Error { text: error.clone() } } else { Event::Notice { text: message } };
        sessions.setup_steps.lock().unwrap().remove(&session);
        *live.refused.lock().unwrap() = refused;
        let _ = live.events.send_blocking(event);
        if gate.is_some() {
            *live.starting.lock().unwrap() = None;
        }
        drop(gate);
    });
    Ok(id)
}

const SETUP_FAILED: &str = "Setup failed. Your draft is unchanged. Review the log and continue when the worktree is ready.";

fn setup_refusal(status: Option<&str>) -> Option<String> {
    match status {
        Some("failed") => Some(SETUP_FAILED.into()),
        Some("preparing" | "interrupted") => Some("Worktree setup was interrupted. Check the files before continuing. Your draft is unchanged.".into()),
        Some("missing") => Some("The worktree was not created. Your draft is unchanged. Check the log and create a new worktree.".into()),
        _ => None,
    }
}

fn verify_setup_folder(root: &Path, meta: &SessionMeta) -> Result<(), String> {
    let project = Path::new(&meta.project);
    let cwd = Path::new(&meta.cwd);
    let valid = if meta.extra.get("setup_layout").and_then(Value::as_bool) == Some(true) {
        workspace::managed_worktree_folder(root, project, cwd)
            && cwd.file_name() == Some(meta.id.as_ref())
            && cwd.symlink_metadata().is_ok_and(|info| info.is_dir())
            && meta.extra.get("setup_status").and_then(Value::as_str) == Some("failed")
    } else {
        let repo = workspace::repo_of(project)?;
        workspace::managed_worktree_folder(root, &repo, cwd) && cwd.file_name() == Some(meta.id.as_ref()) && workspace::repo_of(cwd)? == repo
    };
    if !valid {
        return Err("The original worktree is unavailable. Restore it and try again. Your draft is unchanged.".into());
    }
    Ok(())
}

/// A failed bootstrap script must not trigger the pending prompt without a fresh decision.
#[tauri::command]
pub fn continue_after_setup(store: State<Mutex<Store>>, sessions: State<Sessions>, id: String) -> Result<(), String> {
    let mut store = store.lock().unwrap();
    let mut meta = store.session(&id).ok_or("This session is closed.")?;
    let status = meta.extra.get("setup_status").and_then(Value::as_str);
    if !matches!(status, Some("failed" | "preparing" | "interrupted")) {
        return Err("There is no interrupted setup for this worktree.".into());
    }
    let failed = status == Some("failed");
    let live = sessions.live.lock().unwrap().get(&id).cloned();
    // Once a failed setup has left its refusal, whatever is starting is the agent being warmed for its pickers.
    let warming = |live: &Live| failed && live.refused.lock().unwrap().as_deref() == Some(SETUP_FAILED);
    if live.as_ref().is_some_and(|live| live.starting.lock().unwrap().is_some() && !warming(live)) {
        return Err("Wait for setup to finish before continuing.".into());
    }
    verify_setup_folder(&store.root, &meta)?;
    meta.extra.insert("setup_status".into(), json!("continued"));
    store.save_session(meta)?;
    if let Some(live) = live {
        *live.refused.lock().unwrap() = None;
    }
    Ok(())
}

/// The agent the user allowed to start in this session's pull request, by its command. Another agent is asked about anew.
const PULL_REQUEST_AGENT: &str = "pull_request_agent";

/// Lets the session's agent start in its pull request's worktree, where the request's files may choose what it starts.
#[tauri::command]
pub fn allow_pull_request_agent(store: State<Mutex<Store>>, id: String) -> Result<(), String> {
    let mut store = store.lock().unwrap();
    let mut meta = store.session(&id).ok_or("This session is closed.")?;
    meta.extra.insert(PULL_REQUEST_AGENT.into(), json!(command_of(&meta)));
    store.save_session(meta)
}

/// What the user allowed `source`'s agent goes for `copy`, a session beside it.
pub(crate) fn allow_as(source: &SessionMeta, copy: &mut SessionMeta) {
    if let Some(allowed) = source.extra.get(PULL_REQUEST_AGENT) {
        copy.extra.insert(PULL_REQUEST_AGENT.into(), allowed.clone());
    }
}

pub(crate) fn require_unarchived(meta: &SessionMeta) -> Result<(), String> {
    if meta.archived {
        return Err("This session is archived and read-only. Unarchive it to continue.".into());
    }
    Ok(())
}

fn suggestions_enabled(store: &Store, meta: &SessionMeta) -> bool {
    !meta.private && !meta.archived && meta.parent.is_empty() && !meta.coordinator && store.settings(None).prompt_suggestions_enabled
}

fn eligible_suggestion(text: &str) -> bool {
    let lower = text.to_lowercase();
    text.len() <= 1024
        && text.chars().any(char::is_alphanumeric)
        && !text.chars().any(char::is_control)
        && !text.starts_with(['/', '!'])
        && !lower.starts_with("delegated task")
        && !lower.starts_with("update on pull request #")
        && !lower.starts_with("[t3 code:")
        && text == ade_core::log::redact(text)
}

/// False means the window still owns this follow-up and can queue it.
/// A transport error has an uncertain outcome and must never be auto-retried.
#[tauri::command]
pub async fn claude_steer(app: AppHandle, id: String, text: String) -> Result<bool, String> {
    if text.trim().is_empty() || text.trim_start().starts_with('/') || text.len() > 1024 * 1024 {
        return Ok(false);
    }
    let (meta, launch, live) = prepare(&app, &id)?;
    let bridge = launch.kiro || meta.command.get(1).is_some_and(|s| matches!(Path::new(s).file_name().and_then(|n| n.to_str()), Some("ade-grok.mjs" | "ade-opencode.mjs")));
    if (!bridge && launch.claude_idle_compaction.is_none()) || meta.coordinator {
        return Ok(false);
    }
    let adapter = live.agent.lock().unwrap().clone();
    let Some(Agent::Acp(acp)) = adapter.as_deref() else { return Ok(false) };
    let active = || live.cancel.lock().unwrap().as_ref().filter(|turn| turn.stop.is_empty() && !turn.stop.is_closed()).map(|turn| turn.id.clone());
    let Some(turn) = active() else { return Ok(false) };
    if bridge {
        if live.events.is_closed() || !live.state.lock().unwrap().turn.requests().is_empty() {
            return Ok(false);
        }
        if !acp.steer_provider(&text).await? {
            return Ok(false);
        }
        let _ = live.events.send(Event::User { text, attachments: Vec::new() }).await;
        return Ok(true);
    }
    let Some(target) = acp.steer_target() else { return Ok(false) };
    if let Some(wait) = Duration::from_secs(3).checked_sub(target.1.elapsed()) {
        tauri::async_runtime::spawn_blocking(move || std::thread::sleep(wait)).await.map_err(|_| "The steering delay was interrupted.")?;
    }
    if live.events.is_closed() || active().as_ref() != Some(&turn) || !live.state.lock().unwrap().turn.requests().is_empty() {
        return Ok(false);
    }
    if !acp.steer_after(target, &text).await? {
        return Ok(false);
    }
    let _ = live.events.send(Event::User { text, attachments: Vec::new() }).await;
    Ok(true)
}

struct NativeGoal {
    objective: Option<String>,
}

/// A local composer request only. Peers, tools and queued recovery never enter native goal mode.
#[tauri::command]
pub async fn codex_goal(app: AppHandle, id: String, action: String, objective: String) -> Result<String, String> {
    let (meta, launch, live) = prepare(&app, &id)?;
    if !agents::speaks_codex(&meta.command) || agents::attaches(&meta.command) || meta.coordinator {
        return Err("Goals require a local Codex thread.".into());
    }
    let adapter = agent(&live, &meta, &launch).await?;
    let Agent::Codex(codex) = adapter.as_ref() else {
        return Err("The session is no longer using Codex.".into());
    };
    let active = live.cancel.lock().unwrap().as_ref().map(|turn| (turn.id.clone(), turn.goal));
    let check = match action.as_str() {
        "set" => "check_set",
        "resume" => "check_resume",
        "check_set" | "check_resume" | "status" | "pause" | "clear" => action.as_str(),
        _ => return Err("Unknown goal action.".into()),
    };
    let result = codex.goal_control(check, &objective).await?;
    if matches!(action.as_str(), "set" | "resume") {
        let objective = (action == "set").then_some(objective);
        let text = format!("/goal {}", objective.as_deref().unwrap_or("resume"));
        return send(app, id, text, Vec::new(), Sender { goal: Some(NativeGoal { objective }), ..Sender::default() }).await;
    }
    if let Some((id, goal)) = active
        && matches!(action.as_str(), "clear" | "pause")
        && goal
        && live.cancel.lock().unwrap().as_ref().is_some_and(|turn| turn.id == id)
    {
        cancel_local(&live)?;
    }
    Ok(result)
}

/// Only the local, active Codex thread may upload its own feedback. Do not
/// create a new conversation, persist the reason or include it in diagnostics.
#[tauri::command]
pub async fn codex_upload_feedback(app: AppHandle, id: String, reason: String, confirmed: bool) -> Result<String, String> {
    if !confirmed || reason.len() > 4096 || ade_core::log::redact(&reason) != reason {
        return Err("Confirm sending this thread and Codex logs to OpenAI. Keep the description under 4 KiB and remove credentials.".into());
    }
    let adapter = {
        let store = app.state::<Mutex<Store>>().inner().lock().unwrap();
        let meta = store.session(&id).ok_or("Session not found.")?;
        require_unarchived(&meta)?;
        if meta.private || store.running().contains(&id) || !agents::speaks_codex(&command_of(&meta)) {
            return Err("Finish the turn in a local Codex session before sending feedback.".into());
        }
        let sessions = app.state::<Sessions>();
        let live = sessions.live.lock().unwrap().get(&id).cloned().ok_or("Open the Codex thread before sending feedback.")?;
        live.agent.lock().unwrap().clone().ok_or("Open the Codex thread before sending feedback.")?
    };
    let Agent::Codex(codex) = adapter.as_ref() else { return Err("Feedback to OpenAI requires a local Codex thread.".into()) };
    codex.upload_feedback(&reason).await
}

/// The agent of session `id` as it runs now, for an app shown in its thread; none is started for one.
pub(crate) fn running_agent(app: &AppHandle, id: &str) -> Result<Arc<Agent>, String> {
    let live = app.state::<Sessions>().live.lock().unwrap().get(id).cloned();
    live.and_then(|live| live.agent.lock().unwrap().clone()).ok_or_else(|| "The app's thread is not running. Send a message in this thread to use the app again.".into())
}

/// Whether the agent of session `id` still listens to the app of call `call`; an error says why not.
pub(crate) fn app_heard(app: &AppHandle, id: &str, call: &str) -> Result<(), String> {
    let live = app.state::<Sessions>().live.lock().unwrap().get(id).cloned().ok_or("The app's thread is not running. Send a message in this thread to use the app again.")?;
    live.state.lock().unwrap().app_heard(call)
}

/// A prediction is ephemeral. It can only come from the already running adapter, once per turn.
/// This command never invokes a tool or starts a conversation.
#[tauri::command]
pub async fn prompt_suggestion(app: AppHandle, id: String) -> Option<String> {
    let store = app.state::<Mutex<Store>>();
    let sessions = app.state::<Sessions>();
    let enabled = || {
        let store = store.lock().unwrap();
        !store.running().contains(&id) && store.session(&id).is_some_and(|meta| suggestions_enabled(&store, &meta))
    };
    if !enabled() {
        return None;
    }
    let live = sessions.live.lock().unwrap().get(&id)?.clone();
    let agent = live.agent.lock().unwrap().clone()?;
    let text = match &*agent {
        Agent::Codex(codex) => codex.prompt_suggestion().await?,
        Agent::Attach(session) => session.prompt_suggestion().await?,
        Agent::Acp(acp) => {
            let receiver = acp.take_suggestion()?;
            tauri::async_runtime::spawn_blocking(move || receiver.recv_timeout(std::time::Duration::from_secs(12)).ok()).await.ok()??
        }
        _ => return None,
    };
    let text = text.trim();
    if !enabled() || !eligible_suggestion(text) || !live.agent.lock().unwrap().as_ref().is_some_and(|current| Arc::ptr_eq(current, &agent)) {
        return None;
    }
    Some(text.to_owned())
}

#[test]
fn predicted_text_cannot_arm_a_command_or_echo_automatic_messages() {
    for text in ["…", "!echo test", "/clear", "Delegated task finished", "Update on pull request #1", "first\nsecond"] {
        assert!(!eligible_suggestion(text));
    }
    assert!(eligible_suggestion("Pokaż zmiany w projekcie"));
}

/// Sends a text prompt to session `id`, starting or resuming its agent, and resolves with the stop reason when the turn
/// ends. Refused while a turn runs.
#[tauri::command]
pub async fn send_prompt(app: AppHandle, id: String, text: String, attachments: Vec<String>) -> Result<String, String> {
    send_as(app, id, text, attachments, None).await
}

/// `send_prompt` for the scheduled run `run`: not sent once the run ended.
pub(crate) async fn send_run(app: AppHandle, id: String, text: String, run: String) -> Result<String, String> {
    send(app, id, text, Vec::new(), Sender { run, ..Sender::default() }).await
}

/// `send_prompt` for the user, or for the bot `author`: what a bot writes brings along only the sessions that bot may
/// read, and the prompt of a job is not sent once the job ended.
pub(crate) async fn send_as(app: AppHandle, id: String, text: String, attachments: Vec<String>, author: Option<crate::bots::Author>) -> Result<String, String> {
    send(app, id, text, attachments, Sender { author, ..Sender::default() }).await
}

async fn send_from(app: AppHandle, id: String, text: String, attachments: Vec<String>, peer: Option<Arc<Live>>) -> Result<String, String> {
    send(app, id, text, attachments, Sender { peer, ..Sender::default() }).await
}

pub(crate) async fn retry_limit(app: AppHandle, id: String, ticket: String) -> Result<String, String> {
    send(app, id, String::new(), Vec::new(), Sender { ticket: Some(ticket), ..Sender::default() }).await
}

async fn send(app: AppHandle, id: String, mut text: String, mut attachments: Vec<String>, sender: Sender) -> Result<String, String> {
    let Sender { peer, ticket, goal, author, run } = sender;
    if peer.is_none() && ticket.is_none() {
        place_first_prompt(&app, &id, &attachments).await?;
    }
    let (cancel, stopped) = async_channel::bounded(1);
    let (meta, launch, live, cap, mentions, brief, local, instructions) = {
        let mut store = app.state::<Mutex<Store>>().inner().lock().unwrap();
        let meta = store.session(&id).ok_or_else(|| format!("no session {id}"))?;
        require_unarchived(&meta)?;
        require_cloned(&store.root, meta.project())?;
        crate::providers::require_enabled(&store, &command_of(&meta), meta.project())?;
        if store.running().contains(&id) {
            return Err("A turn is running. Your draft is unchanged.".into());
        }
        let sessions = app.state::<Sessions>();
        let meta = crate::providers::follow_codex_login(&mut store, &sessions, meta)?;
        if let Some(ticket) = &ticket {
            let retry = crate::providers::recovery::claim(&store, &sessions, &meta, ticket)?;
            text = retry.text;
            attachments = retry.attachments;
        }
        if !meta.private {
            validate_attachments(&store, &attachments)?;
        }
        let live = live(&app, &store, &id)?;
        if let Some(expected) = &peer {
            peers::require_target(&meta)?;
            if !Arc::ptr_eq(&live, expected) {
                return Err("The receiving session has changed.".into());
            }
        }
        let instructions = peers::instructions(&store, &meta)?;
        let (command, launch) = launch_for_session(&app, &store, &meta, &live)?;
        let cap = store.settings(Some(meta.project())).handoff_budget();
        if goal.is_some() && (!agents::speaks_codex(&command) || agents::attaches(&command) || meta.coordinator) {
            return Err("The goal target has changed.".into());
        }
        {
            let mut active = live.cancel.lock().unwrap();
            if active.is_some() {
                return Err("The previous message is still being sent. Your draft is unchanged.".into());
            }
            let work = author.as_ref().and_then(|author| author.job.clone()).unwrap_or_else(|| run.clone());
            *active = Some(ActiveTurn { id: new_id(), stop: cancel, goal: goal.is_some(), work });
            live.halted.store(false, std::sync::atomic::Ordering::SeqCst);
        }
        // A cancel either ended the job or the run before this look, or comes after it and finds the channel above.
        let ended = || (!run.is_empty() && app.state::<crate::automations::Automations>().run_ended(&run)).then(|| "The run ended before its message was sent.".to_string());
        if let Some(error) = author.as_ref().and_then(|author| author.refused(&store.root, &meta.bot)).or_else(ended) {
            live.cancel.lock().unwrap().take();
            return Err(error);
        }
        if ticket.is_none() {
            sessions.recovery.cancel(&id);
        }
        // Waiting for a cold ACP handshake counts as work, even before we know it is safe to
        // send the prompt. A session server alone decides when a shared turn starts and ends.
        let local = !agents::attaches(&command);
        if local {
            store.set_running(&id, true);
        }
        let mentions = if peer.is_some() || meta.private || !(text.contains("ade://session/") || text.contains("@thread:")) {
            Vec::new()
        } else {
            let known = author.as_ref().map(|author| author.known(&store.root));
            let may = |other: &SessionMeta| author.as_ref().zip(known.as_ref()).is_none_or(|(author, bots)| author.reads(bots, other));
            crate::branches::mention_blocks(&store, &app.state::<Sessions>(), &id, &text, may)
        };
        let brief = crate::bots::brief(&store.root, &meta);
        (SessionMeta { command, ..meta }, launch, live, cap, mentions, brief, local, instructions)
    };
    if local {
        let _ = app.emit("session-progress", &id);
    }
    // Only fixed labels leave the adapter boundary. An arbitrary failure or stop
    // reason can contain a path or a prompt, even after secret redaction.
    let mut trace = (!meta.private).then(|| app.state::<crate::diagnostics::Diagnostics>().span("session.prompt"));
    if let Some(span) = &mut trace {
        span.attr("adapter", if local { "local" } else { "serve" });
    }
    let result = async {
        // The Antigravity transport chooses inline media only after initialize. Keep a
        // path-only fallback for automatic retries, which may open a different runtime.
        let media = launch.antigravity_auth.is_some() && !meta.private && !attachments.is_empty();
        let mut blocks = if meta.private {
            let mut blocks = prompt_blocks(&text, &[]);
            blocks.extend(app.state::<Sessions>().uploads.blocks(&id, &attachments)?);
            blocks
        } else if media {
            antigravity::linked_prompt(&text, &attachments)?
        } else {
            let audio = local && live.state.lock().unwrap().options.iter().any(|o| o.category == "model" && o.choices.iter().any(|m| m.value == o.current && m.audio_input == Some(true)));
            ade_core::prompt::prompt_with_audio(&text, &attachments, audio)
        };
        if let Some(run) = &goal {
            blocks[0]["text"] = Value::String(match &run.objective {
                Some(objective) => format!("The thread goal is already set. Work on this objective now without creating another goal: {objective}"),
                None => "Resume work on this thread's existing goal.".to_string(),
            });
        }
        // The CLI expects all history before the prompt and all resources after it.
        let (context, snapshots): (Vec<_>, Vec<_>) = mentions.into_iter().partition(|block| block["type"] == "text");
        blocks.splice(..0, context);
        let snapshots_len = snapshots.len();
        blocks.extend(snapshots);
        if let Some(instructions) = instructions {
            blocks.insert(0, instructions);
        }
        // Part of the prompt a fresh agent session gets again after an overflow, and counted against its window.
        if let Some((text, _)) = &brief {
            blocks.insert(0, json!({"type": "text", "text": text,"_meta":{"adeContext":true}}));
        }
        let (before, window, has_prompt, wake_through) = {
            let state = live.state.lock().unwrap();
            (state.next_seq, state.window_size, state.has_prompt, state.wake_notes.prepend(&mut blocks))
        };
        let portable = local && !meta.private && meta.command.first().is_none_or(|s| s != "terminal");
        let budget = if portable || meta.handoff { portable::capacity(&blocks, window, cap)? } else { 0 };
        let retry = goal.is_none() && portable && peer.is_none() && !meta.coordinator && has_prompt;
        let next = retry.then(|| blocks.clone());
        if meta.handoff {
            portable::prepend(&mut blocks, portable::prefix(&app, &id, before, budget)?);
        }
        let agent = {
            let mut opening = trace.as_ref().map(|span| span.child("session.agent"));
            let opened = agent(&live, &meta, &launch).await;
            if let Some(span) = &mut opening
                && opened.is_err()
            {
                span.fail("Agent unavailable");
            }
            opened?
        };
        if media && let Agent::Acp(acp) = &*agent {
            // The input stays before any mention snapshots. Keep the optional
            // history, instructions and shared thread context intact.
            let offset = blocks.len() - snapshots_len - attachments.len();
            blocks.splice(offset..offset + attachments.len(), antigravity::attachments(&attachments, acp.prompt_capabilities())?);
        }
        // ACP enqueues the initial Config before returning from startup. The
        // recorder may still be applying it when the first prompt of a crew or a subagent arrives, whose mode is checked
        // below.
        if (peer.is_some() && meta.extra.contains_key("crew_task")) || children::delegated(&meta) {
            until_shown(&live, |state| !state.options.is_empty()).await?;
        }
        // A session server that has just started still loads its models. One without any refuses the prompt itself.
        if matches!(&*agent, Agent::Attach(attach) if attach.names_options()) {
            until_shown_for(&live, Duration::from_secs(8), |state| state.options.iter().any(|option| option.category == "model")).await?;
        }
        let cancelled = stopped.try_recv().is_ok();
        live.state.lock().unwrap().check_mode()?;
        if children::delegated(&meta) {
            let store = app.state::<Mutex<Store>>().inner().lock().unwrap();
            let mode = live.state.lock().unwrap().options.iter().find(|o| o.category == "mode").map(|o| o.current.clone()).unwrap_or_default();
            children::check_access(&app, &store, &meta, &mode)?;
        }
        if matches!(&*agent, Agent::Attach(_)) {
            if cancelled {
                return Err("Sending was cancelled. Your draft is unchanged.".to_string());
            }
            // The server emits User, TurnStart, errors and TurnEnd for every client. In particular a
            // rejected prompt must never appear in the conversation or retire the user's draft.
            let (reason, _) = prompt_until_stopped(&agent, blocks, stopped).await?;
            live.state.lock().unwrap().wake_notes.delivered(wake_through);
            return Ok(reason);
        }
        if live.events.is_closed() {
            return Err("The active agent changed. Check the session and send the draft again.".into());
        }
        let events = &live.events;
        // Peer messages are never answers to a gate, even when they arrive first.
        if meta.coordinator && peer.is_none() && live.state.lock().unwrap().turn.gate().is_some() {
            let _ = events.send(Event::Decided).await;
        }
        if !cancelled {
            live.state.lock().unwrap().wake_notes.delivered(wake_through);
        }
        let _ = events.send(Event::User { text, attachments: std::mem::take(&mut attachments) }).await;
        let _ = events.send(Event::TurnStart).await;
        let force_stop = stopped.clone();
        let mut outcome = if cancelled { Ok(("cancelled".to_string(), None)) } else { prompt_with_goal(&agent, blocks, stopped.clone(), goal).await };
        if let Err(message) = &outcome
            && portable::overflow(message)
        {
            if let Some(request) = next
                && portable::retryable(&agent)
                && stopped.is_empty()
                && !stopped.is_closed()
                && !live.events.is_closed()
            {
                outcome = async {
                    let history = portable::prefix(&app, &id, before, if meta.handoff { budget / 2 } else { budget })?;
                    portable::retry(&live, &meta, &launch, request, history, stopped).await
                }
                .await;
            } else if !has_prompt {
                outcome = Err(portable::TOO_LARGE.into());
            }
        }
        // The force-stop path closes this turn's channel. Preserve the intake and the log until the
        // ordinary recorder has drained the agent's stdout and appended the single terminal event.
        if force_stop.is_closed() {
            live.agent.lock().unwrap().take();
            outcome = Ok(("cancelled".to_string(), None));
        }
        let (stop_reason, tokens) = match outcome {
            Ok(ended) => {
                // A prompt that was cancelled before it was sent told the agent nothing.
                if let Some((_, mark)) = brief.filter(|_| !cancelled) {
                    crate::bots::briefed(&mut app.state::<Mutex<Store>>().lock().unwrap(), &id, mark);
                }
                ended
            }
            Err(error) => {
                live.agent.lock().unwrap().take();
                let _ = events.send(Event::Error { text: error }).await;
                ("error".into(), None)
            }
        };
        live.ends.sent();
        let _ = events.send(Event::TurnEnd { stop_reason: stop_reason.clone(), tokens }).await;
        Ok(stop_reason)
    }
    .await;
    if local {
        app.state::<Mutex<Store>>().lock().unwrap().set_running(&id, false);
        if result.is_err() {
            let _ = app.emit("session-progress", &id);
        }
    }
    if let Some(span) = &mut trace {
        match result.as_deref() {
            Ok("cancelled" | "canceled") => span.interrupt(),
            Ok("error") | Err(_) => span.fail("Turn failed"),
            _ => {}
        }
    }
    if meta.private && result.is_ok() {
        let store = app.state::<Mutex<Store>>().inner().lock().unwrap();
        let saved = store.session(&id);
        let draft = saved.as_ref().map_or(&[][..], |session| session.draft_attachments.as_slice());
        app.state::<Sessions>().uploads.sent(&id, &attachments, draft);
    }
    live.cancel.lock().unwrap().take();
    peers::resume(&app, &id, &live);
    result
}

/// Only a successful upload to the window's blob store may be passed on to an agent.
pub fn validate_attachments(store: &Store, paths: &[String]) -> Result<(), String> {
    if paths.is_empty() {
        return Ok(());
    }
    let error = "An attachment is missing or outside Agent storage. Your draft is unchanged. Attach the file again.";
    let root = ade_core::workspace::canonicalize(store.blobs()).map_err(|_| error)?;
    if paths.len() > 100 {
        return Err("Attach up to 100 files per message.".into());
    }
    let mut images = 0;
    for path in paths {
        let path = ade_core::workspace::canonicalize(path).map_err(|_| error)?;
        if !path.starts_with(&root) || !path.is_file() {
            return Err(error.into());
        }
        let size = path.metadata().map_err(|_| error)?.len();
        if ade_core::prompt::is_image(&path.to_string_lossy()) {
            images += size;
            if size > 10 << 20 || images > 80 << 20 {
                return Err("Images may take up to 10 MB each and 80 MB per message.".into());
            }
        } else if size > uploads::LOCAL_FILE_BYTES {
            return Err("Attach files up to 2 GB each.".into());
        }
    }
    Ok(())
}

/// Poll the prompt first so a stop never reaches the protocol before its prompt request.
async fn prompt_until_stopped(agent: &Agent, blocks: Vec<Value>, stopped: async_channel::Receiver<()>) -> Result<(String, Option<event::Tokens>), String> {
    prompt_with_goal(agent, blocks, stopped, None).await
}

async fn prompt_with_goal(agent: &Agent, blocks: Vec<Value>, stopped: async_channel::Receiver<()>, goal: Option<NativeGoal>) -> Result<(String, Option<event::Tokens>), String> {
    use std::future::{Future, poll_fn};
    use std::pin::pin;
    use std::task::Poll;
    let mut prompt = pin!(async {
        match (agent, goal) {
            (Agent::Codex(codex), Some(run)) => codex.goal_prompt(blocks, run.objective.as_deref()).await,
            (_, Some(_)) => Err("The goal target has changed.".into()),
            (_, None) => agent.prompt(blocks).await,
        }
    });
    let mut stop = pin!(stopped.recv());
    let completed = poll_fn(|cx| {
        if let Poll::Ready(result) = prompt.as_mut().poll(cx) {
            return Poll::Ready(Some(result));
        }
        stop.as_mut().poll(cx).map(|_| None)
    })
    .await;
    if let Some(result) = completed {
        return result;
    }
    if !stopped.is_closed() {
        agent.cancel()?;
    }
    // The provider may race Stop with a context failure. A cancelled request must never be resent.
    match prompt.await {
        Err(error) if portable::overflow(&error) => Ok(("cancelled".into(), None)),
        result => result,
    }
}

/// Starts session `id`'s agent before its first prompt, so the composer shows its pickers (mechanic 22).
#[tauri::command]
pub async fn warm_session(app: AppHandle, id: String) -> Result<(), String> {
    let (meta, launch, live) = prepare(&app, &id)?;
    let after_failure = meta.extra.get("setup_status").and_then(Value::as_str) == Some("failed");
    if after_failure {
        verify_setup_folder(&live.root, &meta)?;
    }
    start_or_get(&live, &meta, &launch, after_failure).await?;
    // A limited session's mode is set right after, by what its agent offers.
    if !live.state.lock().unwrap().max_mode.is_empty() {
        until_shown(&live, |state| !state.options.is_empty()).await?;
    }
    Ok(())
}

/// Attaches to the session server of session `id` and returns once this app knows what was said and asked there. A
/// thread no window opened since the app started reads as empty and idle until then, though its server may hold a turn
/// or a question open. With `start` a server is also started for a conversation that has none, as opening the thread
/// does; without it only one that runs is joined, which on another computer means one that has started there. Whether
/// the thread is attached now.
pub(crate) async fn join(app: AppHandle, id: String, start: bool) -> Result<bool, String> {
    if attached(&app, &id).is_none() {
        let (command, session) = {
            let store = app.state::<Mutex<Store>>().inner().lock().unwrap();
            let Some(meta) = store.session(&id).filter(|meta| !meta.private && !meta.archived) else { return Ok(false) };
            (launch_of(&store, &meta).0, meta.agent_session)
        };
        if !agents::attaches(&command) || session.is_empty() || !(start || agents::attach::serving(&command, &session)) {
            return Ok(false);
        }
        warm_session(app.clone(), id.clone()).await?;
    }
    caught_up(app, id).await
}

/// The live session `id` and its connection to its session server, while that is open.
fn attached(app: &AppHandle, id: &str) -> Option<(Arc<Live>, Arc<Agent>)> {
    let live = app.state::<Sessions>().live.lock().unwrap().get(id).cloned()?;
    let agent = live.agent.lock().unwrap().clone().filter(|agent| matches!(&**agent, Agent::Attach(attach) if !attach.closed()))?;
    Some((live, agent))
}

/// Waits until this app has all of the history the session server of session `id` sent it. False when it is attached
/// to none.
pub(crate) async fn caught_up(app: AppHandle, id: String) -> Result<bool, String> {
    let Some((live, agent)) = attached(&app, &id) else { return Ok(false) };
    if std::ptr::eq(live.joined.lock().unwrap().as_ptr(), Arc::as_ptr(&agent)) {
        return Ok(true);
    }
    tauri::async_runtime::spawn_blocking(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        let until = |ready: &dyn Fn() -> Result<bool, String>| {
            while !ready()? {
                if std::time::Instant::now() > deadline {
                    return Err("Agent could not read this thread's session yet. Try again in a moment.".to_string());
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Ok(())
        };
        until(&|| if let Agent::Attach(attach) = &*agent { attach.follows() } else { Ok(true) })?;
        // The recorder may still hold a part of the history. A record sent now comes after all of it.
        let next = live.state.lock().unwrap().next_seq;
        live.events.send_blocking(Event::Link { up: true }).map_err(|_| "The session closed.".to_string())?;
        let marked = |history: &Vec<Record>| {
            history.iter().rev().take_while(|record| record.seq >= next && !matches!(record.event, Event::Started { .. })).any(|record| matches!(record.event, Event::Link { up: true }))
        };
        until(&|| Ok(live.events.is_closed() || live.state.lock().unwrap().mirror.as_ref().is_none_or(marked)))?;
        *live.joined.lock().unwrap() = Arc::downgrade(&agent);
        Ok(true)
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Waits until the recorder has applied what `shown` looks for, three seconds at most: an agent's start and a change of
/// its options answer before the session knows them.
async fn until_shown(live: &Arc<Live>, shown: impl Fn(&SessionState) -> bool + Send + 'static) -> Result<(), String> {
    until_shown_for(live, Duration::from_secs(3), shown).await
}

async fn until_shown_for(live: &Arc<Live>, limit: Duration, shown: impl Fn(&SessionState) -> bool + Send + 'static) -> Result<(), String> {
    if shown(&live.state.lock().unwrap()) {
        return Ok(());
    }
    let live = live.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = live.state.lock().unwrap();
        drop(live.config_ready.wait_timeout_while(state, limit, |state| !shown(state)).unwrap());
    })
    .await
    .map_err(|error| error.to_string())
}

/// Sets the agent's picker `option` to `value`, starting the agent when it is not running.
#[tauri::command]
pub async fn set_option(app: AppHandle, id: String, option: ConfigOption, value: String, confirmed: Option<bool>) -> Result<(), String> {
    let (meta, launch, live) = prepare(&app, &id)?;
    let agent = agent(&live, &meta, &launch).await?;
    set_on(&app, &meta, &live, &agent, option, value, confirmed).await.map(|_| ())
}

/// `set_option` on the agent that runs in `live`, and on no later one of the session. The agent's pickers after it; none
/// when it named none.
async fn set_on(app: &AppHandle, meta: &SessionMeta, live: &Arc<Live>, agent: &Agent, option: ConfigOption, value: String, confirmed: Option<bool>) -> Result<Vec<ConfigOption>, String> {
    if live.events.is_closed() {
        return Err("The active agent changed. Check the session and choose again.".into());
    }
    let option = live.state.lock().unwrap().select_shown(&option, &value, confirmed.unwrap_or_default())?;
    if option.category == "mode" {
        let store = app.state::<Mutex<Store>>().inner().lock().unwrap();
        children::check_access(app, &store, meta, &value)?;
    }
    let options = agent.set_option(&option, &value).await?;
    // A mode set through session/set_mode answers with nothing, so the picker shows the choice from here.
    let options = if options.is_empty() && option.via_mode && !matches!(agent, Agent::Attach(_)) { event::with_mode(&live.state.lock().unwrap().options, &value) } else { options };
    if !options.is_empty() {
        let set = options.iter().find(|set| set.id == option.id).map(|set| set.current.clone());
        let _ = live.events.send(Event::Config { options: options.clone() }).await;
        // A prompt sent right after this answer is checked against a limit by what the recorder has applied.
        until_shown(live, move |state| state.options.iter().find(|known| known.id == option.id).map(|known| known.current.clone()) == set).await?;
    }
    Ok(options)
}

/// Whether the agent stayed in another permission mode than the `wanted` one it was asked for.
fn stayed(options: &[ConfigOption], wanted: &str) -> bool {
    options.iter().any(|option| option.category == "mode" && option.current != wanted)
}

/// Puts the session's picker of `category` on `value`, named as the agent names it. Nothing changes when it is there
/// already. The caller has the user's yes for a permission mode. The session must be `bot`'s: one that goes to another
/// meanwhile gets a new agent, which this does not reach.
pub(crate) async fn choose(app: AppHandle, id: String, bot: &str, category: &str, value: String) -> Result<(), String> {
    let (meta, launch, live) = prepare(&app, &id)?;
    if meta.bot != bot {
        return Err("The session was given away meanwhile.".into());
    }
    let agent = agent(&live, &meta, &launch).await?;
    let word = match category {
        "thought_level" => "thinking level",
        "mode" => "permission mode",
        other => other,
    };
    let mut shown = None;
    // A new model brings its own levels a moment after it was chosen.
    for _ in 0..20 {
        shown = live.state.lock().unwrap().options.iter().find(|option| option.category == category).cloned();
        if shown.as_ref().is_some_and(|option| option.choices.iter().any(|choice| choice.value == value)) {
            break;
        }
        tauri::async_runtime::spawn_blocking(|| std::thread::sleep(std::time::Duration::from_millis(100))).await.map_err(|error| error.to_string())?;
    }
    let shown = shown.ok_or_else(|| format!("The agent offers no choice of {word}. Clear the bot's {word}."))?;
    if shown.current == value {
        return Ok(());
    }
    let options = set_on(&app, &meta, &live, &agent, shown, value.clone(), Some(category == "mode")).await.map_err(|error| format!("The agent did not take the {word} {value}: {error}"))?;
    if category == "mode" && stayed(&options, &value) {
        return Err(format!("The agent did not take the {word} {value}: it stayed in another one."));
    }
    Ok(())
}

#[derive(Debug, serde::Deserialize, Serialize, specta::Type)]
pub struct SessionChoice {
    pub label: String,
    pub command: String,
    #[serde(default)]
    pub remove: Option<String>,
}

#[derive(Debug, serde::Deserialize, Serialize, specta::Type)]
pub struct PluginPanel {
    title: String,
    hint: String,
    plugin: String,
    rows: Vec<PanelRow>,
}

#[derive(Debug, serde::Deserialize, Serialize, specta::Type)]
struct PanelRow {
    label: String,
    detail: String,
    command: String,
}

impl PluginPanel {
    fn redact(&mut self) {
        use ade_core::log::redact;
        self.title = redact(&self.title);
        self.hint = redact(&self.hint);
        self.plugin = redact(&self.plugin);
        self.rows.retain_mut(|row| {
            row.label = redact(&row.label);
            row.detail = redact(&row.detail);
            // The plugin supplies labels and IDs. Only the server can mint an
            // opaque, connection-scoped selection, never an arbitrary command.
            let mut parts = row.command.split(' ');
            parts.next() == Some("/plugins")
                && parts.next() == Some("select")
                && parts.next().is_some_and(|ticket| ticket.parse::<u64>().is_ok())
                && parts.next().is_some_and(|slot| slot.parse::<usize>().is_ok())
                && parts.next().is_none()
        });
    }
}

/// A single-use capability, scoped to the adapter that opened the document.
/// There is deliberately no command to write to a path supplied by the page.
#[derive(Debug, serde::Deserialize, Serialize, specta::Type)]
pub struct MemoryDocument {
    pub ticket: u64,
    /// What the editor calls the document; absent from an older CLI, which opens memory documents only.
    #[serde(default)]
    pub title: Option<String>,
    pub path: String,
    pub content: String,
}

/// A read-only view of the attached CLI's checkout list. Paths belong to
/// that host and must never be treated as local file-open requests.
#[derive(Debug, serde::Deserialize, Serialize, specta::Type)]
pub struct SessionGit {
    pub checkouts: Vec<SessionGitCheckout>,
}

#[derive(Debug, serde::Deserialize, Serialize, specta::Type)]
pub struct SessionGitCheckout {
    pub path: String,
    pub repo: String,
    pub branch: String,
    pub linked: bool,
    pub files: Vec<SessionGitFile>,
}

#[derive(Debug, serde::Deserialize, Serialize, specta::Type)]
pub struct SessionGitFile {
    pub path: String,
    pub status: String,
    pub added: Option<u64>,
    pub removed: Option<u64>,
    pub command: Option<String>,
}

impl SessionGit {
    fn redact(&mut self) {
        use ade_core::log::redact;
        for checkout in &mut self.checkouts {
            let directory = redact(&checkout.path);
            checkout.repo = redact(&checkout.repo);
            checkout.branch = redact(&checkout.branch);
            for file in &mut checkout.files {
                let path = redact(&file.path);
                file.status = redact(&file.status);
                // Selecting a file can only ask the same server to re-check
                // the exact visible pair. Do not retain arbitrary commands.
                file.command = file
                    .command
                    .take()
                    .filter(|command| directory == checkout.path && path == file.path && *command == format!("/git diff {}", json!([directory, path])) && *command == redact(command));
                file.path = path;
            }
            checkout.path = directory;
        }
    }
}

/// Live workflow details belong only to the client that requested /workflows.
#[derive(Debug, serde::Deserialize, Serialize, specta::Type)]
pub struct SessionWorkflow {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub status: String,
    pub description: String,
    pub logs: Vec<String>,
    #[serde(rename = "resumeFromRunId")]
    pub resume_from_run_id: Option<String>,
    pub phases: Vec<SessionWorkflowPhase>,
}

#[derive(Debug, serde::Deserialize, Serialize, specta::Type)]
pub struct SessionWorkflowPhase {
    pub title: String,
    pub summary: String,
    pub steps: Vec<SessionWorkflowStep>,
}

#[derive(Debug, serde::Deserialize, Serialize, specta::Type)]
pub struct SessionWorkflowStep {
    pub label: String,
    pub summary: String,
    pub status: String,
    pub agent: Option<String>,
}

impl SessionWorkflow {
    fn redact(&mut self) {
        use ade_core::log::redact;
        self.id = redact(&self.id);
        self.name = redact(&self.name);
        self.summary = redact(&self.summary);
        self.status = redact(&self.status);
        self.description = redact(&self.description);
        self.logs.iter_mut().for_each(|line| *line = redact(line));
        self.resume_from_run_id = self.resume_from_run_id.take().filter(|id| *id == redact(id));
        for phase in &mut self.phases {
            phase.title = redact(&phase.title);
            phase.summary = redact(&phase.summary);
            for step in &mut phase.steps {
                step.label = redact(&step.label);
                step.summary = redact(&step.summary);
                step.status = redact(&step.status);
                step.agent = step.agent.take().filter(|id| *id == redact(id));
            }
        }
    }
}

#[derive(Debug, serde::Deserialize, Serialize, specta::Type)]
pub struct SessionTask {
    pub kind: String,
    pub id: String,
    pub summary: String,
}

#[derive(Debug, serde::Deserialize, Serialize, specta::Type)]
pub struct SessionModel {
    id: String,
    /// Empty from an older agent.
    #[serde(default)]
    provider: String,
    levels: Vec<String>,
    current: String,
    pinned: bool,
}

#[derive(Debug, Default, serde::Deserialize, Serialize, specta::Type)]
#[serde(default)]
pub struct SessionReply {
    pub text: String,
    pub choices: Vec<SessionChoice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_options: Option<Vec<SessionModel>>,
    pub copy: Option<String>,
    pub draft: Option<String>,
    pub started: bool,
    pub reloading: bool,
    pub panel: Option<PluginPanel>,
    pub document: Option<MemoryDocument>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub git: Option<SessionGit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workflows: Option<Vec<SessionWorkflow>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tasks: Option<Vec<SessionTask>>,
    pub session: Option<String>,
    /// Computed by this window, never accepted from a tool, plugin or remote command.
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub defer_clear: Option<bool>,
    pub cwd: Option<String>,
    pub host: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub moved: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scratch: Option<bool>,
    #[serde(rename = "maxMode", skip_serializing_if = "Option::is_none")]
    pub max_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detached: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branches: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved_sessions: Option<Vec<SavedSession>>,
}

/// What `/resume` adds to a row of `agent connect --sessions`.
#[derive(Debug, serde::Deserialize, Serialize, specta::Type)]
pub struct SavedSession {
    session: String,
    branch: String,
    /// The newest messages as role and first line, only in a preview.
    messages: Vec<(String, String)>,
}

impl SessionReply {
    fn redacted(mut self) -> Self {
        use ade_core::log::redact;
        self.text = redact(&self.text);
        if let Some(panel) = self.panel.as_mut() {
            panel.redact();
        }
        if let Some(git) = self.git.as_mut() {
            git.redact();
        }
        for saved in self.saved_sessions.iter_mut().flatten() {
            saved.messages.iter_mut().for_each(|(_, text)| *text = redact(text));
        }
        if let Some(runs) = self.workflows.as_mut() {
            runs.iter_mut().for_each(SessionWorkflow::redact);
        }
        if let Some(tasks) = self.tasks.as_mut() {
            tasks.retain_mut(|task| {
                task.summary = redact(&task.summary);
                matches!(task.kind.as_str(), "shell" | "agent" | "job" | "session")
                    && task.id == redact(&task.id)
                    && !task.id.is_empty()
                    // A session on another computer is `<computer>:<id>`.
                    && task.id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || (task.kind == "session" && matches!(b, b':' | b'.')))
            });
        }
        if self.document.as_ref().is_some_and(|doc| redact(&doc.content) != doc.content || redact(&doc.path) != doc.path) {
            self.document = None;
            self.text = "This document may contain credentials. It was left unchanged. Review it in your local editor.".into();
        }
        self.cwd = self.cwd.as_deref().map(redact);
        self.copy = self.copy.as_deref().map(redact);
        self.draft = self.draft.as_deref().map(redact);
        if let Some(models) = self.model_options.as_mut() {
            models.retain(|model| {
                model.id == redact(&model.id)
                    && model.levels.contains(&model.current)
                    && model.levels.iter().all(|level| !level.is_empty() && level.bytes().all(|c| c.is_ascii_lowercase()) && *level == redact(level))
            });
        }
        self.choices.retain_mut(|choice| {
            choice.label = redact(&choice.label);
            choice.remove = choice.remove.take().filter(|command| {
                let Some(remove) = command.strip_prefix("/worktree remove ") else { return false };
                let Some(target) = choice.command.strip_prefix("/worktree select ") else { return false };
                target == remove && target.split_once(' ').is_some_and(|(ticket, slot)| ticket.parse::<u64>().is_ok() && slot.parse::<usize>().is_ok())
            });
            choice.command == redact(&choice.command)
        });
        self
    }
}

#[derive(Debug, serde::Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum SessionAction {
    WorkspacePaths,
    Command,
    Queue,
    Steer,
    FollowUp,
    AlternateFollowUp,
    RecallFollowUps,
    /// Ctrl+Enter: the message and everything waiting reach the model at once.
    SendNow,
    /// Ctrl+B: the running foreground command or subagent goes on in the background.
    Background,
}

/// Only an attached, writable session on an upgraded host can authorize a move.
/// Recheck this on every command too, as the session can reconnect in between.
#[tauri::command]
pub async fn session_handoff_status(app: AppHandle, id: String, wait_for_idle: Option<bool>) -> Result<Option<bool>, String> {
    // Only the manual picker waits. An agent suggestion has its own confirmation ticket
    // and may be reviewed while the reply is streaming. Never queue a move or retry it.
    if wait_for_idle == Some(true) {
        let store = app.state::<Mutex<Store>>().inner().lock().unwrap();
        if store.running().contains(&id) || app.state::<Sessions>().live.lock().unwrap().get(&id).is_some_and(|live| live.state.lock().unwrap().turn.open) {
            return Ok(None);
        }
    }
    let (meta, launch, live) = prepare(&app, &id)?;
    if meta.private || agents::attach::private_command(&meta.command) {
        return Err("Private conversations cannot move between computers.".into());
    }
    if !agents::attaches(&meta.command) {
        return Err("Only a session hosted by Agent CLI can continue on another machine. Your conversation is unchanged.".into());
    }
    let adapter = agent(&live, &meta, &launch).await?;
    let Agent::Attach(attach) = &*adapter else { return Err("The session is using another adapter.".into()) };
    if live.events.is_closed() {
        return Err("The session changed. Reconnect and try again.".into());
    }
    Ok(Some(attach.supports_handoff()))
}

#[tauri::command]
pub async fn session_handoff(app: AppHandle, id: String, text: String, handoff: Option<HandoffOptions>) -> Result<SessionReply, String> {
    control(&app, &id, transfer::command(&text, handoff)?).await
}

/// Use a closed set of operations. The page cannot override protocol ids, limits, or session routing.
#[tauri::command]
pub async fn session_action(app: AppHandle, id: String, action: SessionAction, text: String) -> Result<SessionReply, String> {
    let method = match action {
        SessionAction::Command if text.trim_start().starts_with('/') => "command",
        SessionAction::Command => return Err("A session command starts with /.".into()),
        SessionAction::Queue => "queue",
        SessionAction::Steer => "steer",
        // An older host ignores followUp and still understands steer/queue.
        SessionAction::FollowUp => return control(&app, &id, json!({"method":"steer","followUp":"default","text":text})).await,
        SessionAction::AlternateFollowUp => return control(&app, &id, json!({"method":"queue","followUp":"alternate","text":text})).await,
        SessionAction::SendNow => "send_now",
        SessionAction::Background => return control(&app, &id, json!({"method":"background"})).await,
        SessionAction::RecallFollowUps => return control(&app, &id, json!({"method":"recall_follow_ups"})).await,
        SessionAction::WorkspacePaths if text.starts_with('@') || text.starts_with("/workspace add ") || text.starts_with("/workspace remove ") => "workspace_paths",
        SessionAction::WorkspacePaths => return Err("Choose a directory after /workspace add or /workspace remove.".into()),
    };
    control(&app, &id, json!({"method":method,"text":text})).await
}

/// Only the local composer reviews a shell escape. This is deliberately separate from
/// session_action, automation, mobile controls and slash commands suggested by plugins.
#[tauri::command]
pub async fn session_shell(app: AppHandle, id: String, text: Option<String>, ticket: Option<u64>) -> Result<Value, String> {
    let request = match (text, ticket) {
        (Some(text), None) if text.starts_with('!') && ade_core::log::redact(&text) == text => json!({"method":"shell_preview","text":text}),
        (None, Some(ticket)) => json!({"method":"shell_run","ticket":ticket}),
        _ => return Err("Review the command in the composer without including credentials.".into()),
    };
    const CLOSED: &str = "Reconnect to the local Agent CLI session and review the command again.";
    let live = app.state::<Sessions>().live.lock().unwrap().get(&id).cloned().ok_or(CLOSED)?;
    let adapter = live.agent.lock().unwrap().clone();
    let Some(Agent::Attach(attach)) = adapter.as_deref() else { return Err(CLOSED.into()) };
    let reply = attach.control(request).await.map_err(|error| ade_core::log::redact(&error))?;
    if live.events.is_closed() {
        return Err("The session closed. Check the original session before trying again.".into());
    }
    Ok(reply)
}

#[tauri::command]
pub async fn session_save_memory(app: AppHandle, id: String, ticket: u64, text: String) -> Result<String, String> {
    if ade_core::log::redact(&text) != text {
        return Err("The document may contain credentials. It was not saved.".into());
    }
    // Never start a new process to deliver a save meant for an old connection.
    let live = app.state::<Sessions>().live.lock().unwrap().get(&id).cloned().ok_or("The session is closed. Your changes are still in the editor.")?;
    let adapter = live.agent.lock().unwrap().clone();
    let Some(Agent::Attach(attach)) = adapter.as_deref() else { return Err("The original connection is closed. Your changes are still in the editor.".into()) };
    let reply = attach.control(json!({"method":"save_memory","ticket":ticket,"text":text})).await.map_err(|error| ade_core::log::redact(&error))?;
    reply["text"].as_str().filter(|s| !s.is_empty()).map(ade_core::log::redact).ok_or_else(|| "The server did not confirm the save. Check the original file.".into())
}

/// Route a file request to the same CLI and directory that populated the remote file tree.
pub(crate) async fn remote_files(app: &AppHandle, id: &str, cwd: &str, request: Value) -> Result<Value, String> {
    const CHANGED: &str = "The remote workspace changed. Refresh the file tree and try again.";
    let (meta, launch, live) = prepare(app, id)?;
    let host = agents::attach::host(&meta.command).ok_or(CHANGED)?;
    if !agents::attaches(&meta.command)
        || meta.remote_cwd() != Some(cwd)
        || request["cwd"] != cwd
        || request["method"] != "workspace_files"
        || !matches!(request["operation"].as_str(), Some("list" | "read" | "write"))
    {
        return Err(CHANGED.into());
    }
    let writing = request["operation"] == "write";
    let path = writing.then(|| request["path"].clone());
    if writing
        && (meta.private
            || request["text"].as_str().is_none()
            || request["path"].as_str().is_none_or(str::is_empty)
            || request["revision"].as_str().is_none_or(|r| r.len() != 64 || !r.bytes().all(|b| b.is_ascii_hexdigit())))
    {
        return Err("Cannot save this version. Check filesystem:write on the host and reload the original before saving your draft.".into());
    }
    // Queue before dispatch only. A lost acknowledgement must never replay a write.
    let _turn = live.file_requests.lock().await;
    let store = app.state::<Mutex<Store>>();
    let current = store.lock().unwrap().session(id).ok_or(CHANGED)?;
    if live.events.is_closed()
        || agents::attach::host(&current.command) != Some(host)
        || current.remote_cwd() != Some(cwd)
        || current.agent_session != meta.agent_session
        || (writing && current.private)
    {
        return Err(CHANGED.into());
    }
    let adapter = agent(&live, &meta, &launch).await?;
    let Agent::Attach(attach) = &*adapter else { return Err(CHANGED.into()) };
    let mut reply = attach.control(request).await.map_err(|error| ade_core::log::redact(&error))?;
    let current = store.lock().unwrap().session(id).ok_or(CHANGED)?;
    if live.events.is_closed()
        || agents::attach::host(&current.command) != Some(host)
        || current.remote_cwd() != Some(cwd)
        || reply["workspace_files"]["cwd"] != cwd
        || path.is_some_and(|path| reply["workspace_files"]["path"] != path)
    {
        return Err(CHANGED.into());
    }
    Ok(reply["workspace_files"].take())
}

pub async fn control(app: &AppHandle, id: &str, request: Value) -> Result<SessionReply, String> {
    let (meta, launch, live) = prepare(app, id)?;
    if !agents::attaches(&meta.command) {
        return Err("This action requires an Agent CLI session. Your conversation has not changed.".into());
    }
    let adapter = agent(&live, &meta, &launch).await?;
    let Agent::Attach(attach) = &*adapter else { return Err("The session is using another adapter.".into()) };
    let moving = request["method"] == "command" && request["text"].as_str().and_then(|text| text.split_whitespace().next()) == Some("/move");
    let fresh = previous::is_confirmation(&request);
    let defer_clear = request["method"] == "command" && request["text"].as_str().is_some_and(|line| line.trim() == "/clear") && !meta.private && attach.supports_previous();
    let value = attach.control(request).await.map_err(|error| ade_core::log::redact(&error))?;
    if live.events.is_closed() {
        return Err("The session changed while waiting for an answer. Check the original session.".into());
    }
    transfer::check_receipt(&value, moving)?;
    if fresh {
        app.state::<Sessions>().fresh.lock().unwrap().note(&meta, &value);
    }
    let mut reply: SessionReply = serde_json::from_value(value).map_err(|_| "Agent CLI returned an unreadable reply. Check the session before trying again.")?;
    reply.defer_clear = defer_clear.then_some(true);
    // A fork made on a remote server lives there. A move alone supplies a different destination.
    if reply.session.is_some() && reply.host.is_none() {
        reply.host = agents::attach::host(&meta.command).map(str::to_owned);
    }
    Ok(reply.redacted())
}

/// The session, its agent's command line under the settings in effect, and its live state.
fn prepare(app: &AppHandle, id: &str) -> Result<(SessionMeta, Launch, Arc<Live>), String> {
    let mut store = app.state::<Mutex<Store>>().inner().lock().unwrap();
    let meta = store.session(id).ok_or_else(|| format!("no session {id}"))?;
    require_unarchived(&meta)?;
    let meta = crate::providers::follow_codex_login(&mut store, &app.state::<Sessions>(), meta)?;
    crate::worktrees::mark_earlier_pull_request(&store, &meta);
    let live = live(app, &store, id)?;
    let (command, launch) = launch_for_session(app, &store, &meta, &live)?;
    Ok((SessionMeta { command, ..meta }, launch, live))
}

#[tauri::command]
pub fn codex_visual_approvals(store: State<Mutex<Store>>, project: String, revoke: Option<String>) -> Result<Vec<String>, String> {
    let store = store.lock().unwrap();
    if store.project(&project).is_none() && !store.sessions().iter().any(|session| !session.private && session.remote_host().is_none() && session.project() == project) {
        return Ok(vec![]);
    }
    agents::codex::visual::Policy::settings(&store.root, &project, revoke)
}

fn can_offer_codex_visual(store: &Store, meta: &SessionMeta, command: &[String]) -> bool {
    agents::known(&command_of(meta)).is_some_and(|known| known.name == "Codex")
        && agents::speaks_codex(command)
        && !agents::attaches(command)
        && !meta.private
        && !meta.archived
        && !meta.side
        && !meta.coordinator
        && meta.parent.is_empty()
        && meta.remote_host().is_none()
        && transfer::stored(meta).is_none()
        && !std::path::Path::new(meta.project()).starts_with(ade_core::workspace::scratch_root(&store.root))
        && !store.settings(None).hidden_projects.iter().any(|path| path == meta.project())
}

fn launch_for_session(app: &AppHandle, store: &Store, meta: &SessionMeta, live: &Live) -> Result<(Vec<String>, Launch), String> {
    let (command, mut launch) = launch_of(store, meta);
    if meta.remote_host().is_none() && !agents::attaches(&command) {
        use crate::tool_settings::provider_skills;
        match agents::known(&command_of(meta)).map(|k| k.name) {
            Some(name @ ("Codex" | "Claude Code")) => {
                launch.disabled_skills = provider_skills::disabled(store, meta.project())?;
                crate::tool_settings::mcp_switches::apply(store, &mut launch, name == "Codex")?;
                if !meta.private
                    && !meta.side
                    && !meta.archived
                    && !meta.coordinator
                    && meta.parent.is_empty()
                    && transfer::stored(meta).is_none()
                    && agents::known(&command).is_some_and(|known| known.name == name)
                {
                    crate::tool_settings::mcp_login::apply_native(store, meta.project(), &mut launch);
                }
            }
            Some("OpenCode") => provider_skills::opencode(&mut launch, &provider_skills::disabled(store, meta.project())?)?,
            _ => {}
        }
    }
    if agents::known(&command_of(meta)).is_some_and(|known| known.name == "Claude Code") && !agents::attaches(&command) && !agents::speaks_codex(&command) {
        (launch.claude_chrome, launch.detect_claude_chrome) = if meta.private { (Some(false), false) } else { crate::providers::profile::chrome(store, &meta.account) };
        // Without the shared browser an agent is not handed the user's Chrome either; only their own `--chrome` does that.
        launch.detect_claude_chrome &= crate::browser::automation::access(store, meta);
        let eligible = !meta.private && !meta.archived && meta.parent.is_empty() && !meta.coordinator && !meta.side;
        launch.claude_idle_compaction = Some(eligible && crate::providers::profile::compact_before_expiry(store, &meta.account));
        launch.claude_precompute = eligible && crate::providers::profile::precompute(store, &meta.account);
    }
    launch.prompt_suggestions =
        suggestions_enabled(store, meta) && command.iter().any(|arg| matches!(std::path::Path::new(arg).file_stem().and_then(|s| s.to_str()), Some("claude-agent-acp" | "claude-code-acp")));
    if can_offer_codex_visual(store, meta, &command) {
        launch.codex_visual = agents::codex::visual::Policy::new(&store.root, meta.project(), &meta.account);
    }
    if !meta.private
        && !meta.side
        && !meta.archived
        && !meta.coordinator
        && meta.parent.is_empty()
        && meta.remote_host().is_none()
        && transfer::stored(meta).is_none()
        && !agents::attaches(&command)
        && command == command_of(meta)
        && agents::known(&command).is_some_and(|known| known.name != "agent" && known.name != "agent serve")
    {
        crate::tool_settings::gateway::apply(store, &meta.cwd, &mut launch, agents::speaks_codex(&command));
    }
    let browser = crate::browser::automation::agent_mcp_server(app, store, meta);
    if agents::speaks_codex(&command) {
        launch.codex_mcp_gateways.extend(pull_requests::server(app, live, meta));
        launch.codex_mcp_gateways.extend(browser);
    } else if agents::attaches(&command) {
        // `agent serve` has no session/new to take servers from: it reads them where an ACP client's are left to it.
        launch.env.extend(browser.map(|server| ("AGENT_ACP_MCP_SERVERS".to_string(), serde_json::json!([server]).to_string())));
    } else {
        launch.mcp_servers.extend(browser);
    }
    // `agent serve` on this machine runs them for as long as this window stays attached.
    if agents::attaches(&command) && agents::attach::host(&command).is_none() {
        launch.mcp_servers.extend(pull_requests::server(app, live, meta));
    }
    // Only the ACP adapter on this machine consumes local stdio MCP servers.
    // Never pass a device capability to a remote relay or persist it in settings.
    if !agents::attaches(&command) && !agents::speaks_codex(&command) && !meta.private {
        launch.mcp_servers.extend(crate::visual_mcp::server());
        launch.mcp_servers.extend(pull_requests::server(app, live, meta));
        // A bot reaches the one device it was given through its own tools, and no other bot's.
        if !meta.bot.is_empty() {
            launch.mcp_servers.extend(crate::bots::agent_mcp_server(app, store, meta));
        } else if crate::features::phones() {
            launch.mcp_servers.extend(crate::devices::agent_mcp_server(app, &store.root, &meta.id));
        }
        launch.mcp_servers.extend(crate::linked_hosts::agent_mcp_server(app, store, meta));
    }
    if matches!(launch.antigravity_auth, Some(Ok(_)))
        && !meta.private
        && let Err(error) = crate::providers::antigravity_auth::context::configure(store, meta, &mut launch)
    {
        launch.antigravity_auth = Some(Err(error));
    }
    Ok((command, launch))
}

/// The command line of the session's agent under the settings in effect, and what else its start needs.
pub fn launch_of(store: &Store, meta: &SessionMeta) -> (Vec<String>, Launch) {
    let (command, mut launch) = configured_launch(store, meta);
    launch.for_pull_requests |= meta.extra.get(PULL_REQUEST_AGENT).is_some_and(|allowed| *allowed == json!(command_of(meta)));
    (command, launch)
}

fn configured_launch(store: &Store, meta: &SessionMeta) -> (Vec<String>, Launch) {
    let original = command_of(meta);
    let (mut command, mut launch) = agents::launch(&store.settings(Some(meta.project())), &original, Some(&meta.account), &store.accounts());
    if original.first().is_some_and(|p| p == "ade-acp-registry") || (agents::known(&original).is_none() && crate::providers::acp_login::custom(store, &original)) {
        let (_, mut local) = agents::launch(&store.settings(None), &original, None, &store.accounts());
        let bridge = crate::providers::acp_login::configure(store, &original, &mut local).and_then(|_| crate::providers::registry::resolve(store, &original)).unwrap_or_else(|e| {
            local.adapter_error = Some(e);
            Vec::new()
        });
        return (bridge, local);
    }
    if original == ["muse", "msp"] {
        let (mut native, mut local) = agents::launch(&store.settings(None), &original, None, &store.accounts());
        crate::providers::profile::apply(store, "Muse Code", "", &mut native, &mut local.env);
        let bridge = crate::providers::muse::launch(store, &native, &mut local, false).unwrap_or_else(|e| {
            local.adapter_error = Some(e);
            Vec::new()
        });
        return (bridge, local);
    }
    if original == ["fx", "acp"] {
        let (mut native, mut local) = agents::launch(&store.settings(None), &original, None, &store.accounts());
        crate::providers::profile::apply(store, "fx", "", &mut native, &mut local.env);
        if native.get(1..) != Some(&original[1..]) || native[0].is_empty() {
            local.adapter_error = Some("Choose the fx executable in Providers.".into());
        }
        return (native, local);
    }
    if original == agents::KIRO {
        let (mut native, mut local) = agents::launch(&store.settings(None), &original, Some(&meta.account), &store.accounts());
        crate::providers::profile::apply(store, "Kiro", &meta.account, &mut native, &mut local.env);
        if native.get(1..) != Some(&original[1..]) || native[0].is_empty() {
            local.adapter_error = Some("Choose the Kiro V3 executable in Providers.".into());
        }
        if !meta.handoff
            && meta.agent_session.is_empty()
            && let Some(boundary) = meta.extra.get("kiro_fork").filter(|v| v.is_object())
        {
            local.kiro_fork = boundary["session"].as_str().zip(boundary["run"].as_str()).map(|(s, m)| (s.into(), m.into()));
        }
        return (native, local);
    }
    if original == ["pi", "--mode", "rpc"] {
        let (mut native, mut local) = agents::launch(&store.settings(None), &original, Some(&meta.account), &store.accounts());
        crate::providers::profile::apply(store, "Pi", &meta.account, &mut native, &mut local.env);
        local.env.retain(|(name, _)| !matches!(name.as_str(), "NODE_OPTIONS" | "NODE_PATH"));
        local.env.retain(|(name, _)| name != "ADE_PI_FORK");
        // A fork can resume only a checkpoint made by this device. No prompt text is passed.
        if !meta.handoff
            && meta.agent_session.is_empty()
            && let Some(fork) = meta.extra.get("pi_fork").filter(|v| v.is_object())
        {
            local.env.push(("ADE_PI_FORK".into(), fork.to_string()));
        }
        let bridge = crate::providers::pi::launch(store, &native).unwrap_or_else(|e| {
            local.adapter_error = Some(e);
            Vec::new()
        });
        return (bridge, local);
    }
    if original == ["opencode", "acp"] {
        let (_, mut local) = agents::launch(&store.settings(None), &original, None, &store.accounts());
        match crate::providers::opencode::launch(store, meta, &mut local) {
            Ok(Some(command)) => return (command, local),
            Err(error) => {
                local.adapter_error = Some(error);
                return (original, local);
            }
            Ok(None) => {}
        }
    }
    if original == crate::providers::grok::COMMAND {
        let (_, mut local) = agents::launch(&store.settings(None), &original, Some(&meta.account), &store.accounts());
        let mut command = crate::providers::grok::launch(store, &meta.account, &mut local).unwrap_or_else(|e| {
            local.adapter_error = Some(e);
            Vec::new()
        });
        if let Some(restore) = meta.extra.get("grok_restore")
            && !command.is_empty()
            && !meta.agent_session.is_empty()
            && restore["session"] == meta.agent_session
            && let Some(run) = restore["run"].as_str()
        {
            command.push(run.into());
        }
        return (command, local);
    }
    if original == ["agy", "acp"] {
        // Account references belong to the device. Never send them through a project override.
        (command, launch) = agents::launch(&store.settings(None), &original, Some(&meta.account), &store.accounts());
        crate::providers::antigravity::resolve(store, &mut command);
        crate::providers::antigravity_auth::apply(store, &meta.account, &mut command, &mut launch);
    }
    if agents::attaches(&original) && agents::attach::host(&original).is_none() {
        crate::providers::antigravity::offer(store, &mut launch.env);
        crate::providers::antigravity_auth::sync(store);
    }
    if let Some(known) = agents::known(&original) {
        crate::providers::profile::apply(store, known.name, &meta.account, &mut command, &mut launch.env);
        launch.codex_chatgpt = crate::providers::chatgpt::runs(store, meta);
    }
    if meta.private {
        agents::attach::require_private(&mut command);
    }
    (command, launch)
}

/// The user's Stop: cancels session `id`'s turn and ends its pull request watches, so nothing wakes it on its own.
/// With `replace` the turn only makes room for the user's next message, which is no Stop: the watches go on.
#[tauri::command]
pub fn cancel_turn(app: AppHandle, id: String, replace: Option<bool>) -> Result<(), String> {
    if replace != Some(true) {
        stop_watches(&app, &id);
    }
    end_turn(&app.state::<Sessions>(), &id)
}

/// Cancels session `id`'s turn; its open requests are answered as cancelled first, as ACP asks.
pub(crate) fn end_turn(sessions: &Sessions, id: &str) -> Result<(), String> {
    let children = cancel_children(sessions, id);
    let parent = cancel_one(sessions, id);
    parent.and(children)
}

/// Whether the user stopped the last turn of `id` and sent nothing since.
pub(crate) fn halted(sessions: &Sessions, id: &str) -> bool {
    sessions.live.lock().unwrap().get(id).is_some_and(|live| live.halted.load(std::sync::atomic::Ordering::SeqCst))
}

/// Ends the watches of a session the user stopped, and has its next prompt say so: the agent would wait for a wake
/// that no longer comes.
fn stop_watches(app: &AppHandle, id: &str) {
    // Before the watches go: a call of the stopped turn that is still on its way then starts none.
    if let Some(live) = app.state::<Sessions>().live.lock().unwrap().get(id) {
        live.halted.store(true, std::sync::atomic::Ordering::SeqCst);
    }
    let store = app.state::<Mutex<Store>>();
    let root = store.lock().unwrap().root.clone();
    let stopped = crate::forge::stop_watches(&root, id);
    if stopped.is_empty() {
        return;
    }
    let note = crate::forge::stopped_note(&stopped);
    if let Err(error) = command_wake::wake_up(app, &store.lock().unwrap(), id, "stop", note, ade_core::wake::Reaction::Context) {
        eprintln!("ade: could not note the stopped pull request watches: {error}");
    }
}

fn cancel_children(sessions: &Sessions, parent: &str) -> Result<(), String> {
    let ids: Vec<_> = sessions.live.lock().unwrap().iter().filter(|(id, live)| !parent.is_empty() && id.as_str() != parent && live.parent == parent).map(|(id, _)| id.clone()).collect();
    let mut result = Ok(());
    for id in ids {
        result = result.and(cancel_one(sessions, &id));
    }
    result
}

pub(crate) fn cancel_one(sessions: &Sessions, id: &str) -> Result<(), String> {
    sessions.recovery.cancel(id);
    let Some(live) = sessions.live.lock().unwrap().get(id).cloned() else { return Ok(()) };
    let adapter = live.agent.lock().unwrap().clone();
    if let Some(Agent::Attach(attach)) = adapter.as_deref() {
        // This may be a turn initiated from the terminal. The server resolves any open request.
        return attach.cancel();
    }
    cancel_local(&live)
}

fn cancel_local(live: &Live) -> Result<(), String> {
    let open = live.state.lock().unwrap().turn.requests().to_vec();
    for request in open {
        let (request, answer) = match request {
            Event::Permission { request, .. } => (request, json!({"outcome": {"outcome": "cancelled"}})),
            Event::Question { request, .. } => (request, json!({"action": "cancel"})),
            _ => continue,
        };
        answer_with(live, request, answer)?;
    }
    if let Some(cancel) = live.cancel.lock().unwrap().as_ref() {
        let _ = cancel.stop.try_send(());
    }
    Ok(())
}

#[cfg(any(test, target_os = "linux"))]
fn visible_for_pressure(meta: &SessionMeta, hidden: &[String]) -> bool {
    !meta.private && !meta.archived && !meta.side && meta.remote_host().is_none() && transfer::stored(meta).is_none() && !hidden.iter().any(|path| path == meta.project())
}

/// Only running local agents owned by the desktop may appear in the pressure notice.
/// PID stays inside the process. The confirmation still has to revalidate the turn.
#[cfg(target_os = "linux")]
pub(crate) fn pressure_agents(app: &AppHandle) -> Vec<(u32, String, String)> {
    pressure_roots(&app.state::<Sessions>(), &app.state::<Mutex<Store>>(), |agent| match agent {
        Agent::Acp(a) => Some(a.pid()),
        Agent::Codex(a) => Some(a.pid()),
        _ => None,
    })
}

#[cfg(any(test, target_os = "linux"))]
fn pressure_roots(sessions: &Sessions, store: &Mutex<Store>, pid: impl Fn(&Agent) -> Option<u32>) -> Vec<(u32, String, String)> {
    // Don't hold the session map or store while inspecting each running process.
    let mut live = sessions.live.lock().unwrap().clone();
    {
        let store = store.lock().unwrap();
        let hidden = store.settings(None).hidden_projects;
        live.retain(|id, _| store.session(id).is_some_and(|meta| visible_for_pressure(&meta, &hidden)));
    }
    live.into_iter()
        .filter_map(|(id, live)| {
            let (turn, agent) = {
                let active = live.cancel.lock().unwrap();
                let turn = active.as_ref().filter(|turn| !turn.stop.is_closed())?;
                let agent = live.agent.lock().unwrap().clone()?;
                (turn.id.clone(), agent)
            };
            Some((pid(&agent)?, id, turn))
        })
        .collect()
}

/// Only child processes owned by the desktop can be terminated. No PID or executable comes from the caller.
/// An attached CLI server can be shared with other clients and has its own guarded stop protocol.
#[tauri::command]
pub fn force_stop_turn(app: AppHandle, sessions: State<Sessions>, id: String, expected: Option<String>) -> Result<String, String> {
    let live = sessions.live.lock().unwrap().get(&id).cloned().ok_or("The session is not running.")?;
    if !live.state.lock().unwrap().turn.open {
        return Err("No active turn to stop.".into());
    }
    let active = live.cancel.lock().unwrap();
    let turn = active.as_ref().filter(|turn| !turn.stop.is_closed()).ok_or("This turn has already ended.")?;
    let agent = live.agent.lock().unwrap().clone().ok_or("The agent has already exited.")?;
    if !matches!(agent.as_ref(), Agent::Acp(_) | Agent::Codex(_)) {
        return Err("Only a local ACP or Codex process can be force stopped. This thread runs in a session server, which other windows may share: stop its turn instead.".into());
    }
    // A turn may finish and the next one start while the confirmation is open.
    let Some(expected) = expected else { return Ok(turn.id.clone()) };
    if expected != turn.id {
        return Err("The turn changed. The new turn is still running.".into());
    }
    turn.stop.close();
    let _reaper = match agent.as_ref() {
        Agent::Acp(acp) => acp.force_stop(),
        Agent::Codex(codex) => codex.close(),
        _ => unreachable!(),
    };
    drop(active);
    stop_watches(&app, &id);
    cancel_children(&sessions, &id)?;
    Ok(expected)
}

/// Live permission requests of this conversation's direct children, including those outside visible tabs.
#[tauri::command]
pub fn child_approvals(store: State<Mutex<Store>>, sessions: State<Sessions>, parent: String, include_own: Option<bool>) -> Vec<ChildApproval> {
    approvals::list(&store.lock().unwrap(), &sessions, &parent, include_own.unwrap_or_default())
}

/// Revalidate both ends and the generation under the store lock. Never let a stale parent card
/// approve a new turn with the same JSON-RPC id, or a request belonging to a sibling.
#[tauri::command]
pub async fn answer_child_approval(store: State<'_, Mutex<Store>>, sessions: State<'_, Sessions>, parent: String, child: String, token: String, option: String) -> Result<(), String> {
    let (live, agent, request, answer) = approvals::reserve(&store.lock().unwrap(), &sessions, &parent, &child, &token, option)?;
    if let Agent::Attach(attach) = &*agent
        && !app_approval::own(&request)
    {
        let result = attach.answer_confirmed(&request, answer).await;
        if result.is_err() {
            live.state.lock().unwrap().retry(&request);
        }
        return result;
    }
    send_reserved(&live, &agent, request, answer, None)
}

/// Only an explicit user submission may pair a Claude refusal with text. No queue, follow-up
/// turn, shell interpretation, or implicit fallback to the parent if a child disappeared.
#[tauri::command]
pub async fn reject_with_feedback(store: State<'_, Mutex<Store>>, sessions: State<'_, Sessions>, parent: String, child: String, token: String, text: String) -> Result<(), String> {
    let text = text.trim();
    if text.is_empty() || text.len() > 32_768 || text.starts_with(['/', '!']) {
        return Err("Enter a plain-text comment of up to 32 KiB.".into());
    }
    let (live, agent, request, answer) = approvals::reserve_feedback(&store.lock().unwrap(), &sessions, &parent, &child, &token)?;
    let Agent::Acp(acp) = &*agent else { unreachable!() };
    let delivered = acp.permission_feedback(&request, text).await;
    {
        let mut state = live.state.lock().unwrap();
        if live.events.is_closed() || state.approval_tokens.get(&request.to_string()) != Some(&token) {
            return Err("The approval changed. Check whether Claude received your feedback.".into());
        }
        if let Err(error) = delivered {
            state.retry(&request);
            return Err(error);
        }
    }
    send_reserved(&live, &agent, request, answer, None).map_err(|_| "Claude received the comment but did not confirm the denial. Check the original request.".to_string())?;
    let _ = live.events.send(Event::User { text: text.to_owned(), attachments: Vec::new() }).await;
    Ok(())
}

/// Cancels session `id`'s turn for the end of some work, unless this app sent the turn for something else: the user may
/// have started their own there. `mine`: whether a job or a run, or the user by an empty id, is that work.
pub(crate) fn cancel_work(sessions: State<Sessions>, id: &str, mine: impl Fn(&str) -> bool) -> Result<(), String> {
    let other = sessions.live.lock().unwrap().get(id).is_some_and(|live| live.cancel.lock().unwrap().as_ref().is_some_and(|turn| !mine(&turn.work)));
    if other { Ok(()) } else { end_turn(&sessions, id) }
}

/// Answers the permission request or question `request` of an `Event::Permission` or `Event::Question`.
#[tauri::command]
pub async fn answer(sessions: State<'_, Sessions>, id: String, request: Value, answer: Value) -> Result<(), String> {
    let live = sessions.live.lock().unwrap().get(&id).cloned().ok_or("The agent that asked has ended.")?;
    let adapter = live.agent.lock().unwrap().clone();
    // The session server knows nothing of what Agent itself asked in its session.
    if let Some(Agent::Attach(attach)) = adapter.as_deref().filter(|_| !app_approval::own(&request)) {
        live.state.lock().unwrap().start_answer(&request, &answer)?;
        let result = attach.answer_confirmed(&request, answer).await;
        if result.is_err() {
            live.state.lock().unwrap().retry(&request);
        }
        return result;
    }
    answer_with(&live, request, answer)
}

/// Shows or hides session `id` in a window: showing it reads it, and a turn that ends while shown is seen, not unread.
#[tauri::command]
pub fn show_thread(window: Window, store: State<Mutex<Store>>, sessions: State<Sessions>, id: String, shown: bool, view: Option<String>) -> Result<(), String> {
    let owner = (window.label().to_string(), view.unwrap_or_else(|| id.clone()));
    if !shown {
        if let Some(live) = sessions.live.lock().unwrap().get(&id) {
            *live.last_active.lock().unwrap() = std::time::Instant::now();
        }
        let mut views = sessions.shown.lock().unwrap();
        if views.get(&owner) == Some(&id) {
            views.remove(&owner);
        }
        return Ok(());
    }
    sessions.shown.lock().unwrap().insert(owner, id.clone());
    #[cfg(windows)]
    crate::notice::close(&id);
    let mut store = store.lock().unwrap();
    match store.session(&id) {
        Some(meta) if meta.unread => store.save_session(SessionMeta { unread: false, ..meta }),
        _ => Ok(()),
    }
}

/// Close only the generation belonging to this view. The recorder must see
/// cancellation answers and the end of the turn before its channel goes away.
fn close_local(app: &AppHandle, owner: &str, id: &str) -> Result<(), String> {
    let sessions = app.state::<Sessions>();
    let (live, adapter) = {
        let _store = app.state::<Mutex<Store>>().inner().lock().unwrap();
        let views = sessions.shown.lock().unwrap();
        if views.iter().any(|((window, _), shown)| shown == id && window != owner) {
            return Err("This session is still open in another window.".into());
        }
        let Some(live) = sessions.live.lock().unwrap().get(id).cloned() else {
            return Ok(());
        };
        let agent = live.agent.lock().unwrap().clone();
        let Some(agent) = agent.filter(|agent| matches!(agent.as_ref(), Agent::Acp(_) | Agent::Codex(_))) else {
            // Dropping an attached client must never cancel its shared session.
            sessions.forget(id);
            return Ok(());
        };
        *live.refused.lock().unwrap() = Some("The session is closing.".into());
        (live, agent)
    };
    let _ = cancel_local(&live);
    let waited = std::time::Instant::now();
    while live.cancel.lock().unwrap().is_some() && waited.elapsed() < Duration::from_secs(1) {
        std::thread::sleep(Duration::from_millis(10));
    }
    if let Some(active) = live.cancel.lock().unwrap().as_ref() {
        active.stop.close();
    }
    let _ = adapter.close().join();
    let drained = std::time::Instant::now();
    while (live.cancel.lock().unwrap().is_some() || live.state.lock().unwrap().turn.open) && drained.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(10));
    }
    let _store = app.state::<Mutex<Store>>().inner().lock().unwrap();
    let mut all = sessions.live.lock().unwrap();
    if all.get(id).is_some_and(|current| Arc::ptr_eq(current, &live)) {
        all.remove(id);
        live.events.close();
    }
    Ok(())
}

/// An explicit detach releases this view only. Other windows may still share the connection.
/// In particular a pending prompt must not hold its connection open or receive Cancel on drop.
#[tauri::command]
pub async fn close_session(window: Window, store: State<'_, Mutex<Store>>, sessions: State<'_, Sessions>, id: String, detach_view: Option<String>, stop_if_alone: Option<bool>) -> Result<(), String> {
    let stop = stop_if_alone.unwrap_or(false);
    let Some(view) = detach_view else {
        if stop {
            return Err("Select the active session before closing it.".into());
        }
        let owner = window.label().to_string();
        let app = window.app_handle().clone();
        return tauri::async_runtime::spawn_blocking(move || close_local(&app, &owner, &id)).await.map_err(|err| err.to_string())?;
    };
    let mut store = store.lock().unwrap();
    let owner = (window.label().to_string(), view);
    let mut views = sessions.shown.lock().unwrap();
    if views.get(&owner) != Some(&id) {
        return Err("The conversation changed. Select the session again to detach.".into());
    }
    if views.iter().any(|(key, shown)| *key != owner && shown == &id) {
        if stop {
            return Err("This session is open in another view. Use /detach to leave it running.".into());
        }
        views.remove(&owner);
        return Ok(());
    }
    let mut all = sessions.live.lock().unwrap();
    let live = all.get(&id).ok_or("This session is already disconnected. Reopen it from the sidebar.")?;
    let adapter = live.agent.lock().unwrap().clone();
    let Some(Agent::Attach(attach)) = adapter.as_deref() else {
        return Err("Only an attached Agent CLI session can be detached. The current agent was left running.".into());
    };
    let meta = store.session(&id).ok_or("Session no longer available.")?;
    if meta.agent_session.is_empty() {
        return Err("Agent is still connecting. Wait for the session to open and try again.".into());
    }
    if stop {
        if meta.remote_cwd().is_some() || agents::attach::host(&meta.command).is_some() {
            return Err("This is a remote session. Use /detach to leave it running.".into());
        }
        attach.stop_if_alone(&meta.agent_session)?;
    }
    *live.refused.lock().unwrap() = Some("This view was detached. Reconnect before sending a message.".into());
    live.events.close();
    all.remove(&id);
    views.remove(&owner);
    drop(all);
    drop(views);
    if store.running().contains(&id) {
        store.set_running(&id, false);
    }
    drop(store);
    attach.close();
    Ok(())
}

/// The command that starts the session's agent as the session stores it: its own, or `agent acp`.
pub fn command_of(meta: &SessionMeta) -> Vec<String> {
    if meta.command.is_empty() { vec!["agent".into(), "acp".into()] } else { meta.command.clone() }
}

/// Only the latest pending request for this item can be answered, even from two windows.
#[tauri::command]
pub fn forge_answer_link(app: AppHandle, store: State<Mutex<Store>>, id: String, kind: String, number: u64, seq: u64, linked: bool) -> Result<(), String> {
    use crate::forge::{self, ForgeKind};
    let item = match kind.as_str() {
        "pr" => ForgeKind::PullRequests,
        "issue" => ForgeKind::Issues,
        _ => return Err("Unknown link request.".into()),
    };
    let mut store = store.lock().unwrap();
    let meta = store.session(&id).ok_or("Unknown session.")?;
    require_unarchived(&meta)?;
    let live = live(&app, &store, &id)?;
    let mut state = live.state.lock().unwrap();
    let key = (kind.clone(), number);
    if state.link_requests.get(&key) != Some(&seq) {
        return Err("This link request is no longer pending.".into());
    }
    if linked {
        forge::link(&mut store, &id, item, number)?;
    }
    live.events.try_send(Event::LinkAnswered { kind, number, linked }).map_err(|_| "The session has closed.".to_string())?;
    state.link_requests.remove(&key);
    Ok(())
}

fn answer_with(live: &Live, request: Value, answer: Value) -> Result<(), String> {
    let agent = live.agent.lock().unwrap().clone().ok_or("The agent that asked has ended.")?;
    let schema = live.state.lock().unwrap().start_answer(&request, &answer)?;
    send_reserved(live, &agent, request, answer, schema)
}

fn send_reserved(live: &Live, agent: &Agent, request: Value, answer: Value, schema: Option<Value>) -> Result<(), String> {
    let own = app_approval::deliver(&request, &answer);
    let kept = own.is_some();
    if let Err(error) = own.unwrap_or_else(|| agent.answer(&request, answer.clone())) {
        live.state.lock().unwrap().retry(&request);
        return Err(error);
    }
    if kept || !matches!(agent, Agent::Attach(_)) {
        let answer = match schema {
            Some(schema) => event::without_secrets(&schema, answer),
            None => answer,
        };
        let _ = live.events.send_blocking(Event::Answered { request, answer });
    }
    Ok(())
}

/// A CLI session's only local transcript is a previous adapter's handoff, if one exists.
fn local_records(store: &Store, meta: &SessionMeta) -> Result<Vec<Record>, String> {
    if meta.private {
        return Ok(Vec::new());
    }
    let records = event::retire(store::try_read_records(&store.session_log(&meta.id))?);
    if agents::attaches(&command_of(meta)) && !records.iter().any(|item| matches!(item.event, Event::Handoff { .. })) {
        return Ok(records.into_iter().filter(|r| matches!(r.event, Event::Report { .. })).collect());
    }
    Ok(records)
}

/// Session `id`'s live state, made on first use with an intake thread that stores its records.
fn live(app: &AppHandle, store: &Store, id: &str) -> Result<Arc<Live>, String> {
    crate::worktrees::finish::check_available(app, store, id)?;
    let sessions = app.state::<Sessions>();
    let mut all = sessions.live.lock().unwrap();
    if let Some(live) = all.get(id) {
        return Ok(live.clone());
    }
    let meta = store.session(id).ok_or_else(|| format!("no session {id}"))?;
    let served = agents::attaches(&launch_of(store, &meta).0);
    let (log, records) = if served {
        (None, local_records(store, &meta)?)
    } else {
        let (log, records) = store.open_session(id)?;
        (Some(log), event::retire(records))
    };
    let next = records.last().map_or(0, |record| record.seq + 1);
    let prefix = if served { records.clone() } else { Vec::new() };
    let max_mode = ade_core::policy::tighter(&meta.max_mode, &store.policy.max_mode);
    let inbox = peers::Inbox::new(&meta, &records);
    let starting_mode = if !meta.parent.is_empty() && !meta.extra.contains_key("crew_task") && !meta.max_mode.is_empty() && records.is_empty() && !served {
        Some(meta.max_mode.clone())
    } else if records.is_empty() && meta.agent_session.is_empty() && !served && !meta.private && meta.command.first().is_none_or(|arg| arg != "terminal") {
        agents::known(&command_of(&meta))
            .and_then(|known| store.settings(None).agents.remove(known.name))
            .map(|own| own.mode)
            // An app's own limit lowers the user's default. Above the policy's, the start fails and says so.
            .filter(|mode| !mode.is_empty() && (meta.max_mode.is_empty() || event::mode_within(mode, &meta.max_mode)))
    } else {
        None
    };
    let starting_model = if children::delegated(&meta) && !served && !records.iter().any(|r| matches!(r.event, Event::User { .. })) {
        meta.extra.get("child_model").and_then(Value::as_str).map(str::to_owned)
    } else if records.is_empty() && meta.agent_session.is_empty() && !served && !meta.private && meta.parent.is_empty() {
        Some(crate::providers::models::for_command(store, &command_of(&meta)).default_model).filter(|s| !s.is_empty())
    } else {
        None
    };
    let state = SessionState::new(records, served, max_mode);
    let (events, received) = async_channel::unbounded();
    let ends = Ends::default();
    // A disconnected server may still be working. Only locally persisted adapter turns can be abandoned.
    if !served && state.turn.open {
        ends.sent();
        let _ = events.send_blocking(Event::TurnEnd { stop_reason: "aborted".into(), tokens: None });
    }
    if !served {
        for id in &state.agent_calls {
            let _ = events.send_blocking(Event::Agents { id: id.clone(), name: String::new(), task: String::new(), status: "stopped".into(), phases: Vec::new(), agents: Vec::new() });
        }
    }
    let live = Arc::new(Live { starting_mode: Mutex::new(starting_mode), starting_model: Mutex::new(starting_model), ends, ..Live::new(&store.root, &meta, events, state, inbox) });
    let (app, session, weak) = (app.clone(), id.to_string(), Arc::downgrade(&live));
    std::thread::spawn(move || record_events(&app, &session, log.as_ref(), next, &weak, &prefix, &received));
    all.insert(id.to_string(), live.clone());
    Ok(live)
}

fn require_cloned(root: &Path, project: &str) -> Result<(), String> {
    if let Some(reason) = crate::project_sources::clone_block_reason(root, project) {
        return Err(reason.to_owned());
    }
    Ok(())
}

/// Start at most one adapter. Resuming a saved session must never fall back to a blank one.
async fn agent(live: &Arc<Live>, meta: &SessionMeta, launch: &Launch) -> Result<Arc<Agent>, String> {
    start_or_get(live, meta, launch, false).await
}

/// Warming a verified checkout after failed setup may start the adapter for its pickers.
/// The refusal remains in force for prompts, session actions and option changes.
async fn start_or_get(live: &Arc<Live>, meta: &SessionMeta, launch: &Launch, warm_after_failure: bool) -> Result<Arc<Agent>, String> {
    require_cloned(&live.root, meta.project())?;
    let (done, waiting) = async_channel::bounded::<()>(1);
    loop {
        let other = {
            let mut starting = live.starting.lock().unwrap();
            // Setup may finish after close_session has already detached this generation.
            if live.events.is_closed() {
                return Err("The session closed during startup. No message was sent.".into());
            }
            if let Some(reason) = live.refused.lock().unwrap().clone()
                && !(warm_after_failure && reason == SETUP_FAILED)
            {
                return Err(reason);
            }
            if let Some(agent) = live.agent.lock().unwrap().clone()
                && !matches!(&*agent,Agent::Attach(attach) if attach.closed())
            {
                return Ok(agent);
            }
            let other = starting.clone();
            if other.is_none() {
                *starting = Some(waiting.clone());
            }
            other
        };
        match other {
            Some(other) => drop(other.recv().await),
            None => break,
        }
    }
    let mut started = async {
        // An earlier start may have advertised pickers already. Only this adapter's count.
        let before = live.state.lock().unwrap().config_version;
        let adapter = start_agent(live, meta, launch).await?;
        if let Agent::Codex(codex) = &adapter {
            codex.restore_app_context(live.state.lock().unwrap().app_notes.clone());
        }
        let initial = live.starting_mode.lock().unwrap().clone();
        if let Some(mode) = initial {
            // Kiro has no intermediate automatic mode. A provider default must
            // never turn Autopilot on without the in-session confirmation.
            let mode = if launch.kiro && matches!(mode.as_str(), "auto" | "acceptEdits" | "accept-edits" | "default") { "ask".to_string() } else { mode };
            let mode = if launch.fx.is_some() && matches!(mode.as_str(), "acceptEdits" | "accept-edits" | "default") { "ask".to_string() } else { mode };
            apply_picker(live, &adapter, before, "mode", mode).await?;
            live.starting_mode.lock().unwrap().take();
        }
        let initial_model = live.starting_model.lock().unwrap().clone();
        if let Some(model) = initial_model {
            apply_picker(live, &adapter, before, "model", model).await?;
            live.starting_model.lock().unwrap().take();
        }
        Ok(Arc::new(adapter))
    }
    .await;
    if live.events.is_closed() {
        started = Err("The session closed during startup. No message was sent.".into());
    }
    *live.agent.lock().unwrap() = started.as_ref().ok().cloned();
    *live.starting.lock().unwrap() = None;
    drop(done);
    started
}

pub(crate) async fn switch_fallback_model(app: &AppHandle, id: &str, model: String) -> Result<(), String> {
    let live = app.state::<Sessions>().live.lock().unwrap().get(id).cloned().ok_or("The session is inactive.")?;
    if live.cancel.lock().unwrap().is_some() {
        return Err("A turn is running.".into());
    }
    let agent = live.agent.lock().unwrap().clone().ok_or("The agent stopped. Choose a model before retrying.")?;
    apply_picker(&live, &agent, 0, "model", model).await
}

/// The recorder folds Config on another thread. Never send the first prompt
/// until the adapter has advertised the picker and accepted the selection.
/// The adapter's answer is on its way by now, so only a busy machine waits long.
async fn apply_picker(live: &Arc<Live>, agent: &Agent, before: u64, category: &'static str, mode: String) -> Result<(), String> {
    let ready = live.clone();
    let (shown, version) = tauri::async_runtime::spawn_blocking(move || {
        let state = ready.state.lock().unwrap();
        let (state, _) = ready.config_ready.wait_timeout_while(state, Duration::from_secs(10), |state| state.config_version <= before).unwrap();
        (state.options.iter().find(|item| item.category == category).cloned(), state.config_version)
    })
    .await
    .map_err(|error| error.to_string())?;
    let option = shown.ok_or_else(|| format!("This agent did not offer a starting {category}. Clear its starting {category} in Providers."))?;
    if category == "model" && option.via_mode {
        return Err("The agent did not offer a model selector.".into());
    }
    let option = live.state.lock().unwrap().select_shown(&option, &mode, false)?;
    if option.current == mode {
        return Ok(());
    }
    let mut options = agent.set_option(&option, &mode).await?;
    if options.is_empty() && option.via_mode {
        options = event::with_mode(&live.state.lock().unwrap().options, &mode);
    }
    if !options.iter().any(|item| item.category == category && item.current == mode) {
        return Err(format!("The agent did not confirm the starting {category}. No prompt was sent."));
    }
    live.events.send(Event::Config { options }).await.map_err(|_| "The session closed during setup.")?;
    let ready = live.clone();
    let applied = tauri::async_runtime::spawn_blocking(move || {
        let state = ready.state.lock().unwrap();
        let (state, _) = ready.config_ready.wait_timeout_while(state, Duration::from_secs(3), |state| state.config_version <= version).unwrap();
        state.options.iter().any(|item| item.category == category && item.current == mode)
    })
    .await
    .map_err(|error| error.to_string())?;
    if applied { Ok(()) } else { Err(format!("The starting {category} changed. No prompt was sent.")) }
}

async fn start_agent(live: &Live, meta: &SessionMeta, launch: &Launch) -> Result<Agent, String> {
    if meta.private && !agents::attach::private_command(&meta.command) {
        return Err("The selected adapter cannot keep this session private. Restore Agent CLI and retry. No prompt was sent.".into());
    }
    let events = live.events.clone();
    // Read a repository-specific GitHub login only for a trusted local project.
    // The provider's own explicit environment takes precedence over that preference.
    let mut launch = launch.clone();
    agents::check_consent(&meta.command, &launch, &meta.cwd)?;
    if launch.fx.is_some() {
        let command = meta.command.clone();
        let vars = launch.env.clone();
        let cwd = meta.cwd.clone();
        launch.fx = Some(tauri::async_runtime::spawn_blocking(move || crate::providers::fx::session(&command, &vars, Path::new(&cwd))).await.map_err(|e| e.to_string())??);
    }
    if !launch.own_github_login && agents::attach::host(&meta.command).is_none() && launch.var("GH_TOKEN").is_none() && launch.var("GITHUB_TOKEN").is_none() {
        let cwd = std::path::PathBuf::from(&meta.cwd);
        let root = live.root.clone();
        let vars =
            tauri::async_runtime::spawn_blocking(
                move || {
                    if std::env::home_dir().is_some_and(|home| crate::tool_settings::trusted(&home, &cwd)) { crate::forge::agent_env(&root, &cwd) } else { Vec::new() }
                },
            )
            .await
            .map_err(|error| format!("Could not check the project account. Your draft is unchanged. {error}"))?;
        launch.env.extend(vars);
    }
    if agents::attaches(&meta.command) {
        let (command, cwd, session) = (meta.command.clone(), meta.remote_cwd().unwrap_or(&meta.cwd).to_owned(), meta.agent_session.clone());
        let limit = live.state.lock().unwrap().max_mode.clone();
        return tauri::async_runtime::spawn_blocking(move || agents::attach::start_window(&command, &cwd, &session, events, &launch, &limit).map(Agent::Attach))
            .await
            .map_err(|error| error.to_string())?;
    }
    if agents::abilities(&meta.command).in_terminal {
        // Its own interface sets the permissions, so Agent could neither see nor stop a wider mode there.
        let limit = live.state.lock().unwrap().max_mode.clone();
        if !limit.is_empty() && limit != "full-access" {
            return Err(format!("This agent runs in its own terminal, where Agent cannot keep the {limit} permission limit. Choose another agent. No prompt was sent."));
        }
        if meta.private || meta.remote_host().is_some() {
            return Err("Use a local session for a terminal agent.".into());
        }
        launch.env.retain(|(name, _)| !matches!(name.as_str(), "AGENT_SOCKET" | "AGENT_ACTIVITY_TOKEN" | "AGENT_TERMINAL_ID"));
        launch.env.push(("AGENT_SOCKET".into(), live.root.join("ade.sock").to_string_lossy().into_owned()));
        return agents::terminal::start_window(&meta.command[1..], &launch, &meta.cwd, &meta.agent_session, events).map(Agent::Terminal);
    }
    if meta.extra.get("terminal_replay").and_then(Value::as_str) == Some(&meta.agent_session) && !meta.agent_session.is_empty() && agents::abilities(&meta.command).replays {
        return agents::load(&meta.command, &launch, &meta.cwd, &meta.agent_session, events).await;
    }
    agents::start(&meta.command, &launch, &meta.cwd, &meta.agent_session, events).await.map_err(|error| {
        if meta.agent_session.is_empty() { error } else { format!("Cannot resume this agent session ({error}). Your saved conversation is unchanged. Check the provider and try again.") }
    })
}

fn signal_plugins(app: &AppHandle, sessions: &Sessions, id: &str) {
    // The payload contains no plugin content. Only windows displaying
    // this session need to read the new value.
    let windows: HashSet<_> = sessions.shown.lock().unwrap().iter().filter(|(_, session)| session.as_str() == id).map(|((label, _), _)| label.clone()).collect();
    for label in windows {
        let _ = app.emit_to(tauri::EventTarget::webview(label), "session-plugin-status", id);
    }
}

/// The store lock protects both the adapter identity and its snapshot. A late batch from an adapter
/// that lost its session to a rewind or handoff must never overwrite the new agent's metadata.
fn record_events(app: &AppHandle, id: &str, log: Option<&Log>, mut next: u64, source: &std::sync::Weak<Live>, prefix: &[Record], received: &async_channel::Receiver<Event>) {
    let sessions = app.state::<Sessions>();
    let mut first_turn = true;
    let mut new_reports = Vec::new();
    while let Ok(first) = received.recv_blocking() {
        let Some(live) = source.upgrade() else { return };
        *live.last_active.lock().unwrap() = std::time::Instant::now();
        let mut records = Vec::new();
        let mut plugins = None;
        for event in std::iter::once(first).chain(std::iter::from_fn(|| received.try_recv().ok()).take(511)) {
            if let Event::Push { text } = event {
                if sessions.live.lock().unwrap().get(id).is_some_and(|active| Arc::ptr_eq(active, &live)) {
                    let labels: Vec<_> = sessions.shown.lock().unwrap().iter().filter(|(_, session)| session.as_str() == id).map(|((label, _), _)| label.clone()).collect();
                    let foreground = labels.iter().any(|label| app.get_window(label).is_some_and(|window| crate::os::is_front(&window).unwrap_or(true)));
                    if !foreground {
                        crate::os::push_notification(app, id, &text);
                    }
                }
                continue;
            }
            if let Event::MoveProposal { state } = event {
                if sessions.is_shown(id) && sessions.live.lock().unwrap().get(id).is_some_and(|active| Arc::ptr_eq(active, &live)) {
                    let _ = app.emit_to(tauri::EventTarget::webview("main"), "move-proposal", json!({"session":id,"state":state}));
                }
                continue;
            }
            if let Event::OpenPage { url } = event {
                let shown = sessions.is_shown(id);
                if shown && sessions.live.lock().unwrap().get(id).is_some_and(|active| Arc::ptr_eq(active, &live)) {
                    let _ = app.emit_to(tauri::EventTarget::webview("main"), "open-page", json!({"session":id,"url":url}));
                }
                continue;
            }
            let Some(event) = plugin_status::separate(event, &mut plugins) else { continue };
            // Before the event is cut to the log's size: an app's page is often larger.
            let event = if log.is_some() { crate::mcp_apps::keep(&live.root.join("blobs"), event) } else { event };
            let replay = matches!(event, Event::Replay);
            records.push(Record { seq: next, at: store::now_ms(), event: event::bound(event) });
            next += 1;
            if log.is_none()
                && let Some(item) = records.last()
                && matches!(item.event, Event::Report { .. })
            {
                new_reports.push(item.clone());
            }
            if replay {
                for item in prefix.iter().chain(&new_reports) {
                    records.push(Record { seq: next, ..item.clone() });
                    next += 1;
                }
            }
        }
        if records.is_empty() && plugins.is_none() {
            continue;
        }
        let shown = sessions.is_shown(id);
        let mut store = app.state::<Mutex<Store>>().inner().lock().unwrap();
        if !sessions.live.lock().unwrap().get(id).is_some_and(|active| Arc::ptr_eq(active, &live)) {
            return;
        }
        if records.is_empty() {
            let plugins_changed = plugins.is_some_and(|next| plugin_status::replace(&store, id, &live, next));
            drop(store);
            if plugins_changed {
                signal_plugins(app, &sessions, id);
            }
            continue;
        }
        if records.iter().any(|r| matches!(r.event, Event::Config { .. }))
            && let Some(meta) = store.session(id)
        {
            let prefs = crate::providers::models::for_command(&store, &command_of(&meta));
            for record in &mut records {
                if let Event::Config { options } = &mut record.event {
                    prefs.apply(options);
                }
            }
        }
        // Pause peer delivery before the turn becomes observable as idle.
        live.inbox.lock().unwrap().observe_stop(&records);
        let (effects, readable) = {
            let mut state = live.state.lock().unwrap();
            let effects = state.apply(&mut records, shown);
            if records.iter().any(|r| matches!(r.event, Event::Config { .. })) {
                live.config_ready.notify_all();
            }
            (effects, state.latest.readable)
        };
        let confirm = effects.contains(&Effect::Running(false)) || records.iter().any(|r| peers::coordination(&r.event));
        // A served session keeps no log here, and its turns' ends are its server's.
        let saved = log.map_or(Ok(()), |log| live.ends.save(log, &records, confirm));
        let checkpoint = records
            .iter()
            .any(|r| matches!(&r.event,Event::TurnEnd{stop_reason,..} if stop_reason=="end_turn"))
            .then(|| match live.agent.lock().unwrap().as_deref() {
                Some(Agent::Acp(acp)) => acp.take_checkpoint(),
                _ => None,
            })
            .flatten();
        let indexed = update_meta(&mut store, id, &records, &effects, readable, checkpoint);
        let mut ended = None;
        if saved.is_ok() && indexed.is_ok() {
            children::enforce(app, &store, id, &records);
            peers::recorded(app, &mut store, id, &live, &records);
            if let Some(reason) = records.iter().rev().find_map(|r| match &r.event {
                Event::TurnEnd { stop_reason, .. } => Some(stop_reason.as_str()),
                _ => None,
            }) {
                if reason == "end_turn" {
                    command_wake::watch_commands(app, &store, id, &live);
                }
                crate::providers::recovery::finished(app, &mut store, &sessions, id, reason);
                ended = Some(reason.to_owned());
                if std::mem::take(&mut first_turn) && reason == "end_turn" {
                    crate::forge::text::first_title(app, &store, &sessions, id);
                    branch_naming::schedule(app, &store, &sessions, &live, id);
                }
            }
        }
        let plugins_changed = plugins.is_some_and(|next| plugin_status::replace(&store, id, &live, next));
        drop(store);
        if plugins_changed {
            signal_plugins(app, &sessions, id);
        }
        if let Some(reason) = ended {
            crate::client_access::turn_over(app, id, &reason);
        }
        if let Err(reason) = saved.and(indexed) {
            let text = format!("Agent could not save this session ({reason}). Copy any unsaved text, check disk access and reopen the session.");
            // Fail closed after a lost write. Do not silently build a new log past a gap.
            *live.refused.lock().unwrap() = Some(text.clone());
            records.push(Record { seq: next, at: store::now_ms(), event: Event::Error { text } });
            next += 1;
        }
        sessions.announce(id, &records);
    }
}

/// The index record after `records`: the agent's session id, the title, and the turn's state.
fn update_meta(store: &mut Store, id: &str, records: &[Record], effects: &[Effect], readable: bool, checkpoint: Option<(String, String)>) -> Result<(), String> {
    let Some(mut meta) = store.session(id) else { return Ok(()) };
    let before = meta.clone();
    for effect in effects {
        match effect {
            Effect::Running(running) => {
                meta.working = *running;
                meta.worked = store::now_ms();
                store.set_running(id, *running);
            }
            Effect::Failed(failed) => meta.failed = *failed,
            Effect::Unread => meta.unread = readable && !crate::bots::looks(&store.root, &meta),
            Effect::Seen(seq) => meta.seen = Some(*seq),
            Effect::Said(text) if !meta.bot.is_empty() && !meta.private => meta.said.clone_from(text),
            Effect::Said(_) => {}
        }
    }
    // A detached CLI has no local transcript to consult after the window restarts.
    if agents::attaches(&meta.command) && effects.iter().any(|effect| matches!(effect, Effect::Running(_))) {
        meta.extra.insert("latest_run_readable".into(), json!(readable));
    }
    // A handoff prefix is prior context, never a new message or a new session identity.
    let start = records.iter().rposition(|r| matches!(r.event, Event::Handoff { .. })).map_or(0, |i| i + 1);
    for record in &records[start..] {
        match &record.event {
            Event::Link { up } => store.set_unreachable(id, !up),
            Event::Started { agent_session, private, .. } => {
                meta.asleep = false;
                if meta.extra.contains_key("terminal_replay") {
                    meta.extra.insert("terminal_replay".into(), Value::Null);
                }
                meta.agent_session = agent_session.clone();
                if meta.extra.contains_key("kiro_fork") {
                    meta.extra.insert("kiro_fork".into(), Value::Null);
                }
                if meta.extra.contains_key("pi_fork") {
                    meta.extra.insert("pi_fork".into(), Value::Null);
                }
                if meta.extra.contains_key("grok_restore") {
                    meta.extra.insert("grok_restore".into(), Value::Null);
                }
                if *private {
                    meta.private = true;
                    agents::attach::require_private(&mut meta.command);
                }
            }
            Event::TransferChanged { transfer } if agents::attaches(&meta.command) && !meta.private => {
                // save_session preserves omitted extension fields for older clients.
                // Write an explicit empty receipt when the server clears a past transfer.
                if transfer.active() || meta.extra.contains_key("thread_transfer") {
                    meta.extra.insert("thread_transfer".into(), json!(transfer));
                }
            }
            Event::WorkspaceChanged { cwd } if agents::attaches(&meta.command) && meta.remote_cwd().unwrap_or(&meta.cwd) != cwd => {
                if agents::attach::host(&meta.command).is_some() {
                    // A remote server cannot turn its paths into new local editor roots.
                    meta.extra.insert("remote_cwd".into(), json!(cwd));
                } else if Path::new(cwd).is_absolute() && Path::new(cwd).is_dir() {
                    if meta.project.is_empty() {
                        meta.project.clone_from(&meta.cwd);
                    }
                    meta.cwd.clone_from(cwd);
                }
            }
            Event::Title { title } => meta.title = title.clone(),
            Event::User { text, .. } => {
                if meta.title.is_empty() {
                    meta.title = text.lines().next().unwrap_or_default().to_string();
                }
                meta.handoff = false;
            }
            _ => {}
        }
    }
    let pi = meta.command == ["pi", "--mode", "rpc"] && meta.agent_session.starts_with("ade-pi:");
    let kiro = meta.command == agents::KIRO;
    if (kiro || pi || meta.command == crate::providers::grok::COMMAND)
        && let Some((session, run)) = checkpoint
        && session == meta.agent_session
        && let Some(record) = records.iter().rfind(|r| matches!(&r.event,Event::TurnEnd { stop_reason,.. } if stop_reason=="end_turn"))
    {
        let entries = meta
            .extra
            .entry(if kiro {
                "kiro_runs"
            } else if pi {
                "pi_runs"
            } else {
                "grok_runs"
            })
            .or_insert_with(|| json!([]));
        if let Some(runs) = entries.as_array_mut() {
            runs.push(json!({"seq":record.seq,"session":session,"run":run}));
            // Older turns still support the ordinary transcript-based rewind.
            runs.drain(..runs.len().saturating_sub(128));
        }
    }
    if meta == before {
        return Ok(());
    }
    meta.updated = store::now_ms();
    store.save_session(meta)
}

/// The first update after idle goes at once; a burst goes as one message per frame.
fn coalesce(updates: &async_channel::Receiver<Update>, channel: &Channel<Vec<Update>>) {
    while let Ok(first) = updates.recv_blocking() {
        let mut batch = vec![first];
        while !batch.is_empty() {
            batch.extend(std::iter::from_fn(|| updates.try_recv().ok()));
            if channel.send(std::mem::take(&mut batch)).is_err() {
                return;
            }
            std::thread::sleep(FRAME);
            batch.extend(std::iter::from_fn(|| updates.try_recv().ok()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mode_counts_as_taken_unless_the_agent_names_another() {
        let mode = |current: &str| ConfigOption { category: "mode".into(), current: current.into(), ..Default::default() };
        let model = ConfigOption { category: "model".into(), current: "deep".into(), ..Default::default() };
        assert!(stayed(&[model.clone(), mode("full-access")], "plan"));
        assert!(!stayed(&[model, mode("plan")], "plan"));
        assert!(!stayed(&[], "plan"), "an agent may answer with no pickers");
    }

    #[test]
    fn host_pressure_omits_inactive_private_hidden_or_nonlocal_sessions() {
        let home = tempfile::tempdir().unwrap();
        let store = Mutex::new(Store::open(home.path()).unwrap());
        assert!(pressure_roots(&Sessions::default(), &store, |_| panic!("no live agents")).is_empty());
        let meta = SessionMeta { id: "thread".into(), cwd: "/folder".into(), ..SessionMeta::default() };
        assert!(visible_for_pressure(&meta, &[]));
        assert!(!visible_for_pressure(&meta, &["/folder".into()]));
        let remote = SessionMeta { command: ["agent", "serve", "--on", "other"].map(String::from).to_vec(), ..meta.clone() };
        assert_eq!(remote.remote_host(), Some("other"));
        assert!(!visible_for_pressure(&remote, &[]));
        for session in [SessionMeta { private: true, ..meta.clone() }, SessionMeta { archived: true, ..meta.clone() }, SessionMeta { side: true, ..meta.clone() }] {
            assert!(!visible_for_pressure(&session, &[]));
        }
    }

    #[test]
    fn codex_visual_is_only_offered_to_an_ordinary_local_project() {
        let home = tempfile::tempdir().unwrap();
        let mut store = Store::open(home.path()).unwrap();
        let session = SessionMeta { id: "thread".into(), cwd: home.path().to_string_lossy().into_owned(), command: vec!["codex".into(), "app-server".into()], ..SessionMeta::default() };
        let allowed = |s: &SessionMeta| can_offer_codex_visual(&store, s, &s.command);
        assert!(allowed(&session));
        for change in [
            SessionMeta { private: true, ..session.clone() },
            SessionMeta { archived: true, ..session.clone() },
            SessionMeta { side: true, ..session.clone() },
            SessionMeta { coordinator: true, ..session.clone() },
            SessionMeta { parent: "owner".into(), ..session.clone() },
            SessionMeta { command: vec!["other".into(), "app-server".into()], ..session.clone() },
            SessionMeta { project: ade_core::workspace::scratch_root(&store.root).join("draft").to_string_lossy().into_owned(), ..session.clone() },
        ] {
            assert!(!allowed(&change));
        }
        store.change_settings(None, |settings| settings.hidden_projects.push(session.cwd.clone())).unwrap();
        assert!(!can_offer_codex_visual(&store, &session, &session.command));
    }

    #[test]
    fn a_normal_thread_replaces_every_transfer_flag_in_the_session_index() {
        let home = tempfile::tempdir().unwrap();
        let mut store = Store::open(home.path()).unwrap();
        let mut source =
            SessionMeta { id: "moved".into(), cwd: home.path().to_string_lossy().into_owned(), command: vec!["agent".into(), "serve".into()], max_mode: "plan".into(), ..SessionMeta::default() };
        source.extra.insert("future".into(), json!({"shapes":[3]}));
        store.save_session(source).unwrap();
        let update = |store: &mut Store, seq, status| {
            let transfer = event::ThreadTransfer::from_status(&status);
            update_meta(store, "moved", &[Record { seq, at: seq, event: Event::TransferChanged { transfer } }], &[], false, None).unwrap();
        };
        update(&mut store, 1, json!({"maxMode":"ask","movePending":"studio"}));
        assert!(transfer::stored(&store.session("moved").unwrap()).is_some());
        update(&mut store, 2, json!({}));
        assert_eq!(transfer::stored(&store.session("moved").unwrap()), None);
        drop(store);
        let reopened = Store::open(home.path()).unwrap().session("moved").unwrap();
        assert_eq!(transfer::stored(&reopened), None);
        assert_eq!(reopened.max_mode, "plan");
        assert_eq!(reopened.extra["future"], json!({"shapes":[3]}));
    }

    #[test]
    fn new_thread_on_branch_keeps_the_workspace_and_restrictions_but_no_conversation_data() {
        let source = SessionMeta {
            id: "original".into(),
            cwd: "/tmp/example/worktree".into(),
            project: "/tmp/example/root".into(),
            command: vec!["agent".into(), "serve".into(), "--no-session".into()],
            draft: "unsent".into(),
            draft_attachments: vec!["memory://secret".into()],
            max_mode: "plan".into(),
            title: "sensitive title".into(),
            working: true,
            ..SessionMeta::default()
        };
        let next = thread_on_branch(&source, &source.cwd, Some("fix"), "fix").unwrap();
        assert_ne!(next.id, source.id);
        assert!(next.private && agents::attach::private_command(&next.command));
        assert_eq!((next.cwd, next.project, next.max_mode), (source.cwd, source.project, source.max_mode));
        assert!(next.draft.is_empty() && next.draft_attachments.is_empty() && next.title.is_empty() && !next.working);
        assert!(next.forked_from.is_empty() && !next.side && next.extra.is_empty());
    }

    #[test]
    fn new_thread_on_branch_refuses_stale_or_unavailable_workspaces() {
        let mut source = SessionMeta { id: "thread".into(), cwd: "/tmp/project".into(), ..SessionMeta::default() };
        for (cwd, actual) in [("/tmp/other", Some("fix")), ("/tmp/project", None), ("/tmp/project", Some("main"))] {
            assert!(thread_on_branch(&source, cwd, actual, "fix").is_err());
        }
        let refused = |source: &SessionMeta| thread_on_branch(source, &source.cwd, Some("fix"), "fix").is_err();
        for status in ["preparing", "failed", "interrupted", "missing"] {
            source.extra.insert("setup_status".into(), json!(status));
            assert!(refused(&source));
        }
        source.extra.clear();
        source.archived = true;
        assert!(refused(&source));
        source.archived = false;
        source.command = vec!["agent".into(), "serve".into(), "--on".into(), "host".into()];
        assert!(refused(&source));
    }

    #[test]
    fn destroying_one_window_removes_its_channel_and_only_its_views() {
        let sessions = Sessions::default();
        let subscribe = |label: &str| {
            let (send, receive) = async_channel::unbounded();
            sessions.windows.lock().unwrap().insert(label.into(), send);
            receive
        };
        let main = subscribe("main");
        let popup = subscribe("pop-0");
        for (window, view, id) in [("main", "chat", "a"), ("pop-0", "chat", "a"), ("pop-0", "lane", "b")] {
            sessions.shown.lock().unwrap().insert((window.into(), view.into()), id.into());
        }
        sessions.forget_window("pop-0");
        sessions.forget_window("pop-0");
        assert!(popup.is_closed());
        assert!(!main.is_closed());
        assert!(sessions.is_shown("a"));
        assert!(!sessions.is_shown("b"));
        sessions.forget_window("main");
        assert!(main.is_closed());
        assert!(!sessions.is_shown("a"));
    }

    #[test]
    fn memory_documents_are_either_lossless_or_withheld_completely() {
        let reply = |path: &str, text: &str| SessionReply { document: Some(MemoryDocument { ticket: 1, title: None, path: path.into(), content: text.into() }), ..Default::default() }.redacted();
        let plain = "\u{feff}# Rules\r\n\r\nKeep this space.  \r\n";
        let private = "ghp_abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNO";
        assert_eq!(reply("/memo.md", plain).document.unwrap().content, plain);
        assert!(reply("/memo.md", private).document.is_none());
        assert!(reply(private, plain).document.is_none());
    }

    #[test]
    fn git_rows_only_request_the_visible_pair_from_the_attached_cli() {
        let private = "ghp_abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNO";
        let remote = r"C:\src\other checkout";
        let same = format!("/git diff {}", json!([remote, "a file.rs"]));
        let reply = serde_json::from_value::<SessionReply>(json!({"git":{"checkouts":[
            {"path":remote,"repo":"tools","branch":"main","linked":true,"files":[
                {"path":"a file.rs","status":" M","added":5,"removed":0,"command":same},
                {"path":"another.rs","status":"??","command":same},
                {"path":"third.rs","status":"D","command":"/reload"},
                {"path":"fourth.rs","status":"M","command": format!("{same} /reload")},
                {"path":private,"status":"??","command":format!("/git diff {}",json!([remote,private]))},
                {"path":"masked","status":"M"}
            ]},
            {"path":private,"repo":private,"branch":private,"linked":false,"files":[
                {"path":"b.rs","status":private,"command":format!("/git diff {}",json!([private,"b.rs"]))}
            ]}
        ]}}))
        .unwrap()
        .redacted();
        let checkouts = &reply.git.as_ref().unwrap().checkouts;
        assert_eq!(checkouts[0].files[0].command.as_deref(), Some(same.as_str()));
        assert!(checkouts.iter().flat_map(|checkout| &checkout.files).skip(1).all(|file| file.command.is_none()));
        assert!(!serde_json::to_string(&reply).unwrap().contains(private));
        let old = serde_json::from_value::<SessionReply>(json!({"text":"No repositories"})).unwrap().redacted();
        assert!(serde_json::to_value(old).unwrap().get("git").is_none());
    }

    #[test]
    fn private_workflow_metadata_is_redacted_before_display() {
        let token = "ghp_abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNO";
        let reply = serde_json::from_value::<SessionReply>(json!({"workflows":[{
            "id":token, "name":token, "summary":token, "status":token, "description":token,
            "logs":[token,"ordinary output"],"resumeFromRunId":token,
            "phases":[{"title":token,"summary":token,"steps":[
                {"label":token,"summary":token,"status":token,"agent":token},
                {"label":"visible","summary":"ready","status":"done","agent":"sa-2"}
            ]}]
        }]}))
        .unwrap()
        .redacted();
        let workflow = &reply.workflows.as_ref().unwrap()[0];
        assert_eq!(workflow.logs[1], "ordinary output");
        assert!(workflow.resume_from_run_id.is_none());
        assert!(workflow.phases[0].steps[0].agent.is_none());
        assert_eq!(workflow.phases[0].steps[1].agent.as_deref(), Some("sa-2"));
        assert!(!serde_json::to_string(&reply).unwrap().contains(token));
    }

    #[test]
    fn a_task_keeps_its_place_only_with_an_id_a_command_can_name() {
        let kept = |kind: &str, id: &str| !serde_json::from_value::<SessionReply>(json!({"tasks":[{"kind":kind,"id":id,"summary":"Pears"}]})).unwrap().redacted().tasks.unwrap().is_empty();
        assert!(kept("session", "cafe1234") && kept("session", "studio.example:cafe1234") && kept("shell", "sh-2"));
        assert!(!kept("shell", "studio:sh-2") && !kept("session", "cafe1234 /reload") && !kept("session", "") && !kept("other", "a"));
    }

    #[test]
    fn private_replies_do_not_expose_secrets_in_alternate_fields() {
        let token = "ghp_abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNO";
        let reply = SessionReply {
            text: format!("token={token}"),
            choices: vec![
                SessionChoice { label: token.into(), command: "/help".into(), remove: Some(format!("/worktree remove {token}")) },
                SessionChoice { label: "continue".into(), command: format!("/do {token}"), remove: None },
            ],
            copy: Some(token.into()),
            draft: Some(token.into()),
            cwd: Some(token.into()),
            panel: Some(PluginPanel {
                title: token.into(),
                hint: token.into(),
                plugin: token.into(),
                rows: vec![
                    PanelRow { label: token.into(), detail: token.into(), command: "/plugins select 123 0".into() },
                    PanelRow { label: "bad".into(), detail: "invalid".into(), command: "/reload".into() },
                    PanelRow { label: "bad".into(), detail: "invalid".into(), command: "/plugins select 123 1 /reload".into() },
                ],
            }),
            ..Default::default()
        }
        .redacted();
        assert_eq!(reply.panel.as_ref().unwrap().rows.len(), 1);
        assert_eq!(reply.choices.len(), 1);
        assert_eq!(reply.choices[0].command, "/help");
        assert!(!serde_json::to_string(&reply).unwrap().contains(token));
    }

    const BINDINGS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../web/src/bindings.ts");

    /// The CI check that the web's types follow the Rust ones: `UPDATE_BINDINGS=1 cargo test -p ade-tauri` rewrites them.
    #[test]
    fn bindings_match_the_rust_types() {
        // Every integer the contract sends (seq, milliseconds, counts) stays below 2^53, which a JS number holds exactly.
        let types = specta_util::Remapper::new().dangerous_bigints_as_number().remap_types(
            specta::Types::default()
                .register::<Update>()
                .register::<ChildApproval>()
                .register::<SetupAsk>()
                .register::<AgentChoice>()
                .register::<SessionReply>()
                .register::<SessionGit>()
                .register::<SessionGitCheckout>()
                .register::<SessionGitFile>()
                .register::<SessionWorkflow>()
                .register::<SessionWorkflowPhase>()
                .register::<SessionWorkflowStep>()
                .register::<SessionTask>()
                .register::<previous::PreviousHistory>()
                .register::<previous::PreviousChanges>()
                .register::<previous::PreviousRow>()
                .register::<previous::PreviousRole>()
                .register::<SessionAction>()
                .register::<crate::thread::RewindScope>()
                .register::<HandoffOptions>()
                .register::<ade_core::event::ThreadTransfer>()
                .register::<ade_core::event::MoveDestination>()
                .register::<crate::cli_sessions::CliSession>()
                .register::<crate::themes::Themes>()
                .register::<crate::LaunchInfo>()
                .register::<crate::os::Opened>()
                .register::<ade_core::layout::Layout>()
                .register::<crate::window::SessionInfo>()
                .register::<crate::sidebar::Listing>()
                .register::<ade_core::sidebar::View>()
                .register::<ade_core::sidebar::Filed>()
                .register::<ade_core::sidebar::Card>()
                .register::<crate::thread::Transcript>()
                .register::<crate::review::Changes>()
                .register::<ade_core::review::git::DiffScope>()
                .register::<ade_core::review::git::ReviewSnapshot>()
                .register::<ade_core::review::git::CheckoutInfo>()
                .register::<ade_core::review::hunks::HunkAction>()
                .register::<ade_core::review::git::CommitRequest>()
                .register::<ade_core::review::hunks::FilePatch>()
                .register::<crate::review::commands::ReviewCommitResponse>()
                .register::<crate::files::FileListing>()
                .register::<ade_core::files::Found>()
                .register::<ade_core::files::Blame>()
                .register::<crate::files::EditorDraft>()
                .register::<crate::branches::BranchKind>()
                .register::<crate::branches::Branch>()
                .register::<crate::branches::BranchOptions>()
                .register::<crate::branches::BranchSetup>()
                .register::<crate::branches::ForkPlan>()
                .register::<crate::branches::ForkArguments>()
                .register::<crate::branches::Related>()
                .register::<crate::branches::Relations>()
                .register::<crate::branches::Mention>()
                .register::<crate::branches::Inherited>()
                .register::<crate::project_settings::model::Target>()
                .register::<crate::project_settings::model::Snapshot>()
                .register::<crate::project_settings::model::Change>()
                .register::<crate::project_settings::model::Preview>()
                .register::<crate::forge::ForgeConfirm>()
                .register::<crate::forge::ForgeScope>()
                .register::<crate::forge::ForgeOutcome>()
                .register::<crate::forge::ForgeHostsView>()
                .register::<crate::forge::ForgeSettings>()
                .register::<crate::forge::ForgeRepo>()
                .register::<crate::forge::ForgeQuery>()
                .register::<crate::forge::ForgeGitStatus>()
                .register::<crate::forge::ForgeGitAction>()
                .register::<crate::forge::ForgeDraft>()
                .register::<crate::forge::ForgeWriteKind>()
                .register::<crate::forge::ForgeCiAction>()
                .register::<crate::forge::ForgeStackAction>()
                .register::<crate::forge::ForgeStackOutcome>()
                .register::<crate::forge::ForgeIssueTemplate>()
                .register::<crate::forge::ForgeIssueInput>()
                .register::<crate::forge::ForgeLink>()
                .register::<crate::forge::ForgeWatchState>()
                .register::<crate::forge::ForgeWatchEvent>()
                .register::<crate::forge::ForgeTrackerRequest>()
                .register::<crate::file_preview::PreviewStat>()
                .register::<crate::file_preview::RemoteWorkspace>()
                .register::<crate::file_preview::RemoteRead>()
                .register::<crate::file_preview::EditorsInfo>()
                .register::<crate::file_preview::OpenTarget>()
                .register::<crate::tool_settings::ToolSettingsView>()
                .register::<crate::tool_settings::ProviderRouting>()
                .register::<crate::tool_settings::DeviceAccountEdit>()
                .register::<crate::tool_settings::DeviceAccounts>()
                .register::<crate::tool_settings::RoutingEdit>()
                .register::<crate::tool_settings::McpSaveInput>()
                .register::<crate::tool_settings::SkillChange>()
                .register::<crate::tool_settings::PluginValue>()
                .register::<crate::tool_settings::ToolHookInput>()
                .register::<crate::tool_settings::LspInput>()
                .register::<crate::tool_settings::PluginAction>()
                .register::<crate::tool_settings::McpScope>()
                .register::<crate::usage::UsageAccess>()
                .register::<crate::usage::UsageAccessInput>()
                .register::<crate::browser::BrowserState>()
                .register::<crate::browser::BrowserOpening>()
                .register::<crate::browser::BrowserPick>()
                .register::<crate::browser::BrowserKeyEvent>()
                .register::<crate::browser::BrowserAddress>()
                .register::<crate::browser::BrowserAction>()
                .register::<crate::browser::FindResult>()
                .register::<crate::browser::BrowserCapture>()
                .register::<crate::browser::LocalServer>()
                .register::<crate::browser::BrowserBounds>()
                .register::<crate::browser::RecentPage>()
                .register::<crate::browser::import::BrowserImportSources>()
                .register::<crate::browser::import::BrowserImportOutcome>()
                .register::<crate::local_page::McpAppDocument>()
                .register::<crate::local_page::McpAppCsp>()
                .register::<crate::media::CaptureSource>()
                .register::<crate::media::MediaSources>()
                .register::<crate::media::MediaFile>()
                .register::<crate::media::RecordingInfo>()
                .register::<crate::media::MediaClip>()
                .register::<crate::media::MediaPermissions>()
                .register::<crate::media::PrivacyPane>()
                .register::<crate::speech::DictationOptions>()
                .register::<crate::speech::DictationEvent>()
                .register::<crate::speech::VoiceStatus>()
                .register::<crate::speech::reading::SpeechChoices>()
                .register::<crate::speech::voices::ReadingModels>()
                .register::<crate::providers::ProvidersView>()
                .register::<crate::providers::ProviderStatus>()
                .register::<crate::providers::ProviderChange>()
                .register::<crate::providers::TerminalCommand>()
                .register::<crate::providers::AuthAction>()
                .register::<crate::providers::SessionLimits>()
                .register::<crate::providers::FailoverOutcome>()
                .register::<crate::project_sources::SourcesInfo>()
                .register::<crate::project_sources::AddedFolder>()
                .register::<crate::project_sources::NewProject>()
                .register::<crate::project_sources::Listing>()
                .register::<crate::project_sources::CloneSnapshot>()
                .register::<crate::project_sources::GithubStatus>()
                .register::<crate::project_sources::GithubRepository>()
                .register::<crate::usage::UsageSummaryInput>()
                .register::<crate::usage::UsageSummary>()
                .register::<crate::usage::UsageLimits>()
                .register::<crate::usage::quota::QuotaSource>()
                .register::<crate::usage::quota::QuotaAccount>()
                .register::<ade_core::workspace::plan::Options>()
                .register::<ade_core::workspace::plan::Plan>()
                .register::<ade_core::workspace::plan::Pick>()
                .register::<ade_core::workspace::plan::BranchPreview>()
                .register::<ade_core::workspace::plan::Action>()
                .register::<ade_core::workspace::job::Event>()
                .register::<ade_core::workspace::job::Outcome>()
                .register::<ade_core::workspace::job::ScriptStatus>()
                .register::<ade_core::workspace::job::Settled>()
                .register::<ade_core::workspace::job::WorktreeInfo>()
                .register::<ade_core::workspace::recover::Entry>()
                .register::<ade_core::workspace::recover::Pruned>()
                .register::<ade_core::workspace::recover::Rules>()
                .register::<ade_core::workspace::recover::Verdict>()
                .register::<ade_core::workspace::layout::Layout>()
                .register::<crate::worktrees::JobEvent>()
                .register::<crate::worktrees::JobInfo>()
                .register::<crate::worktrees::JobSummary>()
                .register::<crate::worktrees::LogChunk>()
                .register::<crate::worktrees::Removal>()
                .register::<crate::worktrees::SweepEntry>()
                .register::<crate::worktrees::ActionsView>()
                .register::<crate::files::SessionHit>()
                .register::<crate::settings::ManagedPolicy>()
                .register::<crate::settings::SettingsView>()
                .register::<crate::settings::Triage>()
                .register::<crate::forge::ForgeKind>()
                .register::<crate::forge::ForgeRow>()
                .register::<crate::forge::ForgeItem>()
                .register::<crate::forge::ForgeAction>()
                .register::<ade_core::forge::Stop>()
                .register::<crate::projects::ProjectEntry>()
                .register::<ade_core::projects::Form>()
                .register::<ade_core::activity::Entry>()
                .register::<crate::review::ReviewComment>(),
        );
        // The `_Serialize` shapes are what Rust sends; serde defaults make the `_Deserialize` ones looser.
        let header = "// `UPDATE_BINDINGS=1 cargo test -p ade-tauri` regenerates this file from the Rust types.";
        let bindings = specta_typescript::Typescript::default().header(header).export(&types, specta_serde::PhasesFormat).unwrap();
        if std::env::var_os("UPDATE_BINDINGS").is_some() {
            std::fs::write(BINDINGS, &bindings).unwrap();
        }
        assert!(std::fs::read_to_string(BINDINGS).unwrap() == bindings, "ade/web/src/bindings.ts is stale: run UPDATE_BINDINGS=1 cargo test -p ade-tauri");
    }
}
