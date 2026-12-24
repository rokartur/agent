//! The worktree commands: what a new session may choose and a dry run of it, the creation as a job whose steps, output,
//! exit code and log reach every window and survive a reload, the approval of a repository's scripts, and the
//! inventory, recovery and sweep of worktrees. The decisions are `ade_core::workspace`'s; this only carries them,
//! checks what the page names (a folder, a script text, a job) against what Rust knows, and never takes a path from the
//! page to delete.
//!

use std::path::{Path, PathBuf};

mod cleanup;
pub(crate) mod finish;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ade_core::store::{Layers, Section, SessionMeta, Store};
use ade_core::workspace::job::{self, Control, Event, Log, Outcome, ScriptStatus, Settled};
use ade_core::workspace::layout::{self, Layout};
use ade_core::workspace::plan::{self, Action, BranchPreview, Options, Pick, Plan};
use ade_core::workspace::recover::{self, Candidate, Entry, Kind, Pruned, Rules, Verdict};
use ade_core::workspace::{self, Creation, Discard};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

/// The event every window hears: one `JobEvent` per step, line and end of a job.
pub const EVENT: &str = "worktree-job";
/// Jobs the app remembers so a window that reloads can read them again.
const JOBS_KEPT: usize = 20;
/// Events kept per job. Past this the oldest output lines go first; steps, warnings and the end never do.
const EVENTS_KEPT: usize = 1500;
/// The most of a log one `worktree_job_log` call returns.
const LOG_CHUNK: u64 = 64 * 1024;

#[derive(Default)]
pub struct Worktrees {
    finishing: Mutex<Vec<PathBuf>>,
    jobs: Mutex<Vec<Arc<Job>>>,
}

struct Job {
    id: String,
    project: String,
    started: u64,
    control: Control,
    recorded: Mutex<Recorded>,
}

#[derive(Default)]
struct Recorded {
    events: Vec<JobEvent>,
    next: u64,
    done: bool,
}

/// One event of a job with its number: a window that attaches again asks for what came after the last number it saw,
/// so a replayed line never shows twice.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct JobEvent {
    pub job: String,
    pub seq: u64,
    pub event: Event,
}

#[derive(Debug, Serialize, specta::Type)]
pub struct JobInfo {
    pub job: String,
    /// Where its log will be.
    pub log: String,
}

#[derive(Debug, Serialize, specta::Type)]
pub struct JobSummary {
    pub job: String,
    pub project: String,
    pub done: bool,
    pub started: u64,
}

#[derive(Debug, PartialEq, Serialize, specta::Type)]
pub struct LogChunk {
    pub text: String,
    /// Where the next call starts.
    pub next: u64,
    pub size: u64,
}

#[derive(Debug, Serialize, specta::Type)]
pub struct Removal {
    pub removed: bool,
    /// What a removal would lose, when it did not remove: the page shows it and asks again with it confirmed.
    pub confirm: Vec<String>,
    /// The cleanup script's failure, when the removal went on without it.
    pub notice: Option<String>,
}

#[derive(Debug, Serialize, specta::Type)]
pub struct SweepEntry {
    pub status: String,
    pub confirmation: Option<String>,
    pub path: String,
    pub verdict: Verdict,
}

#[derive(Debug, Serialize, specta::Type)]
pub struct ActionsView {
    pub actions: Vec<Action>,
    pub default_tabs: Vec<String>,
    pub warnings: Vec<String>,
}

impl From<Discard> for Removal {
    fn from(discard: Discard) -> Removal {
        match discard {
            Discard::Removed(notice) => Removal { removed: true, confirm: Vec::new(), notice },
            Discard::Confirm(confirm) => Removal { removed: false, confirm, notice: None },
        }
    }
}

/// What the store says about the sessions, copied so the work runs off the lock.
struct Context {
    root: PathBuf,
    layers: Layers,
    sessions: Vec<SessionMeta>,
    /// The folders of every session.
    known: Vec<PathBuf>,
    /// The folders a turn is running in.
    busy: Vec<PathBuf>,
}

fn context(app: &AppHandle, project: &str) -> Context {
    let store = app.state::<Mutex<Store>>();
    let store = store.lock().unwrap();
    let sessions = store.sessions();
    let known = sessions.iter().map(|session| PathBuf::from(&session.cwd)).collect();
    let busy = sessions.iter().filter(|session| store.running().contains(&session.id)).map(|session| PathBuf::from(&session.cwd)).collect();
    Context { root: store.root.clone(), layers: store.layers(project), sessions, known, busy }
}

/// The folder a command works for: absolute and there. A page cannot name a relative path or a missing one.
fn project_dir(project: &str) -> Result<PathBuf, String> {
    let dir = Path::new(project.trim_end_matches(['/', '\\']));
    if !dir.is_absolute() || !dir.is_dir() {
        return Err(format!("{project} is not the full path of a folder."));
    }
    Ok(dir.to_path_buf())
}

/// A session or job id: it becomes a branch name, a folder and a log file, so only these characters.
fn valid_id(id: &str) -> Result<(), String> {
    if id.is_empty() || id.len() > 64 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err(format!("{id:?} is not a valid session id: use letters, digits, - and _ (at most 64)."));
    }
    Ok(())
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|error| format!("The worktree task stopped: {error}"))
}

/// `layers` with the branch prefix the page picked as the project's override.
fn with_prefix(mut layers: Layers, prefix: Option<&str>) -> Layers {
    let Some(prefix) = prefix else { return layers };
    if !layers.project.is_object() {
        layers.project = serde_json::json!({});
    }
    layers.project["worktree"]["branchPrefix"] = serde_json::Value::String(prefix.to_string());
    layers
}

fn now_ms() -> u64 {
    ade_core::store::now_ms()
}

#[tauri::command]
pub async fn worktree_options(app: AppHandle, project: String) -> Result<Options, String> {
    let dir = project_dir(&project)?;
    let context = context(&app, &project);
    blocking(move || plan::options(&context.root, &dir, &context.layers, &context.busy)).await
}

/// A dry run: what creating session `id` in `pick` would do, with nothing changed. Problems that would stop it are in
/// the plan, not an error.
#[tauri::command]
pub async fn worktree_plan(app: AppHandle, project: String, pick: Pick, id: String) -> Result<Plan, String> {
    valid_id(&id)?;
    let dir = project_dir(&project)?;
    let context = context(&app, &project);
    let layers = match &pick {
        Pick::New { prefix, .. } => with_prefix(context.layers.clone(), prefix.as_deref()),
        _ => context.layers.clone(),
    };
    blocking(move || plan::plan(&context.root, &dir, &layers, &pick, &id, &context.busy)).await?
}

