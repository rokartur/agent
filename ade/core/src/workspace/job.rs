//! A worktree creation as a job. The steps and the setup script's lines stream out as events, the script's whole output
//! lands in a log file, a failure says which stage failed and with what exit code, a cancellation kills the script's
//! process group, and a creation that stops half-way takes its own worktree away again, unless that would lose a
//! file nobody has seen.
//!
//! The same module reads the approvals of the scripts a repository runs, and runs the `runOnSettle` actions.

use std::fs::File;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::plan::Action;
use super::*;

/// The log of one job stops growing here: a script that prints for minutes must not fill the disk.
pub const LOG_LIMIT: u64 = 1 << 20;
/// Logs kept in the logs folder; the oldest go first.
pub const LOGS_KEPT: usize = 50;
/// Where a job's log lives under ADE's root.
pub const LOG_DIR: &str = "worktree-logs";

/// A cancellation and a time limit for one job.
#[derive(Clone, Debug, Default)]
pub struct Control {
    cancelled: Arc<AtomicBool>,
    limit: Option<Duration>,
    review_only: bool,
    skip_automatic_setup: bool,
    skip_setup: bool,
    skip_hooks: bool,
}

impl Control {
    pub(super) fn layout_allowed(&self) -> bool {
        !self.review_only && !self.skip_automatic_setup && !self.is_cancelled()
    }
    pub(super) fn cancellation(&self) -> &AtomicBool {
        &self.cancelled
    }

    /// A pull request may contain untrusted code. Keep cancellation, never inherit setup or shared files.
    pub fn for_review(&self) -> Self {
        Self { review_only: true, ..self.clone() }
    }

    /// Restrict only T3 automatic actions. ADE's separately confirmed setup stays available.
    pub fn without_automatic_setup(&self) -> Self {
        Self { skip_automatic_setup: true, ..self.clone() }
    }

    /// No setup script of any kind. Without `hooks` the repository's git hooks do not run either.
    pub fn without_setup(&self, hooks: bool) -> Self {
        Self { skip_automatic_setup: !hooks, skip_setup: true, skip_hooks: !hooks, ..self.clone() }
    }

    /// The script is stopped after `limit` instead of the default quarter hour.
    pub fn with_limit(limit: Duration) -> Control {
        Control { limit: Some(limit), ..Control::default() }
    }

    /// Stops the job: a running script's process group is killed, and what the job made is taken away if that loses
    /// nothing. Safe to call again and after the job ended.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    fn limit(&self) -> Duration {
        self.limit.unwrap_or(LOCAL_LIMIT)
    }
}

/// A job's output, kept in a file that only its user reads. The file appears with the first line, so a job that says
/// nothing leaves none.
pub struct Log {
    target: Option<PathBuf>,
    file: Option<File>,
    written: u64,
    limit: u64,
    full: bool,
}

impl Log {
    /// No file: the jobs of `create` keep only the tail an error carries.
    pub fn none() -> Log {
        Log { target: None, file: None, written: 0, limit: LOG_LIMIT, full: false }
    }

    /// `<dir>/<name>.log`, appended to when it exists: a retry of a job continues its log.
    pub fn in_dir(dir: &Path, name: &str) -> Log {
        Log::limited(dir, name, LOG_LIMIT)
    }

    pub fn limited(dir: &Path, name: &str, limit: u64) -> Log {
        let safe: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
        Log { target: Some(dir.join(format!("{safe}.log"))), file: None, written: 0, limit, full: false }
    }

    /// The file, once it exists.
    pub fn path(&self) -> Option<&Path> {
        self.target.as_deref().filter(|path| path.exists())
    }

    pub fn line(&mut self, text: &str) {
        let Some(target) = &self.target else { return };
        if self.full {
            return;
        }
        if self.file.is_none() {
            let opened = target.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| {
                let mut options = std::fs::OpenOptions::new();
                options.create(true).append(true);
                #[cfg(unix)]
                std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
                options.open(target)
            });
            match opened {
                Ok(file) => self.file = Some(file),
                // A log that cannot be written must not stop the job: the output still streams.
                Err(_) => {
                    self.full = true;
                    return;
                }
            }
        }
        let bytes = text.len() as u64 + 1;
        let file = self.file.as_mut().expect("opened above");
        if self.written + bytes > self.limit {
            let _ = writeln!(file, "… the log stops here at {} bytes; the job goes on.", self.limit);
            self.full = true;
            return;
        }
        if writeln!(file, "{text}").is_err() {
            self.full = true;
        }
        self.written += bytes;
    }
}

/// Deletes the oldest `.log` files in `dir` past `keep`.
pub fn prune_logs(dir: &Path, keep: usize) {
    let mut logs: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|extension| extension == "log"))
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .collect();
    logs.sort();
    let excess = logs.len().saturating_sub(keep);
    for (_, path) in logs.into_iter().take(excess) {
        let _ = std::fs::remove_file(path);
    }
}

