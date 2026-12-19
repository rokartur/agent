//! The one seam between ade-core and the web: plain commands, and each session's records as one Channel message per
//! frame to every window. The TypeScript side of every type here is generated into `ade/web/src/bindings.ts`.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ade_core::agents::{self, Agent, Launch};
use ade_core::event::{self, ConfigOption, Event, Record};
use ade_core::prompt::prompt_blocks;
use ade_core::sidebar::Status;
use ade_core::store::{self, Log, SessionMeta, Store};
use ade_core::turn::{Effect, Turn};
use ade_core::workspace::{self, Creation, Progress, Script};
use serde::Serialize;
use serde_json::{Value, json};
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
    /// The sessions whose agent ran in this app, by store id.
    live: Mutex<HashMap<String, Arc<Live>>>,
    /// Each window's coalescer, by window label. A page that reloads subscribes again and replaces its own.
    windows: Mutex<HashMap<String, async_channel::Sender<Update>>>,
    /// The sessions a window shows: a turn that ends there is seen, elsewhere it is unread.
    shown: Mutex<HashSet<String>>,
}

/// A session's agent and its intake: everything the agent and the app say goes through `events`, and one thread
/// stores it as records, so each record's seq follows the last.
struct Live {
    events: async_channel::Sender<Event>,
    agent: Mutex<Option<Arc<Agent>>>,
    cancel: Mutex<Option<async_channel::Sender<()>>>,
    /// Closed once the agent being started is up or failed: a second caller waits on it rather than starting another.
    starting: Mutex<Option<async_channel::Receiver<()>>>,
    /// Why the agent must not start: its worktree was not made.
    refused: Mutex<Option<String>>,
    turn: Arc<Mutex<Turn>>,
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
    /// The status of each session whose turn runs here: Needs you while its agent waits on an answer.
    pub fn statuses(&self, running: &HashSet<String>) -> HashMap<String, Status> {
        let live = self.live.lock().unwrap();
        let status = |id: &String| {
            let waits = live.get(id).is_some_and(|live| !live.turn.lock().unwrap().requests().is_empty());
            if waits { Status::NeedsYou } else { Status::Working }
        };
        running.iter().map(|id| (id.clone(), status(id))).collect()
    }

    /// Drops the session's agent, which closes its process: a rewind or a close.
    pub fn forget(&self, id: &str) {
        self.live.lock().unwrap().remove(id);
    }
}

#[tauri::command]
pub fn subscribe(window: Window, sessions: State<Sessions>, channel: Channel<Vec<Update>>) {
    let (updates, received) = async_channel::unbounded();
    sessions.windows.lock().unwrap().insert(window.label().to_string(), updates);
    std::thread::spawn(move || coalesce(&received, &channel));
}

/// Makes a new session for `command` in `cwd`; its agent starts with the first prompt.
#[tauri::command]
pub fn start_session(store: State<Mutex<Store>>, command: Vec<String>, cwd: String) -> Result<String, String> {
    let id = new_id();
    store.lock().unwrap().save_session(SessionMeta { id: id.clone(), cwd, command, updated: store::now_ms(), ..SessionMeta::default() })?;
    Ok(id)
}

/// A remote session's path is on its host; a worktree being prepared may not exist yet.
#[tauri::command]
pub async fn folder_missing(app: AppHandle, id: String) -> Result<bool, String> {
    let store = app.state::<Mutex<Store>>().inner().lock().unwrap();
    let meta = store.session(&id).ok_or_else(|| format!("no session {id}"))?;
    let sessions = app.state::<Sessions>();
    let starting = sessions.live.lock().unwrap().get(&id).is_some_and(|live| live.starting.lock().unwrap().is_some());
    let remote = agents::attaches(&meta.command) && agents::attach::host(&meta.command).is_some();
    Ok(!(starting || remote || Path::new(&meta.cwd).is_dir()))
}

