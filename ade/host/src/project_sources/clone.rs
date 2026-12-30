//! Cloning a repository into a project folder in the background, as T3 Code's clone tracker does: the project is
//! registered first and opens at once, git reports its stages, a silent transfer reads as stalled after 20 seconds,
//! an SSH clone the server refused tries HTTPS (and a GitHub HTTPS one SSH), and a cancelled or failed clone can be
//! retried or discarded. Only a partial clone is ever emptied: the folder the clone claimed, its `.git` from this
//! remote, and nothing the fetched commit does not hold; the folder itself stays, since the project points at it.
//!
//! An unfinished clone is written down in the store (`project-clones.json`) until it finishes or is discarded, so a
//! restart in the middle keeps its project blocked: it comes back as failed, to retry or discard.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::run::{Tool, clamp, run};

const STALL_AFTER: Duration = Duration::from_secs(20);
const DONE_RETENTION: Duration = Duration::from_secs(30);
const DETAIL_MAX: usize = 200;
const ERROR_MAX: usize = 1000;
const TAIL_LINES: usize = 4;
pub const IN_PROGRESS: &str = "A clone into this destination is already in progress.";
pub const STILL_CLONING: &str = "The repository is still being cloned.";
pub const NOT_CLONED: &str = "The repository was not cloned. Retry the clone first.";
pub const INTERRUPTED: &str = "Agent quit before the clone finished.";
const CLONE_FAILED: &str = "The repository could not be cloned.";
const NOT_TRACKED: &str = "This clone is no longer tracked.";
const NOT_FROM_CLONE: &str = "Destination path contains files that are not from the clone.";
const REPLACED: &str = "The folder at this path is not the one the clone made, so nothing in it was removed.";
const OTHER_REPOSITORY: &str = "The folder holds another repository, so nothing in it was removed.";
/// The store's file of unfinished clones.
const LEDGER: &str = "project-clones.json";
// Progress at once on a pipe, no credential prompt without a terminal, English messages without touching LC_CTYPE.
const CLONE_ENV: [(&str, &str); 3] = [("GIT_PROGRESS_DELAY", "0"), ("GIT_TERMINAL_PROMPT", "0"), ("LANGUAGE", "C")];
// An automatic SSH retry asks no GUI for a passphrase; ssh-agent still answers.
const SSH_FALLBACK_ENV: [(&str, &str); 2] = [("SSH_ASKPASS", ""), ("SSH_ASKPASS_REQUIRE", "never")];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "lowercase")]
#[serde(rename = "ClonePhase")]
pub enum Phase {
    Running,
    Done,
    Failed,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "lowercase")]
#[serde(rename = "CloneStage")]
pub enum Stage {
    Connecting,
    Counting,
    Receiving,
    Resolving,
    Checkout,
}

#[derive(Clone, Debug, Serialize, specta::Type)]
#[serde(rename = "CloneSnapshot")]
pub struct Snapshot {
    /// The project folder, which keys the clone.
    pub path: String,
    /// The URL with any login or query taken out.
    pub remote_url: String,
    /// `owner/name` when the clone came from a GitHub lookup.
    pub repository: Option<String>,
    pub phase: Phase,
    pub stage: Stage,
    pub percent: Option<u32>,
    pub detail: Option<String>,
    pub stalled: bool,
    pub error: Option<String>,
    /// Milliseconds since the epoch.
    pub started_at: u64,
    pub ended_at: Option<u64>,
}

pub struct Request {
    pub remote_url: String,
    pub destination: PathBuf,
    pub repository: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    Done,
    Failed,
    Stopped,
}

struct Job {
    snapshot: Snapshot,
    /// What git is given; it may hold credentials and never leaves this module, nor reaches the ledger.
    clone_url: String,
    destination: PathBuf,
    git: Tool,
    /// The store file the clone is written down in until it finishes or is discarded.
    ledger: PathBuf,
    /// The claim made the folder, so dropping the claim takes it away again.
    created: bool,
    /// The folder the claim found or made; a different one put at the path is never emptied.
    folder: Option<FolderId>,
    /// A fresh one for every launch, so a clone thread that lost its job writes nothing.
    generation: u64,
    /// Cancel or discard asked the clone to stop.
    stop: bool,
    child: Option<Arc<Mutex<Child>>>,
    thread: Option<JoinHandle<Outcome>>,
    last_progress: Instant,
    ended: Option<Instant>,
}

impl Job {
    /// A clone the ledger kept from before a restart: its git was gone with the app, so it ended there.
    fn interrupted(record: Record, ledger: PathBuf, git: Tool) -> Job {
        let snapshot = Snapshot {
            path: record.path.clone(),
            remote_url: record.remote_url.clone(),
            repository: record.repository,
            phase: Phase::Failed,
            stage: Stage::Connecting,
            percent: None,
            detail: None,
            stalled: false,
            error: Some(INTERRUPTED.into()),
            started_at: record.started_at,
            ended_at: Some(ade_core::store::now_ms()),
        };
        Job {
            snapshot,
            // The ledger holds the URL without login or query: a retry after a restart asks the credential helpers.
            clone_url: record.remote_url,
            destination: PathBuf::from(record.path),
            git,
            ledger,
            created: record.created,
            folder: record.folder,
            generation: next_generation(),
            stop: false,
            child: None,
            thread: None,
            last_progress: Instant::now(),
            ended: Some(Instant::now()),
        }
    }

    fn record(&self) -> Record {
        Record {
            path: self.snapshot.path.clone(),
            remote_url: self.snapshot.remote_url.clone(),
            repository: self.snapshot.repository.clone(),
            started_at: self.snapshot.started_at,
            created: self.created,
            folder: self.folder,
        }
    }

    fn owner(&self) -> Owner {
        Owner { folder: self.folder, urls: owned_urls(&self.clone_url), git: self.git.clone() }
    }

    fn view(&self) -> Snapshot {
        let mut snapshot = self.snapshot.clone();
        snapshot.stalled = snapshot.phase == Phase::Running && self.last_progress.elapsed() >= STALL_AFTER;
        snapshot
    }

    fn finish(&mut self, phase: Phase, error: Option<String>) {
        self.snapshot.phase = phase;
        self.snapshot.ended_at = Some(ade_core::store::now_ms());
        if phase == Phase::Done {
            self.snapshot.percent = Some(100);
        }
        self.snapshot.stalled = false;
        self.snapshot.error = error.map(|error| clamp(&error, ERROR_MAX));
        self.ended = Some(Instant::now());
        self.child = None;
    }
}