/// Where in the creation something happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// agent.json, the branch name, the start ref, the approvals: nothing exists yet.
    Validate,
    Fetch,
    Worktree,
    Link,
    Copy,
    Submodules,
    Setup,
    Cleanup,
}

/// Why a stage failed, with what the user needs to read it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Failure {
    pub stage: Stage,
    pub message: String,
    /// The script's exit code.
    pub exit_code: Option<i32>,
    /// The signal that ended it, on Unix.
    pub signal: Option<i32>,
    pub timed_out: bool,
    pub cancelled: bool,
    /// The last lines the script printed.
    pub tail: Vec<String>,
    /// The log file with all of its output.
    pub log: Option<String>,
}

impl Failure {
    fn new(stage: Stage, message: String) -> Failure {
        Failure { stage, message, exit_code: None, signal: None, timed_out: false, cancelled: false, tail: Vec::new(), log: None }
    }
}

/// The worktree a job made, as the window gets it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct WorktreeInfo {
    pub repo: String,
    pub path: String,
    pub branch: String,
    pub base: String,
    pub start_from: String,
}

impl From<&Worktree> for WorktreeInfo {
    fn from(worktree: &Worktree) -> WorktreeInfo {
        WorktreeInfo {
            repo: worktree.repo.to_string_lossy().into_owned(),
            path: worktree.path.to_string_lossy().into_owned(),
            branch: worktree.branch.clone(),
            base: worktree.base.clone(),
            start_from: worktree.start_from.clone(),
        }
    }
}

/// A job that was cancelled, and what became of what it had made.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Cancelled {
    /// The new worktree and branch were removed.
    pub rolled_back: bool,
    /// The worktree that stays, when it holds something the job's script made that nobody has seen.
    pub kept_at: Option<String>,
    /// One sentence for the user: what stays and how to continue.
    pub note: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Stop {
    Failed(Failure),
    Cancelled(Cancelled),
}

