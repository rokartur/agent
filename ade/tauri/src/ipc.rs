//! The one seam between ade-core and the web: plain commands, and each session's records as one Channel message per
//! frame to every window. The TypeScript side of every type here is generated into `ade/web/src/bindings.ts`.

mod memory;
pub(crate) mod plugin_status;
pub(crate) mod previous;
pub(crate) mod question_file;
pub(crate) mod transfer;
pub use transfer::HandoffOptions;
mod state;

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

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
    pub(crate) fresh: Mutex<previous::Confirmations>,
    /// Private files are never written to the blob store.
    pub(crate) uploads: memory::Files,
    /// The sessions whose agent ran in this app, by store id.
    live: Mutex<HashMap<String, Arc<Live>>>,
    /// Each window's coalescer, by window label. A page that reloads subscribes again and replaces its own.
    windows: Mutex<HashMap<String, async_channel::Sender<Update>>>,
    /// The sessions a window shows: a turn that ends there is seen, elsewhere it is unread.
    shown: Mutex<HashMap<(String, String), String>>,
}

/// The prompt this app sends to a session, until its turn ends.
struct Sending {
    cancel: async_channel::Sender<()>,
    /// The bot's job or the scheduled run it is of; empty for the user's own.
    work: String,
}

/// A session's agent and its intake: everything the agent and the app say goes through `events`, and one thread
/// stores it as records, so each record's seq follows the last.
struct Live {
    root: std::path::PathBuf,
    events: async_channel::Sender<Event>,
    agent: Mutex<Option<Arc<Agent>>>,
    sending: Mutex<Option<Sending>>,
    /// Closed once the agent being started is up or failed: a second caller waits on it rather than starting another.
    starting: Mutex<Option<async_channel::Receiver<()>>>,
    /// The CLI permits a single background job per client. Opening a linked
    /// document and its tree can start both reads in the same frame.
    file_requests: tauri::async_runtime::Mutex<()>,
    /// Why the agent must not start: its worktree was not made.
    refused: Mutex<Option<String>>,
    state: Mutex<SessionState>,
    plugins: Mutex<Vec<event::PluginStatus>>,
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
        let sending = self.live.lock().unwrap().get(id).is_some_and(|session| session.sending.lock().unwrap().is_some());
        self.uploads.retain(id, paths, sending)
    }

    pub fn forget_window(&self, label: &str) {
        self.windows.lock().unwrap().remove(label);
        self.shown.lock().unwrap().retain(|(owner, _), _| owner != label);
    }

    fn is_shown(&self, id: &str) -> bool {
        self.shown.lock().unwrap().values().any(|session| session == id)
    }

    /// The status of each session whose turn runs here: Needs you while its agent waits on an answer.
    pub fn statuses(&self, running: &HashSet<String>) -> HashMap<String, Status> {
        let live = self.live.lock().unwrap();
        let status = |id: &String| {
            let waits = live.get(id).is_some_and(|live| !live.state.lock().unwrap().turn.requests().is_empty());
            if waits { Status::NeedsYou } else { Status::Working }
        };
        running.iter().map(|id| (id.clone(), status(id))).collect()
    }

    /// Drops the session's agent, which closes its process: a rewind or a close.
    pub fn forget(&self, id: &str) {
        if let Some(live) = self.live.lock().unwrap().remove(id) {
            *live.refused.lock().unwrap() = Some("This session has been closed or handed to another agent.".into());
            live.events.close();
        }
    }

    /// Whether something the session's agent said, such as the end of its turn, may not be in the log yet.
    pub fn writes(&self, id: &str) -> bool {
        self.live.lock().unwrap().get(id).is_some_and(|live| !live.events.is_empty() || live.state.lock().unwrap().turn.open)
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

/// Makes a new session for `command` in `cwd`; its agent starts with the first prompt.
#[tauri::command]
pub fn start_session(store: State<Mutex<Store>>, command: Vec<String>, cwd: String) -> Result<String, String> {
    let id = new_id();
    let mut store = store.lock().unwrap();
    let scratch = ade_core::workspace::scratch_root(&store.root);
    // The historic empty command means ACP. Persist the choice on new sessions instead of changing old ones.
    let command = if command.is_empty() { crate::cli_sessions::default_command() } else { command };
    let mut meta = SessionMeta { id: id.clone(), cwd, command, updated: store::now_ms(), ..SessionMeta::default() };
    if meta.cwd.is_empty() || Path::new(&meta.cwd) == scratch {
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
    store.save_session(meta)?;
    Ok(id)
}

/// A new conversation in the existing checkout. It never switches branches, moves a
/// draft, shares the parent log or reuses the server's session ID.
#[tauri::command]
pub async fn start_session_on_branch(app: AppHandle, source: String, branch: String) -> Result<String, String> {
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
    let actual = tauri::async_runtime::spawn_blocking(move || workspace::branch(Path::new(&folder))).await.map_err(|_| "Could not read the branch. Check the project and try again.")?;
    let mut store = store.lock().unwrap();
    let from = store.session(&source).ok_or(missing)?;
    let next = thread_on_branch(&from, &cwd, actual.as_deref(), &branch)?;
    require_cloned(&store.root, next.project())?;
    let id = next.id.clone();
    store.save_session(next)?;
    Ok(id)
}

fn thread_on_branch(from: &SessionMeta, cwd: &str, actual: Option<&str>, expected: &str) -> Result<SessionMeta, String> {
    if from.archived || from.remote_host().is_some() || transfer::stored(from).is_some() || from.cwd != cwd || expected.is_empty() || actual != Some(expected) {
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
    let dir = {
        let store = store.lock().unwrap();
        // A message of the bots' group conversation belongs to no session yet; it is never private.
        if !headers.contains_key("agent-room") {
            let id = headers.get("agent-session").and_then(|value| value.to_str().ok()).ok_or("Choose a conversation before attaching a file.")?;
            let meta = store.session(id).ok_or("The session is closed. Reopen it and attach the file again.")?;
            if meta.private {
                return sessions.uploads.add(id, name, bytes);
            }
        }
        store.blobs().join(new_id())
    };
    let started = std::time::Instant::now();
    std::fs::create_dir_all(&dir).map_err(|error| format!("Cannot create {}: {error}", dir.display()))?;
    let path = dir.join(name);
    std::fs::write(&path, bytes).map_err(|error| format!("Cannot write {}: {error}", path.display()))?;
    diagnostics.io("attachments", "save", 0, bytes.len() as u64, started.elapsed());
    Ok(path.to_string_lossy().into_owned())
}

/// The known agents on `PATH`, for the composer's agent picker.
#[tauri::command]
pub async fn agents_on_path() -> Vec<AgentChoice> {
    agents::on_path().into_iter().map(|known| AgentChoice { name: known.name.into(), command: known.command_line() }).collect()
}

/// Runs session `id` on `command` from its next start, under that agent's account. After a prompt no agent session
/// carries over, so the next prompt carries the history (mechanic 16).
#[tauri::command]
pub fn switch_agent(app: AppHandle, id: String, command: Vec<String>) -> Result<(), String> {
    let store = app.state::<Mutex<Store>>().inner();
    let mut store = store.lock().unwrap();
    let mut meta = store.session(&id).ok_or_else(|| format!("no session {id}"))?;
    let old = command_of(&meta);
    if store.running().contains(&id) {
        return Err("A turn is running".into());
    }
    if meta.private && old != command {
        return Err("This private session cannot be copied to another agent. Use /model here or start a separate conversation. The current session is unchanged.".into());
    }
    if old != command && transfer::stored(&meta).is_some() {
        return Err("Open the destination or finish the transfer before switching agents. A limited thread must first be reviewed on its host.".into());
    }
    if old == command {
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
        snapshot.push(Record { seq: next, at: store::now_ms(), event: Event::Handoff { from, to } });
        log.append(&snapshot)?;
        log.sync()?;
    }
    let known = agents::known(&command).map(|known| known.name);
    meta.account = known.and_then(|name| store.settings(Some(meta.project())).agents.remove(name)).map(|own| own.account).unwrap_or_default();
    meta.command = command.clone();
    meta.agent_session.clear();
    meta.handoff |= prompted;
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
pub async fn start_in_worktree(app: AppHandle, project: String, consent: Option<String>) -> Result<String, String> {
    let pick = Pick::New { start_from: String::new(), prefix: None, repositories: Vec::new() };
    new_workspace(&app, None, project, new_id(), pick, consent).await
}

/// A new thread starts in the selected checkout. Its transcript is independent,
/// and the original draft and attachments remain accessible on Back.
#[tauri::command]
pub async fn workspace_session(app: AppHandle, source: String, id: String, pick: Pick, consent: Option<String>) -> Result<String, String> {
    let project = {
        let store = app.state::<Mutex<Store>>().inner().lock().unwrap();
        let meta = store.session(&source).ok_or("The source conversation was closed. Reopen it and try again.")?;
        if agents::attach::host(&meta.command).is_some() {
            return Err("Choose a local conversation to create a worktree on this computer.".into());
        }
        meta.project().to_owned()
    };
    new_workspace(&app, Some(source), project, id, pick, consent).await
}

/// A new session for `project` in a worktree of its own, under an id the caller chose.
pub(crate) async fn worktree_session(app: &AppHandle, project: String, id: String) -> Result<String, String> {
    let pick = Pick::New { start_from: String::new(), prefix: None, repositories: Vec::new() };
    new_workspace(app, None, project, id, pick, None).await
}

async fn new_workspace(app: &AppHandle, source: Option<String>, project: String, id: String, pick: Pick, consent: Option<String>) -> Result<String, String> {
    require_cloned(&app.state::<Mutex<Store>>().lock().unwrap().root, &project)?;
    let prepared = crate::worktrees::prepare(app, &project, pick, &id, consent).await?;
    let mut store = app.state::<Mutex<Store>>().inner().lock().unwrap();
    if store.session(&id).is_some() {
        return Err("That session already exists. Open the saved session instead of creating it again.".into());
    }
    let mut meta =
        SessionMeta { id: id.clone(), cwd: prepared.path.clone(), project: project.clone(), command: crate::cli_sessions::default_command(), updated: store::now_ms(), ..SessionMeta::default() };
    if let Some(source) = source {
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
    let multi = prepared.multi;
    meta.extra.insert("setup_status".into(), json!("preparing"));
    if multi {
        meta.extra.insert("setup_layout".into(), json!(true));
    }
    store.save_session(meta)?;
    let live = live(app, &store, &id)?;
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
        while let Ok(progress) = steps.recv_blocking() {
            let line = match progress {
                JobEvent::Output { line } => line,
                JobEvent::Step { text } | JobEvent::Warning { text, .. } => {
                    let text = ade_core::log::redact(&text);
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
        *live.refused.lock().unwrap() = refused;
        let _ = live.events.send_blocking(event);
        if gate.is_some() {
            *live.starting.lock().unwrap() = None;
        }
        drop(gate);
    });
    Ok(id)
}

fn setup_refusal(status: Option<&str>) -> Option<String> {
    match status {
        Some("failed") => Some("Setup failed. Your draft is unchanged. Review the log and continue when the worktree is ready.".into()),
        Some("preparing" | "interrupted") => Some("Worktree setup was interrupted. Check the files before continuing. Your draft is unchanged.".into()),
        Some("missing") => Some("The worktree was not created. Your draft is unchanged. Check the log and create a new worktree.".into()),
        _ => None,
    }
}

/// A failed bootstrap script must not trigger the pending prompt without a fresh decision.
#[tauri::command]
pub fn continue_after_setup(store: State<Mutex<Store>>, sessions: State<Sessions>, id: String) -> Result<(), String> {
    let mut store = store.lock().unwrap();
    let mut meta = store.session(&id).ok_or("This session is closed.")?;
    if !matches!(meta.extra.get("setup_status").and_then(Value::as_str), Some("failed" | "preparing" | "interrupted")) {
        return Err("There is no interrupted setup for this worktree.".into());
    }
    let live = sessions.live.lock().unwrap().get(&id).cloned();
    if live.as_ref().is_some_and(|live| live.starting.lock().unwrap().is_some()) {
        return Err("Wait for setup to finish before continuing.".into());
    }
    let project = Path::new(&meta.project);
    let cwd = Path::new(&meta.cwd);
    let valid = if meta.extra.get("setup_layout").and_then(Value::as_bool) == Some(true) {
        workspace::layout::layout_path(&store.root, project, &id) == cwd
            && cwd.symlink_metadata().is_ok_and(|info| info.is_dir())
            && meta.extra.get("setup_status").and_then(Value::as_str) == Some("failed")
    } else {
        let repo = workspace::repo_of(project)?;
        workspace::worktree_path(&store.root, &repo, &id) == cwd && workspace::repo_of(cwd)? == repo
    };
    if !valid {
        return Err("The original worktree is unavailable. Restore it and try again. Your draft is unchanged.".into());
    }
    meta.extra.insert("setup_status".into(), json!("continued"));
    store.save_session(meta)?;
    if let Some(live) = live {
        *live.refused.lock().unwrap() = None;
    }
    Ok(())
}

/// Sends a text prompt to session `id`, starting or resuming its agent, and resolves with the stop reason when the turn
/// ends. Refused while a turn runs.
#[tauri::command]
pub async fn send_prompt(app: AppHandle, id: String, text: String, attachments: Vec<String>) -> Result<String, String> {
    send_as(app, id, text, attachments, None).await
}

/// `send_prompt` for the scheduled run `run`: not sent once the run ended.
pub(crate) async fn send_run(app: AppHandle, id: String, text: String, run: String) -> Result<String, String> {
    send(app, id, text, Vec::new(), None, run).await
}

/// `send_prompt` for the user, or for the bot `author`: what a bot writes brings along only the sessions that bot may
/// read, and the prompt of a job is not sent once the job ended.
pub(crate) async fn send_as(app: AppHandle, id: String, text: String, attachments: Vec<String>, author: Option<crate::bots::Author>) -> Result<String, String> {
    send(app, id, text, attachments, author, String::new()).await
}

async fn send(app: AppHandle, id: String, text: String, mut attachments: Vec<String>, author: Option<crate::bots::Author>, run: String) -> Result<String, String> {
    let (cancel, stopped) = async_channel::bounded(1);
    let (meta, launch, live, history, mentions, brief, local) = {
        let mut store = app.state::<Mutex<Store>>().inner().lock().unwrap();
        let meta = store.session(&id).ok_or_else(|| format!("no session {id}"))?;
        require_cloned(&store.root, meta.project())?;
        if store.running().contains(&id) {
            return Err("A turn is running. Your draft is unchanged.".into());
        }
        if !meta.private {
            validate_attachments(&store, &attachments)?;
        }
        let live = live(&app, &store, &id)?;
        let (command, launch) = launch_for_session(&app, &store, &meta);
        let history = if meta.handoff {
            let records = event::retire(store::try_read_records(&store.session_log(&id))?);
            event::history(records.iter().map(|record| &record.event), store.settings(Some(meta.project())).handoff_budget())
        } else {
            String::new()
        };
        {
            let mut active = live.sending.lock().unwrap();
            if active.is_some() {
                return Err("The previous message is still being sent. Your draft is unchanged.".into());
            }
            let work = author.as_ref().and_then(|author| author.job.clone()).unwrap_or_else(|| run.clone());
            *active = Some(Sending { cancel, work });
        }
        // A cancel either ended the job or the run before this look, or comes after it and finds the channel above.
        let ended = || (!run.is_empty() && app.state::<crate::automations::Automations>().run_ended(&run)).then(|| "The run ended before its message was sent.".to_string());
        if let Some(error) = author.as_ref().and_then(|author| author.refused(&store.root, &meta.bot)).or_else(ended) {
            live.sending.lock().unwrap().take();
            return Err(error);
        }
        // Waiting for a cold ACP handshake counts as work, even before we know it is safe to
        // send the prompt. A session server alone decides when a shared turn starts and ends.
        let local = !agents::attaches(&command);
        if local {
            store.set_running(&id, true);
        }
        let mentions = if meta.private || !text.contains("ade://session/") {
            Vec::new()
        } else {
            let known = author.as_ref().map(|author| author.known(&store.root));
            let may = |other: &SessionMeta| author.as_ref().zip(known.as_ref()).is_none_or(|(author, bots)| author.reads(bots, other));
            crate::branches::mention_blocks(&store, &app.state::<Sessions>(), &id, &text, may)
        };
        let brief = crate::bots::brief(&store.root, &meta);
        (SessionMeta { command, ..meta }, launch, live, history, mentions, brief, local)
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
        let mut blocks = if meta.private {
            let mut blocks = prompt_blocks(&text, &[]);
            blocks.extend(app.state::<Sessions>().uploads.blocks(&id, &attachments)?);
            blocks
        } else {
            prompt_blocks(&text, &attachments)
        };
        blocks.splice(..0, mentions);
        if !history.is_empty() {
            blocks.insert(0, json!({"type": "text", "text": history,"_meta":{"adeContext":true}}));
        }
        if let Some((text, _)) = &brief {
            blocks.insert(0, json!({"type": "text", "text": text,"_meta":{"adeContext":true}}));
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
        let cancelled = stopped.try_recv().is_ok();
        live.state.lock().unwrap().check_mode()?;
        if matches!(&*agent, Agent::Attach(_)) {
            if cancelled {
                return Err("Sending was cancelled. Your draft is unchanged.".to_string());
            }
            // The server emits User, TurnStart, errors and TurnEnd for every client. In particular a
            // rejected prompt must never appear in the conversation or retire the user's draft.
            return prompt_until_stopped(&agent, blocks, stopped).await.map(|(reason, _)| reason);
        }
        if live.events.is_closed() {
            return Err("The active agent changed. Check the session and send the draft again.".into());
        }
        let events = &live.events;
        let _ = events.send(Event::User { text, attachments: std::mem::take(&mut attachments) }).await;
        let _ = events.send(Event::TurnStart).await;
        let outcome = if cancelled { Ok(("cancelled".to_string(), None)) } else { prompt_until_stopped(&agent, blocks, stopped).await };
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
    live.sending.lock().unwrap().take();
    result
}

/// Only a successful upload to the window's blob store may be passed on to an agent.
pub fn validate_attachments(store: &Store, paths: &[String]) -> Result<(), String> {
    if paths.is_empty() {
        return Ok(());
    }
    let error = "An attachment is missing or outside Agent storage. Your draft is unchanged. Attach the file again.";
    let root = store.blobs().canonicalize().map_err(|_| error)?;
    for path in paths {
        let path = Path::new(path).canonicalize().map_err(|_| error)?;
        if !path.starts_with(&root) || !path.is_file() {
            return Err(error.into());
        }
    }
    Ok(())
}

/// Poll the prompt first so a stop never reaches the protocol before its prompt request.
async fn prompt_until_stopped(agent: &Agent, blocks: Vec<Value>, stopped: async_channel::Receiver<()>) -> Result<(String, Option<event::Tokens>), String> {
    use std::future::{Future, poll_fn};
    use std::pin::pin;
    use std::task::Poll;

    let mut prompt = pin!(agent.prompt(blocks));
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
    agent.cancel()?;
    prompt.await
}

/// Starts session `id`'s agent before its first prompt, so the composer shows its pickers (mechanic 22).
#[tauri::command]
pub async fn warm_session(app: AppHandle, id: String) -> Result<(), String> {
    let (meta, launch, live) = prepare(&app, &id)?;
    agent(&live, &meta, &launch).await.map(drop)
}

/// Sets the agent's picker `option` to `value`, starting the agent when it is not running.
#[tauri::command]
pub async fn set_option(app: AppHandle, id: String, option: ConfigOption, value: String, confirmed: Option<bool>) -> Result<(), String> {
    let (meta, launch, live) = prepare(&app, &id)?;
    let agent = agent(&live, &meta, &launch).await?;
    set_on(&live, &agent, option, value, confirmed).await
}

/// `set_option` on the agent that runs in `live`, and on no later one of the session.
async fn set_on(live: &Live, agent: &Agent, option: ConfigOption, value: String, confirmed: Option<bool>) -> Result<(), String> {
    if live.events.is_closed() {
        return Err("The active agent changed. Check the session and choose again.".into());
    }
    let option = live.state.lock().unwrap().select_shown(&option, &value, confirmed.unwrap_or_default())?;
    let options = agent.set_option(&option, &value).await?;
    // A mode set through session/set_mode answers with nothing, so the picker shows the choice from here.
    let options = if options.is_empty() && option.via_mode && !matches!(agent, Agent::Attach(_)) { event::with_mode(&live.state.lock().unwrap().options, &value) } else { options };
    if !options.is_empty() {
        let _ = live.events.send(Event::Config { options }).await;
    }
    Ok(())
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
    set_on(&live, &agent, shown, value.clone(), Some(category == "mode")).await.map_err(|error| format!("The agent did not take the {word} {value}: {error}"))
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

#[derive(Debug, Default, serde::Deserialize, Serialize, specta::Type)]
#[serde(default)]
pub struct SessionReply {
    pub text: String,
    pub choices: Vec<SessionChoice>,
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
        if let Some(runs) = self.workflows.as_mut() {
            runs.iter_mut().for_each(SessionWorkflow::redact);
        }
        if let Some(tasks) = self.tasks.as_mut() {
            tasks.retain_mut(|task| {
                task.summary = redact(&task.summary);
                matches!(task.kind.as_str(), "shell" | "agent" | "job" | "session")
                    && task.id == redact(&task.id)
                    && !task.id.is_empty()
                    && task.id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            });
        }
        if self.document.as_ref().is_some_and(|doc| redact(&doc.content) != doc.content || redact(&doc.path) != doc.path) {
            self.document = None;
            self.text = "This memory document may contain credentials. It was left unchanged. Review it in your local editor.".into();
        }
        self.cwd = self.cwd.as_deref().map(redact);
        self.copy = self.copy.as_deref().map(redact);
        self.draft = self.draft.as_deref().map(redact);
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
}

/// Only an attached, writable session on an upgraded host can authorize a move.
/// Recheck this on every command too, as the session can reconnect in between.
#[tauri::command]
pub async fn session_handoff_status(app: AppHandle, id: String) -> Result<bool, String> {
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
    Ok(attach.supports_handoff())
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
        SessionAction::WorkspacePaths if text.starts_with("/workspace add ") || text.starts_with("/workspace remove ") => "workspace_paths",
        SessionAction::WorkspacePaths => return Err("Choose a directory after /workspace add or /workspace remove.".into()),
    };
    control(&app, &id, json!({"method":method,"text":text})).await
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
    let store = app.state::<Mutex<Store>>().inner().lock().unwrap();
    let meta = store.session(id).ok_or_else(|| format!("no session {id}"))?;
    let live = live(app, &store, id)?;
    let (command, launch) = launch_for_session(app, &store, &meta);
    Ok((SessionMeta { command, ..meta }, launch, live))
}

fn launch_for_session(app: &AppHandle, store: &Store, meta: &SessionMeta) -> (Vec<String>, Launch) {
    let (command, mut launch) = launch_of(store, meta);
    // Only the ACP adapter on this machine consumes local stdio MCP servers.
    // Never pass a device capability to a remote relay or persist it in settings.
    if !agents::attaches(&command) && !agents::speaks_codex(&command) && !meta.private {
        // A bot reaches the one device it was given through its own tools, and no other bot's.
        if meta.bot.is_empty() {
            launch.mcp_servers.extend(crate::devices::agent_mcp_server(app, &store.root, &meta.id));
        } else {
            launch.mcp_servers.extend(crate::bots::agent_mcp_server(app, store, meta));
        }
        launch.mcp_servers.extend(crate::linked_hosts::agent_mcp_server(app, store, meta));
    }
    (command, launch)
}

pub fn launch_of(store: &Store, meta: &SessionMeta) -> (Vec<String>, Launch) {
    let (mut command, launch) = agents::launch(&store.settings(Some(meta.project())), &command_of(meta), Some(&meta.account), &store.accounts());
    if meta.private {
        agents::attach::require_private(&mut command);
    }
    (command, launch)
}

/// Cancels session `id`'s turn; its open requests are answered as cancelled first, as ACP asks.
#[tauri::command]
pub fn cancel_turn(sessions: State<Sessions>, id: String) -> Result<(), String> {
    let Some(live) = sessions.live.lock().unwrap().get(&id).cloned() else { return Ok(()) };
    let adapter = live.agent.lock().unwrap().clone();
    if let Some(Agent::Attach(attach)) = adapter.as_deref() {
        // This may be a turn initiated from the terminal. The server resolves any open request.
        return attach.cancel();
    }
    let open = live.state.lock().unwrap().turn.requests().to_vec();
    for request in open {
        let (request, answer) = match request {
            Event::Permission { request, .. } => (request, json!({"outcome": {"outcome": "cancelled"}})),
            Event::Question { request, .. } => (request, json!({"action": "cancel"})),
            _ => continue,
        };
        answer_with(&live, request, answer)?;
    }
    if let Some(sending) = live.sending.lock().unwrap().as_ref() {
        let _ = sending.cancel.try_send(());
    }
    Ok(())
}

/// Cancels session `id`'s turn for the end of some work, unless this app sent the turn for something else: the user may
/// have started their own there. `mine`: whether a job or a run, or the user by an empty id, is that work.
pub(crate) fn cancel_work(sessions: State<Sessions>, id: &str, mine: impl Fn(&str) -> bool) -> Result<(), String> {
    let other = sessions.live.lock().unwrap().get(id).is_some_and(|live| live.sending.lock().unwrap().as_ref().is_some_and(|sending| !mine(&sending.work)));
    if other { Ok(()) } else { cancel_turn(sessions, id.to_string()) }
}

/// Answers the permission request or question `request` of an `Event::Permission` or `Event::Question`.
#[tauri::command]
pub async fn answer(sessions: State<'_, Sessions>, id: String, request: Value, answer: Value) -> Result<(), String> {
    let live = sessions.live.lock().unwrap().get(&id).cloned().ok_or("The agent that asked has ended.")?;
    let adapter = live.agent.lock().unwrap().clone();
    if let Some(Agent::Attach(attach)) = adapter.as_deref() {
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
        let mut views = sessions.shown.lock().unwrap();
        if views.get(&owner) == Some(&id) {
            views.remove(&owner);
        }
        return Ok(());
    }
    sessions.shown.lock().unwrap().insert(owner, id.clone());
    let mut store = store.lock().unwrap();
    match store.session(&id) {
        Some(meta) if meta.unread => store.save_session(SessionMeta { unread: false, ..meta }),
        _ => Ok(()),
    }
}

/// An explicit detach releases this view only. Other windows may still share the connection.
/// In particular a pending prompt must not hold its connection open or receive Cancel on drop.
#[tauri::command]
pub fn close_session(window: Window, store: State<Mutex<Store>>, sessions: State<Sessions>, id: String, detach_view: Option<String>) -> Result<(), String> {
    let Some(view) = detach_view else {
        sessions.forget(&id);
        return Ok(());
    };
    let mut store = store.lock().unwrap();
    let owner = (window.label().to_string(), view);
    let mut views = sessions.shown.lock().unwrap();
    if views.get(&owner) != Some(&id) {
        return Err("The conversation changed. Select the session again to detach.".into());
    }
    if views.iter().any(|(key, shown)| *key != owner && shown == &id) {
        views.remove(&owner);
        return Ok(());
    }
    let mut all = sessions.live.lock().unwrap();
    let live = all.get(&id).ok_or("This session is already disconnected. Reopen it from the sidebar.")?;
    let adapter = live.agent.lock().unwrap().clone();
    let Some(Agent::Attach(attach)) = adapter.as_deref() else {
        return Err("Only an attached Agent CLI session can be detached. The current agent was left running.".into());
    };
    if store.session(&id).is_none_or(|meta| meta.agent_session.is_empty()) {
        return Err("Agent is still connecting. Wait for the session to open and try again.".into());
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

fn answer_with(live: &Live, request: Value, answer: Value) -> Result<(), String> {
    let agent = live.agent.lock().unwrap().clone().ok_or("The agent that asked has ended.")?;
    let schema = live.state.lock().unwrap().start_answer(&request, &answer)?;
    if let Err(error) = agent.answer(&request, answer.clone()) {
        live.state.lock().unwrap().retry(&request);
        return Err(error);
    }
    if !matches!(&*agent, Agent::Attach(_)) {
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
        return Ok(Vec::new());
    }
    Ok(records)
}

/// Session `id`'s live state, made on first use with an intake thread that stores its records.
fn live(app: &AppHandle, store: &Store, id: &str) -> Result<Arc<Live>, String> {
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
    let state = SessionState::new(records, served, max_mode);
    let (events, received) = async_channel::unbounded();
    // A disconnected server may still be working. Only locally persisted adapter turns can be abandoned.
    if !served && state.turn.open {
        let _ = events.send_blocking(Event::TurnEnd { stop_reason: "aborted".into(), tokens: None });
    }
    let live = Arc::new(Live {
        root: store.root.clone(),
        events,
        agent: Mutex::new(None),
        sending: Mutex::new(None),
        starting: Mutex::new(None),
        file_requests: tauri::async_runtime::Mutex::new(()),
        refused: Mutex::new(setup_refusal(meta.extra.get("setup_status").and_then(Value::as_str))),
        state: Mutex::new(state),
        plugins: Mutex::new(Vec::new()),
    });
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
async fn agent(live: &Live, meta: &SessionMeta, launch: &Launch) -> Result<Arc<Agent>, String> {
    require_cloned(&live.root, meta.project())?;
    let (done, waiting) = async_channel::bounded::<()>(1);
    loop {
        let other = {
            let mut starting = live.starting.lock().unwrap();
            if let Some(reason) = live.refused.lock().unwrap().clone() {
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
    let mut started = start_agent(live, meta, launch).await.map(Arc::new);
    if live.events.is_closed() {
        started = Err("The session closed during startup. No message was sent.".into());
    }
    *live.agent.lock().unwrap() = started.as_ref().ok().cloned();
    *live.starting.lock().unwrap() = None;
    drop(done);
    started
}

async fn start_agent(live: &Live, meta: &SessionMeta, launch: &Launch) -> Result<Agent, String> {
    if meta.private && !agents::attach::private_command(&meta.command) {
        return Err("The selected adapter cannot keep this session private. Restore Agent CLI and retry. No prompt was sent.".into());
    }
    let events = live.events.clone();
    // Read a repository-specific GitHub login only for a trusted local project.
    // The provider's own explicit environment takes precedence over that preference.
    let mut launch = launch.clone();
    if agents::attach::host(&meta.command).is_none() && launch.var("GH_TOKEN").is_none() && launch.var("GITHUB_TOKEN").is_none() {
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
    while let Ok(first) = received.recv_blocking() {
        let Some(live) = source.upgrade() else { return };
        let mut records = Vec::new();
        let mut plugins = None;
        for event in std::iter::once(first).chain(std::iter::from_fn(|| received.try_recv().ok()).take(511)) {
            if let Event::OpenPage { url } = event {
                let shown = sessions.is_shown(id);
                if shown && sessions.live.lock().unwrap().get(id).is_some_and(|active| Arc::ptr_eq(active, &live)) {
                    let _ = app.emit_to(tauri::EventTarget::webview("main"), "open-page", json!({"session":id,"url":url}));
                }
                continue;
            }
            let Some(event) = plugin_status::separate(event, &mut plugins) else { continue };
            let replay = matches!(event, Event::Replay);
            records.push(Record { seq: next, at: store::now_ms(), event: event::bound(event) });
            next += 1;
            if replay {
                for item in prefix {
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
        let effects = live.state.lock().unwrap().apply(&mut records, shown);
        let save = || -> Result<(), String> {
            if let Some(log) = log {
                log.append_queued(&records)?;
                if effects.contains(&Effect::Running(false)) {
                    log.sync()?;
                }
            }
            Ok(())
        };
        let saved = save();
        let indexed = update_meta(&mut store, id, &records, &effects);
        let plugins_changed = plugins.is_some_and(|next| plugin_status::replace(&store, id, &live, next));
        drop(store);
        if plugins_changed {
            signal_plugins(app, &sessions, id);
        }
        if let Err(reason) = saved.and(indexed) {
            let text = format!("Agent could not save this session ({reason}). Copy any unsaved text, check disk access and reopen the session.");
            // Fail closed after a lost write. Do not silently build a new log past a gap.
            *live.refused.lock().unwrap() = Some(text.clone());
            records.push(Record { seq: next, at: store::now_ms(), event: Event::Error { text } });
            next += 1;
        }
        let windows: Vec<_> = sessions.windows.lock().unwrap().values().cloned().collect();
        for window in windows {
            for record in &records {
                if window.send_blocking(Update { session: id.to_string(), record: record.clone() }).is_err() {
                    break;
                }
            }
        }
    }
}

/// The index record after `records`: the agent's session id, the title, and the turn's state.
fn update_meta(store: &mut Store, id: &str, records: &[Record], effects: &[Effect]) -> Result<(), String> {
    let Some(mut meta) = store.session(id) else { return Ok(()) };
    let before = meta.clone();
    for effect in effects {
        match effect {
            Effect::Running(running) => {
                meta.working = *running;
                store.set_running(id, *running);
            }
            Effect::Failed(failed) => meta.failed = *failed,
            Effect::Unread => meta.unread = true,
            Effect::Seen(seq) => meta.seen = Some(*seq),
            Effect::Said(text) if !meta.bot.is_empty() && !meta.private => meta.said.clone_from(text),
            Effect::Said(_) => {}
        }
    }
    // A handoff prefix is prior context, never a new message or a new session identity.
    let start = records.iter().rposition(|r| matches!(r.event, Event::Handoff { .. })).map_or(0, |i| i + 1);
    for record in &records[start..] {
        match &record.event {
            Event::Link { up } => store.set_unreachable(id, !up),
            Event::Started { agent_session, private, .. } => {
                meta.agent_session = agent_session.clone();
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
                meta.archived = false;
            }
            _ => {}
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
    fn a_normal_thread_replaces_every_transfer_flag_in_the_session_index() {
        let home = tempfile::tempdir().unwrap();
        let mut store = Store::open(home.path()).unwrap();
        let mut source =
            SessionMeta { id: "moved".into(), cwd: home.path().to_string_lossy().into_owned(), command: vec!["agent".into(), "serve".into()], max_mode: "plan".into(), ..SessionMeta::default() };
        source.extra.insert("future".into(), json!({"shapes":[3]}));
        store.save_session(source).unwrap();
        let update = |store: &mut Store, seq, status| {
            let transfer = event::ThreadTransfer::from_status(&status);
            update_meta(store, "moved", &[Record { seq, at: seq, event: Event::TransferChanged { transfer } }], &[]).unwrap();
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
        let reply = |path: &str, text: &str| SessionReply { document: Some(MemoryDocument { ticket: 1, path: path.into(), content: text.into() }), ..Default::default() }.redacted();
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
                .register::<HandoffOptions>()
                .register::<ade_core::event::ThreadTransfer>()
                .register::<ade_core::event::MoveDestination>()
                .register::<crate::cli_sessions::CliSession>()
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