static JOBS: LazyLock<Mutex<HashMap<String, Job>>> = LazyLock::new(Mutex::default);
static GENERATION: AtomicU64 = AtomicU64::new(1);
/// The ledgers read since the app started; each is read once, before any clone of its store is looked at.
static RESTORED: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(Mutex::default);

/// A folder's identity, so emptying it can tell it from another one put at the same path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct FolderId {
    dev: u64,
    ino: u64,
}

fn folder_id(path: &Path) -> Option<FolderId> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(path).ok().filter(std::fs::Metadata::is_dir).map(|metadata| FolderId { dev: metadata.dev(), ino: metadata.ino() })
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}

/// An unfinished clone as the ledger keeps it: no phase, since after a restart every one of them is interrupted.
#[derive(Debug, Serialize, Deserialize)]
struct Record {
    path: String,
    /// Without login or query, as the snapshot shows it: the ledger never holds a secret.
    remote_url: String,
    #[serde(default)]
    repository: Option<String>,
    started_at: u64,
    #[serde(default)]
    created: bool,
    #[serde(default)]
    folder: Option<FolderId>,
}

#[derive(Default, Serialize, Deserialize)]
struct Ledger {
    #[serde(default)]
    clones: Vec<Record>,
}

/// What decides that a folder's contents are the clone's to remove.
struct Owner {
    folder: Option<FolderId>,
    /// The remotes the clone may have written as `origin`, compared without login or query.
    urls: Vec<String>,
    git: Tool,
}

fn comparable_url(url: &str) -> String {
    redact_remote_url(url.trim()).trim_end_matches('/').to_string()
}

fn owned_urls(clone_url: &str) -> Vec<String> {
    let mut urls = vec![comparable_url(clone_url), comparable_url(&git_url(clone_url))];
    if let Some(fallback) = fallback(clone_url) {
        urls.push(comparable_url(&fallback.url));
    }
    urls
}

/// Writes down the unfinished clones of `ledger`, running, failed or cancelled; with none left the file goes.
fn persist(jobs: &HashMap<String, Job>, ledger: &Path) -> Result<(), String> {
    let mut clones: Vec<Record> = jobs.values().filter(|job| job.ledger == ledger && job.snapshot.phase != Phase::Done).map(Job::record).collect();
    if clones.is_empty() {
        return match std::fs::remove_file(ledger) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(format!("Cannot remove {}: {error}", ledger.display())),
            _ => Ok(()),
        };
    }
    clones.sort_by(|a, b| a.path.cmp(&b.path));
    let value = serde_json::to_value(Ledger { clones }).map_err(|error| error.to_string())?;
    ade_core::store::write_json(ledger, &value)
}

fn persist_or_log(jobs: &HashMap<String, Job>, ledger: &Path) {
    if let Err(error) = persist(jobs, ledger) {
        eprintln!("ade: {error}");
    }
}

/// Reads, once, the clones the store at `root` wrote down before a restart. Each comes back failed, so its project
/// stays blocked until it is retried or discarded, unless its checkout finished after all (git writes the index
/// last) or another folder now stands at its path; those are dropped. A missing folder stays blocked: a retry makes it.
pub fn restore(root: &Path) {
    restore_with(root, &Tool::system("git"));
}

fn restore_with(root: &Path, git: &Tool) {
    let ledger = root.join(LEDGER);
    if !RESTORED.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).insert(ledger.clone()) {
        return;
    }
    let records = match ade_core::store::read_json::<Ledger>(&ledger) {
        Ok(found) => found.unwrap_or_default().clones,
        Err(error) => {
            eprintln!("ade: {error}");
            return;
        }
    };
    if records.is_empty() {
        return;
    }
    let mut jobs = jobs();
    let mut dropped = false;
    for record in records {
        if jobs.contains_key(&record.path) {
            continue;
        }
        let destination = Path::new(&record.path);
        let replaced = matches!((record.folder, folder_id(destination)), (Some(was), Some(now)) if was != now);
        if replaced || destination.join(".git").join("index").is_file() {
            dropped = true;
            continue;
        }
        jobs.insert(record.path.clone(), Job::interrupted(record, ledger.clone(), git.clone()));
    }
    if dropped {
        persist_or_log(&jobs, &ledger);
    }
}

fn next_generation() -> u64 {
    GENERATION.fetch_add(1, Ordering::Relaxed)
}

fn jobs() -> std::sync::MutexGuard<'static, HashMap<String, Job>> {
    JOBS.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Claims `request.destination` for a clone: no running clone there, the folder empty or missing (then made, with its
/// parents, so the project can open on it), and records the clone as running, in the store at `root` too. Nothing
/// runs until [`launch`].
pub fn claim(request: Request, git: Tool, root: &Path) -> Result<Snapshot, String> {
    let remote_url = request.remote_url.trim().to_string();
    if remote_url.is_empty() {
        return Err("Enter a repository path or clone URL before cloning.".into());
    }
    restore(root);
    let key = super::paths::display(&request.destination);
    let mut jobs = jobs();
    prune(&mut jobs);
    // Only a running clone owns its destination; a failed or cancelled one left an empty folder behind.
    if jobs.get(&key).is_some_and(|job| job.snapshot.phase == Phase::Running) {
        return Err(IN_PROGRESS.into());
    }
    let created = prepare_destination(&request.destination)?;
    let snapshot = Snapshot {
        path: key.clone(),
        remote_url: redact_remote_url(&remote_url),
        repository: request.repository.filter(|repository| !repository.trim().is_empty()),
        phase: Phase::Running,
        stage: Stage::Connecting,
        percent: None,
        detail: None,
        stalled: false,
        error: None,
        started_at: ade_core::store::now_ms(),
        ended_at: None,
    };
    let ledger = root.join(LEDGER);
    let job = Job {
        snapshot: snapshot.clone(),
        clone_url: remote_url,
        folder: folder_id(&request.destination),
        destination: request.destination,
        git,
        ledger: ledger.clone(),
        created,
        generation: next_generation(),
        stop: false,
        child: None,
        thread: None,
        last_progress: Instant::now(),
        ended: None,
    };
    let previous = jobs.insert(key.clone(), job);
    // A clone a restart could forget would leave its project open on a half-cloned folder.
    if let Err(error) = persist(&jobs, &ledger) {
        let job = jobs.remove(&key);
        if let Some(previous) = previous {
            jobs.insert(key, previous);
        }
        if let Some(job) = job.filter(|job| job.created) {
            let _ = std::fs::remove_dir(&job.destination);
        }
        return Err(format!("The clone could not be written down: {error}"));
    }
    Ok(snapshot)
}

/// Starts the clone [`claim`] recorded at `path`.
pub fn launch(path: &str) {
    if let Some(job) = jobs().get_mut(path) {
        start_thread(path, job);
    }
}

/// Drops a claim whose project could not be registered; a folder the claim made is empty and goes too.
pub fn forget(path: &str) {
    let mut jobs = jobs();
    if let Some(job) = jobs.remove(path) {
        if job.created {
            let _ = std::fs::remove_dir(&job.destination);
        }
        persist_or_log(&jobs, &job.ledger);
    }
}

/// Every clone of the store at `root`: running, failed or cancelled ones, and those done in the last 30 seconds.
pub fn list(root: &Path) -> Vec<Snapshot> {
    restore(root);
    let mut jobs = jobs();
    prune(&mut jobs);
    let mut snapshots: Vec<Snapshot> = jobs.values().map(Job::view).collect();
    snapshots.sort_by(|a, b| a.started_at.cmp(&b.started_at).then_with(|| a.path.cmp(&b.path)));
    snapshots
}

#[cfg(test)]
pub fn snapshot(path: &str) -> Option<Snapshot> {
    let mut jobs = jobs();
    prune(&mut jobs);
    jobs.get(path).map(Job::view)
}

/// Why a session in project `path` cannot start yet: its clone is running, failed, was cancelled, or was cut short by a
/// restart. `root` is the store's folder, whose ledger is read the first time.
pub fn clone_block_reason(root: &Path, path: &str) -> Option<&'static str> {
    restore(root);
    let key = super::paths::display(&super::paths::fold(Path::new(path.trim())));
    match jobs().get(&key)?.snapshot.phase {
        Phase::Running => Some(STILL_CLONING),
        Phase::Failed | Phase::Cancelled => Some(NOT_CLONED),
        Phase::Done => None,
    }
}