/// Relocates only the session whose missing directory prompted the dialog. Cancelling leaves the store untouched.
#[tauri::command]
pub async fn choose_session_folder(app: AppHandle, window: tauri::WebviewWindow, id: String, cwd: String) -> Result<(), String> {
    let Some(folder) = crate::folder_dialog::pick(&window).await? else { return Ok(()) };
    if !Path::new(&folder).is_dir() {
        return Err("The selected directory is unavailable".into());
    }
    let mut store = app.state::<Mutex<Store>>().inner().lock().unwrap();
    let mut meta = store.session(&id).ok_or_else(|| format!("no session {id}"))?;
    if meta.cwd != cwd || Path::new(&meta.cwd).is_dir() {
        return Err("The session folder has already changed or returned".into());
    }
    let live = live(&app, &store, &id)?;
    if store.running().contains(&id) || live.starting.lock().unwrap().is_some() {
        return Err("The session is busy".into());
    }
    meta.cwd = folder.clone();
    store.save_session(meta)?;
    *live.refused.lock().unwrap() = None;
    if let Some(agent) = live.agent.lock().unwrap().take() {
        agent.close();
    }
    let _ = live.events.send_blocking(Event::Notice { text: format!("Moved to {folder}") });
    Ok(())
}

/// Keeps a file pasted or dropped into the composer in the store's blobs, under the name in the `name` header, and
/// returns its path for `send_prompt`.
#[tauri::command]
pub fn save_attachment(store: State<Mutex<Store>>, request: tauri::ipc::Request) -> Result<String, String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else { return Err("The file comes as raw bytes.".into()) };
    let name = request.headers().get("name").and_then(|name| name.to_str().ok()).unwrap_or("file");
    // Only the last part of the name: a page's "../x" must not leave the blobs folder.
    let name = Path::new(name).file_name().and_then(|name| name.to_str()).unwrap_or("file");
    let dir = store.lock().unwrap().blobs().join(new_id());
    std::fs::create_dir_all(&dir).map_err(|error| format!("Cannot create {}: {error}", dir.display()))?;
    let path = dir.join(name);
    std::fs::write(&path, bytes).map_err(|error| format!("Cannot write {}: {error}", path.display()))?;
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
    if old == command {
        return Ok(());
    }
    let prompted = event::retire(store::read_records(&store.session_log(&id))).iter().any(|record| matches!(record.event, Event::User { .. }));
    // shortcut: what the replaced agent sends while it closes can still reach the log, as on a rewind.
    app.state::<Sessions>().forget(&id);
    let known = agents::known(&command).map(|known| known.name);
    meta.account = known.and_then(|name| store.settings(Some(meta.project())).agents.remove(name)).map(|own| own.account).unwrap_or_default();
    meta.command = command.clone();
    meta.agent_session.clear();
    meta.handoff |= prompted;
    store.save_session(meta)?;
    if prompted {
        let (from, to) = (agents::name(&old).to_string(), agents::name(&command).to_string());
        let _ = live(&app, &store, &id)?.events.send_blocking(Event::Handoff { from, to });
    }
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

/// A new session in a new worktree of `project`, on a branch from its current one (mechanic 21). The worktree's steps
/// show in the thread, and its agent starts once the worktree is made. `consent` is the setup script the user approved.
#[tauri::command]
pub fn start_in_worktree(app: AppHandle, project: String, consent: Option<String>) -> Result<String, String> {
    let store = app.state::<Mutex<Store>>().inner();
    let mut store = store.lock().unwrap();
    let repo = workspace::repo_of(Path::new(&project))?;
    let start_from = workspace::git(Path::new(&project), &["rev-parse", "--abbrev-ref", "HEAD"])?;
    let id = new_id();
    let path = workspace::worktree_path(&store.root, &repo, &id);
    let meta = SessionMeta { id: id.clone(), cwd: path.to_string_lossy().into_owned(), project: project.clone(), updated: store::now_ms(), ..SessionMeta::default() };
    store.save_session(meta)?;
    let creation = Creation { repo, path, name: id.clone(), start_from: start_from.trim().to_string() };
    prepare_worktree(&app, &store, &project, creation, consent)?;
    Ok(id)
}

pub(crate) fn prepare_worktree(app: &AppHandle, store: &Store, project: &str, creation: Creation, consent: Option<String>) -> Result<(), String> {
    let live = live(app, store, &creation.name)?;
    // The agent waits on this gate, as on another caller's start, until the worktree is made.
    let (done, gate) = async_channel::bounded::<()>(1);
    *live.starting.lock().unwrap() = Some(gate);
    let steps = workspace::create_in_background(creation, store.root.clone(), store.layers(project), consent);
    std::thread::spawn(move || {
        while let Ok(progress) = steps.recv_blocking() {
            let event = match progress {
                // shortcut: the setup script's output is dropped; it shows in a terminal row with #506.
                Progress::Output(_) => continue,
                Progress::Step(text) => Event::Notice { text },
                Progress::SetupFailed(text) => Event::Error { text },
                Progress::Done(Ok(worktree)) => Event::Notice { text: format!("Worktree ready on {}", worktree.branch) },
                Progress::Done(Err(text)) => {
                    *live.refused.lock().unwrap() = Some("The worktree was not created, so the agent does not start.".into());
                    Event::Error { text }
                }
            };
            let _ = live.events.send_blocking(event);
        }
        *live.starting.lock().unwrap() = None;
        drop(done);
    });
    Ok(())
}