/// What a job reports while it runs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename = "WorktreeEvent")] // its name in bindings.ts: `Event`, `Layout` and `Kind` exist there already
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event {
    Step {
        text: String,
    },
    /// A line of the setup script, stdout and stderr in order.
    Output {
        line: String,
    },
    /// Something failed that does not stop the job: an offline fetch, a submodule.
    Warning {
        stage: Stage,
        text: String,
    },
    /// The worktree exists and the setup script has not run: the agent may start now when `wait_for_setup` is off.
    Ready {
        worktree: WorktreeInfo,
        wait_for_setup: bool,
    },
    /// The setup script failed; the worktree stays.
    SetupFailed {
        failure: Failure,
    },
    /// The last event of a job, exactly once.
    Done {
        outcome: Outcome,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Outcome {
    Created {
        worktree: WorktreeInfo,
        setup_failure: Option<Failure>,
        log: Option<String>,
    },
    /// A layout over several repositories; each repository's setup failure is in it.
    Layout {
        layout: super::layout::Layout,
        log: Option<String>,
    },
    Failed {
        failure: Failure,
    },
    Cancelled {
        cancelled: Cancelled,
        log: Option<String>,
    },
}

/// A creation that went through; the setup script's failure rides along.
#[derive(Debug)]
pub struct Created {
    pub worktree: Worktree,
    pub setup_failure: Option<Failure>,
}

fn failed(stage: Stage, message: String) -> Stop {
    Stop::Failed(Failure::new(stage, message))
}

fn nothing_made() -> Stop {
    Stop::Cancelled(Cancelled { rolled_back: false, kept_at: None, note: "Cancelled before anything was created. Nothing was changed.".into() })
}

/// Removes the worktree and branch this job made. With `check`, only when nothing in it is unseen work: uncommitted
/// files or commits, which the setup script may have written. Err says what stays.
pub(super) fn undo(worktree: &Worktree, cleanup: Option<&str>, check: bool) -> Result<(), String> {
    if worktree.path.symlink_metadata().is_ok() {
        if check {
            let risk = at_risk(worktree)?;
            if !risk.is_empty() {
                return Err(format!("{} keeps {} change(s) the script made: {}", worktree.path.display(), risk.len(), risk.iter().take(3).cloned().collect::<Vec<_>>().join(", ")));
            }
        }
        if let Some(cleanup) = cleanup.filter(|script| !script.is_empty()) {
            let _ = run_script(cleanup, &worktree.repo, &worktree.path, &mut |_| {});
        }
        let _writing = writing();
        git(&worktree.repo, &["worktree", "remove", "--force", &worktree.path.to_string_lossy()])?;
    }
    let _writing = writing();
    let _ = git(&worktree.repo, &["worktree", "prune"]);
    // The branch only while it is where this job put it: a commit on it is somebody's work.
    let tip = git(&worktree.repo, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{}", worktree.branch)]);
    match tip {
        Ok(tip) if tip == worktree.base => git(&worktree.repo, &["branch", "-D", &worktree.branch]).map(drop),
        Ok(_) => Err(format!("The branch {} has commits of its own and stays.", worktree.branch)),
        Err(_) => Ok(()),
    }
}

/// How a script ended.
struct Ended {
    failure: Option<Failure>,
}

fn run_setup_script(script: &str, repo: &Path, path: &Path, control: &Control, log: &mut Log, emit: &mut dyn FnMut(Event), stage: Stage) -> Ended {
    let mut command = Command::new("sh");
    command.args(["-c", script]).current_dir(path).env("ADE_REPO", repo).env_remove("GIT_DIR").env_remove("GIT_WORK_TREE").env_remove("GIT_INDEX_FILE");
    let script = crate::log::redact(script);
    log.line(&format!("$ {script}"));
    let limit = control.limit();
    let result = run_streaming_with(command, limit, Some(&control.cancelled), &mut |line| {
        log.line(line);
        emit(Event::Output { line: line.to_string() });
    });
    let streamed = match result {
        Ok(streamed) => streamed,
        Err(error) => {
            log.line(&error);
            return Ended { failure: Some(Failure::new(stage, format!("`{script}`: {error}"))) };
        }
    };
    let code = streamed.status.code();
    #[cfg(unix)]
    let signal = std::os::unix::process::ExitStatusExt::signal(&streamed.status);
    #[cfg(not(unix))]
    let signal: Option<i32> = None;
    if streamed.cancelled {
        log.line("cancelled");
    } else if streamed.timed_out {
        log.line(&format!("timed out after {} s", limit.as_secs()));
    } else {
        log.line(&match (code, signal) {
            (Some(code), _) => format!("exit code {code}"),
            (None, Some(signal)) => format!("killed by signal {signal}"),
            (None, None) => "ended".into(),
        });
    }
    if streamed.status.success() && !streamed.cancelled && !streamed.timed_out {
        return Ended { failure: None };
    }
    let message = if streamed.cancelled {
        format!("`{script}` was cancelled.")
    } else if streamed.timed_out {
        format!("`{script}`: {} ran past {} s and was stopped", streamed.program, limit.as_secs())
    } else {
        format!("`{script}` failed ({}):\n{}", streamed.status, streamed.tail.join("\n"))
    };
    Ended { failure: Some(Failure { stage, message, exit_code: code, signal, timed_out: streamed.timed_out, cancelled: streamed.cancelled, tail: streamed.tail, log: None }) }
}

/// Read both files from the exact commit being checked out, never from the user's working tree.
pub(super) fn sparse_patterns(repo: &Path, base: &str) -> Result<Option<Vec<u8>>, String> {
    let config = git_raw(repo, &["cat-file", "blob", &format!("{base}:t3.json")])?;
    if !config.status.success() {
        return Ok(None);
    }
    let Ok(config) = serde_json::from_slice::<Value>(&config.stdout) else { return Ok(None) };
    let Some(file) = config["worktreeSparsePatternsPath"].as_str() else { return Ok(None) };
    let key = file.trim_start_matches("./");
    if key.is_empty() || key.starts_with('/') || key.split('/').any(|part| part == "..") {
        return Err("worktreeSparsePatternsPath must name a file inside the repository.".into());
    }
    let patterns = git_raw(repo, &["cat-file", "blob", &format!("{base}:{key}")])?;
    if !patterns.status.success() {
        return Err(format!("t3.json names the sparse-checkout pattern file {file}, which is not a file in {base}."));
    }
    Ok(Some(patterns.stdout))
}

fn apply_patterns(path: &Path, patterns: &[u8]) -> Result<(), String> {
    let output = super::run(git_command(path, &["sparse-checkout", "set", "--no-cone", "--stdin"]), Some(patterns), LOCAL_LIMIT)?;
    if !output.status.success() {
        return Err(format!("Sparse checkout requires Git 2.35 or later. {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    Ok(())
}

/// The creation of `creation`, stage by stage: `emit` hears each, `log` keeps the script's output, `control` stops it.
/// Mechanic 21 as `create` has it, with a rollback: a failure after `worktree add`, and a cancellation, remove the
/// worktree and branch this call made. A rollback that would lose work (the script wrote files) keeps them and says so.
pub fn run(creation: &Creation, root: &Path, layers: &Layers, consent: Option<&str>, control: &Control, log: &mut Log, emit: &mut dyn FnMut(Event)) -> Result<Created, Stop> {
    let Creation { repo, path, name, start_from, branch } = creation;
    let hooks: &[&str] = if control.skip_hooks { &["-c", "core.hooksPath=/dev/null"] } else { &[] };
    let git = |dir: &Path, args: &[&str]| super::git(dir, &[hooks, args].concat());
    let project = ProjectFile::read(repo, layers).map_err(|error| failed(Stage::Validate, error))?;
    let branch = branch.clone().unwrap_or_else(|| format!("{}{name}", project.worktree.branch_prefix));
    if let Some(rule) = plan::branch_rule(&branch) {
        return Err(failed(Stage::Validate, rule));
    }
    // `worktree add` takes an empty directory: a second session must never land in a first one's worktree.
    let unused = || match path.symlink_metadata() {
        Ok(_) => Err(failed(Stage::Validate, format!("{} already exists; Agent does not share a worktree between threads.", path.display()))),
        Err(_) => Ok(()),
    };
    let early = ahead::claim(repo, path);
    if early.is_none() {
        unused()?;
    }
    if git(repo, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{branch}")]).is_ok() {
        return Err(failed(Stage::Validate, format!("The branch {branch} already exists; Agent does not share a branch between threads.")));
    }
    let setup = &project.scripts.setup;
    // Before `worktree add`: a broken approvals file must not leave a half-made worktree.
    let restricted = control.skip_automatic_setup && project.automatic_setup;
    if restricted && !control.skip_setup {
        emit(Event::Warning { stage: Stage::Setup, text: "Skipped automatic project setup because this thread does not have Full access.".into() });
    }
    let run_setup = !restricted && !control.skip_setup && !control.review_only && will_run(root, repo, setup, consent).map_err(|error| failed(Stage::Validate, error))?;
    if !run_setup && !setup.is_empty() && consent.is_some_and(|seen| seen != setup) {
        emit(Event::Warning { stage: Stage::Setup, text: "The setup script changed after you approved it, so it does not run. Approve the new text to run it.".into() });
    }
    if control.is_cancelled() {
        return Err(nothing_made());
    }
    if let Some((remote, name)) = remote_branch(repo, start_from).map_err(|error| failed(Stage::Validate, error))? {
        emit(Event::Step { text: format!("Fetching {start_from}") });
        // Offline, the local copy of the remote branch still works as a start point.
        if let Err(error) = git_within(repo, &[hooks, &["fetch", "--end-of-options", remote, name]].concat(), NETWORK_LIMIT) {
            emit(Event::Warning { stage: Stage::Fetch, text: error });
        }
    }
    let base = git(repo, &["rev-parse", "--verify", "--end-of-options", &format!("{start_from}^{{commit}}")]).map_err(|error| failed(Stage::Validate, error))?;
    let patterns = if control.review_only || !project.worktree.sparse.is_empty() { None } else { sparse_patterns(repo, &base).map_err(|error| failed(Stage::Validate, error))? };
    emit(Event::Step { text: format!("Creating {branch}") });
    let worktree = Worktree { repo: repo.to_path_buf(), path: path.to_path_buf(), branch: branch.clone(), base: base.clone(), start_from: start_from.to_string() };
    let custom_layout = if control.review_only { None } else { custom::checked(root, repo, layers, custom::CREATE).map_err(|why| failed(Stage::Validate, why))? };
    let ordinary = !control.review_only && project.worktree.sparse.is_empty() && patterns.is_none() && custom_layout.is_none();
    let early = early.filter(|early| ordinary && early.is_at(&base));
    if early.is_none() {
        unused()?;
    }
    if let Some(text) = custom_layout.as_deref() {
        if control.skip_automatic_setup {
            return Err(failed(Stage::Validate, "Project layout commands require Full access.".into()));
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| failed(Stage::Worktree, err.to_string()))?;
        }
        let result = custom::execute(text, repo, path, &branch, start_from, ".", Some(&control.cancelled));
        if let Err(why) = custom::validate(&worktree) {
            return Err(failed(Stage::Worktree, format!("{} {why} Nothing unverified was deleted.", result.err().unwrap_or_default())));
        }
        if let Err(why) = result {
            return Err(failed(
                Stage::Worktree,
                match undo(&worktree, None, true) {
                    Ok(()) => why,
                    Err(note) => format!("{why} {note}"),
                },
            ));
        }
    }
    let made: Result<(), (Stage, String)> = (|| {
        // Two sessions made at once (shift-click on models) fail on git's config lock without this.
        let _writing = writing();
        let target = path.to_string_lossy();
        let sparse = &project.worktree.sparse;
        if custom_layout.is_some() { /* The project already created and checked out this worktree. */
        } else if let Some(early) = early {
            early.take(&branch, hooks).map_err(|error| (Stage::Worktree, error))?;
        } else if sparse.is_empty() && patterns.is_none() {
            #[cfg(target_os = "macos")]
            let cloned = !control.review_only && !control.skip_hooks && fast::allowed(root, layers) && fast::add(root, &worktree).map_err(|error| (Stage::Worktree, error))?;
            #[cfg(not(target_os = "macos"))]
            let cloned = false;
            if cloned {
                emit(Event::Step { text: "Created worktree from an APFS copy-on-write checkout".into() });
            } else {
                git(repo, &["worktree", "add", "-b", &branch, &target, &base]).map_err(|error| (Stage::Worktree, error))?;
            }
        } else {
            git(repo, &["worktree", "add", "--no-checkout", "-b", &branch, &target, &base]).map_err(|error| (Stage::Worktree, error))?;
            if let Some(patterns) = &patterns {
                apply_patterns(path, patterns).map_err(|error| (Stage::Worktree, error))?;
            } else {
                let mut set = vec!["sparse-checkout", "set", "--cone", "--end-of-options"];
                set.extend(sparse.iter().map(String::as_str));
                git(path, &set).map_err(|error| (Stage::Worktree, error))?;
            }
            // `set` checks out nothing in a worktree added without its files.
            git(path, &["read-tree", "-mu", "HEAD"]).map_err(|error| (Stage::Worktree, error))?;
        }
        git(repo, &["config", &format!("branch.{branch}.{BASE_KEY}"), &base]).map_err(|error| (Stage::Worktree, error))?;
        git(repo, &["config", &format!("branch.{branch}.{START_KEY}"), start_from]).map_err(|error| (Stage::Worktree, error))?;
        if control.review_only {
            return Ok(());
        }
        share(repo, path, &project.worktree.shared).map_err(|error| (Stage::Link, error))
    })()
    .and_then(|()| if control.review_only { Ok(()) } else { copy_included(repo, path).map_err(|error| (Stage::Copy, error)) });
    if let Err((stage, message)) = made {
        // Only this job has touched the folder so far: nothing in it is anybody's work.
        return Err(failed(
            stage,
            match undo(&worktree, None, custom_layout.is_some()) {
                Ok(()) => format!("{message}\nThe worktree and branch were removed; nothing is left behind. Fix the cause and try again."),
                Err(why) => format!("{message}\nThe worktree could not be removed ({why}); it stays at {}.", path.display()),
            },
        ));
    }
    if control.is_cancelled() {
        return Err(Stop::Cancelled(match undo(&worktree, None, custom_layout.is_some()) {
            Ok(()) => Cancelled { rolled_back: true, kept_at: None, note: "Cancelled. The new worktree and branch were removed.".into() },
            Err(why) => Cancelled { rolled_back: false, kept_at: Some(path.to_string_lossy().into_owned()), note: format!("Cancelled, but the worktree stays: {why}") },
        }));
    }
    let submodules = match project.worktree.submodules {
        Submodules::None => None,
        Submodules::Init => Some(&["submodule", "update", "--init"][..]),
        Submodules::Recursive => Some(&["submodule", "update", "--init", "--recursive"][..]),
    };
    if let Some(update) = submodules.filter(|_| !control.review_only && path.join(".gitmodules").is_file()) {
        emit(Event::Step { text: "Checking out the submodules".into() });
        // The worktree stays usable without them, as after an offline fetch.
        if let Err(error) = git(path, update) {
            emit(Event::Warning { stage: Stage::Submodules, text: format!("{error}\nThe worktree works without them; run `git submodule update --init` in it to retry.") });
        }
    }
    emit(Event::Ready { worktree: WorktreeInfo::from(&worktree), wait_for_setup: !project.setup_in_background });
    let mut setup_failure = None;
    if run_setup {
        emit(Event::Step { text: "Running the setup script".into() });
        let ended = run_setup_script(setup, repo, path, control, log, emit, Stage::Setup);
        if let Some(mut failure) = ended.failure {
            failure.log = log.path().map(|path| path.to_string_lossy().into_owned());
            if failure.cancelled {
                // The cleanup script undoes what the setup did, when the user approved it.
                let cleanup = will_run(root, repo, &project.scripts.cleanup, None).ok().filter(|run| *run).map(|_| project.scripts.cleanup.as_str());
                return Err(Stop::Cancelled(match undo(&worktree, cleanup, true) {
                    Ok(()) => Cancelled { rolled_back: true, kept_at: None, note: "Cancelled. The script was stopped and the new worktree and branch were removed.".into() },
                    Err(why) => Cancelled { rolled_back: false, kept_at: Some(path.to_string_lossy().into_owned()), note: format!("Cancelled and the script was stopped. The worktree stays: {why}") },
                }));
            }
            // The worktree stays and the agent still starts: the user can fix what the script left undone.
            emit(Event::SetupFailed { failure: failure.clone() });
            setup_failure = Some(failure);
        }
    } else if control.review_only {
        emit(Event::Step { text: "Isolated checkout: skipped setup, shared files, local copies and submodules.".into() });
    } else if control.skip_setup && !setup.is_empty() {
        emit(Event::Step { text: "Skipped the setup script.".into() });
    } else if !setup.is_empty() {
        emit(Event::Step { text: "Skipped the setup script: it is not approved.".into() });
    }
    Ok(Created { worktree, setup_failure })
}

/// A started job: its events, its control and where its log will be.
pub struct Handle {
    pub job: String,
    pub events: async_channel::Receiver<Event>,
    pub control: Control,
    pub log: PathBuf,
}

/// Where the log of job `name` lives under `root`: `<root>/worktree-logs/<name>.log`, the name made safe as a file name.
pub fn log_path(root: &Path, name: &str) -> PathBuf {
    Log::in_dir(&root.join(LOG_DIR), name).target.expect("a log in a directory has a path")
}

/// The outcome a stopped or finished creation reports; `log` is the log's file when it exists.
pub fn finish(result: Result<Created, Stop>, log: &Log) -> Outcome {
    let path = log.path().map(|path| path.to_string_lossy().into_owned());
    match result {
        Ok(created) => Outcome::Created { worktree: WorktreeInfo::from(&created.worktree), setup_failure: created.setup_failure, log: path },
        Err(Stop::Failed(mut failure)) => {
            failure.log = failure.log.or(path);
            Outcome::Failed { failure }
        }
        Err(Stop::Cancelled(cancelled)) => Outcome::Cancelled { cancelled, log: path },
    }
}

/// `run` on a thread of its own, with the log in `<root>/worktree-logs/<job>.log`. The events end with exactly one
/// `Done`, also when the thread panics.
pub fn start(job: &str, creation: Creation, root: PathBuf, layers: Layers, consent: Option<String>) -> Handle {
    start_with(job, creation, root, layers, consent, Control::default())
}

pub fn start_with(job: &str, creation: Creation, root: PathBuf, layers: Layers, consent: Option<String>, control: Control) -> Handle {
    let work_root = root.clone();
    spawn(job, root, control, move |control, log, emit| finish(run(&creation, &work_root, &layers, consent.as_deref(), control, log, emit), log))
}

/// Runs `work` on a thread of its own with a log and a control; its events, then one `Done` with what it returns, also
/// when it panics. `start_with` is this for one worktree; a layout over several repositories is another work.
pub fn spawn<F>(job: &str, root: PathBuf, control: Control, work: F) -> Handle
where
    F: FnOnce(&Control, &mut Log, &mut dyn FnMut(Event)) -> Outcome + Send + 'static,
{
    let (sender, events) = async_channel::unbounded();
    let dir = root.join(LOG_DIR);
    let mut log = Log::in_dir(&dir, job);
    let handle = Handle { job: job.to_string(), events, control: control.clone(), log: log.target.clone().expect("a log in a directory has a path") };
    std::thread::spawn(move || {
        let send = |event: Event| drop(sender.send_blocking(event));
        let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&control, &mut log, &mut |event| send(event))));
        let outcome =
            ran.unwrap_or_else(|_| Outcome::Failed { failure: Failure::new(Stage::Worktree, "The worktree job stopped unexpectedly. Check the app log; nothing was changed in your work.".into()) });
        send(Event::Done { outcome });
        prune_logs(&dir, LOGS_KEPT);
    });
    handle
}

/// One script of the repository and whether the user approved its exact text.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ScriptStatus {
    /// `setup`, `cleanup` or `settle`.
    pub kind: String,
    /// For `settle`, the action's name.
    pub name: String,
    pub script: String,
    pub file: String,
    pub hash: String,
    pub approved: bool,
}

/// The scripts `repo` would run on its own, with their approvals: setup, cleanup, and each `runOnSettle` action. The
/// text approved is the text shown; an edit makes it unapproved again.
pub fn approval_status(root: &Path, repo: &Path, layers: &Layers) -> Result<Vec<ScriptStatus>, String> {
    let project = ProjectFile::read(repo, layers)?;
    let mut statuses = Vec::new();
    let mut add = |kind: &str, name: &str, script: &str, file: &str| -> Result<(), String> {
        if script.is_empty() {
            return Ok(());
        }
        statuses.push(ScriptStatus { kind: kind.into(), name: name.into(), script: script.into(), file: file.into(), hash: script_hash(script)?, approved: approved(root, repo, script)? });
        Ok(())
    };
    add("setup", "Setup", &project.scripts.setup, project.setup_file)?;
    add("cleanup", "Cleanup", &project.scripts.cleanup, project.cleanup_file)?;
    add("format", "Format on save", &project.format, "agent.json")?;
    for action in project.actions.iter().filter(|action| action.run_on_settle) {
        add("settle", &action.name, &action.command, &action.source)?;
    }
    for (kind, name) in [(custom::CREATE, "Create worktree layout"), (custom::REMOVE, "Remove worktree layout")] {
        if let Some(script) = custom::declared(repo, kind)? {
            let allowed = approved(root, repo, &custom::key(kind, &script))?;
            statuses.push(ScriptStatus { kind: kind.into(), name: name.into(), hash: script_hash(&script)?, file: "t3.json".into(), script, approved: allowed });
        }
    }
    Ok(statuses)
}

/// Approves `script` only when it is one of the scripts `repo` runs on its own right now: the window cannot approve a
/// text the repository does not hold, or one edited since the user saw it.
pub fn approve_current(root: &Path, repo: &Path, layers: &Layers, script: &str) -> Result<(), String> {
    if !approval_status(root, repo, layers)?.iter().any(|status| !status.kind.starts_with("worktreeLayout.") && status.script == script) {
        return Err("That script is not one this repository runs, or it changed since you saw it. Nothing was approved.".into());
    }
    approve(root, repo, script)
}

/// What happened to one `runOnSettle` action.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SettleResult {
    Ran {
        name: String,
    },
    Failed {
        name: String,
        failure: Failure,
    },
    /// The text is not approved: it did not run.
    NeedsApproval {
        name: String,
        script: String,
    },
    /// The folder is the main checkout: a settle script never runs there.
    SkippedMainCheckout {
        name: String,
    },
}