/// Stops a running clone and empties its folder; a clone that finished meanwhile keeps its checkout.
pub fn cancel(path: &str) -> Result<Snapshot, String> {
    let (child, thread, generation) = {
        let mut jobs = jobs();
        let job = jobs.get_mut(path).ok_or(NOT_TRACKED)?;
        if job.snapshot.phase != Phase::Running {
            return Ok(job.view());
        }
        job.stop = true;
        (job.child.clone(), job.thread.take(), job.generation)
    };
    if let Some(child) = child {
        let _ = child.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).kill();
    }
    settle(thread);
    let mut jobs = jobs();
    let job = jobs.get_mut(path).filter(|job| job.generation == generation).ok_or(NOT_TRACKED)?;
    if job.snapshot.phase == Phase::Done {
        return Ok(job.view());
    }
    job.finish(Phase::Cancelled, None);
    job.generation = next_generation();
    let (snapshot, destination, owner) = (job.view(), job.destination.clone(), job.owner());
    drop(jobs);
    // A folder that also holds files the clone did not write keeps them all, and the clone stays to retry or discard.
    let _ = discard_destination(&destination, &owner);
    Ok(snapshot)
}

/// Clones a failed or cancelled clone's repository again, into its emptied folder.
pub fn retry(path: &str) -> Result<Snapshot, String> {
    let (destination, owner) = {
        let jobs = jobs();
        let job = jobs.get(path).ok_or(NOT_TRACKED)?;
        if !matches!(job.snapshot.phase, Phase::Failed | Phase::Cancelled) {
            return Err("Only a failed or cancelled clone can be retried.".into());
        }
        (job.destination.clone(), job.owner())
    };
    discard_destination(&destination, &owner)?;
    let mut jobs = jobs();
    let job = jobs.get_mut(path).ok_or(NOT_TRACKED)?;
    if !matches!(job.snapshot.phase, Phase::Failed | Phase::Cancelled) {
        return Err(IN_PROGRESS.into());
    }
    // Emptying makes a missing folder again, a new one.
    job.folder = folder_id(&destination).or(job.folder);
    job.generation = next_generation();
    job.stop = false;
    job.child = None;
    job.ended = None;
    job.last_progress = Instant::now();
    job.snapshot = Snapshot {
        phase: Phase::Running,
        stage: Stage::Connecting,
        percent: None,
        detail: None,
        stalled: false,
        error: None,
        started_at: ade_core::store::now_ms(),
        ended_at: None,
        ..job.snapshot.clone()
    };
    start_thread(path, job);
    let (snapshot, ledger) = (job.view(), job.ledger.clone());
    persist_or_log(&jobs, &ledger);
    Ok(snapshot)
}

/// Stops tracking the clone at `path`: a running one is stopped first, and an unfinished checkout emptied. A folder
/// that holds anything the clone did not write keeps all of it, and the clone stays tracked, its project blocked.
pub fn discard(path: &str) -> Result<(), String> {
    let running = jobs().get(path).is_some_and(|job| job.snapshot.phase == Phase::Running);
    if running {
        cancel(path)?;
    }
    let (destination, owner, generation) = {
        let jobs = jobs();
        let Some(job) = jobs.get(path) else { return Ok(()) };
        // Git may have finished while the kill landed; a complete checkout is the user's.
        if job.snapshot.phase == Phase::Done { (None, None, job.generation) } else { (Some(job.destination.clone()), Some(job.owner()), job.generation) }
    };
    if let (Some(destination), Some(owner)) = (destination, owner) {
        discard_destination(&destination, &owner)?;
    }
    let mut jobs = jobs();
    if let Some(job) = jobs.remove(path) {
        if job.generation != generation {
            // A retry started meanwhile; it keeps the clone.
            jobs.insert(path.to_string(), job);
            return Err(IN_PROGRESS.into());
        }
        persist_or_log(&jobs, &job.ledger);
    }
    Ok(())
}

fn prune(jobs: &mut HashMap<String, Job>) {
    jobs.retain(|_, job| !(job.snapshot.phase == Phase::Done && job.ended.is_some_and(|ended| ended.elapsed() >= DONE_RETENTION)));
}

fn start_thread(path: &str, job: &mut Job) {
    let (key, generation, url, destination, git) = (path.to_string(), job.generation, job.clone_url.clone(), job.destination.clone(), job.git.clone());
    job.thread = Some(std::thread::spawn(move || run_job(&key, generation, &url, &destination, &git)));
}