#[tauri::command]
pub async fn worktree_branch_preview(project: String, prefix: String, name: String) -> Result<BranchPreview, String> {
    let dir = project_dir(&project)?;
    blocking(move || {
        let repo = workspace::repo_of(&dir)?;
        Ok(plan::preview_branch(&repo, &prefix, &name))
    })
    .await?
}

/// The project's actions (menu, palette, `script.<id>.run`) from `t3.json` and `agent.json`.
#[tauri::command]
pub async fn worktree_actions(app: AppHandle, project: String) -> Result<ActionsView, String> {
    let dir = project_dir(&project)?;
    let context = context(&app, &project);
    blocking(move || {
        let repo = workspace::repo_of(&dir).unwrap_or(dir);
        let file = workspace::ProjectFile::read(&repo, &context.layers)?;
        let mut default_tabs = Vec::new();
        for tab in &file.tabs {
            if let Some(action) = file.actions.iter().find(|action| !action.run_on_worktree_create && !action.run_on_settle && action.name == tab.name && action.command == tab.command)
                && !default_tabs.contains(&action.id)
            {
                default_tabs.push(action.id.clone());
            }
        }
        Ok(ActionsView { actions: file.actions, default_tabs, warnings: file.action_warnings })
    })
    .await?
}

/// Only a script still present in the selected session's project can be
/// launched. A new command with the same display name needs a fresh review.
#[tauri::command]
pub async fn worktree_action_command(app: AppHandle, id: String, cwd: String, action: Action) -> Result<Vec<String>, String> {
    let source = app
        .state::<Mutex<Store>>()
        .lock()
        .unwrap()
        .session(&id)
        .filter(|m| !m.archived && m.cwd == cwd && ade_core::agents::attach::host(&m.command).is_none())
        .ok_or("The session or working folder changed. Nothing ran. Reopen the session.")?;
    project_dir(&cwd)?;
    let actions = worktree_actions(app, source.project().to_owned()).await?.actions;
    if action.run_on_worktree_create || action.run_on_settle || !actions.contains(&action) {
        return Err("The project script changed. Nothing ran. Close this dialog and review the current command.".into());
    }
    #[cfg(windows)]
    let command = vec!["cmd.exe".into(), "/d".into(), "/s".into(), "/c".into(), action.command];
    #[cfg(not(windows))]
    let command = vec!["/bin/sh".into(), "-c".into(), action.command];
    Ok(command)
}

/// Resolving a choice is read-only. The session writer can commit the ID,
/// source and draft before handing the job to its worker.
pub(crate) struct Prepared {
    pub path: String,
    pub multi: bool,
    pub custom_layout: bool,
    root: PathBuf,
    work: Option<Work>,
}

impl Prepared {
    pub fn restrict_automatic_setup(&mut self) {
        if let Some(work) = self.work.take() {
            self.work = Some(Box::new(move |control, log, emit| work(&control.without_automatic_setup(), log, emit)));
        }
    }

    pub fn creates(&self) -> bool {
        self.work.is_some()
    }

    pub fn start(self, app: &AppHandle, project: &str, id: &str, forward: Option<async_channel::Sender<Event>>) -> Result<JobInfo, String> {
        let work = self.work.ok_or("Local and existing workspaces need no creation job.")?;
        Ok(launch(app, project, id, self.root, work, forward))
    }
}

/// What a new worktree gets beside the files of its commit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Checkout {
    /// The project's setup, shared files and layout.
    Project,
    /// Nothing.
    Isolated,
    /// Nothing, and nobody has read the files yet: they never choose what the app starts there.
    PullRequest,
    /// For a session that continues one on a pull request: `Project` from the project's own default branch, else
    /// `PullRequest`.
    AfterPullRequest,
}

impl Checkout {
    /// That of a session that continues the work done in `dir`.
    pub fn after(dir: &Path) -> Self {
        if workspace::pull_request::of(dir).is_some() { Self::AfterPullRequest } else { Self::Project }
    }

    /// What it is for a worktree of each of `repos` that starts from `start`.
    fn settled(self, repos: &[PathBuf], start: &str, layers: &Layers) -> Result<Self, String> {
        if self != Self::AfterPullRequest {
            return Ok(self);
        }
        for repo in repos {
            if !plan::on_default_branch(repo, start, layers)? {
                return Ok(Self::PullRequest);
            }
        }
        Ok(Self::Project)
    }

    fn control(self, control: &Control) -> Control {
        match self {
            Self::Project => control.clone(),
            Self::Isolated => control.for_review(),
            Self::PullRequest | Self::AfterPullRequest => control.for_pull_request(),
        }
    }
}

/// Whether 0.1.160 or 0.1.161 made the worktree of session `meta` for a pull request. What they left is this line in the
/// session's own record. A subagent's has it too, but its worktree is the project's.
fn made_for_pull_request(store: &Store, meta: &SessionMeta) -> bool {
    let mut next = Some(meta.clone());
    // A fork continues what its source works on, and there may be a fork of a fork.
    for _ in 0..100 {
        let Some(meta) = next else { break };
        let folder = Path::new(&meta.cwd).file_name().unwrap_or_default().to_string_lossy().into_owned();
        // Only while the session is where the app put it: it may have moved to a folder of the user's.
        let own = folder == meta.id;
        if own && meta.parent.is_empty() && !meta.extra.contains_key("setup_layout") && meta.worktree_setup.iter().any(|line| line.starts_with("Isolated checkout: ")) {
            return true;
        }
        if meta.side || !(own || folder.ends_with(&format!("-fork-{}", meta.id))) {
            break;
        }
        next = store.session(&meta.forked_from);
    }
    false
}

/// Marks the worktree of session `meta` when an earlier version made it for a pull request: those knew no mark.
pub(crate) fn mark_earlier_pull_request(store: &Store, meta: &SessionMeta) {
    let worktree = Path::new(&meta.cwd);
    if made_for_pull_request(store, meta)
        && worktree.is_dir()
        && workspace::pull_request::of(worktree).is_none()
        && let Err(error) = workspace::pull_request::mark(worktree)
    {
        eprintln!("ade: could not protect the pull request's worktree {}: {error}", worktree.display());
    }
}

