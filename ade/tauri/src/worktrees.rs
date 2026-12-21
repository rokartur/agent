//! The worktree commands: what a new session may choose and a dry run of it, the creation as a job whose steps, output,
//! exit code and log reach every window and survive a reload, the approval of a repository's scripts, and the
//! inventory, recovery and sweep of worktrees. The decisions are `ade_core::workspace`'s; this only carries them,
//! checks what the page names (a folder, a script text, a job) against what Rust knows, and never takes a path from the
//! page to delete.
//!

use std::path::{Path, PathBuf};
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
    pub path: String,
    pub verdict: Verdict,
}

#[derive(Debug, Serialize, specta::Type)]
pub struct ActionsView {
    pub actions: Vec<Action>,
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
        Ok(ActionsView { actions: file.actions, warnings: file.action_warnings })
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
    root: PathBuf,
    work: Option<Work>,
}

impl Prepared {
    pub fn creates(&self) -> bool {
        self.work.is_some()
    }

    pub fn start(self, app: &AppHandle, project: &str, id: &str, forward: Option<async_channel::Sender<Event>>) -> Result<JobInfo, String> {
        let work = self.work.ok_or("Local and existing workspaces need no creation job.")?;
        Ok(launch(app, project, id, self.root, work, forward))
    }
}

pub(crate) async fn prepare(app: &AppHandle, project: &str, pick: Pick, id: &str, consent: Option<String>) -> Result<Prepared, String> {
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
        let mut prepared = Prepared { path: view.path, multi: false, root: root.clone(), work: None };
        let Pick::New { repositories, .. } = pick else {
            if matches!(pick, Pick::Existing { .. }) && plan::existing(&root, Path::new(&view.repo), &path, &context.busy)?.in_use {
                return Err("A turn is running in that worktree. Wait for it to finish or select another worktree.".into());
            }
            return Ok(prepared);
        };
        if let Some(script) = &consent
            && view.setup.as_ref().map(|plan| &plan.script) != Some(script)
        {
            return Err("The setup script changed. No worktree was created. Review the current script and try again.".into());
        }
        if view.repo.is_empty() {
            prepared.multi = true;
            let selected: Vec<_> = repositories.into_iter().map(PathBuf::from).collect();
            prepared.work = Some(Box::new(move |control, log, emit| {
                let selection = layout::Selection { project: &dir, selected: &selected, base: &view.start_from, id: &id };
                match layout::create(&root, selection, &layers, control, log, emit) {
                    Ok(layout) => Outcome::Layout { layout, log: log.path().map(|path| path.to_string_lossy().into_owned()) },
                    Err(stop) => job::finish(Err(stop), log),
                }
            }));
        } else {
            let creation = Creation { repo: PathBuf::from(view.repo), path, name: id, start_from: view.start_from };
            prepared.work = Some(Box::new(move |control, log, emit| job::finish(job::run(&creation, &root, &layers, consent.as_deref(), control, log, emit), log)));
        }
        Ok(prepared)
    })
    .await?
}

/// Starts the same recorded job when no conversation is requested.
#[tauri::command]
pub async fn worktree_job_start(app: AppHandle, project: String, pick: Pick, id: String, consent: Option<String>) -> Result<JobInfo, String> {
    prepare(&app, &project, pick, &id, consent).await?.start(&app, &project, &id, None)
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
pub async fn worktree_approve(app: AppHandle, project: String, script: String) -> Result<(), String> {
    let dir = project_dir(&project)?;
    let context = context(&app, &project);
    blocking(move || workspace::job::approve_current(&context.root, &workspace::repo_of(&dir).unwrap_or(dir), &context.layers, &script)).await?
}

/// Takes the approval of `script` back. Whether there was one.
#[tauri::command]
pub async fn worktree_revoke(app: AppHandle, project: String, script: String) -> Result<bool, String> {
    let dir = project_dir(&project)?;
    let context = context(&app, &project);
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

/// Removes an orphan or half-made worktree. Without `confirmed` covering everything it would lose it removes nothing
/// and returns the list.
#[tauri::command]
pub async fn worktree_remove(app: AppHandle, project: String, path: String, confirmed: Vec<String>, consent: Option<String>) -> Result<Removal, String> {
    let dir = project_dir(&project)?;
    let context = context(&app, &project);
    blocking(move || {
        recover::remove(&context.root, &workspace::repo_of(&dir)?, Path::new(&path), &confirmed, consent.as_deref(), &context.layers, recover::Occupancy { known: &context.known, busy: &context.busy })
            .map(Removal::from)
    })
    .await?
}

/// Removes a layout folder of this project with every worktree in it, under the same confirmation.
#[tauri::command]
pub async fn worktree_layout_discard(app: AppHandle, project: String, folder: String, confirmed: Vec<String>) -> Result<Removal, String> {
    let dir = project_dir(&project)?;
    let context = context(&app, &project);
    blocking(move || {
        let layout: Layout = layout::load(&context.root, &dir, Path::new(&folder))?;
        if layout.repos.iter().any(|repo| context.busy.iter().any(|busy| busy.starts_with(&repo.worktree.path))) {
            return Err("A turn runs in this layout; wait until it ends.".to_string());
        }
        layout::discard_layout(&context.root, &layout, &confirmed, &context.layers).map(Removal::from)
    })
    .await?
}

/// The sweep of the worktrees of `project`'s repository by `rules`; with `apply` it removes the ones judged removable,
/// each through the confirmation, so a file written since the verdict keeps its worktree.
#[tauri::command]
pub async fn worktree_sweep(app: AppHandle, project: String, rules: Rules, apply: bool) -> Result<Vec<SweepEntry>, String> {
    let dir = project_dir(&project)?;
    let context = context(&app, &project);
    blocking(move || {
        let repo = workspace::repo_of(&dir)?;
        let entries = recover::inventory(&context.root, &repo, &context.known, &context.busy)?;
        let candidates: Vec<Candidate> = entries.iter().filter(|entry| matches!(entry.kind, Kind::Active | Kind::Orphan)).map(|entry| candidate(entry, &context.sessions)).collect();
        let mut verdicts = recover::sweep(&candidates, &rules, now_ms(), &context.busy);
        if apply {
            verdicts = recover::apply(&context.root, &context.layers, &verdicts, &context.busy);
        }
        Ok(verdicts.into_iter().map(|(path, verdict)| SweepEntry { path, verdict }).collect())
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
    if !context.known.iter().any(|known| known == Path::new(&cwd)) {
        return Err(format!("{cwd} is not a session's folder."));
    }
    let mut log = Log::in_dir(&context.root.join(job::LOG_DIR), &format!("settle-{}", now_ms()));
    blocking(move || job::run_settle(&context.root, Path::new(&cwd), &context.layers, &Control::with_limit(Duration::from_secs(600)), &mut log)).await?
}

#[cfg(test)]
mod tests {
    use super::*;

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