/// Waits a while for a clone thread to end and returns how it ended; a thread stuck on a pipe is left behind, and
/// its fresh generation keeps it from writing.
fn settle(thread: Option<JoinHandle<Outcome>>) -> Option<Outcome> {
    let thread = thread?;
    let deadline = Instant::now() + Duration::from_secs(10);
    while !thread.is_finished() {
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    thread.join().ok()
}

/// Whether the clone may go into `destination`, and whether it had to be made.
fn prepare_destination(destination: &Path) -> Result<bool, String> {
    match std::fs::read_dir(destination) {
        Ok(mut entries) => match entries.next() {
            Some(_) => Err("Destination path already exists and is not empty.".into()),
            None => Ok(false),
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir_all(destination).map(|()| true).map_err(|error| format!("Could not create {}: {error}", destination.display()))
        }
        Err(_) if destination.exists() => Err("Destination path already exists and is not a directory.".into()),
        Err(error) => Err(format!("Could not read {}: {error}", destination.display())),
    }
}

/// Empties a partial clone's folder and keeps the folder, which the project points at; a missing one is made again.
/// Nothing is removed unless all of it is the clone's: the folder is the one the claim found or made, it holds a
/// `.git` whose origin (when git wrote one) is the clone's remote, and every other file is in the fetched commit.
fn discard_destination(destination: &Path, owner: &Owner) -> Result<(), String> {
    let names: Vec<std::ffi::OsString> = match std::fs::read_dir(destination) {
        Ok(entries) => entries.filter_map(|entry| entry.ok().map(|entry| entry.file_name())).collect(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return std::fs::create_dir_all(destination).map_err(|error| format!("Could not create {}: {error}", destination.display()));
        }
        Err(_) => return Err("The clone destination could not be inspected.".into()),
    };
    if names.is_empty() {
        return Ok(());
    }
    if let (Some(was), Some(now)) = (owner.folder, folder_id(destination))
        && was != now
    {
        return Err(REPLACED.into());
    }
    if !names.iter().any(|name| name == ".git") {
        return Err(NOT_FROM_CLONE.into());
    }
    if let Some(origin) = origin_url(&owner.git, destination)
        && !owner.urls.contains(&comparable_url(&origin))
    {
        return Err(OTHER_REPOSITORY.into());
    }
    if has_foreign_files(&owner.git, destination)? {
        return Err(NOT_FROM_CLONE.into());
    }
    // Git that was just killed may still be closing files.
    for attempt in 0..6 {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(200));
        }
        if empty_folder(destination).is_ok() {
            return Ok(());
        }
    }
    Err("The partial clone could not be removed.".into())
}

/// The `origin` the partial clone's own config names; None when git had not written it yet.
fn origin_url(git: &Tool, destination: &Path) -> Option<String> {
    let config = destination.join(".git").join("config");
    if !config.is_file() {
        return None;
    }
    let mut command = git.command();
    command.arg("config").arg("--file").arg(&config).args(["--get", "remote.origin.url"]);
    let output = run(command, Duration::from_secs(10)).ok().filter(|output| output.status.success())?;
    Some(String::from_utf8_lossy(&output.stdout).trim().to_string()).filter(|url| !url.is_empty())
}