pub(crate) async fn prepare(app: &AppHandle, project: &str, pick: Pick, id: &str, consent: Option<String>, checkout: Checkout) -> Result<Prepared, String> {
    valid_id(id)?;
    let dir = project_dir(project)?;
    let context = context(app, project);
    let id = id.to_owned();
    blocking(move || {
        let layers = match &pick {
            Pick::New { prefix, .. } => with_prefix(context.layers, prefix.as_deref()),
            _ => context.layers,
        };
        let root = context.root;
        let view = plan::plan(&root, &dir, &layers, &pick, &id, &context.busy)?;
        if !view.problems.is_empty() {
            return Err(view.problems.join(" "));
        }
        let path = PathBuf::from(&view.path);
        let mut prepared = Prepared { path: view.path, multi: false, custom_layout: false, root: root.clone(), work: None };
        let Pick::New { repositories, .. } = pick else {
            if matches!(pick, Pick::Existing { .. }) && plan::existing(&root, Path::new(&view.repo), &path, &context.busy)?.in_use {
                return Err("A turn is running in that worktree. Wait for it to finish or select another worktree.".into());
            }
            return Ok(prepared);
        };
        let selected: Vec<_> = if view.repo.is_empty() { repositories.into_iter().map(PathBuf::from).collect() } else { vec![PathBuf::from(&view.repo)] };
        let checkout = checkout.settled(&selected, &view.start_from, &layers)?;
        // Reject before the session writer persists a new thread. The worker checks
        // the current command and its approval again immediately before execution.
        if checkout == Checkout::Project {
            let project = if view.repo.is_empty() { dir.as_path() } else { Path::new(&view.repo) };
            prepared.custom_layout = workspace::custom::checked(&root, project, &layers, workspace::custom::CREATE)?.is_some();
        }
        if let Some(script) = &consent
            && view.setup.as_ref().map(|plan| &plan.script) != Some(script)
        {
            return Err("The setup script changed. No worktree was created. Review the current script and try again.".into());
        }
        if view.repo.is_empty() {
            if checkout == Checkout::PullRequest {
                return Err("Select the pull request’s repository first.".into());
            }
            if checkout == Checkout::Isolated {
                return Err("Select one repository first.".into());
            }
            prepared.multi = true;
            prepared.work = Some(Box::new(move |control, log, emit| {
                let selection = layout::Selection { project: &dir, selected: &selected, base: &view.start_from, id: &id };
                match layout::create(&root, selection, &layers, control, log, emit) {
                    Ok(layout) => Outcome::Layout { layout, log: log.path().map(|path| path.to_string_lossy().into_owned()) },
                    Err(stop) => job::finish(Err(stop), log),
                }
            }));
        } else {
            let creation = Creation { repo: PathBuf::from(view.repo), path, name: id, start_from: view.start_from };
            prepared.work = Some(Box::new(move |control, log, emit| job::finish(job::run(&creation, &root, &layers, consent.as_deref(), &checkout.control(control), log, emit), log)));
        }
        Ok(prepared)
    })
    .await?
}

/// Starts the same recorded job when no conversation is requested.
#[tauri::command]
pub async fn worktree_job_start(app: AppHandle, project: String, pick: Pick, id: String, consent: Option<String>) -> Result<JobInfo, String> {
    prepare(&app, &project, pick, &id, consent, Checkout::Project).await?.start(&app, &project, &id, None)
}

type Work = Box<dyn FnOnce(&Control, &mut Log, &mut dyn FnMut(Event)) -> Outcome + Send>;

/// Runs `work` as a recorded job: every event is kept, sent to the windows, and forwarded when `forward` is given.
fn launch(app: &AppHandle, project: &str, id: &str, root: PathBuf, work: Work, forward: Option<async_channel::Sender<Event>>) -> JobInfo {
    let started = now_ms();
    let name = format!("{id}-{started:x}");
    let control = Control::default();
    let handle = job::spawn(&name, root, control.clone(), move |control, log, emit| work(control, log, emit));
    let record = Arc::new(Job { id: name.clone(), project: project.to_string(), started, control, recorded: Mutex::new(Recorded::default()) });
    {
        let worktrees = app.state::<Worktrees>();
        let mut jobs = worktrees.jobs.lock().unwrap();
        jobs.push(record.clone());
        let finished = jobs.iter().filter(|job| job.recorded.lock().unwrap().done).count();
        if jobs.len() > JOBS_KEPT && finished > 0 {
            let oldest = jobs.iter().position(|job| job.recorded.lock().unwrap().done).expect("one is done");
            jobs.remove(oldest);
        }
    }
    let info = JobInfo { job: name, log: handle.log.to_string_lossy().into_owned() };
    let app = app.clone();
    std::thread::spawn(move || {
        while let Ok(event) = handle.events.recv_blocking() {
            let sent = record_event(&record, event.clone());
            let _ = app.emit(EVENT, &sent);
            if let Some(forward) = &forward {
                let _ = forward.send_blocking(event);
            }
        }
    });
    info
}

fn record_event(job: &Job, event: Event) -> JobEvent {
    let mut recorded = job.recorded.lock().unwrap();
    let sent = JobEvent { job: job.id.clone(), seq: recorded.next, event };
    recorded.next += 1;
    recorded.done |= matches!(sent.event, Event::Done { .. });
    recorded.events.push(sent.clone());
    if recorded.events.len() > EVENTS_KEPT
        && let Some(oldest) = recorded.events.iter().position(|kept| matches!(kept.event, Event::Output { .. }))
    {
        recorded.events.remove(oldest);
    }
    sent
}

fn find(worktrees: &Worktrees, job: &str) -> Result<Arc<Job>, String> {
    worktrees.jobs.lock().unwrap().iter().find(|known| known.id == job).cloned().ok_or_else(|| format!("No worktree job {job}: it ended before this app started. Its log may still be on disk."))
}

/// The events of `job` numbered `since` and after: what a window that reloaded missed, without a repeat.
#[tauri::command]
pub fn worktree_job_events(worktrees: State<Worktrees>, job: String, since: u64) -> Result<Vec<JobEvent>, String> {
    let job = find(&worktrees, &job)?;
    let recorded = job.recorded.lock().unwrap();
    Ok(recorded.events.iter().filter(|event| event.seq >= since).cloned().collect())
}

#[tauri::command]
pub fn worktree_jobs(worktrees: State<Worktrees>) -> Vec<JobSummary> {
    worktrees.jobs.lock().unwrap().iter().map(|job| JobSummary { job: job.id.clone(), project: job.project.clone(), done: job.recorded.lock().unwrap().done, started: job.started }).collect()
}

/// Stops job `job`: its script's process group is killed and what it made is removed when that loses nothing. Whether
/// it was still running; the outcome arrives as the job's `Done`.
#[tauri::command]
pub fn worktree_job_cancel(worktrees: State<Worktrees>, job: String) -> Result<bool, String> {
    let job = find(&worktrees, &job)?;
    let running = !job.recorded.lock().unwrap().done;
    job.control.cancel();
    Ok(running)
}

/// A part of job `job`'s log from byte `offset`, also for a job of an earlier run of the app.
#[tauri::command]
pub fn worktree_job_log(app: AppHandle, job: String, offset: u64) -> Result<LogChunk, String> {
    valid_id(&job)?;
    let root = app.state::<Mutex<Store>>().lock().unwrap().root.clone();
    read_chunk(&job::log_path(&root, &job), offset)
}

