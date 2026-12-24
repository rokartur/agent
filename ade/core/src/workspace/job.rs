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
    pull_request: bool,
    skip_automatic_setup: bool,
}

impl Control {
    pub(super) fn layout_allowed(&self) -> bool {
        !self.review_only && !self.skip_automatic_setup && !self.is_cancelled()
    }
    pub(super) fn cancellation(&self) -> &AtomicBool {
        &self.cancelled
    }

    /// An isolated checkout: keep cancellation, never inherit setup or shared files.
    pub fn for_review(&self) -> Self {
        Self { review_only: true, ..self.clone() }
    }

    /// One of a pull request, whose files may be hostile: they never choose what the app starts there.
    pub fn for_pull_request(&self) -> Self {
        Self { pull_request: true, ..self.for_review() }
    }

    /// Restrict only T3 automatic actions. ADE's separately confirmed setup stays available.
    pub fn without_automatic_setup(&self) -> Self {
        Self { skip_automatic_setup: true, ..self.clone() }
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

/// The worktree a job made, as the page gets it.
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
fn sparse_patterns(repo: &Path, base: &str) -> Result<Option<Vec<u8>>, String> {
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
    let Creation { repo, path, name, start_from } = creation;
    let project = ProjectFile::read(repo, layers).map_err(|error| failed(Stage::Validate, error))?;
    let branch = format!("{}{name}", project.worktree.branch_prefix);
    if let Some(rule) = plan::branch_rule(&branch) {
        return Err(failed(Stage::Validate, rule));
    }
    // `worktree add` takes an empty directory: a second session must never land in a first one's worktree.
    if path.symlink_metadata().is_ok() {
        return Err(failed(Stage::Validate, format!("{} already exists; Agent does not share a worktree between sessions.", path.display())));
    }
    if git(repo, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{branch}")]).is_ok() {
        return Err(failed(Stage::Validate, format!("The branch {branch} already exists; Agent does not share a branch between sessions.")));
    }
    let setup = &project.scripts.setup;
    // Before `worktree add`: a broken approvals file must not leave a half-made worktree.
    let restricted = control.skip_automatic_setup && project.automatic_setup;
    if restricted {
        emit(Event::Warning { stage: Stage::Setup, text: "Skipped automatic project setup because this session does not have Full access.".into() });
    }
    let run_setup = !restricted && !control.review_only && will_run(root, repo, setup, consent).map_err(|error| failed(Stage::Validate, error))?;
    if !run_setup && !setup.is_empty() && consent.is_some_and(|seen| seen != setup) {
        emit(Event::Warning { stage: Stage::Setup, text: "The setup script changed after you approved it, so it does not run. Approve the new text to run it.".into() });
    }
    if control.is_cancelled() {
        return Err(nothing_made());
    }
    if let Some((remote, name)) = remote_branch(repo, start_from).map_err(|error| failed(Stage::Validate, error))? {
        emit(Event::Step { text: format!("Fetching {start_from}") });
        // Offline, the local copy of the remote branch still works as a start point.
        if let Err(error) = git_within(repo, &["fetch", "--end-of-options", remote, name], NETWORK_LIMIT) {
            emit(Event::Warning { stage: Stage::Fetch, text: error });
        }
    }
    let base = git(repo, &["rev-parse", "--verify", "--end-of-options", &format!("{start_from}^{{commit}}")]).map_err(|error| failed(Stage::Validate, error))?;
    let patterns = if control.review_only || !project.worktree.sparse.is_empty() { None } else { sparse_patterns(repo, &base).map_err(|error| failed(Stage::Validate, error))? };
    emit(Event::Step { text: format!("Creating {branch}") });
    let worktree = Worktree { repo: repo.to_path_buf(), path: path.to_path_buf(), branch: branch.clone(), base: base.clone(), start_from: start_from.to_string() };
    let custom_layout = if control.review_only { None } else { custom::checked(root, repo, layers, custom::CREATE).map_err(|why| failed(Stage::Validate, why))? };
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
        let add = |checkout: &[&str]| -> Result<(), (Stage, String)> {
            let args = [&["worktree", "add"], checkout, &["-b", &branch, &target, &base]].concat();
            git(repo, &args).map(drop).map_err(|error| (Stage::Worktree, error))
        };
        let narrow = || {
            let mut set = vec!["sparse-checkout", "set", "--cone", "--end-of-options"];
            set.extend(sparse.iter().map(String::as_str));
            git(path, &set)
        };
        if custom_layout.is_some() { /* The project already created and checked out this worktree. */
        } else if control.pull_request {
            // Empty and on the project's own commit until it has the mark: a job cut off before leaves nothing of the
            // pull request in it.
            let args = ["worktree", "add", "--detach", "--no-checkout", &target, "HEAD"];
            let mut command = git_command(repo, &args);
            pull_request::without_hooks(&mut command, repo);
            run_git(command, &args, LOCAL_LIMIT)
                .and_then(|_| pull_request::mark(path))
                .and_then(|()| if sparse.is_empty() { Ok(String::new()) } else { narrow() })
                .and_then(|_| git(path, &["checkout", "--quiet", "--force", "--no-recurse-submodules", "--no-track", "-b", &branch, &base]))
                .map_err(|error| (Stage::Worktree, error))?;
        } else if sparse.is_empty() && patterns.is_none() {
            #[cfg(target_os = "macos")]
            let cloned = !control.review_only && fast::allowed(root, layers) && fast::add(root, &worktree).map_err(|error| (Stage::Worktree, error))?;
            #[cfg(not(target_os = "macos"))]
            let cloned = false;
            if cloned {
                emit(Event::Step { text: "Created worktree from an APFS copy-on-write checkout".into() });
            } else {
                add(&[])?;
            }
        } else {
            add(&["--no-checkout"])?;
            if let Some(patterns) = &patterns {
                apply_patterns(path, patterns).map_err(|error| (Stage::Worktree, error))?;
            } else {
                narrow().map_err(|error| (Stage::Worktree, error))?;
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
    if let Some(update) = submodules.filter(|_| !control.review_only) {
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
        if control.pull_request {
            emit(Event::Step { text: "The cleanup and settle scripts do not run in a pull request's checkout.".into() });
        }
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

/// Approves `script` only when it is one of the scripts `repo` runs on its own right now: the page cannot approve a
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
    /// The actions whose terminals and processes the page stops (`stopOnSettle`), by id.
    pub stop: Vec<String>,
}

/// Runs the approved `runOnSettle` actions of the project in the worktree `dir`, one after another; one that fails
/// does not stop the next. Never in the repository's own checkout, nor in a pull request's.
pub fn run_settle(root: &Path, dir: &Path, layers: &Layers, control: &Control, log: &mut Log) -> Result<Settled, String> {
    let repo = repo_of(dir)?;
    let project = ProjectFile::read(&repo, layers)?;
    let top = git(dir, &["rev-parse", "--show-toplevel"])?;
    let main = same_dir(Path::new(&top), &repo);
    let mut settled = Settled { results: Vec::new(), stop: project.actions.iter().filter(|action| action.stop_on_settle).map(|action| action.id.clone()).collect() };
    if pull_request::of(dir).is_some() {
        log.line("Skipped the settle scripts: this is a pull request's checkout.");
        return Ok(settled);
    }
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

    fn branches(repo: &Path) -> String {
        git(repo, &["branch", "--list"]).unwrap()
    }

    fn read_log(log: &Log) -> String {
        std::fs::read_to_string(log.path().expect("a log file")).unwrap()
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
    fn project_actions_inherit_and_automatic_setup_requires_full_access_even_when_approved() {
        let repo = repo("wt-agent-permissions");
        let text = "echo approved > approved.txt";
        std::fs::write(repo.join("t3.json"), r#"{"scripts":[{"name":"Repository","command":"echo repo"}]}"#).unwrap();
        let mut layers = Layers::default();
        assert_eq!(ProjectFile::read(&repo, &layers).unwrap().actions[0].name, "Repository");
        layers.user = serde_json::json!({"defaultProjectScripts":[{"id":"stable-id","name":"Environment tool","command":"echo environment"}]});
        let file = ProjectFile::read(&repo, &layers).unwrap();
        assert_eq!((file.actions[0].id.as_str(), file.actions[0].source.as_str()), ("stable-id", "Environment"));
        layers.project = serde_json::json!({"defaultProjectScripts":[]});
        assert!(ProjectFile::read(&repo, &layers).unwrap().actions.is_empty());
        layers.project = serde_json::json!({"defaultProjectScripts":[{"name":"Local setup","command":text,"runOnWorktreeCreate":true,"async":false}]});
        let root = app_root(&repo);
        approve(&root, &repo, text).unwrap();
        let setup = ProjectFile::read(&repo, &layers).unwrap();
        assert_eq!(setup.setup_file, "Project override");
        assert!(!setup.setup_in_background);
        let create = |id, control: &Control| run(&creation(&repo, id), &root, &layers, None, control, &mut Log::none(), &mut |_| {}).unwrap().worktree.path;
        assert!(!create("restricted", &Control::default().without_automatic_setup()).join("approved.txt").exists());
        assert!(create("allowed", &Control::default()).join("approved.txt").exists());
    }

    // WT-10
    #[test]
    fn a_job_streams_steps_then_ready_then_the_output_and_logs_the_command_and_the_exit_code() {
        let repo = repo("wt-job-ok");
        approve_setup(&repo, "echo one; echo two >&2");
        let (result, events, log) = run_job(&repo, "s1", None, &Control::default());
        let created = result.unwrap();
        assert!(created.setup_failure.is_none());
        let kinds: Vec<String> = events
            .iter()
            .map(|event| match event {
                Event::Step { text } => format!("step:{text}"),
                Event::Output { line } => format!("out:{line}"),
                Event::Ready { wait_for_setup, .. } => format!("ready:{wait_for_setup}"),
                other => format!("{other:?}"),
            })
            .collect();
        assert_eq!(kinds, ["step:Creating ade/s1", "ready:true", "step:Running the setup script", "out:one", "out:two"]);
        assert_eq!(read_log(&log), "$ echo one; echo two >&2\none\ntwo\nexit code 0\n");
        #[cfg(unix)]
        assert_eq!(std::fs::metadata(log.path().unwrap()).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt as _;

    #[test]
    fn a_t3_create_script_does_not_hold_the_agent_back_unless_async_is_false() {
        let repo = repo("wt-job-ready");
        std::fs::write(repo.join("t3.json"), r#"{"scripts": [{"name": "s", "command": "true", "runOnWorktreeCreate": true}]}"#).unwrap();
        approve(&app_root(&repo), &repo, "true").unwrap();
        let (_, events, _) = run_job(&repo, "s1", None, &Control::default());
        assert!(events.iter().any(|event| matches!(event, Event::Ready { wait_for_setup: false, .. })));
        std::fs::write(repo.join("t3.json"), r#"{"scripts": [{"name": "s", "command": "true", "runOnWorktreeCreate": true, "async": false}]}"#).unwrap();
        let (_, events, _) = run_job(&repo, "s2", None, &Control::default());
        assert!(events.iter().any(|event| matches!(event, Event::Ready { wait_for_setup: true, .. })));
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

    // WT-11
    #[test]
    fn a_failing_setup_script_reports_its_exit_code_its_tail_and_its_log_and_keeps_the_worktree() {
        let repo = repo("wt-job-fail");
        approve_setup(&repo, "echo building; echo broken >&2; exit 3");
        let (result, events, log) = run_job(&repo, "s1", None, &Control::default());
        let created = result.unwrap();
        assert!(created.worktree.path.exists() && branches(&repo).contains("ade/s1"));
        let failure = created.setup_failure.unwrap();
        assert_eq!((failure.stage, failure.exit_code, failure.signal, failure.timed_out, failure.cancelled), (Stage::Setup, Some(3), None, false, false));
        assert_eq!(failure.tail, ["building", "broken"]);
        assert!(failure.message.contains("exit code") || failure.message.contains("exit status: 3"), "{}", failure.message);
        assert_eq!(failure.log.as_deref(), log.path().map(|path| path.to_str().unwrap()));
        assert!(events.iter().any(|event| matches!(event, Event::SetupFailed { failure } if failure.exit_code == Some(3))));
        assert!(read_log(&log).ends_with("building\nbroken\nexit code 3\n"));
    }

    #[cfg(unix)]
    #[test]
    fn a_script_killed_by_a_signal_has_the_signal_and_no_exit_code() {
        let repo = repo("wt-job-signal");
        approve_setup(&repo, "kill -9 $$");
        let failure = run_job(&repo, "s1", None, &Control::default()).0.unwrap().setup_failure.unwrap();
        assert_eq!((failure.exit_code, failure.signal), (None, Some(9)));
    }

    #[test]
    fn a_script_past_its_limit_is_stopped_and_says_so() {
        let repo = repo("wt-job-timeout");
        approve_setup(&repo, "sleep 30");
        let started = Instant::now();
        let failure = run_job(&repo, "s1", None, &Control::with_limit(Duration::from_millis(300))).0.unwrap().setup_failure.unwrap();
        assert!(failure.timed_out && !failure.cancelled, "{failure:?}");
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    // WT-12
    #[test]
    fn a_creation_that_cannot_start_fails_before_anything_exists_with_the_messages_create_always_had() {
        let repo = repo("wt-job-validate");
        new_worktree(&repo, "s1");
        let failed_with = |id: &str, from: &str| match run(
            &Creation::new(&repo, &repo.parent().unwrap().join(id), id, from),
            &app_root(&repo),
            &Layers::default(),
            None,
            &Control::default(),
            &mut Log::none(),
            &mut |_| {},
        ) {
            Err(Stop::Failed(failure)) => failure,
            other => panic!("{other:?}"),
        };
        let taken = failed_with("s1", "main");
        assert_eq!(taken.stage, Stage::Validate);
        assert!(taken.message.contains("already exists"), "{}", taken.message);
        let bad_ref = failed_with("s2", "nope");
        assert!(bad_ref.stage == Stage::Validate && bad_ref.message.contains("nope"), "{bad_ref:?}");
        assert!(!repo.parent().unwrap().join("s2").exists() && !branches(&repo).contains("ade/s2"));
        let log = Log::in_dir(&app_root(&repo).join(LOG_DIR), "s2");
        assert!(log.path().is_none(), "a failure without output left a log");
        std::fs::write(repo.join("agent.json"), r#"{"worktree": {"branchPrefix": "a b/"}}"#).unwrap();
        assert!(failed_with("s3", "main").message.contains("spaces"));
    }

    // WT-13
    #[cfg(unix)]
    #[test]
    fn cancelling_a_running_script_kills_it_and_removes_the_new_worktree_and_branch() {
        let repo = repo("wt-job-cancel");
        approve_setup(&repo, "echo started; sleep 30; echo late");
        let control = Control::default();
        let canceller = control.clone();
        let started = Instant::now();
        let (result, events, log) = std::thread::scope(|scope| {
            let handle = scope.spawn(|| run_job(&repo, "s1", None, &control));
            wait_for("the script to start", || {
                let log = app_root(&repo).join(LOG_DIR).join("s1.log");
                std::fs::read_to_string(log).is_ok_and(|text| text.contains("started"))
            });
            canceller.cancel();
            handle.join().unwrap()
        });
        assert!(started.elapsed() < Duration::from_secs(15), "the script ran on for {:?}", started.elapsed());
        let Err(Stop::Cancelled(cancelled)) = result else { panic!("not cancelled") };
        assert!(cancelled.rolled_back && cancelled.kept_at.is_none(), "{cancelled:?}");
        assert!(!repo.parent().unwrap().join("s1").exists() && !branches(&repo).contains("ade/s1"));
        assert!(git(&repo, &["worktree", "list"]).unwrap().lines().count() == 1);
        assert!(!events.iter().any(|event| matches!(event, Event::SetupFailed { .. })));
        assert!(read_log(&log).ends_with("cancelled\n"));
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
    fn cancelling_before_the_start_creates_nothing_and_cancelling_after_the_end_changes_nothing() {
        let repo = repo("wt-job-cancel-early");
        let control = Control::default();
        control.cancel();
        let (result, events, _) = run_job(&repo, "s1", None, &control);
        let Err(Stop::Cancelled(cancelled)) = result else { panic!("not cancelled") };
        assert!(!cancelled.rolled_back && cancelled.kept_at.is_none() && cancelled.note.contains("Nothing was changed"));
        assert!(events.is_empty() && !repo.parent().unwrap().join("s1").exists());
        let late = Control::default();
        let created = run_job(&repo, "s2", None, &late).0.unwrap();
        late.cancel();
        assert!(created.worktree.path.exists() && branches(&repo).contains("ade/s2"));
    }

    #[test]
    fn cancelling_a_script_runs_the_approved_cleanup_so_what_it_set_up_is_undone() {
        let repo = repo("wt-job-cancel-cleanup");
        let marker = repo.parent().unwrap().join("cleaned");
        let cleanup = "touch ../cleaned";
        project(&repo, serde_json::json!({"scripts": {"setup": "sleep 30", "cleanup": cleanup}}));
        approve(&app_root(&repo), &repo, "sleep 30").unwrap();
        approve(&app_root(&repo), &repo, cleanup).unwrap();
        let control = Control::default();
        let canceller = control.clone();
        let (result, _, _) = std::thread::scope(|scope| {
            let handle = scope.spawn(|| run_job(&repo, "s1", None, &control));
            wait_for("the script", || app_root(&repo).join(LOG_DIR).join("s1.log").exists());
            canceller.cancel();
            handle.join().unwrap()
        });
        assert!(matches!(result, Err(Stop::Cancelled(Cancelled { rolled_back: true, .. }))));
        assert!(marker.exists(), "the cleanup did not run");
    }

    // WT-14
    #[cfg(unix)]
    #[test]
    fn a_failure_after_the_worktree_was_added_removes_it_again() {
        let repo = repo("wt-job-rollback");
        std::fs::write(repo.join(".gitignore"), ".env\n").unwrap();
        std::fs::write(repo.join(".worktreeinclude"), ".env\n").unwrap();
        commit_all(&repo, "include");
        std::fs::write(repo.join(".env"), "KEY=1").unwrap();
        std::fs::set_permissions(repo.join(".env"), std::fs::Permissions::from_mode(0o000)).unwrap();
        // A user that can read it anyway (root) cannot make this fail.
        if std::fs::read(repo.join(".env")).is_ok() {
            return;
        }
        let (result, _, _) = run_job(&repo, "s1", None, &Control::default());
        std::fs::set_permissions(repo.join(".env"), std::fs::Permissions::from_mode(0o644)).unwrap();
        let Err(Stop::Failed(failure)) = result else { panic!("did not fail") };
        assert_eq!(failure.stage, Stage::Copy);
        assert!(failure.message.contains("Cannot copy .env") && failure.message.contains("nothing is left behind"), "{}", failure.message);
        assert!(!repo.parent().unwrap().join("s1").exists() && !branches(&repo).contains("ade/s1"));
        assert_eq!(git(&repo, &["worktree", "list"]).unwrap().lines().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn a_failure_to_link_a_shared_directory_removes_the_worktree_too() {
        let repo = repo("wt-job-rollback-link");
        let outside = repo.parent().unwrap().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, repo.join("deps")).unwrap();
        project(&repo, serde_json::json!({"worktree": {"shared": ["deps/node_modules"]}}));
        commit_all(&repo, "link");
        std::fs::remove_file(repo.join("deps")).unwrap();
        std::fs::create_dir_all(repo.join("deps/node_modules")).unwrap();
        let (result, _, _) = run_job(&repo, "s1", None, &Control::default());
        let Err(Stop::Failed(failure)) = result else { panic!("did not fail") };
        assert_eq!(failure.stage, Stage::Link);
        assert!(failure.message.contains("outside the worktree"), "{}", failure.message);
        assert!(!repo.parent().unwrap().join("s1").exists() && !branches(&repo).contains("ade/s1"));
    }

    // WT-15
    #[test]
    fn a_submodule_that_cannot_be_fetched_is_a_warning_and_the_worktree_works() {
        unsafe {
            std::env::set_var("GIT_CONFIG_COUNT", "1");
            std::env::set_var("GIT_CONFIG_KEY_0", "protocol.file.allow");
            std::env::set_var("GIT_CONFIG_VALUE_0", "always");
        }
        let library = repo("wt-job-library");
        let repo = repo("wt-job-submodule");
        git(&repo, &["submodule", "add", "--quiet", &library.to_string_lossy(), "lib"]).unwrap();
        project(&repo, serde_json::json!({"worktree": {"submodules": "init"}}));
        commit_all(&repo, "sub");
        let (result, events, _) = run_job(&repo, "ok", None, &Control::default());
        assert!(result.unwrap().worktree.path.join("lib/README.md").exists());
        assert!(!events.iter().any(|event| matches!(event, Event::Warning { .. })));
        // The library goes away: the update fails, the worktree stays.
        std::fs::remove_dir_all(library.parent().unwrap()).unwrap();
        std::fs::remove_dir_all(repo.join(".git/modules")).unwrap();
        let (result, events, _) = run_job(&repo, "gone", None, &Control::default());
        let created = result.unwrap();
        assert!(created.worktree.path.exists());
        let warning = events.iter().find_map(|event| match event {
            Event::Warning { stage: Stage::Submodules, text } => Some(text.clone()),
            _ => None,
        });
        assert!(warning.is_some_and(|text| text.contains("works without them")), "{events:?}");
    }

    #[test]
    fn t3_sparse_checkout_uses_the_committed_pattern_file_and_rejects_missing_or_outside_paths() {
        let repo = repo("wt-t3-patterns");
        let config = |file: &str| std::fs::write(repo.join("t3.json"), serde_json::json!({"worktreeSparsePatternsPath":file}).to_string()).unwrap();
        config("./patterns");
        std::fs::write(repo.join("patterns"), "/app/\n!/app/skip\n").unwrap();
        std::fs::create_dir(repo.join("app")).unwrap();
        for path in ["app/keep", "app/skip", "other"] {
            std::fs::write(repo.join(path), "data").unwrap();
        }
        commit_all(&repo, "patterns");
        std::fs::write(repo.join("patterns"), "/other\n").unwrap();
        let worktree = run_job(&repo, "filtered", None, &Control::default()).0.unwrap().worktree;
        assert!(worktree.path.join("app/keep").exists());
        assert!(!worktree.path.join("app/skip").exists());
        assert!(!worktree.path.join("other").exists());
        for path in ["missing", "../outside"] {
            config(path);
            commit_all(&repo, "bad path");
            let before = branches(&repo);
            assert!(run_job(&repo, "bad", None, &Control::default()).0.is_err());
            assert_eq!(branches(&repo), before);
            assert!(!repo.parent().unwrap().join("bad").exists());
        }
    }

    #[test]
    fn t3_json_names_the_submodule_mode_only_where_agent_names_none() {
        let repo = repo("wt-job-t3-sub");
        std::fs::write(repo.join("t3.json"), r#"{"worktreeSubmodules": "recursive"}"#).unwrap();
        assert_eq!(ProjectFile::read(&repo, &Layers::default()).unwrap().worktree.submodules, Submodules::Recursive);
        std::fs::write(repo.join("t3.json"), r#"{"worktreeSubmodules": "top-level"}"#).unwrap();
        assert_eq!(ProjectFile::read(&repo, &Layers::default()).unwrap().worktree.submodules, Submodules::Init);
        project(&repo, serde_json::json!({"worktree": {"submodules": "none"}}));
        assert_eq!(ProjectFile::read(&repo, &Layers::default()).unwrap().worktree.submodules, Submodules::None);
    }

    // WT-16
    #[test]
    fn a_log_is_capped_with_a_note_appended_across_retries_and_pruned_to_the_newest() {
        let dir = std::env::temp_dir().join(format!("ade-wt-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut log = Log::limited(&dir, "job/../1", 40);
        assert!(log.path().is_none());
        for n in 0..10 {
            log.line(&format!("line number {n}"));
        }
        let path = log.path().unwrap().to_path_buf();
        assert_eq!(path.file_name().unwrap(), "job____1.log", "a job name never leaves the folder");
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("line number 0\nline number 1\n") && text.contains("the log stops here at 40 bytes"), "{text}");
        assert!(text.len() < 40 + 80, "{}", text.len());
        let mut again = Log::limited(&dir, "job/../1", 1000);
        again.line("retry");
        assert!(std::fs::read_to_string(&path).unwrap().ends_with("retry\n"));
        for n in 0..5 {
            std::thread::sleep(Duration::from_millis(15));
            Log::in_dir(&dir, &format!("n{n}")).line("x");
            let mut log = Log::in_dir(&dir, &format!("n{n}"));
            log.line("x");
        }
        prune_logs(&dir, 3);
        let mut left: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["n2.log", "n3.log", "n4.log"]);
    }

    #[test]
    fn the_log_holds_what_the_script_printed_and_never_its_environment() {
        let repo = repo("wt-job-log-env");
        approve_setup(&repo, "true");
        unsafe { std::env::set_var("ADE_WT_TEST_SECRET", "hunter2-s3cret") };
        let (_, _, log) = run_job(&repo, "s1", None, &Control::default());
        assert!(!read_log(&log).contains("hunter2"));
    }

    // WT-17
    #[test]
    fn approval_status_follows_the_text_and_a_revoked_script_asks_again() {
        let repo = repo("wt-approval");
        let root = app_root(&repo);
        project(&repo, serde_json::json!({"scripts": {"setup": "bun install", "cleanup": "docker compose down"}}));
        let status = approval_status(&root, &repo, &Layers::default()).unwrap();
        assert_eq!(status.iter().map(|s| (s.kind.as_str(), s.approved)).collect::<Vec<_>>(), [("setup", false), ("cleanup", false)]);
        assert_eq!(status[0].file, "agent.json");
        approve_current(&root, &repo, &Layers::default(), "bun install").unwrap();
        assert!(approval_status(&root, &repo, &Layers::default()).unwrap()[0].approved);
        // The page cannot approve a text the repository does not hold, or an edited one.
        let error = approve_current(&root, &repo, &Layers::default(), "rm -rf /").unwrap_err();
        assert!(error.contains("Nothing was approved"), "{error}");
        assert!(!approved(&root, &repo, "rm -rf /").unwrap());
        assert!(revoke(&root, &repo, "bun install").unwrap());
        assert!(!revoke(&root, &repo, "bun install").unwrap(), "nothing left to revoke");
        assert!(!approval_status(&root, &repo, &Layers::default()).unwrap()[0].approved);
        let mut steps = Vec::new();
        run_job(&repo, "s1", None, &Control::default()).1.into_iter().for_each(|event| {
            if let Event::Step { text } = event {
                steps.push(text);
            }
        });
        assert_eq!(steps.last().unwrap(), "Skipped the setup script: it is not approved.");
    }

    #[test]
    fn a_script_edited_after_the_user_saw_it_warns_and_does_not_run() {
        let repo = repo("wt-approval-edited");
        project(&repo, serde_json::json!({"scripts": {"setup": "touch ran; touch also"}}));
        let (result, events, _) = run_job(&repo, "s1", Some("touch ran"), &Control::default());
        assert!(!result.unwrap().worktree.path.join("ran").exists());
        assert!(events.iter().any(|event| matches!(event, Event::Warning { stage: Stage::Setup, text } if text.contains("changed after you approved"))), "{events:?}");
    }

    #[test]
    fn two_scripts_with_one_text_share_one_approval_and_a_revoke_takes_both_back() {
        let repo = repo("wt-approval-shared");
        let root = app_root(&repo);
        project(&repo, serde_json::json!({"scripts": {"setup": "make", "cleanup": "make"}}));
        approve(&root, &repo, "make").unwrap();
        assert!(approval_status(&root, &repo, &Layers::default()).unwrap().iter().all(|status| status.approved));
        revoke(&root, &repo, "make").unwrap();
        assert!(approval_status(&root, &repo, &Layers::default()).unwrap().iter().all(|status| !status.approved));
    }

    // WT-18
    #[test]
    fn settle_scripts_run_in_order_in_the_session_worktree_and_one_failure_does_not_stop_the_next() {
        let repo = repo("wt-settle");
        let root = app_root(&repo);
        std::fs::write(
            repo.join("t3.json"),
            serde_json::json!({"scripts": [
                {"name": "First", "command": "echo one > first.txt", "runOnSettle": true},
                {"name": "Broken", "command": "exit 4", "runOnSettle": true},
                {"name": "Pending", "command": "echo never > never.txt", "runOnSettle": true},
                {"name": "Dev", "command": "bun dev", "stopOnSettle": true},
                {"name": "Last", "command": "echo last > last.txt", "runOnSettle": true}
            ]})
            .to_string(),
        )
        .unwrap();
        for script in ["echo one > first.txt", "exit 4", "echo last > last.txt"] {
            approve(&root, &repo, script).unwrap();
        }
        let worktree = new_worktree(&repo, "s1");
        let mut log = Log::in_dir(&root.join(LOG_DIR), "settle-s1");
        let settled = run_settle(&root, &worktree.path, &Layers::default(), &Control::default(), &mut log).unwrap();
        assert_eq!(settled.stop, ["dev"]);
        let shape: Vec<String> = settled
            .results
            .iter()
            .map(|result| match result {
                SettleResult::Ran { name } => format!("ran {name}"),
                SettleResult::Failed { name, failure } => format!("failed {name} {:?}", failure.exit_code),
                SettleResult::NeedsApproval { name, .. } => format!("approve {name}"),
                SettleResult::SkippedMainCheckout { name } => format!("main {name}"),
            })
            .collect();
        assert_eq!(shape, ["ran First", "failed Broken Some(4)", "approve Pending", "ran Last"]);
        assert!(worktree.path.join("first.txt").exists() && worktree.path.join("last.txt").exists() && !worktree.path.join("never.txt").exists());
        let in_main = run_settle(&root, &repo, &Layers::default(), &Control::default(), &mut Log::none()).unwrap();
        assert!(in_main.results.iter().all(|result| matches!(result, SettleResult::SkippedMainCheckout { .. })), "{in_main:?}");
        assert!(!repo.join("first.txt").exists());
        let nested = repo.join("nested");
        std::fs::create_dir(&nested).unwrap();
        let in_nested = run_settle(&root, &nested, &Layers::default(), &Control::default(), &mut Log::none()).unwrap();
        assert_eq!(in_nested, in_main);
        assert!(!nested.join("first.txt").exists());
    }

    // The background job: its events end in exactly one Done, whatever happens.
    #[test]
    fn a_started_job_ends_with_exactly_one_done_and_the_log_path_it_announced() {
        let repo = repo("wt-start");
        approve_setup(&repo, "echo hi; exit 2");
        let handle = start("job-1", creation(&repo, "s1"), app_root(&repo), Layers::default(), None);
        let mut events = Vec::new();
        while let Ok(event) = handle.events.recv_blocking() {
            events.push(event);
        }
        let dones: Vec<&Event> = events.iter().filter(|event| matches!(event, Event::Done { .. })).collect();
        assert_eq!(dones.len(), 1);
        assert!(matches!(events.last(), Some(Event::Done { .. })));
        let Some(Event::Done { outcome: Outcome::Created { worktree, setup_failure: Some(failure), log: Some(log) } }) = events.last() else { panic!("{:?}", events.last()) };
        assert_eq!((worktree.branch.as_str(), failure.exit_code), ("ade/s1", Some(2)));
        assert_eq!(Path::new(log), handle.log);
        let failed = start("job-2", creation(&repo, "s1"), app_root(&repo), Layers::default(), None);
        let mut last = None;
        while let Ok(event) = failed.events.recv_blocking() {
            last = Some(event);
        }
        assert!(matches!(last, Some(Event::Done { outcome: Outcome::Failed { failure } }) if failure.stage == Stage::Validate));
    }

    #[test]
    fn the_legacy_create_keeps_its_progress_and_its_error_text() {
        let repo = repo("wt-legacy");
        approve_setup(&repo, "echo x; exit 1");
        let mut seen = Vec::new();
        let made = create(&creation(&repo, "s1"), &app_root(&repo), &Layers::default(), None, &mut |progress| {
            seen.push(match progress {
                Progress::Step(step) => format!("step {step}"),
                Progress::Output(line) => format!("out {line}"),
                Progress::SetupFailed(error) => format!("failed {}", error.lines().next().unwrap()),
                Progress::Done(_) => "done".into(),
            })
        });
        assert!(made.is_ok());
        assert_eq!(seen[0], "step Creating ade/s1");
        assert!(seen.contains(&"out x".to_string()) && seen.last().unwrap().starts_with("failed `echo x; exit 1` failed ("), "{seen:?}");
        let error = create(&creation(&repo, "s1"), &app_root(&repo), &Layers::default(), None, &mut |_| {}).unwrap_err();
        assert!(error.contains("already exists; Agent does not share a worktree between sessions."));
    }
}