/// Sends a text prompt to session `id`, starting or resuming its agent, and resolves with the stop reason when the turn
/// ends. Refused while a turn runs.
#[tauri::command]
pub async fn send_prompt(app: AppHandle, id: String, text: String, attachments: Vec<String>) -> Result<String, String> {
    let (cancel, stopped) = async_channel::bounded(1);
    let (meta, launch, live, history) = {
        let mut store = app.state::<Mutex<Store>>().inner().lock().unwrap();
        let mut meta = store.session(&id).ok_or_else(|| format!("no session {id}"))?;
        if store.unreachable().contains(&id) {
            return Err("The session host is unreachable".into());
        }
        if meta.archived {
            return Err("This session is archived".into());
        }
        if store.running().contains(&id) {
            return Err("A turn is running".into());
        }
        let live = live(&app, &store, &id)?;
        let (command, launch) = launch_of(&store, &meta);
        // Mechanic 16: after a rewind or a switch the next prompt carries the history the new agent session lacks.
        let history = if meta.handoff {
            let records = event::retire(store::read_records(&store.session_log(&id)));
            event::history(records.iter().map(|record| &record.event), store.settings(Some(meta.project())).handoff_budget())
        } else {
            String::new()
        };
        if meta.handoff {
            meta.handoff = false;
            store.save_session(meta.clone())?;
        }
        *live.cancel.lock().unwrap() = Some(cancel);
        store.set_running(&id, true);
        (SessionMeta { command, ..meta }, launch, live, history)
    };
    let mut blocks = prompt_blocks(&text, &attachments);
    if !history.is_empty() {
        blocks.insert(0, json!({"type": "text", "text": history}));
    }
    let events = live.events.clone();
    let _ = events.send(Event::User { text, attachments }).await;
    let _ = events.send(Event::TurnStart).await;
    let ended = match agent(&live, &meta, &launch).await {
        Ok(_) if stopped.try_recv().is_ok() => Ok(("cancelled".into(), None)),
        Ok(agent) => prompt_until_stopped(&agent, blocks, stopped).await,
        Err(error) => Err(error),
    };
    let (stop_reason, tokens) = match ended {
        Ok(ended) => ended,
        Err(error) => {
            live.agent.lock().unwrap().take();
            let _ = events.send(Event::Error { text: error }).await;
            ("error".into(), None)
        }
    };
    // Through the intake, so the turn ends after every event the agent sent before its answer.
    let _ = events.send(Event::TurnEnd { stop_reason: stop_reason.clone(), tokens }).await;
    // At once, not when the intake reaches the end: a prompt queued in the page goes as soon as this answers.
    live.cancel.lock().unwrap().take();
    app.state::<Mutex<Store>>().lock().unwrap().set_running(&id, false);
    Ok(stop_reason)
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
    if let Err(error) = agent(&live, &meta, &launch).await {
        let _ = live.events.send(Event::Error { text: error }).await;
    }
    Ok(())
}

/// Sets the agent's picker `option` to `value`, starting the agent when it is not running.
#[tauri::command]
pub async fn set_option(app: AppHandle, id: String, option: ConfigOption, value: String) -> Result<(), String> {
    let (meta, launch, live) = prepare(&app, &id)?;
    let options = agent(&live, &meta, &launch).await?.set_option(&option, &value).await?;
    // A mode set through session/set_mode answers with nothing, so the picker shows the choice from here.
    let options = if options.is_empty() && option.via_mode { vec![ConfigOption { current: value, ..option }] } else { options };
    if !options.is_empty() {
        let _ = live.events.send(Event::Config { options }).await;
    }
    Ok(())
}