fn read_chunk(path: &Path, offset: u64) -> Result<LogChunk, String> {
    use std::io::{Read as _, Seek as _, SeekFrom};
    let mut file = std::fs::File::open(path).map_err(|error| format!("No log at {}: {error}", path.display()))?;
    let size = file.metadata().map_err(|error| error.to_string())?.len();
    if offset >= size {
        return Ok(LogChunk { text: String::new(), next: size, size });
    }
    file.seek(SeekFrom::Start(offset)).map_err(|error| error.to_string())?;
    let mut bytes = Vec::new();
    file.take(LOG_CHUNK).read_to_end(&mut bytes).map_err(|error| error.to_string())?;
    // Stop before a character the chunk cuts in two: the next call starts with it whole.
    let valid = match std::str::from_utf8(&bytes) {
        Ok(_) => bytes.len(),
        Err(error) if error.error_len().is_none() => error.valid_up_to(),
        Err(_) => bytes.len(),
    };
    let text = String::from_utf8_lossy(&bytes[..valid]).into_owned();
    Ok(LogChunk { text, next: offset + valid as u64, size })
}

#[tauri::command]
pub async fn worktree_approvals(app: AppHandle, project: String) -> Result<Vec<ScriptStatus>, String> {
    let dir = project_dir(&project)?;
    let context = context(&app, &project);
    blocking(move || workspace::job::approval_status(&context.root, &workspace::repo_of(&dir).unwrap_or(dir), &context.layers)).await?
}

/// Approves `script`, the exact text the page showed. Refused unless the repository runs that very text now.
#[tauri::command]
pub async fn worktree_approve(app: AppHandle, project: String, script: String, kind: Option<String>) -> Result<(), String> {
    let dir = project_dir(&project)?;
    let context = context(&app, &project);
    if let Some(kind) = kind.filter(|kind| kind.starts_with("worktreeLayout.")) {
        return blocking(move || workspace::custom::allow(&context.root, &workspace::repo_of(&dir).unwrap_or(dir), &kind, &script)).await?;
    }
    blocking(move || workspace::job::approve_current(&context.root, &workspace::repo_of(&dir).unwrap_or(dir), &context.layers, &script)).await?
}

/// Takes the approval of `script` back. Whether there was one.
#[tauri::command]
pub async fn worktree_revoke(app: AppHandle, project: String, script: String, kind: Option<String>) -> Result<bool, String> {
    let dir = project_dir(&project)?;
    let context = context(&app, &project);
    let script = if let Some(kind) = kind.filter(|kind| kind.starts_with("worktreeLayout.")) { workspace::custom::key(&kind, &script) } else { script };
    blocking(move || workspace::revoke(&context.root, &workspace::repo_of(&dir).unwrap_or(dir), &script)).await?
}

#[tauri::command]
pub async fn worktree_inventory(app: AppHandle, project: String) -> Result<Vec<Entry>, String> {
    let dir = project_dir(&project)?;
    let context = context(&app, &project);
    blocking(move || recover::inventory(&context.root, &workspace::repo_of(&dir)?, &context.known, &context.busy)).await?
}

/// Forgets the worktrees git lists whose folder is gone, and deletes the branches that never got a commit.
#[tauri::command]
pub async fn worktree_prune(project: String) -> Result<Pruned, String> {
    let dir = project_dir(&project)?;
    blocking(move || recover::prune(&workspace::repo_of(&dir)?)).await?
}

/// Marks the half-made worktree at `path` as Agent's, started from `start_from`.
#[tauri::command]
pub async fn worktree_adopt(app: AppHandle, project: String, path: String, start_from: String) -> Result<job::WorktreeInfo, String> {
    let dir = project_dir(&project)?;
    let context = context(&app, &project);
    blocking(move || recover::adopt(&context.root, &workspace::repo_of(&dir)?, Path::new(&path), &start_from).map(|worktree| job::WorktreeInfo::from(&worktree))).await?
}

/// A live agent keeps its old working directory even after the checkout is gone.
fn close_removed(app: &AppHandle, folder: &Path) {
    let store = app.state::<Mutex<Store>>();
    let store = store.lock().unwrap();
    let sessions = app.state::<crate::ipc::Sessions>();
    for meta in store.sessions() {
        if meta.remote_host().is_none() && Path::new(&meta.cwd).starts_with(folder) && !store.running().contains(&meta.id) {
            sessions.forget(&meta.id);
        }
    }
}

/// A running process, for `Processes::ours`.
#[cfg(any(windows, test))]
struct Process {
    parent: Option<u32>,
    /// Seconds since the epoch.
    started: u64,
    /// It made a console for others, as the terminal of an editor does.
    hosts_console: bool,
}

#[cfg(any(windows, test))]
struct Processes(std::collections::HashMap<u32, Process>);

#[cfg(any(windows, test))]
impl Processes {
    fn now() -> Self {
        let mut system = sysinfo::System::new();
        system.refresh_processes_specifics(sysinfo::ProcessesToUpdate::All, sysinfo::ProcessRefreshKind::new());
        let of = |process: &sysinfo::Process| Process { parent: process.parent().map(sysinfo::Pid::as_u32), started: process.start_time(), hosts_console: false };
        let mut all: std::collections::HashMap<_, _> = system.processes().iter().map(|(pid, process)| (pid.as_u32(), of(process))).collect();
        for host in system.processes().values().filter(|process| ["conhost.exe", "openconsole.exe"].iter().any(|name| process.name().eq_ignore_ascii_case(name))) {
            if let Some(parent) = host.parent().and_then(|pid| all.get_mut(&pid.as_u32())) {
                parent.hosts_console = true;
            }
        }
        Processes(all)
    }

    /// Windows gives the id of a process that ended to a new one, which is nobody's parent yet.
    fn parent(&self, pid: u32) -> Option<u32> {
        let child = self.0.get(&pid)?;
        child.parent.filter(|parent| self.0.get(parent).is_some_and(|parent| parent.started <= child.started))
    }

    /// Whether the app may end session server `pid`: `app` started it itself, for a thread that may be gone since, or an
    /// agent did that runs in one of `terminals`, by the ids of their programs. An agent in a terminal of an editor does
    /// not end with the terminal the editor was opened from: between the two is the process that hosts its console.
    fn ours(&self, pid: u32, app: u32, terminals: &[u32]) -> bool {
        let starter = self.parent(pid);
        starter == Some(app) || std::iter::successors(starter, |pid| if self.0[pid].hosts_console { None } else { self.parent(*pid) }).take(64).any(|pid| terminals.contains(&pid))
    }
}