/// Whether the folder holds anything beside `.git` that the clone's checkout did not write: a file or folder the
/// fetched commit does not have. Before the fetch finishes there is no commit, and any file at all is someone else's.
fn has_foreign_files(git: &Tool, destination: &Path) -> Result<bool, String> {
    let mut command = git.command();
    // The partial `.git` only: a broken one must fail, never fall back to a repository above the folder.
    command.arg(format!("--git-dir={}", destination.join(".git").display())).args(["ls-tree", "-r", "-z", "--full-tree", "--name-only", "HEAD"]);
    let tracked: HashSet<String> = match run(command, Duration::from_secs(60)) {
        Ok(output) if output.status.success() => output.stdout.split(|&byte| byte == 0).filter(|name| !name.is_empty()).map(|name| String::from_utf8_lossy(name).into_owned()).collect(),
        _ => HashSet::new(),
    };
    let folders: HashSet<&str> = tracked.iter().flat_map(|name| name.match_indices('/').map(move |(slash, _)| &name[..slash])).collect();
    let mut pending = vec![(destination.to_path_buf(), String::new())];
    while let Some((folder, prefix)) = pending.pop() {
        let entries = std::fs::read_dir(&folder).map_err(|_| "The clone destination could not be inspected.".to_string())?;
        for entry in entries {
            let entry = entry.map_err(|_| "The clone destination could not be inspected.".to_string())?;
            let Some(name) = entry.file_name().to_str().map(str::to_string) else { return Ok(true) };
            if prefix.is_empty() && name == ".git" {
                continue;
            }
            let relative = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
            let is_folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
            if is_folder && folders.contains(relative.as_str()) {
                pending.push((entry.path(), relative));
            } else if !tracked.contains(&relative) || (is_folder && !std::fs::read_dir(entry.path()).is_ok_and(|mut inside| inside.next().is_none())) {
                // A submodule's folder is checked out empty; anything in it came from elsewhere.
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Removes everything inside `folder`, which stays, so it keeps the identity the claim saw.
fn empty_folder(folder: &Path) -> std::io::Result<()> {
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        let removed = if entry.file_type()?.is_dir() { std::fs::remove_dir_all(entry.path()) } else { std::fs::remove_file(entry.path()) };
        if let Err(error) = removed
            && error.kind() != std::io::ErrorKind::NotFound
        {
            return Err(error);
        }
    }
    Ok(())
}

fn run_job(key: &str, generation: u64, clone_url: &str, destination: &Path, git: &Tool) -> Outcome {
    let mut result = attempt(key, generation, git, clone_url, destination, false);
    if let Attempt::Failed { detail, reason } = &result
        && let Some(fallback) = fallback(clone_url)
        && fallback.retries(*reason)
        && !stopped(key, generation)
    {
        let primary = detail.clone();
        result = match attempt(key, generation, git, &fallback.url, destination, fallback.protocol == Protocol::Ssh) {
            Attempt::Failed { detail, .. } => Attempt::Failed { detail: fallback.failure(&primary, &detail), reason: None },
            other => other,
        };
    }
    let outcome = match &result {
        Attempt::Done => Outcome::Done,
        Attempt::Failed { .. } => Outcome::Failed,
        Attempt::Stopped => Outcome::Stopped,
    };
    let mut jobs = jobs();
    let Some(job) = jobs.get_mut(key).filter(|job| job.generation == generation) else { return outcome };
    match result {
        // A clone that finished wins over a cancel that came too late.
        Attempt::Done => {
            job.finish(Phase::Done, None);
            let ledger = job.ledger.clone();
            persist_or_log(&jobs, &ledger);
        }
        Attempt::Failed { detail, .. } if !job.stop => job.finish(Phase::Failed, Some(detail)),
        _ => {}
    }
    outcome
}

enum Attempt {
    Done,
    Failed { detail: String, reason: Option<Reason> },
    Stopped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reason {
    Authentication,
    HostKey,
}

fn stopped(key: &str, generation: u64) -> bool {
    jobs().get(key).is_none_or(|job| job.generation != generation || job.stop)
}

/// One `git clone` of `url` into `destination`, its progress written to the job.
fn attempt(key: &str, generation: u64, git: &Tool, url: &str, destination: &Path, ssh_fallback: bool) -> Attempt {
    let (Some(parent), Some(name)) = (destination.parent(), destination.file_name()) else {
        return Attempt::Failed { detail: CLONE_FAILED.into(), reason: None };
    };
    let mut command = git.command();
    command.args(["clone", "--progress", "--"]).arg(git_url(url)).arg(name).current_dir(parent).envs(CLONE_ENV);
    if ssh_fallback {
        command.envs(SSH_FALLBACK_ENV);
    }
    #[cfg(windows)]
    ade_core::windows::ask_on_no_console(&mut command);
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Attempt::Failed { detail: "Git isn't installed on this machine. Install Git to clone a repository.".into(), reason: None };
        }
        Err(error) => return Attempt::Failed { detail: format!("Could not run git: {error}"), reason: None },
    };
    let stderr = child.stderr.take();
    let child = Arc::new(Mutex::new(child));
    let registered = {
        let mut jobs = jobs();
        match jobs.get_mut(key).filter(|job| job.generation == generation && !job.stop) {
            Some(job) => {
                job.child = Some(child.clone());
                true
            }
            None => false,
        }
    };
    let lock = || child.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if !registered {
        let _ = lock().kill();
        let _ = lock().wait();
        return Attempt::Stopped;
    }
    let mut tail = VecDeque::new();
    let (mut authentication, mut host_key) = (false, false);
    if let Some(stderr) = stderr {
        read_lines(stderr, |line| {
            if let Some((stage, percent, detail)) = parse_progress(line) {
                if let Some(job) = jobs().get_mut(key).filter(|job| job.generation == generation) {
                    job.snapshot.stage = stage;
                    job.snapshot.percent = percent;
                    job.snapshot.detail = detail.map(|detail| clamp(&detail, DETAIL_MAX));
                    job.last_progress = Instant::now();
                }
                return;
            }
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with("Cloning into") {
                return;
            }
            match reason(trimmed) {
                Some(Reason::Authentication) => authentication = true,
                Some(Reason::HostKey) => host_key = true,
                None => {}
            }
            // Git echoes the remote in some failures, and the tail is shown to the user.
            tail.push_back(redact(trimmed));
            if tail.len() > TAIL_LINES {
                tail.pop_front();
            }
        });
    }
    let status = loop {
        match lock().try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(_) => break None,
        }
    };
    if status.is_some_and(|status| status.success()) {
        return Attempt::Done;
    }
    if stopped(key, generation) {
        return Attempt::Stopped;
    }
    let detail = if tail.is_empty() { CLONE_FAILED.to_string() } else { Vec::from(tail).join(" ") };
    let reason = if authentication {
        Some(Reason::Authentication)
    } else if host_key {
        Some(Reason::HostKey)
    } else {
        None
    };
    Attempt::Failed { detail, reason }
}

/// Calls `line` for every line of `pipe`, a bare carriage return (git's progress redraw) ending one too.
fn read_lines(mut pipe: impl Read, mut line: impl FnMut(&str)) {
    let mut pending = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let read = match pipe.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(read) => read,
        };
        for &byte in &chunk[..read] {
            if byte == b'\n' || byte == b'\r' {
                line(&String::from_utf8_lossy(&pending));
                pending.clear();
            } else if pending.len() < 64 * 1024 {
                pending.push(byte);
            }
        }
    }
    if !pending.is_empty() {
        line(&String::from_utf8_lossy(&pending));
    }
}

const STAGES: [(&str, Stage); 8] = [
    ("remote: Enumerating objects", Stage::Counting),
    ("remote: Counting objects", Stage::Counting),
    ("remote: Compressing objects", Stage::Counting),
    ("Receiving objects", Stage::Receiving),
    ("Resolving deltas", Stage::Resolving),
    ("Updating files", Stage::Checkout),
    ("Checking out files", Stage::Checkout),
    ("Filtering content", Stage::Checkout),
];

/// A git progress line's stage, percent and detail (`1.20 MiB | 2.00 MiB/s`), as T3 Code reads them.
fn parse_progress(line: &str) -> Option<(Stage, Option<u32>, Option<String>)> {
    let trimmed = line.trim();
    let stage = STAGES.iter().find(|(prefix, _)| trimmed.starts_with(prefix))?.1;
    let Some((percent, tail)) = percent_and_tail(trimmed) else { return Some((stage, None, None)) };
    let mut tail = tail.trim_end();
    if let Some(rest) = tail.strip_suffix(", done.") {
        tail = rest.trim_end();
    }
    if !tail.is_empty() && !tail.starts_with(',') {
        return Some((stage, None, None));
    }
    let detail = tail.get(1..).unwrap_or_default().trim();
    let detail = (!detail.is_empty() && detail != "done.").then(|| detail.to_string());
    Some((stage, Some(percent), detail))
}

/// The first `: <n>% (<a>/<b>)` in `line`: the percent, clamped to 100, and the text after it.
fn percent_and_tail(line: &str) -> Option<(u32, &str)> {
    line.match_indices(':').find_map(|(at, _)| {
        let rest = spaces(&line[at + 1..])?;
        let (percent, rest) = digits(rest)?;
        let rest = spaces(rest.strip_prefix('%')?)?;
        let (_, rest) = digits(rest.strip_prefix('(')?)?;
        let (_, rest) = digits(rest.strip_prefix('/')?)?;
        let rest = rest.strip_prefix(')')?;
        Some((percent.parse::<u64>().unwrap_or(u64::MAX).min(100) as u32, rest))
    })
}

/// `text` after at least one whitespace character.
fn spaces(text: &str) -> Option<&str> {
    let rest = text.trim_start();
    (rest.len() < text.len()).then_some(rest)
}

fn digits(text: &str) -> Option<(&str, &str)> {
    let end = text.bytes().take_while(u8::is_ascii_digit).count();
    (end > 0).then(|| text.split_at(end))
}