/// The session, its agent's command line under the settings in effect, and its live state.
fn prepare(app: &AppHandle, id: &str) -> Result<(SessionMeta, Launch, Arc<Live>), String> {
    let store = app.state::<Mutex<Store>>().inner().lock().unwrap();
    let meta = store.session(id).ok_or_else(|| format!("no session {id}"))?;
    let live = live(app, &store, id)?;
    let (command, launch) = launch_of(&store, &meta);
    Ok((SessionMeta { command, ..meta }, launch, live))
}

pub fn launch_of(store: &Store, meta: &SessionMeta) -> (Vec<String>, Launch) {
    agents::launch(&store.settings(Some(meta.project())), &command_of(meta), Some(&meta.account), &store.accounts())
}

/// Cancels session `id`'s turn; its open requests are answered as cancelled first, as ACP asks.
#[tauri::command]
pub fn cancel_turn(sessions: State<Sessions>, id: String) -> Result<(), String> {
    let Some(live) = sessions.live.lock().unwrap().get(&id).cloned() else { return Ok(()) };
    let open = live.turn.lock().unwrap().requests().to_vec();
    for request in open {
        let (request, answer) = match request {
            Event::Permission { request, .. } => (request, json!({"outcome": {"outcome": "cancelled"}})),
            Event::Question { request, .. } => (request, json!({"action": "cancel"})),
            _ => continue,
        };
        answer_with(&live, None, request, answer)?;
    }
    if let Some(cancel) = live.cancel.lock().unwrap().as_ref() {
        let _ = cancel.try_send(());
    }
    Ok(())
}

/// Answers the permission request or question `request` of an `Event::Permission` or `Event::Question`.
#[tauri::command]
pub fn answer(sessions: State<Sessions>, id: String, request: Value, answer: Value) -> Result<(), String> {
    let live = sessions.live.lock().unwrap().get(&id).cloned().ok_or("The agent that asked has ended.")?;
    let schema = live.turn.lock().unwrap().requests().iter().find_map(|open| match open {
        Event::Question { request: asked, schema, .. } if *asked == request => Some(schema.clone()),
        _ => None,
    });
    answer_with(&live, schema.as_ref(), request, answer)
}

/// Shows or hides session `id` in a window: showing it reads it, and a turn that ends while shown is seen, not unread.
#[tauri::command]
pub fn show_thread(store: State<Mutex<Store>>, sessions: State<Sessions>, id: String, shown: bool) -> Result<(), String> {
    if !shown {
        sessions.shown.lock().unwrap().remove(&id);
        return Ok(());
    }
    sessions.shown.lock().unwrap().insert(id.clone());
    let mut store = store.lock().unwrap();
    match store.session(&id) {
        Some(meta) if meta.unread => store.save_session(SessionMeta { unread: false, ..meta }),
        _ => Ok(()),
    }
}

/// Dropping the agent closes its process.
#[tauri::command]
pub fn close_session(sessions: State<Sessions>, id: String) {
    sessions.forget(&id);
}

/// The command that starts the session's agent as the session stores it: its own, or `agent acp`.
pub fn command_of(meta: &SessionMeta) -> Vec<String> {
    if meta.command.is_empty() { vec!["agent".into(), "acp".into()] } else { meta.command.clone() }
}

fn answer_with(live: &Live, schema: Option<&Value>, request: Value, answer: Value) -> Result<(), String> {
    let agent = live.agent.lock().unwrap().clone().ok_or("The agent that asked has ended.")?;
    agent.answer(&request, answer.clone())?;
    // A secret typed into a question never reaches the log.
    let answer = schema.map_or(answer.clone(), |schema| event::without_secrets(schema, answer));
    let _ = live.events.send_blocking(Event::Answered { request, answer });
    Ok(())
}

/// Session `id`'s live state, made on first use with an intake thread that stores its records.
fn live(app: &AppHandle, store: &Store, id: &str) -> Result<Arc<Live>, String> {
    let sessions = app.state::<Sessions>();
    let mut all = sessions.live.lock().unwrap();
    if let Some(live) = all.get(id) {
        return Ok(live.clone());
    }
    let (log, records) = store.open_session(id)?;
    let records = event::retire(records);
    let turn = Arc::new(Mutex::new(Turn::of(&records)));
    let (events, received) = async_channel::unbounded();
    // Mechanic 6: a turn a crash or a quit left open ends as aborted.
    if turn.lock().unwrap().open {
        let _ = events.send_blocking(Event::TurnEnd { stop_reason: "aborted".into(), tokens: None });
    }
    let next = records.last().map_or(0, |record| record.seq + 1);
    let (app, session, folded) = (app.clone(), id.to_string(), turn.clone());
    std::thread::spawn(move || record_events(&app, &session, &log, next, &folded, &received));
    let live = Arc::new(Live { events, agent: Mutex::new(None), cancel: Mutex::new(None), starting: Mutex::new(None), refused: Mutex::new(None), turn });
    all.insert(id.to_string(), live.clone());
    Ok(live)
}