/// The app's sessions and session servers in `folder`, a canonical path, which a removal ends. An Agent CLI session that
/// is in a turn, or that is not the app's to end, is an error.
#[cfg(windows)]
pub fn vacating(app: &AppHandle, folder: &Path) -> Result<(Vec<SessionMeta>, ade_core::agents::attach::Servers), String> {
    let (here, known) = {
        let store = app.state::<Mutex<Store>>();
        let store = store.lock().unwrap();
        let local: Vec<_> = store.sessions().into_iter().filter(|meta| meta.remote_host().is_none()).collect();
        let known: std::collections::HashSet<_> = local.iter().map(|meta| meta.agent_session.clone()).filter(|session| !session.is_empty()).collect();
        let here: Vec<_> = local.into_iter().filter(|meta| workspace::inside(&meta.cwd, folder)).collect();
        if here.iter().any(|meta| store.running().contains(&meta.id)) {
            return Err("A turn runs in this folder. Nothing was removed. Wait for it to end.".into());
        }
        (here, known)
    };
    let mut terminals = app.state::<crate::term::Terminals>().pids_in(folder);
    terminals.extend(ade_core::terminal::pids_in(folder));
    let processes = std::cell::LazyCell::new(Processes::now);
    let servers = ade_core::agents::attach::servers_in(folder, |session, pid| known.contains(session) || processes.ours(pid, std::process::id(), &terminals))?;
    Ok((here, servers))
}

/// Ends the app's sessions and terminals in `folder`, a canonical path, so that Windows deletes it, unless `vacating`
/// refuses: then nothing ends.
#[cfg(windows)]
pub fn vacate(app: &AppHandle, folder: &Path) -> Result<(), String> {
    let (sessions, servers) = vacating(app, folder)?;
    for meta in sessions {
        app.state::<crate::ipc::Sessions>().end(&meta.id);
    }
    app.state::<crate::term::Terminals>().close_in(folder);
    ade_core::terminal::close_in(folder);
    // Last: a session whose server ends under it would start another one.
    servers.stop();
    Ok(())
}

/// Removes an orphan or half-made worktree. Without `confirmed` covering everything it would lose it removes nothing
/// and returns the list.
#[tauri::command]
pub async fn worktree_remove(app: AppHandle, project: String, path: String, confirmed: Vec<String>, consent: Option<String>) -> Result<Removal, String> {
    let dir = project_dir(&project)?;
    let context = context(&app, &project);
    let removed = PathBuf::from(&path);
    let result = blocking(move || {
        recover::remove(&context.root, &workspace::repo_of(&dir)?, Path::new(&path), &confirmed, consent.as_deref(), &context.layers, recover::Occupancy { known: &context.known, busy: &context.busy })
            .map(Removal::from)
    })
    .await??;
    if result.removed {
        close_removed(&app, &removed);
    }
    Ok(result)
}

/// Removes a layout folder of this project with every worktree in it, under the same confirmation.
#[tauri::command]
pub async fn worktree_layout_discard(app: AppHandle, project: String, folder: String, confirmed: Vec<String>) -> Result<Removal, String> {
    let dir = project_dir(&project)?;
    let context = context(&app, &project);
    let removed = PathBuf::from(&folder);
    let result = blocking(move || {
        let layout: Layout = layout::load_with_layers(&context.root, &dir, Path::new(&folder), &context.layers)?;
        workspace::check_occupancy(&[PathBuf::from(&layout.root)], &context.busy)?;
        layout::discard_project_layout(&context.root, &dir, &layout, &confirmed, &context.layers).map(Removal::from)
    })
    .await??;
    if result.removed {
        close_removed(&app, &removed);
    }
    Ok(result)
}

#[tauri::command]
pub async fn fast_worktree_checkout(app: AppHandle, enabled: Option<bool>) -> Result<serde_json::Value, String> {
    let (active, locked, root) = {
        let mut store = app.state::<Mutex<Store>>().inner().lock().unwrap();
        if let Some(on) = enabled {
            if on && !cfg!(target_os = "macos") {
                return Err("Fast worktree checkout requires macOS and APFS.".into());
            }
            store.set_key(None, &["fastWorktreeCheckout"], Some(serde_json::json!(on)))?;
        }
        (workspace::fast::enabled(&store.layers("")), store.locked(&["fastWorktreeCheckout"]), store.root.clone())
    };
    if enabled == Some(false) {
        tauri::async_runtime::spawn_blocking(move || workspace::fast::clear(&root)).await.map_err(|error| error.to_string())??;
    }
    Ok(serde_json::json!({"enabled":active,"locked":locked}))
}

#[tauri::command]
pub fn worktree_cleanup_rules(store: State<'_, Mutex<Store>>, project: String, scope: Option<String>, settings: Option<serde_json::Value>) -> Result<serde_json::Value, String> {
    project_dir(&project)?;
    cleanup::settings(&mut store.lock().unwrap(), &project, scope, settings)
}