fn reason(line: &str) -> Option<Reason> {
    let lower = line.to_lowercase();
    let denied = lower.match_indices("permission denied (").any(|(at, prefix)| {
        let rest = &lower[at + prefix.len()..];
        rest.find(')').is_some_and(|end| rest[..end].split(',').all(|method| !method.is_empty() && method.bytes().all(|byte| byte.is_ascii_lowercase() || byte == b'-')))
    });
    let authentication = ["authentication failed", "could not read username", "could not read password", "permission denied, please try again"];
    if denied || authentication.iter().any(|phrase| lower.contains(phrase)) {
        Some(Reason::Authentication)
    } else if lower.contains("host key verification failed") {
        Some(Reason::HostKey)
    } else {
        None
    }
}

/// Git misreads an `@` in a pathless URL's query as a login: `https://host?x` goes as `https://host/?x`.
fn git_url(url: &str) -> String {
    if let Some((scheme, rest)) = split_scheme(url) {
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        if end > 0 && rest[end..].starts_with('?') {
            return format!("{scheme}{}/{}", &rest[..end], &rest[end..]);
        }
    }
    url.to_string()
}

/// `(scheme://, rest)` when `text` starts with a URL scheme.
fn split_scheme(text: &str) -> Option<(&str, &str)> {
    let at = text.find("://")?;
    let scheme = &text[..at];
    let valid = scheme.chars().next().is_some_and(|first| first.is_ascii_alphabetic()) && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'));
    valid.then(|| text.split_at(at + 3))
}

/// The URL shown to the user: no login, no query (a clone URL has none, so one is a token).
pub fn redact_remote_url(url: &str) -> String {
    let Some((scheme, rest)) = split_scheme(url) else { return url.to_string() };
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = rest[..authority_end].rsplit_once('@').map_or(&rest[..authority_end], |(_, host)| host);
    let mut path = rest[authority_end..].to_string();
    if let Some(query) = path.find('?') {
        let end = path[query..].find('#').map_or(path.len(), |hash| query + hash);
        path.replace_range(query..end, "");
    }
    format!("{scheme}{host}{path}")
}