/// What settling a session did.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Settled {
    pub results: Vec<SettleResult>,
    /// The actions whose terminals and processes the window stops (`stopOnSettle`), by id.
    pub stop: Vec<String>,
}

/// Runs the approved `runOnSettle` actions of the project in the worktree `dir`, one after another; one that fails
/// does not stop the next. Never in the repository's own checkout.
pub fn run_settle(root: &Path, dir: &Path, layers: &Layers, control: &Control, log: &mut Log) -> Result<Settled, String> {
    let repo = repo_of(dir)?;
    let project = ProjectFile::read(&repo, layers)?;
    let top = git(dir, &["rev-parse", "--show-toplevel"])?;
    let main = same_dir(Path::new(&top), &repo);
    let mut settled = Settled { results: Vec::new(), stop: project.actions.iter().filter(|action| action.stop_on_settle).map(|action| action.id.clone()).collect() };
    for action in project.actions.iter().filter(|action: &&Action| action.run_on_settle) {
        let name = action.name.clone();
        if main {
            settled.results.push(SettleResult::SkippedMainCheckout { name });
        } else if !approved(root, &repo, &action.command)? {
            settled.results.push(SettleResult::NeedsApproval { name, script: action.command.clone() });
        } else {
            let ended = run_setup_script(&action.command, &repo, dir, control, log, &mut |_| {}, Stage::Setup);
            settled.results.push(match ended.failure {
                None => SettleResult::Ran { name },
                Some(mut failure) => {
                    failure.log = log.path().map(|path| path.to_string_lossy().into_owned());
                    SettleResult::Failed { name, failure }
                }
            });
        }
    }
    Ok(settled)
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use super::*;

    fn project(repo: &Path, json: Value) {
        std::fs::write(repo.join("agent.json"), json.to_string()).unwrap();
    }

    fn creation(repo: &Path, id: &str) -> Creation {
        Creation::new(repo, &repo.parent().unwrap().join(id), id, "main")
    }

    fn run_job(repo: &Path, id: &str, consent: Option<&str>, control: &Control) -> (Result<Created, Stop>, Vec<Event>, Log) {
        let mut log = Log::in_dir(&app_root(repo).join(LOG_DIR), id);
        let mut events = Vec::new();
        let result = run(&creation(repo, id), &app_root(repo), &Layers::default(), consent, control, &mut log, &mut |event| events.push(event));
        (result, events, log)
    }

    fn approve_setup(repo: &Path, script: &str) {
        project(repo, serde_json::json!({"scripts": {"setup": script}}));
        approve(&app_root(repo), repo, script).unwrap();
    }

    #[cfg(unix)]
    fn branches(repo: &Path) -> String {
        git(repo, &["branch", "--list"]).unwrap()
    }

    fn read_log(log: &Log) -> String {
        std::fs::read_to_string(log.path().expect("a log file")).unwrap()
    }

    #[test]
    #[cfg(unix)]
    fn a_restricted_job_runs_no_setup_and_no_hook_and_takes_the_branch_it_is_given() {
        use std::os::unix::fs::PermissionsExt as _;
        let repo = repo("wt-job-restricted");
        project(&repo, serde_json::json!({"scripts": {"setup": "touch setup.txt"}}));
        commit_all(&repo, "setup");
        approve(&app_root(&repo), &repo, "touch setup.txt").unwrap();
        let hook = repo.join(".git/hooks/post-checkout");
        std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
        std::fs::write(&hook, "#!/bin/sh\ntouch hook.txt\n").unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        let control = Control::default();
        for (id, control, setup, hooked) in [("s1", control.without_setup(false), false, false), ("s2", control.without_setup(true), false, true), ("s3", control.clone(), true, true)] {
            let branch = format!("feat/{id}");
            let creation = Creation { branch: Some(branch.clone()), ..creation(&repo, id) };
            let mut log = Log::in_dir(&app_root(&repo).join(LOG_DIR), id);
            let made = run(&creation, &app_root(&repo), &Layers::default(), None, &control, &mut log, &mut |_| {}).unwrap();
            assert_eq!(made.worktree.branch, branch);
            assert_eq!(git(&made.worktree.path, &["branch", "--show-current"]).unwrap(), branch);
            assert_eq!((made.worktree.path.join("setup.txt").exists(), made.worktree.path.join("hook.txt").exists()), (setup, hooked), "{id}");
        }
    }

    #[test]
    fn review_checkouts_never_inherit_setup_approval_or_local_files() {
        let repo = repo("wt-job-review");
        let setup = "echo ran > ran.txt";
        project(&repo, serde_json::json!({"scripts": {"setup": setup}, "worktree": {"shared": ["deps"]}}));
        std::fs::write(repo.join(".gitignore"), ".env\ndeps/\n").unwrap();
        std::fs::write(repo.join(".worktreeinclude"), ".env\n").unwrap();
        commit_all(&repo, "include");
        std::fs::write(repo.join(".env"), "LOCAL=1").unwrap();
        std::fs::create_dir(repo.join("deps")).unwrap();
        approve(&app_root(&repo), &repo, setup).unwrap();
        let control = Control::default();
        for (id, consent) in [("s1", None), ("s2", Some(setup))] {
            let (result, events, _) = run_job(&repo, id, consent, &control.for_review());
            assert!(result.unwrap().setup_failure.is_none());
            assert!(events.iter().any(|e| matches!(e, Event::Ready { .. })));
            let path = repo.parent().unwrap().join(id);
            for name in ["ran.txt", ".env", "deps"] {
                assert!(path.join(name).symlink_metadata().is_err(), "{name}");
            }
        }
        let (result, _, _) = run_job(&repo, "s3", None, &control);
        assert!(result.unwrap().setup_failure.is_none());
        let path = repo.parent().unwrap().join("s3");
        assert!(path.join("ran.txt").exists() && path.join(".env").exists());
    }

    #[test]
    fn setup_masks_secrets_before_the_log_events_and_failure_tail() {
        let repo = repo("wt-job-redact");
        let token = "ghp_abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNO";
        let key = "testKeyMaterial";
        approve_setup(&repo, &format!("echo {token}; echo '-----BEGIN PRIVATE KEY-----'; echo {key}; echo '-----END PRIVATE KEY-----'; echo kept; exit 17"));
        let (result, events, log) = run_job(&repo, "s1", None, &Control::default());
        let failure = result.unwrap().setup_failure.unwrap();
        assert_eq!(failure.exit_code, Some(17));
        for output in [read_log(&log), format!("{events:?}"), format!("{failure:?}")] {
            assert!(output.contains("kept"));
            assert!(!output.contains(token));
            assert!(!output.contains(key));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_cancelled_script_that_wrote_a_file_keeps_the_worktree_and_says_where() {
        let repo = repo("wt-job-cancel-keeps");
        approve_setup(&repo, "echo mine > made-by-script.txt; sleep 30");
        let control = Control::default();
        let canceller = control.clone();
        let (result, _, _) = std::thread::scope(|scope| {
            let handle = scope.spawn(|| run_job(&repo, "s1", None, &control));
            wait_for("the file", || repo.parent().unwrap().join("s1/made-by-script.txt").exists());
            canceller.cancel();
            handle.join().unwrap()
        });
        let Err(Stop::Cancelled(cancelled)) = result else { panic!("not cancelled") };
        let path = repo.parent().unwrap().join("s1");
        assert!(!cancelled.rolled_back, "{cancelled:?}");
        assert_eq!(cancelled.kept_at.as_deref(), Some(path.to_str().unwrap()));
        assert!(cancelled.note.contains("made-by-script.txt"), "{}", cancelled.note);
        assert!(path.join("made-by-script.txt").exists() && branches(&repo).contains("ade/s1"));
    }

    #[test]
    fn the_log_holds_what_the_script_printed_and_never_its_environment() {
        let repo = repo("wt-job-log-env");
        approve_setup(&repo, "true");
        unsafe { std::env::set_var("ADE_WT_TEST_SECRET", "hunter2-s3cret") };
        let (_, _, log) = run_job(&repo, "s1", None, &Control::default());
        assert!(!read_log(&log).contains("hunter2"));
    }

    #[test]
    fn a_script_edited_after_the_user_saw_it_warns_and_does_not_run() {
        let repo = repo("wt-approval-edited");
        project(&repo, serde_json::json!({"scripts": {"setup": "touch ran; touch also"}}));
        let (result, events, _) = run_job(&repo, "s1", Some("touch ran"), &Control::default());
        assert!(!result.unwrap().worktree.path.join("ran").exists());
        assert!(events.iter().any(|event| matches!(event, Event::Warning { stage: Stage::Setup, text } if text.contains("changed after you approved"))), "{events:?}");
    }
}