/// Only entries confirmed after preview are eligible. The identity includes the commit
/// and unique session, so reusing a path doesn't inherit an old confirmation.
#[tauri::command]
pub async fn worktree_sweep(app: AppHandle, project: String, rules: Rules, apply: bool, confirmed: Option<Vec<String>>) -> Result<Vec<SweepEntry>, String> {
    let dir = project_dir(&project)?;
    let confirmed = confirmed.unwrap_or_default();
    if apply && confirmed.is_empty() {
        return Err("Review and select worktrees before deleting them.".into());
    }
    // Query only linked PRs and only for an explicitly enabled merge rule. A
    // missing response or a closed, unmerged PR does not count as a merge.
    let initial = context(&app, &project);
    let config = cleanup::effective(&initial.layers);
    let triggers = cleanup::parse(&config)?;
    let rules = if let Some(active) = &triggers {
        active.rules()?
    } else if !config.is_null() {
        return Err("Cleanup is off for this project.".into());
    } else {
        rules
    };
    let mut merged = std::collections::HashMap::new();
    if triggers.as_ref().is_some_and(|t| t.worktree_on_merge) {
        for session in initial.sessions.iter().filter(|s| {
            s.project() == project && s.remote_host().is_none() && (s.section == Section::Settled || s.archived || s.section == Section::Snoozed) && s.links.iter().any(|(kind, _)| kind == "pr")
        }) {
            if let Ok(links) = crate::forge::forge_links(app.state::<Mutex<Store>>(), session.id.clone()).await {
                let prs: Vec<_> = links.iter().filter(|entry| entry.kind == "pr").collect();
                if !prs.is_empty() && prs.iter().all(|entry| entry.error.is_empty() && entry.state.eq_ignore_ascii_case("merged")) {
                    merged.insert(session.id.clone(), session.links.clone());
                }
            }
        }
    }
    blocking(move || {
        let repo = workspace::repo_of(&dir)?;
        let initial = context(&app, &project);
        let entries = recover::inventory(&initial.root, &repo, &initial.known, &initial.busy)?;
        let jobs = app.state::<Worktrees>();
        let mut results = Vec::new();
        for entry in entries {
            let path = &entry.path;
            let mut row = SweepEntry {
                path: if path.is_empty() { entry.branch.clone() } else { path.clone() },
                status: "kept".into(),
                verdict: Verdict::Keep { reason: "Not an Agent checkout with a session.".into() },
                confirmation: None,
            };
            let deleted = entry.kind == Kind::Orphan && triggers.as_ref().is_some_and(|t| t.worktree_on_delete) && ade_core::store::checkout_was_deleted(&initial.root, Path::new(path));
            if entry.kind == Kind::Orphan && !deleted {
                row.status = "orphan".into();
                row.verdict = Verdict::Keep { reason: "No linked session. Review separately.".into() };
            } else if entry.kind == Kind::Active || deleted {
                let result = (|| -> Result<(), String> {
                    let tree = workspace::Worktree::of(Path::new(path))?;
                    if !workspace::managed_worktree_folder(&initial.root, &repo, &tree.path) {
                        return Ok(());
                    }
                    if !tree.made_by_ade() || tree.repo != repo || tree.path != Path::new(path) || tree.branch != entry.branch || tree.branch.is_empty() {
                        return Ok(());
                    }
                    let _guard = if apply {
                        let mut active = jobs.finishing.lock().unwrap();
                        if !active.is_empty() {
                            return Err("Another worktree operation is in progress.".into());
                        }
                        *active = vec![tree.path.clone()];
                        Some(finish::Reservation(&jobs))
                    } else {
                        None
                    };
                    let ctx = context(&app, &project);
                    let checkout = ade_core::workspace::canonicalize(&tree.path).map_err(|error| error.to_string())?;
                    let mut owners = ctx.sessions.iter().filter(|s| ade_core::workspace::canonicalize(&s.cwd).is_ok_and(|p| p.starts_with(&checkout)));
                    if cleanup::effective(&ctx.layers) != config {
                        return Err("Cleanup rules changed. Review the list again.".into());
                    }
                    let owner = owners.next();
                    if owners.next().is_some() || owner.is_some_and(|owner| owner.remote_host().is_some() || Path::new(&owner.cwd) != tree.path || Path::new(owner.project()) != repo) {
                        row.verdict = Verdict::Keep { reason: "Shared or external checkout.".into() };
                        return Ok(());
                    }
                    if deleted != owner.is_none() || (deleted && !ade_core::store::checkout_was_deleted(&ctx.root, &tree.path)) {
                        return Ok(());
                    }
                    let head = workspace::git(&tree.path, &["rev-parse", "HEAD"])?;
                    let c = candidate(&entry, &ctx.sessions);
                    let mut matched = rules.clone();
                    let mut trigger = None;
                    if let Some(t) = &triggers {
                        if deleted {
                            trigger = Some("The last linked thread was deleted.")
                        } else if t.worktree_on_merge && owner.is_some_and(|o| merged.get(&o.id) == Some(&o.links)) {
                            trigger = Some("Linked pull requests merged.")
                        } else if t.worktree_unchanged && head == tree.base {
                            trigger = Some("No commits since the worktree was created.")
                        }
                    }
                    if trigger.is_some() {
                        matched.inactive_days = Some(0)
                    }
                    let Some((_, mut verdict)) = recover::sweep(&[c], &matched, now_ms(), &ctx.busy).pop() else { return Ok(()) };
                    if let (Some(message), Verdict::Remove { reason }) = (trigger, &mut verdict) {
                        *reason = message.to_string()
                    }
                    if matches!(verdict, Verdict::Keep { .. }) {
                        row.verdict = verdict;
                        return Ok(());
                    }
                    if !workspace::at_risk(&tree)?.is_empty() || !workspace::ignored_entries(&tree)?.is_empty() {
                        row.verdict = Verdict::Keep { reason: "There are local changes or ignored files.".into() };
                        return Ok(());
                    }
                    let key = serde_json::to_string(&(path, &entry.branch, &head, &tree.base, owner.map(|o| (&o.id, o.updated)), &rules, &config, &verdict)).map_err(|e| e.to_string())?;
                    if !apply {
                        row.status = "eligible".into();
                        row.confirmation = Some(key);
                        row.verdict = verdict;
                    } else if confirmed.contains(&key) {
                        workspace::sweep_clean(&tree, &head, &ctx.root, &ctx.layers)?;
                        row.status = "removed".into();
                        row.verdict = verdict;
                        close_removed(&app, &tree.path);
                    } else {
                        row.verdict = Verdict::Keep { reason: "Not selected or changed since review.".into() };
                    }
                    Ok(())
                })();
                if let Err(reason) = result {
                    row.status = "failed".into();
                    row.verdict = Verdict::Keep { reason };
                }
            }
            results.push(row);
        }
        Ok(results)
    })
    .await?
}

/// What the sessions say about the worktree of `entry`. A settled session counts from its last update: the store keeps
/// no settle time.
fn candidate(entry: &Entry, sessions: &[SessionMeta]) -> Candidate {
    let of: Vec<&SessionMeta> = sessions.iter().filter(|session| Path::new(&session.cwd) == Path::new(&entry.path)).collect();
    let settled = !of.is_empty() && of.iter().all(|session| session.section == Section::Settled || session.archived);
    let last = of.iter().map(|session| session.updated).max().unwrap_or(entry.modified);
    Candidate {
        path: entry.path.clone(),
        last_active: last,
        settled_at: settled.then_some(last),
        active: !of.is_empty() && !settled && !of.iter().all(|session| session.section == Section::Snoozed),
        shared: of.len() > 1,
    }
}