/// Takes logins and queries out of every URL in a line of git's output, as T3 Code does before showing it.
pub fn redact(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(found) = rest.find("://") {
        let Some(start) = scheme_start(rest, found) else {
            out.push_str(&rest[..found + 3]);
            rest = &rest[found + 3..];
            continue;
        };
        out.push_str(&rest[..start]);
        let quote = rest[..start].chars().next_back().filter(|c| *c == '\'' || *c == '"');
        let url_end = rest[start..].find(char::is_whitespace).map_or(rest.len(), |end| start + end);
        let after_scheme = found + 3;
        let authority_end = rest[after_scheme..url_end].find(['/', '?', '#']).map_or(url_end, |end| after_scheme + end);
        let host_start = rest[after_scheme..authority_end].rfind('@').map_or(after_scheme, |at| after_scheme + at + 1);
        out.push_str(&rest[start..after_scheme]);
        let query = rest[host_start..url_end].find('?').map(|at| host_start + at);
        match (query, quote) {
            (Some(query), Some(quote)) => {
                out.push_str(&rest[host_start..query]);
                // Git leaves quotes inside a query unescaped: the query runs to the last closing quote on the line.
                let closing = rest[query..].char_indices().rfind(|(at, c)| *c == quote && rest[query + at + 1..].chars().next().is_none_or(|next| next.is_whitespace() || next == ':'));
                match closing {
                    Some((at, _)) => rest = &rest[query + at..],
                    None => rest = &rest[url_end..],
                }
            }
            (Some(query), None) => {
                out.push_str(&rest[host_start..query]);
                rest = &rest[url_end..];
            }
            (None, _) => {
                out.push_str(&rest[host_start..url_end]);
                rest = &rest[url_end..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Where the scheme of the `://` at `colon` starts: a letter after a word boundary, then letters, digits, `+.-`.
fn scheme_start(text: &str, colon: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut run = colon;
    while run > 0 && (bytes[run - 1].is_ascii_alphanumeric() || matches!(bytes[run - 1], b'+' | b'.' | b'-')) {
        run -= 1;
    }
    let word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    (run..colon).find(|&at| bytes[at].is_ascii_alphabetic() && (at == 0 || !word(bytes[at - 1])))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Protocol {
    Ssh,
    Https,
}

struct Fallback {
    protocol: Protocol,
    url: String,
}

impl Fallback {
    fn retries(&self, reason: Option<Reason>) -> bool {
        match self.protocol {
            Protocol::Https => reason.is_some(),
            Protocol::Ssh => reason == Some(Reason::Authentication),
        }
    }

    fn failure(&self, primary: &str, fallback: &str) -> String {
        match self.protocol {
            Protocol::Https => format!("{primary} Cloning over HTTPS instead also failed: {fallback}"),
            Protocol::Ssh => {
                let sentence = |text: &str| if text.ends_with(['.', '!', '?']) { text.to_string() } else { format!("{text}.") };
                format!(
                    "{} Cloning over SSH instead also failed: {} Run `gh auth setup-git` on the server or add an SSH key to your GitHub account, then retry.",
                    sentence(primary),
                    sentence(fallback)
                )
            }
        }
    }
}

struct Parsed<'a> {
    protocol: Protocol,
    host: &'a str,
    path: &'a str,
    custom_port: bool,
    scp: bool,
}

/// The other protocol's URL to try when the server refused this one: HTTPS after an SSH refusal, SSH after GitHub
/// refused an HTTPS login. A URL with a login or query, a custom port, or a shape that would need guessing has none.
fn fallback(clone_url: &str) -> Option<Fallback> {
    let url = clone_url.trim();
    let parsed = parse_clone_url(url)?;
    if parsed.protocol == Protocol::Ssh {
        if parsed.custom_port || (parsed.scp && parsed.path.starts_with('/')) {
            return None;
        }
        let host = parsed.host.to_ascii_lowercase();
        if matches!(host.as_str(), "ssh.dev.azure.com" | "vs-ssh.visualstudio.com") || !plain_path(parsed.path) {
            return None;
        }
        let host = if matches!(host.as_str(), "bitbucket.org" | "ssh.bitbucket.org" | "altssh.bitbucket.org") { "bitbucket.org" } else { parsed.host };
        return Some(Fallback { protocol: Protocol::Https, url: format!("https://{host}/{}", parsed.path) });
    }
    let https = url.get(..8).is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"));
    if !https || redact_remote_url(url) != url || !parsed.host.eq_ignore_ascii_case("github.com") || parsed.custom_port || url.contains(['?', '#']) || !plain_path(parsed.path) {
        return None;
    }
    Some(Fallback { protocol: Protocol::Ssh, url: format!("git@{}:{}", parsed.host, parsed.path) })
}

/// A repository path that reads the same in either protocol's URL.
fn plain_path(path: &str) -> bool {
    !path.is_empty() && path.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"._~/-".contains(&byte))
}

fn parse_clone_url(url: &str) -> Option<Parsed<'_>> {
    if super::paths::is_windows_style(url) {
        return None;
    }
    for (scheme, protocol) in [("ssh://", Protocol::Ssh), ("https://", Protocol::Https), ("http://", Protocol::Https)] {
        let Some(rest) = url.strip_prefix(scheme) else { continue };
        let (authority, path) = rest.split_once('/')?;
        if path.is_empty() || authority.contains(char::is_whitespace) {
            return None;
        }
        let host_port = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
        let (host, port) = split_port(host_port)?;
        return Some(Parsed { protocol, host, path, custom_port: port.is_some(), scp: false });
    }
    // `[user@]host:path`, the SCP form.
    let user_end = url.find('@').filter(|&at| at > 0 && !url[..at].contains(|c: char| c == '/' || c.is_whitespace()));
    let rest = user_end.map_or(url, |at| &url[at + 1..]);
    let (host, path) = if rest.starts_with('[') {
        let end = rest.find(']')?;
        (&rest[..=end], rest[end + 1..].strip_prefix(':')?)
    } else {
        let (host, path) = rest.split_once(':')?;
        if !host.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_')) {
            return None;
        }
        (host, path)
    };
    if host.is_empty() || path.is_empty() || path.starts_with("//") {
        return None;
    }
    Some(Parsed { protocol: Protocol::Ssh, host, path, custom_port: false, scp: true })
}

/// `host[:port]` or `[v6][:port]`; None when the port is not a number.
fn split_port(host_port: &str) -> Option<(&str, Option<&str>)> {
    let (host, port) = if host_port.starts_with('[') {
        let end = host_port.find(']')?;
        let rest = &host_port[end + 1..];
        (&host_port[..=end], if rest.is_empty() { None } else { Some(rest.strip_prefix(':')?) })
    } else {
        match host_port.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (host_port, None),
        }
    };
    if host.is_empty() || host.contains('@') || port.is_some_and(|port| port.is_empty() || !port.bytes().all(|byte| byte.is_ascii_digit())) {
        return None;
    }
    Some((host, port))
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use super::super::run::fixture_git;
    use super::*;

    /// The store's folder of a test, where its ledger goes.
    #[cfg(unix)]
    fn store(temp: &Path) -> PathBuf {
        let root = temp.join("app");
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    #[cfg(unix)]
    fn start(remote_url: &str, destination: &Path, git: &Tool, root: &Path) -> Result<String, String> {
        let snapshot = claim(Request { remote_url: remote_url.into(), destination: destination.to_path_buf(), repository: None }, git.clone(), root)?;
        launch(&snapshot.path);
        Ok(snapshot.path)
    }

    #[cfg(unix)]
    fn wait_for_stage(path: &str, stage: Stage) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while snapshot(path).is_some_and(|snapshot| snapshot.stage != stage) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(snapshot(path).map(|snapshot| snapshot.stage), Some(stage));
    }

    /// What quitting does to a clone: git goes with the app and so does the table; only the ledger stays.
    #[cfg(unix)]
    fn restart(root: &Path, path: &str) {
        if let Some(child) = jobs().remove(path).and_then(|job| job.child) {
            let mut child = child.lock().unwrap();
            let _ = child.kill();
            let _ = child.wait();
        }
        RESTORED.lock().unwrap().remove(&root.join(LEDGER));
    }

    #[cfg(unix)]
    fn is_empty(folder: &Path) -> bool {
        folder.is_dir() && std::fs::read_dir(folder).unwrap().next().is_none()
    }

    #[cfg(unix)]
    fn fake_git(temp: &Path) -> Tool {
        use std::os::unix::fs::PermissionsExt;
        let script = temp.join("fake-git");
        std::fs::write(
            &script,
            r#"#!/bin/sh
if [ "$1" != clone ]; then exec git "$@"; fi
url="$4"
case "$url" in
  *slow*)
    mkdir -p "$5/.git"
    printf 'Cloning into %s...\n' "$5" >&2
    printf 'remote: Counting objects:  50%% (5/10)\r' >&2
    printf 'Receiving objects:  10%% (1/10), 1.00 KiB | 1.00 KiB/s\r' >&2
    exec sleep 30;;
  git@*|ssh://*)
    echo "git@github.com: Permission denied (publickey)." >&2
    echo "fatal: Could not read from remote repository." >&2
    exit 128;;
  https://*)
    echo "fatal: Authentication failed for 'https://user:secret@github.com/octo/demo.git/?token=abc'" >&2
    exit 128;;
esac
exit 1
"#,
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        // Everything but `clone` is the real git, on the fixture's own config.
        Tool { program: script.into_os_string(), ..fixture_git(temp, "") }
    }

    #[cfg(unix)]
    #[test]
    fn a_clone_cut_short_by_a_restart_stays_blocked() {
        let temp = tempfile::tempdir().unwrap();
        let root = store(temp.path());
        let git = fake_git(temp.path());
        let destination = temp.path().join("slow-restart");
        let path = start("https://user:secret@example.invalid/slow.git?token=abc", &destination, &git, &root).unwrap();
        wait_for_stage(&path, Stage::Receiving);
        let ledger = std::fs::read_to_string(root.join(LEDGER)).unwrap();
        assert!(ledger.contains(&path) && !ledger.contains("secret") && !ledger.contains("token"), "the ledger never holds a login: {ledger}");
        restart(&root, &path);
        assert!(snapshot(&path).is_none());
        restore_with(&root, &git);
        let restored = snapshot(&path).expect("the restart brings the clone back");
        assert_eq!((restored.phase, restored.error.as_deref()), (Phase::Failed, Some(INTERRUPTED)));
        assert_eq!(restored.remote_url, "https://example.invalid/slow.git");
        assert_eq!(clone_block_reason(&root, &path), Some(NOT_CLONED));
        assert!(destination.join(".git").is_dir(), "the partial clone waits for a retry or a discard");
        // A second read of the same store changes nothing.
        restore_with(&root, &git);
        assert_eq!(snapshot(&path).map(|snapshot| snapshot.started_at), Some(restored.started_at));
        // The retry empties the partial `.git` and clones again, with no login, which the ledger never kept.
        assert_eq!(retry(&path).unwrap().phase, Phase::Running);
        wait_for_stage(&path, Stage::Receiving);
        assert_eq!(clone_block_reason(&root, &path), Some(STILL_CLONING));
        discard(&path).unwrap();
        assert!(snapshot(&path).is_none() && is_empty(&destination));
        assert!(!root.join(LEDGER).exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_restart_drops_clones_that_finished_or_lost_their_folder() {
        let temp = tempfile::tempdir().unwrap();
        let root = store(temp.path());
        let git = fixture_git(temp.path(), "");
        let finished = temp.path().join("finished");
        std::fs::create_dir_all(finished.join(".git")).unwrap();
        std::fs::write(finished.join(".git/index"), "").unwrap();
        let replaced = temp.path().join("replaced");
        let interrupted = temp.path().join("interrupted");
        for folder in [&replaced, &interrupted] {
            std::fs::create_dir(folder).unwrap();
        }
        let gone = temp.path().join("gone");
        let key = |path: &Path| super::super::paths::display(path);
        let record = |path: &Path, folder: Option<FolderId>| Record {
            path: key(path),
            remote_url: "https://example.invalid/octo/demo.git".into(),
            repository: Some("octo/demo".into()),
            started_at: 1,
            created: true,
            folder,
        };
        let another = folder_id(&replaced).map(|folder| FolderId { ino: u64::MAX, ..folder });
        let ledger = Ledger { clones: vec![record(&finished, folder_id(&finished)), record(&replaced, another), record(&interrupted, folder_id(&interrupted)), record(&gone, None)] };
        ade_core::store::write_json(&root.join(LEDGER), &serde_json::to_value(&ledger).unwrap()).unwrap();
        restore_with(&root, &git);
        assert_eq!(clone_block_reason(&root, &key(&finished)), None, "a checkout that finished after the quit is the user's");
        assert_eq!(clone_block_reason(&root, &key(&replaced)), None, "another folder at the path is not the clone's");
        assert_eq!(clone_block_reason(&root, &key(&interrupted)), Some(NOT_CLONED));
        assert_eq!(clone_block_reason(&root, &key(&gone)), Some(NOT_CLONED), "a missing folder stays blocked; a retry makes it");
        let kept: Ledger = ade_core::store::read_json(&root.join(LEDGER)).unwrap().unwrap();
        assert_eq!(kept.clones.iter().map(|record| record.path.clone()).collect::<Vec<_>>(), vec![key(&gone), key(&interrupted)]);
        assert!(finished.join(".git/index").is_file() && replaced.is_dir());
        discard(&key(&interrupted)).unwrap();
        discard(&key(&gone)).unwrap();
        assert!(is_empty(&interrupted) && is_empty(&gone), "discarding keeps the project's folder, made again if missing");
        assert!(!root.join(LEDGER).exists());
    }

    #[cfg(unix)]
    #[test]
    fn discarding_leaves_files_the_clone_did_not_write() {
        let temp = tempfile::tempdir().unwrap();
        let root = store(temp.path());
        let git = fake_git(temp.path());
        // A file of someone else's beside the partial `.git`: nothing goes, and the project stays blocked.
        let destination = temp.path().join("slow-foreign");
        let path = start("https://example.invalid/slow.git", &destination, &git, &root).unwrap();
        wait_for_stage(&path, Stage::Receiving);
        std::fs::write(destination.join("notes.txt"), "mine\n").unwrap();
        assert_eq!(cancel(&path).unwrap().phase, Phase::Cancelled);
        assert_eq!(std::fs::read_to_string(destination.join("notes.txt")).unwrap(), "mine\n");
        assert!(destination.join(".git").is_dir());
        assert_eq!(retry(&path).unwrap_err(), NOT_FROM_CLONE);
        assert_eq!(discard(&path).unwrap_err(), NOT_FROM_CLONE);
        assert_eq!(clone_block_reason(&root, &path), Some(NOT_CLONED));
        std::fs::remove_file(destination.join("notes.txt")).unwrap();
        discard(&path).unwrap();
        assert!(is_empty(&destination) && clone_block_reason(&root, &path).is_none());
        // A `.git` whose origin is another repository is not the clone's.
        let other = temp.path().join("slow-other");
        let path = start("https://example.invalid/slow.git", &other, &git, &root).unwrap();
        wait_for_stage(&path, Stage::Receiving);
        std::fs::write(other.join(".git/config"), "[remote \"origin\"]\n\turl = https://example.invalid/someone-else.git\n").unwrap();
        cancel(&path).unwrap();
        assert_eq!(discard(&path).unwrap_err(), OTHER_REPOSITORY);
        assert!(other.join(".git/config").is_file());
        std::fs::write(other.join(".git/config"), "[remote \"origin\"]\n\turl = https://example.invalid/slow.git\n").unwrap();
        discard(&path).unwrap();
        assert!(is_empty(&other));
        // Another folder put at the path keeps everything.
        let swapped = temp.path().join("slow-swapped");
        let path = start("https://example.invalid/slow.git", &swapped, &git, &root).unwrap();
        wait_for_stage(&path, Stage::Receiving);
        cancel(&path).unwrap();
        std::fs::create_dir(swapped.join(".git")).unwrap();
        if let Some(job) = jobs().get_mut(&path) {
            job.folder = job.folder.map(|folder| FolderId { ino: u64::MAX, ..folder });
        }
        assert_eq!(discard(&path).unwrap_err(), REPLACED);
        assert!(swapped.join(".git").is_dir());
        jobs().remove(&path);
    }

    #[test]
    fn logins_and_queries_never_reach_the_user() {
        assert_eq!(redact("fatal: unable to access 'https://user:pw@github.com/x/': 403"), "fatal: unable to access 'https://github.com/x/': 403");
        assert_eq!(redact("see https://a@b@host.example/x?token=1 now"), "see https://host.example/x now");
        assert_eq!(redact("'https://h/x?a='b' c' rest"), "'https://h/x' rest");
        assert_eq!(redact("git+ssh://me@h/x and 1.https://t@h"), "git+ssh://h/x and 1.https://h");
        assert_eq!(redact("no url :// here"), "no url :// here");
        assert_eq!(redact_remote_url("https://user:pw@github.com/octo/demo.git?token=x#frag"), "https://github.com/octo/demo.git#frag");
        assert_eq!(redact_remote_url("git@github.com:octo/demo.git"), "git@github.com:octo/demo.git");
        assert_eq!(git_url("https://host?x=@y"), "https://host/?x=@y");
        assert_eq!(git_url("https://host/a?b"), "https://host/a?b");
    }
}