/// The session's agent, started on first use: the stored agent session resumed, or a new one when that fails.
async fn agent(live: &Live, meta: &SessionMeta, launch: &Launch) -> Result<Arc<Agent>, String> {
    let (done, waiting) = async_channel::bounded::<()>(1);
    loop {
        let other = {
            let mut starting = live.starting.lock().unwrap();
            if let Some(reason) = live.refused.lock().unwrap().clone() {
                return Err(reason);
            }
            let mut cached = live.agent.lock().unwrap();
            if let Some(agent) = cached.as_ref() {
                if !matches!(agent.as_ref(), Agent::Attach(attach) if attach.reader_finished()) {
                    return Ok(agent.clone());
                }
                agent.close();
                cached.take();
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
    let started = start_agent(live, meta, launch).await.map(Arc::new);
    *live.agent.lock().unwrap() = started.as_ref().ok().cloned();
    *live.starting.lock().unwrap() = None;
    drop(done);
    started
}

async fn start_agent(live: &Live, meta: &SessionMeta, launch: &Launch) -> Result<Agent, String> {
    let mut started = agents::start(&meta.command, launch, &meta.cwd, &meta.agent_session, live.events.clone()).await;
    if let Err(error) = &started
        && !meta.agent_session.is_empty()
        && agents::attach::host(&meta.command).is_none()
    {
        let _ = live.events.send(Event::Notice { text: format!("Could not resume the agent's session ({error}); started a new one without its history.") }).await;
        started = agents::start(&meta.command, launch, &meta.cwd, "", live.events.clone()).await;
    }
    started
}

/// Stores each batch of the session's events as records, moves its index record along, and sends the records to every
/// window. Ends when the session is forgotten and its agent closed.
fn record_events(app: &AppHandle, id: &str, log: &Log, mut next: u64, turn: &Mutex<Turn>, received: &async_channel::Receiver<Event>) {
    while let Ok(first) = received.recv_blocking() {
        let mut events = vec![first];
        events.extend(std::iter::from_fn(|| received.try_recv().ok()));
        // Connection state is transient. A reopened thread reads it from the store, independently of its history.
        if let Some(up) = events.iter().rev().find_map(|event| match event {
            Event::Link { up } => Some(*up),
            _ => None,
        }) {
            app.state::<Mutex<Store>>().lock().unwrap().set_unreachable(id, !up);
            let _ = app.emit("session-link", id);
        }
        events.retain(|event| !matches!(event, Event::Link { .. }));
        let records: Vec<Record> = events
            .into_iter()
            .map(|event| {
                next += 1;
                Record { seq: next - 1, at: store::now_ms(), event: event::bound(event) }
            })
            .collect();
        if records.is_empty() {
            continue;
        }
        let shown = app.state::<Sessions>().shown.lock().unwrap().contains(id);
        let effects = turn.lock().unwrap().apply(&records, shown);
        if let Err(error) = log.append_queued(&records) {
            eprintln!("ade: {error}");
        }
        if effects.contains(&Effect::Running(false)) {
            log.sync_queued();
        }
        if let Err(error) = update_meta(&mut app.state::<Mutex<Store>>().lock().unwrap(), id, &records, &effects) {
            eprintln!("ade: {error}");
        }
        let windows: Vec<_> = app.state::<Sessions>().windows.lock().unwrap().values().cloned().collect();
        for window in windows {
            for record in &records {
                let _ = window.send_blocking(Update { session: id.to_string(), record: record.clone() });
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
        }
    }
    for record in records {
        match &record.event {
            Event::Started { agent_session, .. } => meta.agent_session = agent_session.clone(),
            Event::Title { title } => meta.title = title.clone(),
            Event::User { text, .. } if meta.title.is_empty() => meta.title = text.lines().next().unwrap_or_default().to_string(),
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
                .register::<crate::files::FileListing>()
                .register::<ade_core::files::Found>()
                .register::<ade_core::files::Blame>()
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
                .register::<crate::review::ReviewComment>()
                .register::<crate::speech::DictationEvent>(),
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