/// Runs the approved `runOnSettle` actions in session folder `cwd`, which must be a session's folder. Output goes to a
/// log the result's failures name. The page stops the terminals of `Settled::stop`.
#[tauri::command]
pub async fn worktree_settle(app: AppHandle, project: String, cwd: String) -> Result<Settled, String> {
    let context = context(&app, &project);
    if !context.sessions.iter().any(|session| session.cwd == cwd && session.project() == project && session.remote_host().is_none() && session.section == Section::Settled && !session.archived) {
        return Err(format!("{cwd} is not a session's folder."));
    }
    let mut log = Log::in_dir(&context.root.join(job::LOG_DIR), &format!("settle-{}", now_ms()));
    blocking(move || job::run_settle(&context.root, Path::new(&cwd), &context.layers, &Control::with_limit(Duration::from_secs(600)), &mut log)).await?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_server_of_the_app_or_of_a_terminal_it_closes_is_its_own_to_end() {
        const APP: u32 = 10;
        const SHELL: u32 = 20;
        let process = |parent, started, hosts_console| Process { parent: Some(parent), started, hosts_console };
        let processes = Processes(std::collections::HashMap::from([
            (APP, process(1, 100, true)),
            // A thread's server, which has a hidden console of its own.
            (11, process(APP, 200, true)),
            // A shell in a terminal, the agent somebody runs there, and its server.
            (SHELL, process(APP, 200, false)),
            (21, process(SHELL, 300, false)),
            (22, process(21, 301, true)),
            // An editor opened from that shell, the shell in its own terminal, the agent there, and its server.
            (30, process(SHELL, 300, true)),
            (31, process(30, 310, false)),
            (32, process(31, 320, false)),
            (33, process(32, 321, true)),
            // A server whose agent ended, and whose id the shell of a terminal took later.
            (40, process(SHELL, 150, true)),
        ]));
        let ours = |terminals: &[u32]| [11, 22, 33, 40].map(|pid| processes.ours(pid, APP, terminals));
        assert_eq!(ours(&[SHELL]), [true, true, false, false]);
        // The same shell in a terminal of another folder, which stays open.
        assert_eq!(ours(&[]), [true, false, false, false]);
        assert!(!processes.ours(99, APP, &[SHELL]), "a process that ended");
    }

    #[test]
    fn a_process_this_one_starts_is_its_own() {
        let (program, args) = if cfg!(windows) { ("ping", &["-n", "120", "127.0.0.1"][..]) } else { ("sleep", &["120"][..]) };
        let mut child = std::process::Command::new(program).args(args).stdout(std::process::Stdio::null()).spawn().unwrap();
        let processes = Processes::now();
        let ours = |app, terminals: &[u32]| processes.ours(child.id(), app, terminals);
        let answers = [ours(std::process::id(), &[]), ours(0, &[std::process::id()]), ours(0, &[])];
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(answers, [true, true, false]);
    }

    #[test]
    fn only_a_pull_requests_checkout_is_marked_as_one() {
        let repo = workspace::test_support::repo("checkout-kinds");
        for (checkout, marked) in [(Checkout::Project, false), (Checkout::Isolated, false), (Checkout::PullRequest, true)] {
            let id = format!("{checkout:?}");
            let creation = Creation::new(&repo, &repo.with_file_name(&id), &id, "main");
            let control = checkout.control(&Control::default());
            job::run(&creation, &workspace::test_support::app_root(&repo), &Layers::default(), None, &control, &mut Log::none(), &mut |_| {}).unwrap();
            assert_eq!(workspace::pull_request::of(&creation.path).is_some(), marked, "{id}");
        }
    }

    #[test]
    fn a_session_after_a_pull_requests_is_ordinary_only_from_the_projects_own_default_branch() {
        let pull = workspace::test_support::HostilePull::new("pr-picker");
        let git = |args: &[&str]| workspace::git(&pull.repo, args).unwrap();
        std::fs::write(pull.worktree.path.join("more.txt"), "more\n").unwrap();
        workspace::commit(&pull.worktree, "more").unwrap();
        git(&["tag", "v1", "main"]);
        git(&["update-ref", "refs/remotes/origin/main", "main"]);
        git(&["update-ref", "refs/remotes/origin/topic", "main"]);
        git(&["remote", "add", "origin", "https://remote.invalid/app"]);
        let head = workspace::git(&pull.worktree.path, &["rev-parse", "HEAD"]).unwrap();
        let after = Checkout::after(&pull.worktree.path);
        let settled = |start: &str, layers: &Layers| after.settled(std::slice::from_ref(&pull.repo), start, layers).unwrap();
        for (start, expected) in [
            ("main", Checkout::Project),
            ("v1", Checkout::Project),
            ("origin/main", Checkout::Project),
            ("topic", Checkout::PullRequest),
            (pull.worktree.branch.as_str(), Checkout::PullRequest),
            (head.as_str(), Checkout::PullRequest),
            // It is fetched first, and may bring anything.
            ("origin/topic", Checkout::PullRequest),
        ] {
            assert_eq!(settled(start, &Layers::default()), expected, "{start}");
        }
        // The branch the project's settings start from.
        git(&["branch", "next", "main"]);
        git(&["update-ref", "refs/heads/next", &git(&["commit-tree", "-m", "next", "main^{tree}"])]);
        assert_eq!(settled("next", &Layers::default()), Checkout::PullRequest);
        let layers = Layers { project: serde_json::json!({"worktree": {"startFrom": "next"}}), ..Layers::default() };
        assert_eq!(settled("next", &layers), Checkout::Project);
        assert_eq!(Checkout::after(&pull.open.path).settled(&[], "topic", &Layers::default()).unwrap(), Checkout::Project);
    }

    #[test]
    fn the_worktrees_0_1_160_made_for_pull_requests_are_marked_and_no_others() {
        let home = tempfile::tempdir().unwrap();
        let mut store = Store::open(home.path()).unwrap();
        let repo = workspace::test_support::repo("earlier-pulls");
        // As these versions recorded it.
        let isolated = vec!["Creating ade/x".to_string(), "Isolated checkout: skipped setup, shared files, local copies and submodules.".into()];
        let mut session = |id: &str, folder: &str, change: &dyn Fn(&mut SessionMeta)| {
            let path = repo.with_file_name(folder);
            if !path.exists() {
                workspace::git(&repo, &["worktree", "add", "--quiet", "-b", folder, &path.to_string_lossy()]).unwrap();
            }
            let mut meta = SessionMeta { id: id.into(), cwd: path.to_string_lossy().into_owned(), project: repo.to_string_lossy().into_owned(), ..SessionMeta::default() };
            change(&mut meta);
            store.save_session(meta).unwrap();
        };
        let from = |source: &'static str| move |meta: &mut SessionMeta| meta.forked_from = source.into();
        session("pull", "pull", &|meta| meta.worktree_setup = isolated.clone());
        session("fork", "fork", &from("pull"));
        session("served", "repo-fork-served", &from("fork"));
        session("ordinary", "ordinary", &|meta| meta.worktree_setup = vec!["Creating ade/ordinary".into()]);
        session("ordinary-fork", "ordinary-fork", &from("ordinary"));
        session("child", "child", &|meta| (meta.worktree_setup, meta.parent) = (isolated.clone(), "ordinary".into()));
        session("moved", "mine", &|meta| meta.worktree_setup = isolated.clone());
        session("moved-fork", "moved-fork", &from("moved"));
        session("beside", "mine", &from("pull"));
        session("layout", "layout", &|meta| {
            meta.worktree_setup = isolated.clone();
            meta.extra.insert("setup_layout".into(), true.into());
        });
        let sessions = store.sessions();
        for _ in 0..2 {
            sessions.iter().for_each(|meta| mark_earlier_pull_request(&store, meta));
        }
        let mut marked: Vec<_> = sessions.iter().filter(|meta| workspace::pull_request::of(Path::new(&meta.cwd)).is_some()).map(|meta| meta.id.as_str()).collect();
        marked.sort();
        assert_eq!(marked, ["fork", "pull", "served"]);
    }

    fn job(id: &str) -> Job {
        Job { id: id.into(), project: "/p".into(), started: 0, control: Control::default(), recorded: Mutex::default() }
    }

    #[test]
    fn ids_become_branches_folders_and_log_names_so_only_plain_ones_pass() {
        for id in ["s1", "a-b_c", &"x".repeat(64)] {
            assert!(valid_id(id).is_ok(), "{id}");
        }
        for id in ["", "a b", "a/b", "../x", "a.b", "-x;rm", &"x".repeat(65), "é"] {
            let error = valid_id(id).unwrap_err();
            assert!(error.contains("not a valid session id"), "{id}: {error}");
        }
    }

    #[test]
    fn only_a_full_path_of_a_folder_names_a_project() {
        let dir = std::env::temp_dir();
        assert_eq!(project_dir(&dir.to_string_lossy()).unwrap(), dir);
        assert!(project_dir("relative/dir").unwrap_err().contains("full path"));
        assert!(project_dir("/no/such/folder/ade-wt").is_err());
        assert!(project_dir("").is_err());
    }

    #[test]
    fn a_prefix_the_page_picked_is_the_projects_override_and_none_changes_nothing() {
        let layers = with_prefix(Layers::default(), Some("feat/"));
        assert_eq!(layers.project["worktree"]["branchPrefix"], "feat/");
        let kept = with_prefix(Layers { project: serde_json::json!({"scripts": {"setup": "x"}}), ..Layers::default() }, Some("a/"));
        assert_eq!((kept.project["scripts"]["setup"].as_str(), kept.project["worktree"]["branchPrefix"].as_str()), (Some("x"), Some("a/")));
        assert_eq!(with_prefix(Layers::default(), None).project, Layers::default().project);
    }

    #[test]
    fn events_are_numbered_and_a_reattached_window_gets_each_once() {
        let job = job("j1");
        for n in 0..5 {
            record_event(&job, Event::Output { line: format!("line {n}") });
        }
        record_event(&job, Event::Step { text: "done".into() });
        let recorded = job.recorded.lock().unwrap();
        let after = |since: u64| recorded.events.iter().filter(|event| event.seq >= since).map(|event| event.seq).collect::<Vec<_>>();
        assert_eq!(after(0), [0, 1, 2, 3, 4, 5]);
        assert_eq!(after(4), [4, 5]);
        assert!(after(6).is_empty());
    }

    #[test]
    fn a_long_job_keeps_its_steps_and_its_end_and_drops_the_oldest_output() {
        let job = job("j2");
        record_event(&job, Event::Step { text: "first step".into() });
        for n in 0..(EVENTS_KEPT + 100) {
            record_event(&job, Event::Output { line: n.to_string() });
        }
        record_event(
            &job,
            Event::Done {
                outcome: Outcome::Failed {
                    failure: job::Failure { stage: job::Stage::Setup, message: "x".into(), exit_code: Some(1), signal: None, timed_out: false, cancelled: false, tail: Vec::new(), log: None },
                },
            },
        );
        let recorded = job.recorded.lock().unwrap();
        assert!(recorded.done);
        assert_eq!(recorded.events.len(), EVENTS_KEPT);
        assert!(matches!(recorded.events[0].event, Event::Step { .. }), "the first step was dropped");
        assert!(matches!(recorded.events.last().unwrap().event, Event::Done { .. }));
        // The numbers still count every event, so a window that saw 0..n asks for n.
        assert_eq!(recorded.next, EVENTS_KEPT as u64 + 102);
    }

    #[test]
    fn a_log_is_read_in_chunks_that_never_split_a_character() {
        let path = std::env::temp_dir().join(format!("ade-wt-chunk-{}.log", std::process::id()));
        // 'ż' is two bytes: a chunk boundary inside it must hold the character back.
        let text = "ż".repeat(LOG_CHUNK as usize);
        std::fs::write(&path, &text).unwrap();
        let first = read_chunk(&path, 0).unwrap();
        assert_eq!((first.next, first.size), (LOG_CHUNK, 2 * LOG_CHUNK));
        let second = read_chunk(&path, first.next).unwrap();
        assert_eq!(format!("{}{}", first.text, second.text), text);
        assert_eq!(read_chunk(&path, second.next).unwrap(), LogChunk { text: String::new(), next: 2 * LOG_CHUNK, size: 2 * LOG_CHUNK });
        assert!(read_chunk(&path, 10 * LOG_CHUNK).unwrap().text.is_empty());
        assert!(read_chunk(Path::new("/no/such.log"), 0).unwrap_err().contains("No log at"));
        let odd = std::env::temp_dir().join(format!("ade-wt-chunk-odd-{}.log", std::process::id()));
        std::fs::write(&odd, vec![b'a'; LOG_CHUNK as usize - 1].into_iter().chain("ż".bytes()).collect::<Vec<u8>>()).unwrap();
        let held_back = read_chunk(&odd, 0).unwrap();
        assert_eq!(held_back.next, LOG_CHUNK - 1, "the half character waits for the next call");
    }

    #[test]
    fn a_session_in_a_worktree_makes_it_active_unless_every_session_there_is_settled_or_asleep() {
        let entry = Entry { kind: Kind::Active, path: "/w/a".into(), branch: "ade/a".into(), risk: Vec::new(), in_use: false, modified: 7 };
        let session = |cwd: &str, section, archived| SessionMeta { cwd: cwd.into(), section, archived, updated: 100, ..SessionMeta::default() };
        assert_eq!(candidate(&entry, &[]), Candidate { path: "/w/a".into(), last_active: 7, settled_at: None, active: false, shared: false });
        let open = candidate(&entry, &[session("/w/a", Section::Active, false)]);
        assert!(open.active && !open.shared && open.last_active == 100 && open.settled_at.is_none());
        let settled = candidate(&entry, &[session("/w/a", Section::Settled, false)]);
        assert!(!settled.active && settled.settled_at == Some(100));
        let archived = candidate(&entry, &[session("/w/a", Section::Active, true)]);
        assert!(!archived.active && archived.settled_at == Some(100));
        let shared = candidate(&entry, &[session("/w/a", Section::Active, false), session("/w/a", Section::Settled, false)]);
        assert!(shared.shared && shared.active);
        assert!(!candidate(&entry, &[session("/w/a", Section::Snoozed, false)]).active);
        assert!(!candidate(&entry, &[session("/w/other", Section::Active, false)]).active);
    }
}
