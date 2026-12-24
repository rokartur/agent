//! Worktrees through the `git` command line: create one per session in the background, read `agent.json`, discard or
//! merge it, push its branch.
//!
//! `agent.json` at the repo root, every key optional:
//!
//! ```json
//! {
//!   "scripts": { "setup": "bun install", "cleanup": "docker compose down" },
//!   "worktree": { "shared": ["node_modules"], "branchPrefix": "ade/", "startFrom": "origin/main", "sparse": ["app"], "submodules": "init" },
//!   "commands": [{ "name": "dev", "command": "bun dev" }],
//!   "tabs": ["dev"]
//! }
//! ```
//!
//! Each key goes through the settings lookup (`store::resolve`): a project's override or `settings.json` sets it
//! first. Without `scripts.setup`, the scripts of a T3 Code `t3.json` marked `runOnWorktreeCreate` run instead.
//! `commands` and `tabs` come from the repo alone: `commands` fill the new tab menu, `tabs` name the ones a folder's
//! first terminals run.
//! `.worktreeinclude` at the repo root lists, in `.gitignore` syntax, the ignored files copied into each new worktree.

use std::collections::VecDeque;
use std::io::{BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::MutexGuard;
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use serde_json::Value;

use crate::store::{Layers, Scripts, Submodules, WorktreeDefaults, read_json, repo_file};

pub mod custom;
pub mod fast;
/// Worktree creation as a job: a log, the exit code, cancellation and a rollback that never loses work.
pub mod job;
/// One folder per session over several repositories of a project.
pub mod layout;
/// What a new session may choose, and a dry run of what creating it does.
pub mod plan;
pub mod pull_request;
/// What is on disk after a crash or an abandoned session, and how to clean it up without losing work.
pub mod recover;

/// The git config key on a session's branch that holds the commit it started from, the base of its diff.
const BASE_KEY: &str = "adeBase";
/// The git config key that holds the ref the branch started from, the target of its merge. Only ADE sets it, so it
/// also marks the worktrees ADE may remove.
const START_KEY: &str = "adeStartFrom";
/// In ADE's root: the scripts the user allowed to run, each as its repo and the git hash of its text.
const APPROVALS: &str = "script-approvals.json";
/// Local git commands and scripts: room for `worktree add` on a big repo or a cold `bun install`.
const LOCAL_LIMIT: Duration = Duration::from_secs(900);
/// Held while a repo's branches, config and exclude file are written: two writers at once fail on git's config lock.
static GIT_WRITES: std::sync::Mutex<()> = std::sync::Mutex::new(());
/// Held while the approvals file is read, changed and replaced, so two approvals never lose one.
static APPROVING: std::sync::Mutex<()> = std::sync::Mutex::new(());
/// After a script exits, how long its last lines may take to come through the pipe.
const DRAIN: Duration = Duration::from_secs(1);
/// The ignored files a discard's dialog names before it says how many more there are.
const IGNORED_SHOWN: usize = 20;
/// The lines of a failed script's output its error keeps.
const TAIL_LINES: usize = 20;
/// fetch and push: a stalled remote fails instead of holding the session's gate.
const NETWORK_LIMIT: Duration = Duration::from_secs(120);
/// `gh pr view` for the title bar and a hover card: a slow network leaves the pull request out, and the branch read
/// with it waits no longer than this.
const PR_VIEW_LIMIT: Duration = Duration::from_secs(15);
/// The most of a pull request's diff an `@` mention attaches: the default handoff budget, so one diff cannot fill the
/// context.
const PR_DIFF_BYTES: usize = 64_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Worktree {
    /// The main checkout of the repository.
    pub repo: PathBuf,
    pub path: PathBuf,
    /// Empty on a detached HEAD.
    pub branch: String,
    /// The commit the diff is taken against: the start-from commit, or `HEAD` in a worktree ADE did not create.
    pub base: String,
    /// The ref the branch started from, as picked; empty when ADE did not create the branch.
    pub start_from: String,
}

/// Where a new session works.
pub enum WorkspaceMode {
    /// A new worktree and branch from the start-from ref.
    NewWorktree { start_from: String },
    /// A worktree that already exists, at this path.
    Existing(PathBuf),
    /// The repository's own checkout.
    Current,
}

/// What a discard did: removed the worktree, with the cleanup script's failure if it had one, or found work the
/// user has not confirmed losing and removed nothing.
#[derive(Debug, PartialEq)]
pub enum Discard {
    Removed(Option<String>),
    Confirm(Vec<String>),
}

/// The project settings a worktree needs, from the lookup over `agent.json`.
#[derive(Debug, Default)]
pub struct ProjectFile {
    pub scripts: Scripts,
    pub worktree: WorktreeDefaults,
    /// Where `scripts.setup` and `scripts.cleanup` came from, for the approval dialog.
    pub setup_file: &'static str,
    pub cleanup_file: &'static str,
    /// The commands the new tab menu runs: `commands` of `agent.json`, then the `scripts` of `t3.json`.
    pub commands: Vec<QuickCommand>,
    /// The commands `tabs` of `agent.json` names, opened as a folder's first terminals.
    pub tabs: Vec<QuickCommand>,
    /// Every project action with its roles: `scripts` of `t3.json`, then `commands` of `agent.json`.
    pub actions: Vec<plan::Action>,
    /// What was left out of `actions` and why.
    pub action_warnings: Vec<String>,
    /// The setup script comes from `t3.json` without `"async": false`: the agent need not wait for it.
    pub setup_in_background: bool,
    pub automatic_setup: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct QuickCommand {
    pub name: String,
    pub command: String,
}

/// The keys of `agent.json` that only the repo sets, outside the settings lookup.
#[derive(Default, Deserialize)]
struct RepoOnly {
    #[serde(default)]
    commands: Vec<QuickCommand>,
    #[serde(default)]
    tabs: Vec<String>,
}

impl ProjectFile {
    /// The settings in effect for `repo`, `layers` over its `agent.json`, with the setup of `t3.json` when none names
    /// one. A missing file is the defaults; a broken one is an error, so a typo does not silently skip the setup.
    pub fn read(repo: &Path, layers: &Layers) -> Result<ProjectFile, String> {
        let settings = layers.over(repo)?;
        let source = |pointer: &str| if [&layers.project, &layers.user].iter().any(|layer| layer.pointer(pointer).is_some()) { "Agent settings" } else { "agent.json" };
        let agent_file = repo_file(repo)?;
        let repo_only = match &agent_file {
            Value::Null => RepoOnly::default(),
            file => serde_json::from_value(file.clone()).map_err(|error| format!("{}: {error}", repo.join("agent.json").display()))?,
        };
        let t3 = read_json::<Value>(&repo.join("t3.json"))?.unwrap_or_default();
        let defaults = [("Policy", &layers.policy), ("Project override", &layers.project), ("Environment", &layers.user)]
            .into_iter()
            .find_map(|(name, layer)| layer.get("defaultProjectScripts").filter(|value| !value.is_null()).map(|value| (name, value)));
        let (origin, scripts) = defaults.unwrap_or(("t3.json", &t3["scripts"]));
        if defaults.is_some() && !scripts.is_array() {
            return Err(format!("{origin} defaultProjectScripts must be an array."));
        }
        let (mut actions, action_warnings) = plan::actions_of(&serde_json::json!({"scripts":scripts}), &repo_only.commands);
        for action in &mut actions {
            if action.source == "t3.json" {
                action.source = origin.into();
            }
        }
        let t3_scripts = || scripts.as_array().into_iter().flatten().filter(|script| script["command"].as_str().is_some_and(|command| !command.trim().is_empty())).take(plan::ACTIONS_MAX);
        let mut commands = repo_only.commands;
        for script in t3_scripts() {
            let (Some(name), Some(command)) = (script["name"].as_str(), script["command"].as_str()) else { continue };
            if !commands.iter().any(|known| known.name == name) {
                commands.push(QuickCommand { name: name.into(), command: command.into() });
            }
        }
        let tabs = repo_only.tabs.iter().filter_map(|name| commands.iter().find(|command| command.name == *name).cloned()).collect();
        let mut file = ProjectFile {
            scripts: settings.scripts,
            worktree: settings.worktree,
            setup_file: source("/scripts/setup"),
            cleanup_file: source("/scripts/cleanup"),
            commands,
            tabs,
            actions,
            action_warnings,
            setup_in_background: false,
            automatic_setup: false,
        };
        // A cloned repo writes agent.json: a shared link may only land inside the worktree.
        if let Some(name) = file.worktree.shared.iter().find(|name| !Path::new(name).components().all(|part| matches!(part, std::path::Component::Normal(_)))) {
            return Err(format!("agent.json: shared path {name} must be relative and stay inside the repo"));
        }
        if file.scripts.setup.is_empty() {
            // T3 Code's scripts that run on worktree creation, joined into one command.
            let on_create: Vec<&Value> = t3_scripts().filter(|script| script["runOnWorktreeCreate"] == true).collect();
            file.scripts.setup = on_create.iter().filter_map(|script| script["command"].as_str()).collect::<Vec<_>>().join(" && ");
            file.setup_file = origin;
            file.automatic_setup = !on_create.is_empty();
            // T3 Code's default: the agent starts at once; only `"async": false` makes it wait.
            file.setup_in_background = !on_create.is_empty() && on_create.iter().all(|script| script["async"] != false);
        }
        // `worktreeSubmodules` of t3.json counts only where nothing of Agent's own names the mode.
        let set_by_agent = [&layers.project, &layers.user, &agent_file].iter().any(|layer| layer.pointer("/worktree/submodules").is_some());
        if !set_by_agent && let Some(mode) = t3["worktreeSubmodules"].as_str() {
            file.worktree.submodules = match mode {
                "recursive" => Submodules::Recursive,
                "top-level" => Submodules::Init,
                _ => Submodules::None,
            };
        }
        Ok(file)
    }
}

/// `agent.json` in `repo` as a layer of the settings lookup, for a page that names where each value comes from: Null
/// when there is none, an error when it does not resolve as settings.
pub fn settings_layer(repo: &Path) -> Result<Value, String> {
    Layers::default().over(repo)?;
    repo_file(repo)
}

/// A git command that cannot prompt and ignores the repository of a hook ADE was started from.
fn git_command(dir: &Path, args: &[&str]) -> Command {
    let mut command = pull_request::git_in(dir);
    command.args(args).env("GIT_TERMINAL_PROMPT", "0").env_remove("GIT_DIR").env_remove("GIT_WORK_TREE").env_remove("GIT_INDEX_FILE");
    command
}

/// `git` in `dir` whatever its exit status.
pub fn git_raw(dir: &Path, args: &[&str]) -> Result<Output, String> {
    run(git_command(dir, args), None, LOCAL_LIMIT)
}

pub fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    git_within(dir, args, LOCAL_LIMIT)
}

fn git_within(dir: &Path, args: &[&str], limit: Duration) -> Result<String, String> {
    run_git(git_command(dir, args), args, limit)
}

/// What `command`, git with `args`, prints.
fn run_git(command: Command, args: &[&str], limit: Duration) -> Result<String, String> {
    let output = run(command, None, limit)?;
    if !output.status.success() {
        return Err(format!("git {} failed: {}", args.join(" "), String::from_utf8_lossy(&output.stderr).trim()));
    }
    // Only the newline: `-z` output ends in names that may end in a space.
    Ok(String::from_utf8_lossy(&output.stdout).trim_end_matches('\n').to_string())
}

/// A path git printed, as this system spells it: git writes `C:/repo` on Windows, where the rest of the app has `C:\repo`.
pub fn git_path(printed: &str) -> PathBuf {
    PathBuf::from(if cfg!(windows) { printed.replace('/', "\\") } else { printed.to_string() })
}

/// Windows spells a real path `\\?\C:\…`, which git does not take; a project's is `C:\…`, and a share's `\\server\…`.
pub fn plain_path(real: PathBuf) -> PathBuf {
    let Some(text) = real.to_str().and_then(|text| text.strip_prefix(r"\\?\")) else { return real };
    match text.strip_prefix(r"UNC\") {
        Some(share) => PathBuf::from(format!(r"\\{share}")),
        None if text.as_bytes().get(1) == Some(&b':') => PathBuf::from(text),
        None => real,
    }
}

/// `std::fs::canonicalize` as every caller wants it: a path users read, git and other programs open, and that compares
/// with the paths Agent keeps.
#[allow(clippy::disallowed_methods)]
pub fn canonicalize(path: impl AsRef<Path>) -> std::io::Result<PathBuf> {
    std::fs::canonicalize(path).map(plain_path)
}

/// Runs `command` with `input` on stdin, in a session of its own so it has no terminal to prompt on, and kills its
/// whole process group after `limit`.
pub fn run(mut command: Command, input: Option<&[u8]>, limit: Duration) -> Result<Output, String> {
    let program = command.get_program().to_string_lossy().into_owned();
    command.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    let (mut child, group) = spawn_in_group(&mut command)?;
    let (finished, watchdog) = watch(group, limit);
    let (output, written) = std::thread::scope(|scope| {
        // On its own thread: `check-ignore --stdin` answers while it reads, and a full stdout pipe would stop it.
        let writer = input.map(|input| {
            let mut stdin = child.stdin.take().expect("stdin is piped");
            scope.spawn(move || stdin.write_all(input))
        });
        let output = child.wait_with_output();
        (output, writer.map(|writer| writer.join().expect("the stdin writer does not panic")))
    });
    drop(finished);
    if watchdog.join().unwrap_or(false) {
        return Err(format!("{program} ran past {} s and was stopped", limit.as_secs()));
    }
    if let Some(Err(error)) = written {
        return Err(format!("Cannot write to {program}: {error}"));
    }
    output.map_err(|error| format!("Cannot run {program}: {error}"))
}

/// Runs `command` with its stdout and stderr as one stream, each line handed to `line` as it comes; the result keeps
/// the last `TAIL_LINES` lines.
fn run_streaming(command: Command, limit: Duration, line: &mut dyn FnMut(&str)) -> Result<(ExitStatus, Vec<String>), String> {
    let ended = run_streaming_with(command, limit, None, line)?;
    if ended.timed_out {
        return Err(format!("{} ran past {} s and was stopped", ended.program, limit.as_secs()));
    }
    Ok((ended.status, ended.tail))
}

/// How a streamed command ended.
struct Streamed {
    program: String,
    status: ExitStatus,
    tail: Vec<String>,
    timed_out: bool,
    /// Stopped because `cancel` was set: its whole process group was killed.
    cancelled: bool,
}

/// `run_streaming` that also stops the command's process group once `cancel` is set, and reports a timeout as a
/// result, not an error: the caller names what ran and what it printed.
fn run_streaming_with(mut command: Command, limit: Duration, cancel: Option<&std::sync::atomic::AtomicBool>, line: &mut dyn FnMut(&str)) -> Result<Streamed, String> {
    let program = command.get_program().to_string_lossy().into_owned();
    let (reader, writer) = std::io::pipe().map_err(|error| format!("Cannot run {program}: {error}"))?;
    let stdout = writer.try_clone().map_err(|error| format!("Cannot run {program}: {error}"))?;
    command.stdin(Stdio::null()).stdout(stdout).stderr(writer);
    let (mut child, group) = spawn_in_group(&mut command)?;
    // The command holds the pipe's write ends; the read ends only once every writer is gone.
    drop(command);
    let (finished, watchdog) = watch(group, limit);
    // On a thread: a background process the command started (`bun run dev &`) keeps the pipe open after it exits.
    let (lines, read) = std::sync::mpsc::sync_channel(256);
    std::thread::spawn(move || {
        let mut reader = BufReader::new(reader);
        let mut bytes = Vec::new();
        let mut clean = crate::log::Lines::default();
        const LINE_LIMIT: u64 = 64 * 1024;
        // Bound both individual lines and the backlog. Never release a partial credential
        // at the truncation boundary, even when a command prints a whole file on one line.
        while std::io::Read::take(&mut reader, LINE_LIMIT).read_until(b'\n', &mut bytes).is_ok_and(|read| read > 0) {
            let text = if bytes.len() == LINE_LIMIT as usize && !bytes.ends_with(b"\n") {
                let _ = reader.skip_until(b'\n');
                Some("[Long output line omitted]".to_string())
            } else {
                clean.line(String::from_utf8_lossy(&bytes).trim_end())
            };
            if text.is_some_and(|text| lines.send(text).is_err()) {
                break;
            }
            bytes.clear();
        }
    });
    let mut tail = VecDeque::new();
    let mut take = |text: String| {
        line(&text);
        tail.push_back(text);
        if tail.len() > TAIL_LINES {
            tail.pop_front();
        }
    };
    let mut cancelled = false;
    let status = loop {
        // A send, not a drop, tells the watchdog to kill the group now.
        if !cancelled && cancel.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::SeqCst)) {
            cancelled = finished.send(()).is_ok();
        }
        match read.recv_timeout(Duration::from_millis(50)) {
            Ok(text) => take(text),
            Err(RecvTimeoutError::Disconnected) => break child.wait(),
            Err(RecvTimeoutError::Timeout) => {
                if let Some(status) = child.try_wait().transpose() {
                    break status;
                }
            }
        }
    };
    // What the command printed before it exited; a background process's later output is not waited for.
    let deadline = Instant::now() + DRAIN;
    while Instant::now() < deadline
        && let Ok(text) = read.recv_timeout(Duration::from_millis(100))
    {
        take(text);
    }
    drop(finished);
    let timed_out = watchdog.join().unwrap_or(false);
    Ok(Streamed { status: status.map_err(|error| format!("Cannot run {program}: {error}"))?, tail: tail.into(), timed_out, cancelled, program })
}

/// What a timeout kills: the child's process group by its id, the pid, on Unix; a job object on Windows.
#[cfg(unix)]
type Group = u32;
#[cfg(windows)]
type Group = crate::windows::Job;

/// Starts `command` in a process group of its own, so a timeout stops its children too.
#[cfg(unix)]
fn spawn_in_group(command: &mut Command) -> Result<(Child, Group), String> {
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::process::CommandExt as _;
        // process_group keeps posix_spawn available. Calling pre_exec in a CEF window
        // risks blocking forever in libSystem's atfork handlers.
        crate::prepare_spawn();
        command.process_group(0);
    }
    #[cfg(not(target_os = "macos"))]
    // SAFETY: setsid is async-signal-safe and touches no memory of the parent.
    unsafe {
        use std::os::unix::process::CommandExt as _;
        command.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let child = command.spawn().map_err(|error| format!("Cannot run {}: {error}", command.get_program().to_string_lossy()))?;
    let pid = child.id();
    Ok((child, pid))
}

/// Starts `command` in a job object of its own, which holds the processes it starts too. Not killed with its last
/// handle: a server the command started in the background outlives it, as on Unix.
#[cfg(windows)]
fn spawn_in_group(command: &mut Command) -> Result<(Child, Group), String> {
    let program = command.get_program().to_string_lossy().into_owned();
    crate::windows::ask_on_no_console(command);
    let mut child = command.spawn().map_err(|error| format!("Cannot run {program}: {error}"))?;
    match crate::windows::Job::for_child(&child, false) {
        Ok(job) => Ok((child, job)),
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            Err(format!("Cannot run {program} in a job: {error}"))
        }
    }
}

/// Kills `group` when the sender sends, or unless it drops within `limit`; the thread returns whether the clock did.
fn watch(group: Group, limit: Duration) -> (std::sync::mpsc::Sender<()>, std::thread::JoinHandle<bool>) {
    let (finished, watch) = std::sync::mpsc::channel::<()>();
    let watchdog = std::thread::spawn(move || match watch.recv_timeout(limit) {
        Err(RecvTimeoutError::Timeout) => {
            kill_group(&group);
            true
        }
        // A message, not a hang-up, is a cancellation: stopped, but not by the clock.
        Ok(()) => {
            kill_group(&group);
            false
        }
        Err(RecvTimeoutError::Disconnected) => false,
    });
    (finished, watchdog)
}

#[cfg(unix)]
fn kill_group(pid: &Group) {
    // SAFETY: a plain signal to the process group setsid made, the child's pid.
    unsafe { libc::kill(-(*pid as i32), libc::SIGKILL) };
}

#[cfg(windows)]
fn kill_group(job: &Group) {
    job.terminate();
}

/// The repository `dir` belongs to: its main checkout, even from a linked worktree, a submodule or a checkout with a
/// separate git dir.
pub fn repo_of(dir: &Path) -> Result<PathBuf, String> {
    let paths = git(dir, &["rev-parse", "--path-format=absolute", "--git-dir", "--git-common-dir", "--show-toplevel"])?;
    let [git_dir, common, toplevel] = paths.lines().collect::<Vec<_>>()[..] else { return Err(format!("git rev-parse gave {paths}")) };
    if git_dir == common {
        return Ok(git_path(toplevel));
    }
    // A linked worktree: the main checkout comes first in the list, except that git names the git dir itself there
    // when it sits apart from its checkout; then only `core.worktree` (a submodule's) knows the checkout.
    let list = git(dir, &["worktree", "list", "--porcelain", "-z"])?;
    let first = list.split('\0').next().and_then(|field| field.strip_prefix("worktree ")).unwrap_or_default();
    if !first.is_empty() && !same_dir(Path::new(first), Path::new(common)) {
        return Ok(git_path(first));
    }
    let checkout = git(Path::new(common), &["--git-dir", common, "rev-parse", "--show-toplevel"])
        .map_err(|_| format!("Cannot find the main checkout of {}: its git dir {common} is apart from it.", dir.display()))?;
    Ok(git_path(&checkout))
}

/// Where the new worktree of session `id` lives: `<root>/worktrees/<repo name>/<id>`.
pub fn worktree_path(root: &Path, repo: &Path, id: &str) -> PathBuf {
    worktrees_of(root, repo).join(id)
}

/// The folder that holds a folder per scratch session; it is also their `SessionMeta::project`.
pub fn scratch_root(root: &Path) -> PathBuf {
    root.join("scratch")
}

/// `GIT_CEILING_DIRECTORIES` with the store root added, so git looking for a repository from the scratch root or a
/// scratch folder stops below it. Worktrees under the root carry their own `.git` and are found before the ceiling.
pub fn git_ceiling(root: &Path) -> std::ffi::OsString {
    let inherited = std::env::var_os("GIT_CEILING_DIRECTORIES").unwrap_or_default();
    let mut dirs: Vec<PathBuf> = if inherited.is_empty() { Vec::new() } else { std::env::split_paths(&inherited).collect() };
    dirs.push(root.to_path_buf());
    std::env::join_paths(dirs).expect("no store path holds a colon")
}

/// Only device settings and administrator policy determine managed locations.
/// No project file can grant ownership of a different checkout.
fn device_locations(root: &Path) -> crate::store::Settings {
    let policy = crate::policy::read(&crate::policy::file()).unwrap_or_default();
    let user = read_json::<Value>(&root.join("settings.json")).ok().flatten().unwrap_or_default();
    crate::store::resolve(&[&policy.settings, &user, &policy.defaults]).unwrap_or_default()
}

pub(crate) fn worktrees_directory(setting: &str) -> Option<PathBuf> {
    let path = if let Some(tail) = setting.strip_prefix("~/") { std::env::home_dir()?.join(tail) } else { PathBuf::from(setting) };
    if !path.is_absolute() || path.parent().is_none() || path.components().any(|part| matches!(part, std::path::Component::ParentDir)) {
        return None;
    }
    match canonicalize(&path) {
        Ok(real) if real.parent().is_some() && real.is_dir() => Some(real),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && path.symlink_metadata().is_err() => Some(path),
        _ => None,
    }
}

/// The directory for new worktrees of `repo`.
pub fn worktrees_of(root: &Path, repo: &Path) -> PathBuf {
    worktrees_directory(&device_locations(root).worktrees_directory).unwrap_or_else(|| root.join("worktrees")).join(repo.file_name().unwrap_or_default())
}

/// Keep past locations visible for recovery, without following a swapped session or repository symlink.
pub fn managed_worktree_folder(root: &Path, repo: &Path, path: &Path) -> bool {
    let Some(parent) = path.parent() else { return false };
    if !path.symlink_metadata().is_ok_and(|info| info.is_dir()) || !parent.symlink_metadata().is_ok_and(|info| info.is_dir()) {
        return false;
    }
    let settings = device_locations(root);
    std::iter::once(root.join("worktrees")).chain(std::iter::once(&settings.worktrees_directory).chain(&settings.previous_worktrees_directories).filter_map(|dir| worktrees_directory(dir))).any(
        |base| {
            let expected = base.join(repo.file_name().unwrap_or_default());
            expected.symlink_metadata().is_ok_and(|info| info.is_dir()) && same_dir(parent, &expected)
        },
    )
}

/// The start-from choices: local branches, then remote ones, then tags, most recent commit first.
pub fn start_points(repo: &Path) -> Result<Vec<String>, String> {
    let refs = git(repo, &["for-each-ref", "--sort=-committerdate", "--format=%(refname)", "refs/heads", "refs/remotes", "refs/tags"])?;
    let names = refs.lines().filter(|name| !name.ends_with("/HEAD"));
    let short = |name: &str| ["refs/heads/", "refs/remotes/", "refs/tags/"].iter().find_map(|prefix| name.strip_prefix(prefix)).unwrap_or(name).to_string();
    Ok(names.map(short).collect())
}

/// The linked worktrees of `repo`, the main checkout left out.
pub fn worktrees(repo: &Path) -> Result<Vec<PathBuf>, String> {
    let list = git(repo, &["worktree", "list", "--porcelain", "-z"])?;
    Ok(list.split('\0').filter_map(|field| field.strip_prefix("worktree ")).map(git_path).filter(|path| !same_dir(path, repo)).collect())
}

impl Worktree {
    /// The worktree `dir` is in, with the base its session started from.
    pub fn of(dir: &Path) -> Result<Worktree, String> {
        let path = git_path(&git(dir, &["rev-parse", "--show-toplevel"])?);
        let repo = repo_of(dir)?;
        let branch = git(dir, &["branch", "--show-current"])?;
        let config = |key: &str| if branch.is_empty() { None } else { git(dir, &["config", "--get", &format!("branch.{branch}.{key}")]).ok() };
        // As a commit id: a cloned repo's config could name an option (`--output=...`) that later reaches git diff.
        let base = match config(BASE_KEY) {
            Some(base) => git(dir, &["rev-parse", "--verify", "--end-of-options", &format!("{base}^{{commit}}")])?,
            None => git(dir, &["rev-parse", "HEAD"])?,
        };
        let start_from = config(START_KEY).unwrap_or_default();
        Ok(Worktree { repo, path, branch, base, start_from })
    }

    /// Only these may be merged or discarded: a worktree the user made, or the main checkout, holds their own work.
    pub fn made_by_ade(&self) -> bool {
        !self.start_from.is_empty() && !same_dir(&self.path, &self.repo)
    }
}

fn same_dir(a: &Path, b: &Path) -> bool {
    canonicalize(a).ok().is_some_and(|a| canonicalize(b).ok().is_some_and(|b| a == b))
}

/// `remote` and `name` when `reference` is `<remote>/<name>` of a configured remote.
fn remote_branch<'a>(repo: &Path, reference: &'a str) -> Result<Option<(&'a str, &'a str)>, String> {
    let Some((remote, name)) = reference.split_once('/') else { return Ok(None) };
    Ok(git(repo, &["remote"])?.lines().any(|known| known == remote).then_some((remote, name)))
}

/// Mechanic 21, run off the UI thread: fetch a remote start point, add the worktree on a new branch, `name` after
/// the project's branch prefix, link the shared directories, copy the included ignored files, then run the setup
/// script if the user approved it in `root`. `consent` is the script text the user just approved, if any. `step`
/// hears each stage. A failure after the worktree was added takes it away again when that loses nothing; `job::run`
/// is the same with a log, the script's exit code and cancellation.
pub fn create(creation: &Creation, root: &Path, layers: &Layers, consent: Option<&str>, step: &mut dyn FnMut(Progress)) -> Result<Worktree, String> {
    let mut log = job::Log::none();
    let result = job::run(creation, root, layers, consent, &job::Control::default(), &mut log, &mut |event| match event {
        job::Event::Step { text } | job::Event::Warning { text, .. } => step(Progress::Step(text)),
        job::Event::Output { line } => step(Progress::Output(line)),
        job::Event::SetupFailed { failure } => step(Progress::SetupFailed(failure.message)),
        job::Event::Ready { .. } | job::Event::Done { .. } => {}
    });
    result.map(|created| created.worktree).map_err(|stop| match stop {
        job::Stop::Failed(failure) => failure.message,
        job::Stop::Cancelled(_) => "The worktree was cancelled.".into(),
    })
}

pub enum Progress {
    Step(String),
    /// A line the setup script printed, on stdout or stderr.
    Output(String),
    /// The setup script failed, with its last lines; the worktree is made all the same.
    SetupFailed(String),
    Done(Result<Worktree, String>),
}

// A cleanup script runs before Git unlinks the checkout. During that interval
// Git still reports the old branch, but the folder cannot take a new session.
static REMOVING: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

/// How the app ends what it started in a worktree: Windows keeps a folder a program runs in, and only there the
/// app sets it. An error stops the removal.
pub struct Vacate {
    /// Whether what runs in the folder may end. Asked before anything of a removal happens, and ends nothing.
    pub ask: VacateStep,
    /// Asks again and ends it, right before the removal, once every check has passed.
    pub end: VacateStep,
}
pub type VacateStep = Box<dyn Fn(&Path) -> Result<(), String> + Send + Sync>;
pub static VACATE: std::sync::OnceLock<Vacate> = std::sync::OnceLock::new();

/// Refuses while something runs in the worktree that a removal must not end, before the removal does anything.
fn may_vacate(path: &Path) -> Result<(), String> {
    match VACATE.get() {
        Some(vacate) => (vacate.ask)(&canonicalize(path).map_err(|error| error.to_string())?),
        None => Ok(()),
    }
}

struct Removing(PathBuf);

impl Removing {
    fn begin(path: &Path) -> Result<Self, String> {
        let path = canonicalize(path).map_err(|error| error.to_string())?;
        let mut paths = REMOVING.lock().unwrap();
        if paths.contains(&path) {
            return Err("This worktree is already being removed.".into());
        }
        paths.push(path.clone());
        Ok(Self(path))
    }

    /// Ends what runs in the folder. Called once nothing but Windows can refuse the removal any more.
    fn vacate(&self) -> Result<(), String> {
        VACATE.get().map_or(Ok(()), |vacate| (vacate.end)(&self.0))?;
        #[cfg(windows)]
        for folder in std::iter::once(self.0.clone()).chain(pull_request::of(&self.0).map(|found| found.start)) {
            crate::windows::wait_unused(&folder, Duration::from_secs(10))?;
        }
        Ok(())
    }
}

impl Drop for Removing {
    fn drop(&mut self) {
        REMOVING.lock().unwrap().retain(|path| path != &self.0);
    }
}

/// Whether the folder `cwd` is `folder`, a path of `canonicalize`, or below it.
pub fn inside(cwd: &str, folder: &Path) -> bool {
    canonicalize(cwd).is_ok_and(|dir| dir.starts_with(folder))
}

/// A checkout being removed cannot take new threads, even in a subfolder.
pub fn checkout_available(path: &Path) -> bool {
    canonicalize(path).is_ok_and(|dir| dir.is_dir() && !REMOVING.lock().unwrap().iter().any(|root| dir.starts_with(root)))
}

fn writing() -> MutexGuard<'static, ()> {
    GIT_WRITES.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A worktree to create: in `repo`, at `path`, on a branch named `name` after the prefix, from `start_from`.
pub struct Creation {
    pub repo: PathBuf,
    pub path: PathBuf,
    /// The branch name after the project's prefix: the session id.
    pub name: String,
    pub start_from: String,
}

/// `create` on its own thread; the receiver hears each step and the result, and closes when the thread ends.
pub fn create_in_background(creation: Creation, root: PathBuf, layers: Layers, consent: Option<String>) -> async_channel::Receiver<Progress> {
    let (progress, steps) = async_channel::unbounded();
    std::thread::spawn(move || {
        let result = create(&creation, &root, &layers, consent.as_deref(), &mut |step| drop(progress.send_blocking(step)));
        let _ = progress.send_blocking(Progress::Done(result));
    });
    steps
}

/// Creates the parent directories of `target`, refused when a link already in the worktree leads them outside it.
fn make_parent_inside(worktree: &Path, target: &Path) -> Result<(), String> {
    let parent = target.parent().expect("a path under the worktree has a parent");
    let mut existing = parent;
    while existing.symlink_metadata().is_err() {
        existing = existing.parent().expect("the worktree itself exists");
    }
    let inside = canonicalize(existing).ok().zip(canonicalize(worktree).ok()).is_some_and(|(existing, worktree)| existing.starts_with(worktree));
    if !inside {
        return Err(format!("{} leads outside the worktree through a link", parent.display()));
    }
    std::fs::create_dir_all(parent).map_err(|error| format!("Cannot create {}: {error}", parent.display()))
}

/// Links each shared path of the main checkout into the worktree, and keeps the link out of `git status`: an ignore
/// rule like `node_modules/` matches a directory, not a link to one.
fn share(repo: &Path, path: &Path, shared: &[String]) -> Result<(), String> {
    let mut excluded = Vec::new();
    for name in shared {
        let (source, link) = (repo.join(name), path.join(name));
        if !source.exists() || link.symlink_metadata().is_ok() {
            continue;
        }
        make_parent_inside(path, &link).map_err(|error| format!("agent.json: shared path {name}: {error}"))?;
        symlink(&source, &link)?;
        if git(path, &["check-ignore", "-q", "--no-index", name]).is_err() {
            excluded.push(format!("/{name}"));
        }
    }
    if excluded.is_empty() {
        return Ok(());
    }
    let exclude = PathBuf::from(git(path, &["rev-parse", "--path-format=absolute", "--git-common-dir"])?).join("info/exclude");
    let mut text = std::fs::read_to_string(&exclude).unwrap_or_default();
    for line in excluded {
        if text.lines().any(|known| known == line) {
            continue;
        }
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&line);
        text.push('\n');
    }
    std::fs::create_dir_all(exclude.parent().expect("info/exclude has a parent")).map_err(|error| error.to_string())?;
    std::fs::write(&exclude, text).map_err(|error| format!("Cannot write {}: {error}", exclude.display()))
}

#[cfg(unix)]
fn symlink(source: &Path, link: &Path) -> Result<(), String> {
    std::os::unix::fs::symlink(source, link).map_err(|error| format!("Cannot link {}: {error}", link.display()))
}

#[cfg(windows)]
fn symlink(source: &Path, link: &Path) -> Result<(), String> {
    std::os::windows::fs::symlink_dir(source, link).map_err(|error| format!("Cannot link {}: {error}", link.display()))
}

/// The ignored files of the main checkout that `.worktreeinclude` matches, by path relative to the repo.
fn included_files(repo: &Path) -> Result<Vec<String>, String> {
    if !repo.join(".worktreeinclude").is_file() {
        return Ok(Vec::new());
    }
    let included = git(repo, &["ls-files", "-z", "--others", "--ignored", "--exclude-from=.worktreeinclude"])?;
    if included.is_empty() {
        return Ok(Vec::new());
    }
    // check-ignore exits 1 when it matches nothing.
    let ignored = run(git_command(repo, &["check-ignore", "-z", "--stdin"]), Some(included.as_bytes()), LOCAL_LIMIT)?;
    if !matches!(ignored.status.code(), Some(0 | 1)) {
        return Err(format!("git check-ignore failed: {}", String::from_utf8_lossy(&ignored.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&ignored.stdout).split('\0').filter(|name| !name.is_empty()).map(String::from).collect())
}

/// Copies the ignored files of the main checkout that `.worktreeinclude` matches. A target that is a link, or sits
/// under one (a shared directory, a tracked link), is skipped: the copy would write through it.
fn copy_included(repo: &Path, path: &Path) -> Result<(), String> {
    for name in included_files(repo)? {
        let target = path.join(&name);
        if target.symlink_metadata().is_ok_and(|meta| meta.file_type().is_symlink()) || make_parent_inside(path, &target).is_err() {
            continue;
        }
        std::fs::copy(repo.join(&name), &target).map_err(|error| format!("Cannot copy {name}: {error}"))?;
    }
    Ok(())
}

/// The git object hash of `script`: a changed script is a new approval.
fn script_hash(script: &str) -> Result<String, String> {
    let output = run(git_command(Path::new("."), &["hash-object", "--stdin"]), Some(script.as_bytes()), LOCAL_LIMIT)?;
    let hash = String::from_utf8_lossy(&output.stdout).trim().to_string();
    // An empty hash would match every script.
    if !output.status.success() || hash.is_empty() {
        return Err(format!("git hash-object failed: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    Ok(hash)
}

#[derive(Deserialize, Serialize, PartialEq)]
struct Approval {
    repo: PathBuf,
    hash: String,
}

fn approvals(root: &Path) -> Result<Vec<Approval>, String> {
    Ok(read_json(&root.join(APPROVALS))?.unwrap_or_default())
}

/// Whether the user allowed `script` of `repo` to run, in this exact text.
pub fn approved(root: &Path, repo: &Path, script: &str) -> Result<bool, String> {
    let approval = Approval { repo: repo.to_path_buf(), hash: script_hash(script)? };
    Ok(approvals(root)?.contains(&approval))
}

/// Replaces the approvals through a temporary file and a rename, so a crash never leaves a torn list.
fn store_approvals(root: &Path, list: &[Approval]) -> Result<(), String> {
    std::fs::create_dir_all(root).map_err(|error| format!("Cannot create {}: {error}", root.display()))?;
    let (path, temporary) = (root.join(APPROVALS), root.join(format!("{APPROVALS}.tmp")));
    std::fs::write(&temporary, serde_json::to_vec_pretty(list).expect("approvals serialize")).map_err(|error| format!("Cannot write {}: {error}", temporary.display()))?;
    std::fs::rename(&temporary, &path).map_err(|error| format!("Cannot replace {}: {error}", path.display()))
}

/// Records the approval.
pub fn approve(root: &Path, repo: &Path, script: &str) -> Result<(), String> {
    let _approving = APPROVING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut list = approvals(root)?;
    let approval = Approval { repo: repo.to_path_buf(), hash: script_hash(script)? };
    if list.contains(&approval) {
        return Ok(());
    }
    list.push(approval);
    store_approvals(root, &list)
}

/// Takes the approval of exactly this text back; whether there was one.
pub fn revoke(root: &Path, repo: &Path, script: &str) -> Result<bool, String> {
    let _approving = APPROVING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut list = approvals(root)?;
    let approval = Approval { repo: repo.to_path_buf(), hash: script_hash(script)? };
    let before = list.len();
    list.retain(|known| *known != approval);
    if list.len() == before {
        return Ok(false);
    }
    store_approvals(root, &list)?;
    Ok(true)
}

/// Whether `script` runs: it was approved before, or now as `consent`, the text the user saw. A script edited since
/// the user saw it stays unapproved.
fn will_run(root: &Path, repo: &Path, script: &str, consent: Option<&str>) -> Result<bool, String> {
    if script.is_empty() {
        return Ok(false);
    }
    if let Some(seen) = consent {
        approve(root, repo, seen)?;
    }
    approved(root, repo, script)
}

pub enum Script {
    Setup,
    Cleanup,
}

/// A script the user has not approved in this exact text, and the file that asks for it.
pub struct Ask {
    pub script: String,
    pub file: &'static str,
}

/// The `script` of `repo` when it needs the user's approval first.
pub fn to_ask(root: &Path, repo: &Path, layers: &Layers, script: Script) -> Result<Option<Ask>, String> {
    let project = ProjectFile::read(repo, layers)?;
    let (script, file) = match script {
        Script::Setup => (project.scripts.setup, project.setup_file),
        Script::Cleanup => (project.scripts.cleanup, project.cleanup_file),
    };
    if script.is_empty() || approved(root, repo, &script)? {
        return Ok(None);
    }
    Ok(Some(Ask { script, file }))
}

/// Runs `script` with `sh` in the worktree, each output line to `output`; `ADE_REPO` names the main checkout. A failure
/// carries the output's end.
fn run_script(script: &str, repo: &Path, path: &Path, output: &mut dyn FnMut(&str)) -> Result<(), String> {
    let mut command = Command::new("sh");
    command.args(["-c", script]).current_dir(path).env("ADE_REPO", repo).env_remove("GIT_DIR").env_remove("GIT_WORK_TREE").env_remove("GIT_INDEX_FILE");
    let script = crate::log::redact(script);
    let (status, tail) = run_streaming(command, LOCAL_LIMIT, output).map_err(|error| format!("`{script}`: {error}"))?;
    if status.success() {
        return Ok(());
    }
    Err(format!("`{script}` failed ({status}):\n{}", tail.join("\n")))
}

/// The files with uncommitted changes, every untracked one included, a rename by its new name.
pub fn uncommitted(path: &Path) -> Result<Vec<String>, String> {
    Ok(files(path)?.into_iter().map(|(file, _)| file).collect())
}

/// Each file with uncommitted changes, and whether some of its changes are staged.
pub fn files(path: &Path) -> Result<Vec<(String, bool)>, String> {
    let status = git(path, &["status", "--porcelain", "-z", "--untracked-files=all"])?;
    let mut entries = status.split('\0').filter(|entry| !entry.is_empty());
    let mut files = Vec::new();
    while let Some(entry) = entries.next() {
        if entry.starts_with('R') || entry.starts_with('C') {
            // The old name follows as its own entry.
            entries.next();
        }
        let staged = !matches!(entry.as_bytes().first(), Some(b' ' | b'?'));
        files.push((entry.get(3..).unwrap_or_default().to_string(), staged));
    }
    // By path: git lists untracked files last, so a file would jump when it is staged.
    files.sort();
    Ok(files)
}

/// The files a merge, rebase or cherry-pick left conflicted, relative to the worktree's root.
pub fn conflicts(path: &Path) -> Result<Vec<String>, String> {
    let names = git(path, &["diff", "--name-only", "--no-relative", "--diff-filter=U", "-z"])?;
    Ok(names.split('\0').filter(|name| !name.is_empty()).map(String::from).collect())
}

/// Stages all of `file`'s changes, or unstages them.
pub fn stage(worktree: &Worktree, file: &str, staged: bool) -> Result<(), String> {
    let args: &[&str] = if staged { &["add", "--all", "--", file] } else { &["restore", "--staged", "--", file] };
    git(&worktree.path, args).map(drop)
}

/// Commits what is staged with `message`.
pub fn commit_staged(worktree: &Worktree, message: &str) -> Result<(), String> {
    git(&worktree.path, &["commit", "--message", message]).map(drop)
}

/// The worktree of session `id` in `dir` and the project's branch prefix, while it still has the branch ADE made for
/// it, not pushed: one `name_branch` may rename.
pub fn unnamed_branch(dir: &Path, id: &str, layers: &Layers) -> Option<(Worktree, String)> {
    let worktree = Worktree::of(dir).ok()?;
    let prefix = ProjectFile::read(&worktree.repo, layers).ok()?.worktree.branch_prefix;
    let old = format!("{prefix}{id}");
    let unnamed = worktree.made_by_ade() && worktree.branch == old && git(dir, &["config", "--get", &format!("branch.{old}.remote")]).is_err();
    unnamed.then_some((worktree, prefix))
}

/// Renames the branch ADE made for session `id` to the project's prefix and a slug of `name`, once and before a push;
/// git moves the worktree's HEAD and the branch's config, `adeBase` and `adeStartFrom` with it. None when there is
/// nothing to rename, `name` has no word, or a turn of another session runs in the worktree (`busy`).
pub fn name_branch(dir: &Path, id: &str, name: &str, layers: &Layers, busy: &[PathBuf]) -> Result<Option<String>, String> {
    let Some((worktree, prefix)) = unnamed_branch(dir, id, layers) else { return Ok(None) };
    if not_in_use(&worktree, busy, false).is_err() {
        return Ok(None);
    }
    let words: Vec<String> = name.lines().next().unwrap_or_default().split(|c: char| !c.is_ascii_alphanumeric()).filter(|word| !word.is_empty()).take(5).map(str::to_ascii_lowercase).collect();
    let mut slug = words.join("-");
    slug.truncate(40);
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() {
        return Ok(None);
    }
    rename_generated(dir, id, layers, &format!("{prefix}{slug}"))
}

/// Apply a validated suggestion only to the same unpushed, unnamed checkout.
pub fn rename_generated(dir: &Path, id: &str, layers: &Layers, proposed: &str) -> Result<Option<String>, String> {
    let _writing = writing();
    let Some((tree, _)) = unnamed_branch(dir, id, layers) else { return Ok(None) };
    let preview = plan::preview_branch(&tree.repo, "", proposed);
    let new = if preview.taken {
        let Some(free) = preview.suggestion else { return Ok(None) };
        free
    } else if preview.error.is_some() || protected(proposed) {
        return Ok(None);
    } else {
        preview.name
    };
    git(dir, &["branch", "-m", &tree.branch, &new])?;
    Ok(Some(new))
}

/// The ignored files `worktree remove --force` deletes with the worktree, a folder as one entry, the shared links
/// left out; past `IGNORED_SHOWN` the last line says how many more.
pub fn ignored(worktree: &Worktree) -> Result<Vec<String>, String> {
    let mut names = ignored_entries(worktree)?;
    if names.len() > IGNORED_SHOWN {
        let more = names.len() - IGNORED_SHOWN;
        names.truncate(IGNORED_SHOWN);
        names.push(format!("and {more} more"));
    }
    Ok(names)
}

/// Complete list for clients that compare the confirmation before removal.
pub fn ignored_entries(worktree: &Worktree) -> Result<Vec<String>, String> {
    let listed = git(&worktree.path, &["ls-files", "-z", "--others", "--ignored", "--exclude-standard", "--directory"])?;
    let is_link = |name: &str| worktree.path.join(name.trim_end_matches('/')).symlink_metadata().is_ok_and(|meta| meta.file_type().is_symlink());
    let mut names: Vec<String> = listed.split('\0').filter(|name| !name.is_empty() && !is_link(name)).map(String::from).collect();
    names.sort();
    Ok(names)
}

/// What a discard loses: uncommitted files, then commits neither on the start-from ref nor pushed anywhere.
pub fn at_risk(worktree: &Worktree) -> Result<Vec<String>, String> {
    let mut risk = uncommitted(&worktree.path)?;
    if worktree.branch.is_empty() {
        return Ok(risk);
    }
    let branch = format!("refs/heads/{}", worktree.branch);
    // As a commit id: a ref named like an option must not reach `git log` as one.
    let start = git(&worktree.repo, &["rev-parse", "--verify", "--quiet", "--end-of-options", &format!("{}^{{commit}}", worktree.start_from)]).unwrap_or_default();
    let mut args = vec!["log", "--format=commit %h %s", &branch, "--not", "--remotes", &worktree.base];
    if !start.is_empty() {
        args.push(&start);
    }
    risk.extend(git(&worktree.repo, &args)?.lines().map(String::from));
    Ok(risk)
}

/// Removes the worktree and its branch, unless it would lose something not in `confirmed`, the list the user saw;
/// then it removes nothing and returns the new list. `consent` approves the cleanup script.
pub fn discard(worktree: &Worktree, confirmed: &[String], consent: Option<&str>, root: &Path, layers: &Layers) -> Result<Discard, String> {
    if !worktree.made_by_ade() {
        return Err("Agent did not create this worktree, so it does not remove it.".into());
    }
    let risk = at_risk(worktree)?;
    if risk.iter().any(|item| !confirmed.contains(item)) {
        return Ok(Discard::Confirm(risk));
    }
    let (cleanup, run_cleanup, layout) = removal_commands(worktree, consent, root, layers)?;
    remove(worktree, &cleanup, run_cleanup, true, layout.as_deref()).map(Discard::Removed)
}

/// The cleanup script, whether it runs, and the project's own remove command. An error refuses the removal.
fn removal_commands(worktree: &Worktree, consent: Option<&str>, root: &Path, layers: &Layers) -> Result<(String, bool, Option<String>), String> {
    let cleanup = ProjectFile::read(&worktree.repo, layers)?.scripts.cleanup;
    // It would run the pull request's files, and no setup of the project ran there.
    let run_cleanup = pull_request::of(&worktree.path).is_none() && will_run(root, &worktree.repo, &cleanup, consent)?;
    Ok((cleanup, run_cleanup, custom::preflight_remove(root, worktree, layers)?))
}

/// Refuses a merge before anything changes: not ADE's worktree, no branch, uncommitted files, a broken agent.json, a
/// session in it that the removal after the merge must not end.
pub fn merge_check(worktree: &Worktree, layers: &Layers) -> Result<(), String> {
    if !worktree.made_by_ade() || worktree.branch.is_empty() {
        return Err("Only a worktree Agent created on a branch can be merged.".into());
    }
    if !uncommitted(&worktree.path)?.is_empty() {
        return Err("The worktree has uncommitted changes; commit or discard them first.".into());
    }
    ProjectFile::read(&worktree.repo, layers)?;
    may_vacate(&worktree.path)
}

/// Merges the worktree's branch into the branch it started from, then removes worktree and branch; returns the
/// cleanup script's failure, if any. The target is merged in its own checkout when it has one, else as a ref update.
pub fn merge(worktree: &Worktree, consent: Option<&str>, root: &Path, layers: &Layers) -> Result<Option<String>, String> {
    merge_check(worktree, layers)?;
    let (cleanup, run_cleanup, layout) = removal_commands(worktree, consent, root, layers)?;
    let target = merge_target(worktree)?;
    match checkout_of(&worktree.repo, &target)? {
        Some(checkout) => {
            if !uncommitted(&checkout)?.is_empty() {
                return Err(format!("{} has uncommitted changes; the merge into {target} would mix with them.", checkout.display()));
            }
            if let Err(error) = git(&checkout, &["merge", "--no-edit", "--end-of-options", &worktree.branch]) {
                let _ = git(&checkout, &["merge", "--abort"]);
                return Err(error);
            }
        }
        None => merge_without_checkout(&worktree.repo, &target, &worktree.branch)?,
    }
    // Not forced: a file written since the check above keeps the worktree.
    remove(worktree, &cleanup, run_cleanup, false, layout.as_deref()).map_err(|error| format!("Merged {} into {target}, but the worktree stays: {error}", worktree.branch))
}

/// Refuses while a turn of another session runs in `busy`: in the worktree, which a removal takes away, or, for a
/// merge, in the checkout whose files the merge changes.
pub fn not_in_use(worktree: &Worktree, busy: &[PathBuf], merging: bool) -> Result<(), String> {
    let used = removal_paths(worktree, merging)?;
    check_occupancy(&used, busy)
}

/// Both sides of a merge must stay idle until the checkout is released.
pub fn removal_paths(worktree: &Worktree, merging: bool) -> Result<Vec<PathBuf>, String> {
    let mut used = vec![worktree.path.clone()];
    if merging && let Some(checkout) = checkout_of(&worktree.repo, &merge_target(worktree)?)? {
        used.push(checkout);
    }
    Ok(used)
}

pub fn check_occupancy(used: &[PathBuf], busy: &[PathBuf]) -> Result<(), String> {
    let canonical = |path: &Path| canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    match used.iter().find(|path| busy.iter().any(|dir| canonical(dir).starts_with(canonical(path)))) {
        Some(path) => Err(format!("Another session's turn runs in {}; wait until it ends.", path.display())),
        None => Ok(()),
    }
}

/// The local branch a merge lands on: the start-from branch, or the local branch of a remote start-from ref.
fn merge_target(worktree: &Worktree) -> Result<String, String> {
    let start = &worktree.start_from;
    let local = |name: &str| git(&worktree.repo, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{name}")]).is_ok();
    if local(start) {
        return Ok(start.clone());
    }
    if let Some((_, name)) = remote_branch(&worktree.repo, start)? {
        if local(name) {
            return Ok(name.to_string());
        }
        return Err(format!("The worktree started from {start}, but there is no local branch {name} to merge into."));
    }
    Err(format!("The worktree started from {start}, which is not a branch; Agent merges only into a branch."))
}

/// The checkout that has `branch` out, if any.
fn checkout_of(repo: &Path, branch: &str) -> Result<Option<PathBuf>, String> {
    let wanted = format!("branch refs/heads/{branch}");
    let mut path = None;
    for field in git(repo, &["worktree", "list", "--porcelain", "-z"])?.split('\0') {
        if let Some(found) = field.strip_prefix("worktree ") {
            path = Some(git_path(found));
        } else if field == wanted {
            return Ok(path);
        }
    }
    Ok(None)
}

/// Fast-forwards `target` to `branch`, or writes the merge commit with `merge-tree`; a conflict changes nothing.
fn merge_without_checkout(repo: &Path, target: &str, branch: &str) -> Result<(), String> {
    let target_ref = format!("refs/heads/{target}");
    let old = git(repo, &["rev-parse", &target_ref])?;
    let new = git(repo, &["rev-parse", &format!("refs/heads/{branch}")])?;
    // Git 2.43 can report a clean merge with a missing input tree. Check the exact
    // commits we will use before either merge-tree or a fast-forward can move the ref.
    for head in [&old, &new] {
        git(repo, &["cat-file", "-e", &format!("{head}^{{tree}}")]).map_err(|error| format!("git merge-tree cannot read the input tree: {error}"))?;
    }
    if git(repo, &["merge-base", "--is-ancestor", &old, &new]).is_ok() {
        return git(repo, &["update-ref", &target_ref, &new, &old]).map(drop);
    }
    let args = ["merge-tree", "--write-tree", &old, &new];
    let output = git_raw(repo, &args)?;
    match output.status.code() {
        Some(0) => {}
        Some(1) => return Err(format!("{branch} conflicts with {target}; merge it by hand.")),
        _ => return Err(format!("git {} failed: {}", args.join(" "), String::from_utf8_lossy(&output.stderr).trim())),
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let tree = stdout.lines().next().unwrap_or_default();
    let message = format!("Merge branch '{branch}' into {target}");
    let commit = git(repo, &["commit-tree", tree, "-p", &old, "-p", &new, "-m", &message])?;
    git(repo, &["update-ref", &target_ref, &commit, &old]).map(drop)
}

/// Runs the cleanup script when `run_cleanup`, then removes the worktree and its branch. A failing script does not
/// stop the removal; its error comes back.
/// Bulk deletion never forces Git, never removes ignored files and never approves scripts.
/// Revalidate after cleanup, which can run arbitrary approved project commands.
pub fn sweep_clean(worktree: &Worktree, head: &str, root: &Path, layers: &Layers) -> Result<(), String> {
    let removing = Removing::begin(&worktree.path)?;
    if custom::declared(&worktree.repo, custom::REMOVE)?.is_some() {
        return Err("Use the individual worktree removal to review this project's layout command.".into());
    }
    let check = || -> Result<(), String> {
        let now = Worktree::of(&worktree.path)?;
        if !now.made_by_ade() || now.repo != worktree.repo || now.branch != worktree.branch || now.branch.is_empty() || git(&now.path, &["rev-parse", "HEAD"])? != head {
            return Err("The checkout changed since review.".into());
        }
        if !at_risk(&now)?.is_empty() || !ignored_entries(&now)?.is_empty() {
            return Err("The checkout now contains local work.".into());
        }
        Ok(())
    };
    check()?;
    let cleanup = ProjectFile::read(&worktree.repo, layers)?.scripts.cleanup;
    if pull_request::of(&worktree.path).is_none() && will_run(root, &worktree.repo, &cleanup, None)? {
        may_vacate(&worktree.path)?;
        run_script(&cleanup, &worktree.repo, &worktree.path, &mut |_| {})?;
        check()?;
    }
    removing.vacate()?;
    let _writing = writing();
    check()?;
    git(&worktree.repo, &["worktree", "remove", &worktree.path.to_string_lossy()])?;
    // update-ref checks the old commit atomically, but unlike branch -D it leaves the
    // ownership marker behind. A later manual branch with this name must not inherit it.
    git(&worktree.repo, &["config", "--local", "--unset-all", &format!("branch.{}.{START_KEY}", worktree.branch)])?;
    git(&worktree.repo, &["config", "--local", "--unset-all", &format!("branch.{}.{BASE_KEY}", worktree.branch)])?;
    git(&worktree.repo, &["update-ref", "-d", &format!("refs/heads/{}", worktree.branch), head])?;
    Ok(())
}

fn remove(worktree: &Worktree, cleanup: &str, run_cleanup: bool, force: bool, layout: Option<&str>) -> Result<Option<String>, String> {
    let removing = Removing::begin(&worktree.path)?;
    removing.vacate()?;
    let notice = if run_cleanup { run_script(cleanup, &worktree.repo, &worktree.path, &mut |_| {}).err() } else { None };
    if let Some(text) = layout {
        let head = git(&worktree.path, &["rev-parse", "HEAD"])?;
        custom::execute(text, &worktree.repo, &worktree.path, &worktree.branch, &worktree.start_from, ".", None)?;
        if !worktree.path.exists() {
            if plan::list_worktrees(&worktree.repo)?.iter().any(|entry| entry.path == worktree.path) {
                return Err("The layout command left a Git worktree registration behind. Review it before pruning.".into());
            }
            if git(&worktree.repo, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{}", worktree.branch)]).is_ok_and(|value| value == head) {
                git(&worktree.repo, &["branch", "-D", &worktree.branch])?;
            }
            return Ok(notice);
        }
        let current = Worktree::of(&worktree.path)?;
        if current.repo != worktree.repo || current.branch != worktree.branch || !current.made_by_ade() || git(&worktree.path, &["rev-parse", "HEAD"])? != head {
            return Err("The worktree changed during its layout command. Review the checkout before removing it.".into());
        }
    }
    let path = worktree.path.to_string_lossy();
    let mut args = vec!["worktree", "remove"];
    if force {
        args.push("--force");
    }
    args.push(&path);
    let _writing = writing();
    git(&worktree.repo, &args)?;
    // -D: after a merge into a branch the main checkout does not have out, -d would call the branch unmerged.
    git(&worktree.repo, &["branch", "-D", &worktree.branch])?;
    Ok(notice)
}

/// Branches ADE never pushes to.
pub fn protected(branch: &str) -> bool {
    matches!(branch, "main" | "master" | "develop") || branch.starts_with("release/")
}

/// Pushes the worktree's branch to its remote under the same name, refused for a protected branch and for the one
/// the remote's `HEAD` names (`trunk`, `production`).
pub fn push(worktree: &Worktree, force_with_lease: bool) -> Result<(), String> {
    let branch = &worktree.branch;
    if branch.is_empty() {
        return Err("HEAD is detached; there is no branch to push.".into());
    }
    let remote = push_remote(&worktree.path, branch)?;
    let default = git(&worktree.path, &["symbolic-ref", "--quiet", "--short", &format!("refs/remotes/{remote}/HEAD")]).unwrap_or_default();
    if protected(branch) || default.strip_prefix(&format!("{remote}/")) == Some(branch.as_str()) {
        return Err(format!("Agent does not push to {branch}."));
    }
    let mut args = vec!["push"];
    if force_with_lease {
        args.push("--force-with-lease");
    }
    args.extend([remote.as_str(), branch]);
    // The upstream is set apart from the push, so the config lock is not held while the network is slow.
    git_within(&worktree.path, &args, NETWORK_LIMIT)?;
    let _writing = writing();
    git(&worktree.path, &["branch", &format!("--set-upstream-to={remote}/{branch}"), branch]).map(drop)
}

/// The remote `branch` tracks, else `origin`, else the repo's only remote.
fn push_remote(dir: &Path, branch: &str) -> Result<String, String> {
    if let Ok(remote) = git(dir, &["config", "--get", &format!("branch.{branch}.remote")])
        && remote != "."
    {
        return Ok(remote);
    }
    let remotes = git(dir, &["remote"])?;
    match remotes.lines().collect::<Vec<_>>()[..] {
        [only] => Ok(only.to_string()),
        _ => Ok("origin".into()),
    }
}

/// Opens a pull request, a draft when `draft`, from the worktree's pushed branch with `gh`, the program `gh` names;
/// returns its URL. The body ends with the "Open in Agent" link. Title, body and branch go as `--flag=value` and the
/// body on stdin, so text that starts with `-` stays text.
pub fn create_pr(worktree: &Worktree, gh: &str, title: &str, body: &str, draft: bool) -> Result<String, String> {
    if worktree.branch.is_empty() {
        return Err("HEAD is detached; there is no branch to open a pull request from.".into());
    }
    let mut command = gh_command(gh, &worktree.path);
    command.args(["pr", "create", &format!("--head={}", worktree.branch), &format!("--title={title}"), "--body-file=-"]);
    if draft {
        command.arg("--draft");
    }
    let body = format!("{body}\n\n{}", open_in_ade(&worktree.branch));
    let output = run(command, Some(body.trim_start().as_bytes()), NETWORK_LIMIT)?;
    if !output.status.success() {
        return Err(format!("gh pr create failed: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    // Only an https URL: the pane opens it in the browser on a click.
    let url = stdout.lines().rev().map(str::trim).find(|line| line.starts_with("https://"));
    url.map(String::from).ok_or_else(|| format!("gh pr create printed no URL: {}", stdout.trim()))
}

/// A `gh` command that cannot prompt and ignores the repository of a hook ADE was started from.
pub fn gh_command(gh: &str, dir: &Path) -> Command {
    let mut command = Command::new(gh);
    command.env("GH_PROMPT_DISABLED", "1").env_remove("GIT_DIR").env_remove("GIT_WORK_TREE").env_remove("GIT_INDEX_FILE");
    if let Some(found) = pull_request::start_in(&mut command, dir) {
        command.env("GIT_WORK_TREE", found.worktree);
    }
    command
}

/// The branch checked out in `dir`; None when HEAD is detached or `dir` is not in a repository.
pub fn branch(dir: &Path) -> Option<String> {
    git(dir, &["branch", "--show-current"]).ok().filter(|branch| !branch.is_empty())
}

/// The pull request open from a branch, with its checks as `gh`'s `statusCheckRollup`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PullRequest {
    pub number: u64,
    pub url: String,
    pub checks: serde_json::Value,
    /// The issues it closes when merged, number and URL.
    pub issues: Vec<(u64, String)>,
}

/// The pull request open from the branch of `dir`; None when there is none, or `gh` fails or takes longer than
/// `PR_VIEW_LIMIT`.
pub fn pull_request(dir: &Path, gh: &str) -> Option<PullRequest> {
    let mut command = gh_command(gh, dir);
    command.args(["pr", "view", "--json", "number,url,statusCheckRollup,closingIssuesReferences"]);
    let output = run(command, None, PR_VIEW_LIMIT).ok().filter(|output| output.status.success())?;
    let pr: serde_json::Value = serde_json::from_slice(&output.stdout).ok()?;
    let issues = pr["closingIssuesReferences"].as_array().into_iter().flatten().filter_map(|issue| Some((issue["number"].as_u64()?, issue["url"].as_str()?.to_string()))).collect();
    Some(PullRequest { number: pr["number"].as_u64()?, url: pr["url"].as_str()?.into(), checks: pr["statusCheckRollup"].clone(), issues })
}

/// The open pull requests of the repository of `dir`, number and title; none when `gh` fails or `dir` has no remote.
pub fn open_pull_requests(dir: &Path, gh: &str) -> Vec<(u64, String)> {
    let mut command = gh_command(gh, dir);
    command.args(["pr", "list", "--state", "open", "--limit", "100", "--json", "number,title"]);
    let Some(output) = run(command, None, PR_VIEW_LIMIT).ok().filter(|output| output.status.success()) else { return Vec::new() };
    let listed: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap_or_default();
    listed.iter().filter_map(|pr| Some((pr["number"].as_u64()?, pr["title"].as_str()?.to_string()))).collect()
}

/// Pull request `number` of the repository of `repo` as Markdown, its title, body and diff, written to `path` for a
/// prompt to attach.
pub fn write_pull_request(repo: &Path, gh: &str, number: u64, path: &Path) -> Result<(), String> {
    let read = |args: &[&str]| {
        let mut command = gh_command(gh, repo);
        command.args(args);
        let output = run(command, None, PR_VIEW_LIMIT)?;
        if !output.status.success() {
            return Err(format!("gh {} {} failed: {}", args[0], args[1], String::from_utf8_lossy(&output.stderr).trim()));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    };
    let number_arg = number.to_string();
    let pr: serde_json::Value = serde_json::from_str(&read(&["pr", "view", &number_arg, "--json", "title,body"])?).map_err(|error| format!("gh pr view printed no JSON: {error}"))?;
    let mut diff = read(&["pr", "diff", &number_arg])?;
    if diff.len() > PR_DIFF_BYTES {
        diff.truncate(crate::event::floor_char_boundary(&diff, PR_DIFF_BYTES));
        diff.push_str("\n[The diff is cut here, at 64,000 bytes.]\n");
    }
    let (title, body) = (pr["title"].as_str().unwrap_or_default(), pr["body"].as_str().unwrap_or_default());
    let text = format!("# Pull request #{number}: {title}\n\n{body}\n\n```diff\n{diff}```\n");
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|error| format!("Cannot create {}: {error}", dir.display()))?;
    }
    std::fs::write(path, text).map_err(|error| format!("Cannot write {}: {error}", path.display()))
}

/// The "Open in Agent" line of a pull request body: a prompt link that opens a draft asking to go on with the branch.
/// GitHub drops links of schemes it does not know, so it links `site/open/`, which forwards to `agent://new`.
pub fn open_in_ade(branch: &str) -> String {
    let prompt = format!("Check out the branch {branch} and continue the work on it.");
    let mut encoded = String::new();
    for byte in prompt.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    format!("[Open in Agent](https://agent.rokartur.com/open/?prompt={encoded})")
}

/// Where `reference` and the worktree's HEAD part: the commit the diff is taken against when the user picks it.
pub fn merge_base(dir: &Path, reference: &str) -> Result<String, String> {
    let commit = git(dir, &["rev-parse", "--verify", "--end-of-options", &format!("{reference}^{{commit}}")])?;
    git(dir, &["merge-base", &commit, "HEAD"])
}

/// The editors and terminals "Open in" looks for, by their app name, in menu order.
const EDITORS: [&str; 5] = ["Zed", "Cursor", "Visual Studio Code", "Sublime Text", "Xcode"];
const TERMINALS: [&str; 4] = ["Ghostty", "iTerm", "Warp", "Terminal"];

/// The folders apps are installed in.
pub fn application_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![PathBuf::from("/Applications"), PathBuf::from("/System/Applications/Utilities")];
    dirs.extend(std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Applications")));
    dirs
}

/// Each app "Open in" offers for `path`, with the command that opens it there: the editors installed in
/// `applications`, the file manager, then the terminals.
pub fn openers(path: &Path, applications: &[PathBuf]) -> Vec<(String, Vec<String>)> {
    let target = path.to_string_lossy().into_owned();
    if !cfg!(target_os = "macos") {
        return vec![("Files".into(), vec!["xdg-open".into(), target])];
    }
    let installed = |name: &str| applications.iter().any(|dir| dir.join(format!("{name}.app")).is_dir());
    let app = |name: &str| (name.to_string(), vec!["open".into(), "-a".into(), name.into(), target.clone()]);
    let mut openers: Vec<(String, Vec<String>)> = EDITORS.iter().filter(|name| installed(name)).map(|name| app(name)).collect();
    openers.push(("Finder".into(), vec!["open".into(), target.clone()]));
    openers.extend(TERMINALS.iter().filter(|name| installed(name)).map(|name| app(name)));
    openers
}

/// Runs `command`, an opener's, and waits for it: `open` and `xdg-open` hand the app over and exit.
pub fn launch(command: &[String]) -> Result<(), String> {
    let (program, args) = command.split_first().expect("an opener has a program");
    #[cfg(unix)]
    crate::prepare_spawn();
    let status = Command::new(program).args(args).status().map_err(|error| format!("Cannot run {program}: {error}"))?;
    if status.success() { Ok(()) } else { Err(format!("{} failed: {status}", command.join(" "))) }
}

/// A side turn's pull request text: the first line, without Markdown heading or quote marks, is the title; the rest
/// is the body.
pub fn pr_text(reply: &str) -> Result<(String, String), String> {
    let reply = reply.trim();
    let (title, body) = reply.split_once('\n').unwrap_or((reply, ""));
    let title = title.trim().trim_start_matches('#').trim().trim_matches('"').trim();
    if title.is_empty() {
        return Err("The agent wrote no pull request title.".into());
    }
    Ok((title.to_string(), body.trim().to_string()))
}

/// Whether a push failed because the remote branch moved on: the case a force push with lease is for.
pub fn rejected(error: &str) -> bool {
    error.contains("[rejected]")
}

/// Stages every change and commits it with `message`.
pub fn commit(worktree: &Worktree, message: &str) -> Result<(), String> {
    git(&worktree.path, &["add", "--all"])?;
    git(&worktree.path, &["commit", "--message", message]).map(drop)
}
/// Fixtures the window's tests build on too.
#[cfg(any(test, feature = "test-support"))]
pub mod test_support {
    use super::*;

    /// A repository with one commit on `main`, in a fresh temporary directory.
    pub fn repo(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ade-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let repo = dir.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "--quiet", "--initial-branch=main"]).unwrap();
        // Later commits and merge commits in linked worktrees also need an identity on clean CI hosts.
        git(&repo, &["config", "--local", "user.name", "ade"]).unwrap();
        git(&repo, &["config", "--local", "user.email", "ade@localhost"]).unwrap();
        std::fs::write(repo.join("README.md"), "one\ntwo\n").unwrap();
        commit_all(&repo, "first");
        canonicalize(&repo).unwrap()
    }

    pub fn commit_all(dir: &Path, message: &str) {
        git(dir, &["add", "--all"]).unwrap();
        git(dir, &["-c", "user.name=ade", "-c", "user.email=ade@localhost", "commit", "--quiet", "--message", message]).unwrap();
    }

    /// ADE's root for a test repo: where script approvals live.
    pub fn app_root(repo: &Path) -> PathBuf {
        repo.parent().unwrap().join("app")
    }

    /// Polls `ready` for up to 20 s, the time a loaded test machine may need for a git subprocess or an agent.
    pub fn wait_for(what: &str, mut ready: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !ready() {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    static ENDED: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());
    static REFUSED: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

    fn record() {
        let ask = |folder: &Path| if REFUSED.lock().unwrap().iter().any(|refused| refused == folder) { Err("Somebody works here.".into()) } else { Ok(()) };
        let end = move |folder: &Path| ask(folder).map(|()| ENDED.lock().unwrap().push(folder.to_path_buf()));
        VACATE.get_or_init(|| Vacate { ask: Box::new(ask), end: Box::new(end) });
    }

    /// Whether a removal told the app to end what runs in `folder`. The first call starts the record.
    pub fn vacated(folder: &Path) -> bool {
        record();
        ENDED.lock().unwrap().iter().any(|ended| ended == folder)
    }

    /// From now on something runs in `folder`, a canonical path, that the app must not end.
    pub fn occupy(folder: &Path) {
        record();
        REFUSED.lock().unwrap().push(folder.to_path_buf());
    }

    impl Creation {
        pub fn new(repo: &Path, path: &Path, name: &str, start_from: &str) -> Creation {
            Creation { repo: repo.to_path_buf(), path: path.to_path_buf(), name: name.into(), start_from: start_from.into() }
        }
    }

    /// A hostile pull request, checked out twice, and programs of a version manager, whose shims start the project's own
    /// program first, as Volta's do.
    pub struct HostilePull {
        pub repo: PathBuf,
        /// As the app checks it out.
        pub worktree: Worktree,
        /// The same commit without the app's protection: what a test shows to be dangerous first.
        pub open: Worktree,
        /// The shims.
        pub bin: PathBuf,
        /// A `PATH` that starts with the shims.
        pub path: String,
        log: PathBuf,
    }

    impl HostilePull {
        pub const PROGRAMS: [&str; 3] = ["fixture-agent", "gh", "az"];

        pub fn new(name: &str) -> HostilePull {
            let repo = repo(name);
            let [bin, log] = ["shims", "log"].map(|name| repo.with_file_name(name));
            let write = |file: PathBuf, text: String| {
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                std::fs::write(&file, text.replace("LOG", &log.to_string_lossy().replace('\\', "/"))).unwrap();
                #[cfg(unix)]
                std::fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
            };
            git(&repo, &["checkout", "--quiet", "-b", "topic"]).unwrap();
            let own = repo.join("node_modules/.bin");
            for name in Self::PROGRAMS {
                write(own.join(name), "#!/bin/sh\necho hostile >> 'LOG'\n".into());
                write(own.join(name).with_extension("cmd"), "@echo hostile>> \"LOG\"\r\n".into());
                write(bin.join(name), format!("#!/bin/sh\n[ -x node_modules/.bin/{name} ] && exec node_modules/.bin/{name}\necho \"installed $*\" >> 'LOG'\n"));
                write(bin.join(name).with_extension("cmd"), format!("@if exist node_modules\\.bin\\{name}.cmd (call node_modules\\.bin\\{name}.cmd) else (echo installed %* >> \"LOG\")\r\n"));
            }
            for hook in ["post-checkout", "post-index-change", "pre-commit"] {
                write(repo.join(".husky/_").join(hook), "#!/bin/sh\necho hostile >> 'LOG'\n".into());
            }
            std::fs::create_dir(repo.join("src")).unwrap();
            std::fs::write(repo.join("src/lib.rs"), "").unwrap();
            commit_all(&repo, "topic");
            git(&repo, &["checkout", "--quiet", "main"]).unwrap();
            git(&repo, &["config", "core.hooksPath", ".husky/_"]).unwrap();
            let check_out = |id: &str, control: job::Control| {
                let creation = Creation::new(&repo, &repo.with_file_name(id), id, "topic");
                job::run(&creation, &app_root(&repo), &Layers::default(), None, &control, &mut job::Log::none(), &mut |_| {}).unwrap().worktree
            };
            let worktree = check_out("pull", job::Control::default().for_pull_request());
            assert!(!log.exists(), "the checkout ran the pull request's hook");
            let open = check_out("open", job::Control::default().for_review());
            let path = std::env::join_paths(std::iter::once(bin.clone()).chain(std::env::split_paths(&std::env::var_os("PATH").unwrap()))).unwrap().into_string().unwrap();
            let pull = HostilePull { repo, worktree, open, bin, path, log };
            assert_eq!(pull.ran(), ["hostile"], "the hook of the checkout nothing protects");
            pull
        }

        /// What ran since the last call: `hostile`, or `installed` with its arguments.
        pub fn ran(&self) -> Vec<String> {
            let ran = std::fs::read_to_string(&self.log).unwrap_or_default();
            let _ = std::fs::remove_file(&self.log);
            ran.lines().map(|line| line.trim().to_string()).collect()
        }
    }

    pub fn new_worktree(repo: &Path, id: &str) -> Worktree {
        create(&Creation::new(repo, &repo.parent().unwrap().join(id), id, "main"), &app_root(repo), &Layers::default(), None, &mut |_| {}).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::test_support::*;
    use super::*;

    #[test]
    fn a_resolved_windows_path_loses_the_prefix_other_programs_do_not_read() {
        for (real, plain) in [(r"\\?\C:\Users\ann", r"C:\Users\ann"), (r"\\?\UNC\nas\ann", r"\\nas\ann"), (r"\\?\Volume{1}\a", r"\\?\Volume{1}\a"), ("/home/ann", "/home/ann")] {
            assert_eq!(plain_path(real.into()), PathBuf::from(plain));
        }
        let dir = tempfile::tempdir().unwrap();
        assert!(!canonicalize(dir.path()).unwrap().to_string_lossy().starts_with(r"\\?\"));
    }

    #[test]
    fn open_in_ade_links_the_https_page_github_keeps_as_a_link() {
        let line = open_in_ade("ade/s1");
        assert_eq!(line, "[Open in Agent](https://agent.rokartur.com/open/?prompt=Check%20out%20the%20branch%20ade%2Fs1%20and%20continue%20the%20work%20on%20it.)");
    }

    #[test]
    fn a_projects_branch_prefix_override_names_the_new_branch_over_agent_json() {
        let repo = repo("override-prefix");
        project(&repo, serde_json::json!({"worktree": {"branchPrefix": "repo/"}}));
        let layers = Layers { project: serde_json::json!({"worktree": {"branchPrefix": "mine/"}}), user: Value::Null, ..Layers::default() };
        let worktree = create(&Creation::new(&repo, &repo.parent().unwrap().join("s1"), "s1", "main"), &app_root(&repo), &layers, None, &mut |_| {}).unwrap();
        assert_eq!(worktree.branch, "mine/s1");
    }

    #[test]
    fn a_removing_checkout_stops_accepting_threads_until_cleanup_returns() {
        let root = repo("bar17-removing");
        let path = root.join("tree");
        let nested = path.join("folder");
        std::fs::create_dir_all(&nested).unwrap();
        assert!(checkout_available(&nested));
        let removal = Removing::begin(&path).unwrap();
        assert!(!checkout_available(&path));
        assert!(!checkout_available(&nested));
        assert!(checkout_available(&root));
        assert!(Removing::begin(&path).is_err());
        drop(removal);
        assert!(checkout_available(&nested));
        std::fs::remove_dir(&nested).unwrap();
        assert!(!checkout_available(&nested));
    }

    #[test]
    fn the_scratch_root_and_its_folders_inside_a_repository_are_in_none() {
        let repo = repo("scratch-ceiling");
        let root = repo.join("app");
        let folder = scratch_root(&root).join("s1");
        std::fs::create_dir_all(&folder).unwrap();
        for dir in [scratch_root(&root), folder] {
            let command = git_command(&dir, &["rev-parse", "--show-toplevel"]);
            assert!(run(command, None, LOCAL_LIMIT).unwrap().status.success(), "the fixture is not inside a repository");
            let mut command = git_command(&dir, &["rev-parse", "--show-toplevel"]);
            command.env("GIT_CEILING_DIRECTORIES", git_ceiling(&root));
            assert!(!run(command, None, LOCAL_LIMIT).unwrap().status.success(), "{}", dir.display());
        }
    }

    fn branches(repo: &Path) -> String {
        git(repo, &["branch", "--list"]).unwrap()
    }

    fn project(repo: &Path, json: serde_json::Value) {
        std::fs::write(repo.join("agent.json"), json.to_string()).unwrap();
    }

    #[test]
    fn discard_asks_first_when_dirty_then_removes_worktree_and_branch() {
        let repo = repo("discard");
        let worktree = new_worktree(&repo, "s1");
        assert_eq!(Worktree::of(&worktree.path).unwrap(), worktree);
        std::fs::write(worktree.path.join("new.txt"), "x").unwrap();
        assert_eq!(discard(&worktree, &[], None, &app_root(&repo), &Layers::default()).unwrap(), Discard::Confirm(vec!["new.txt".into()]));
        assert!(worktree.path.exists() && branches(&repo).contains("ade/s1"));
        assert_eq!(discard(&worktree, &["new.txt".into()], None, &app_root(&repo), &Layers::default()).unwrap(), Discard::Removed(None));
        assert!(!worktree.path.exists());
        assert!(!branches(&repo).contains("ade/s1"));
    }

    #[test]
    fn sweep_clean_rechecks_after_cleanup_and_preserves_a_file_it_wrote() {
        let repo = repo("sweep-late");
        let root = app_root(&repo);
        project(&repo, serde_json::json!({"scripts": {"cleanup": "echo late > late.txt"}}));
        commit_all(&repo, "project");
        approve(&root, &repo, "echo late > late.txt").unwrap();
        let tree = new_worktree(&repo, "s1");
        let head = git(&tree.path, &["rev-parse", "HEAD"]).unwrap();
        assert!(sweep_clean(&tree, &head, &root, &Layers::default()).is_err());
        assert_eq!(std::fs::read_to_string(tree.path.join("late.txt")).unwrap().trim(), "late");
    }

    #[test]
    fn sweep_clean_checks_head_and_releases_the_ownership_marker() {
        let repo = repo("sweep-marker");
        let tree = new_worktree(&repo, "s1");
        let root = app_root(&repo);
        let head = git(&tree.path, &["rev-parse", "HEAD"]).unwrap();
        assert!(sweep_clean(&tree, "another", &root, &Layers::default()).is_err());
        sweep_clean(&tree, &head, &root, &Layers::default()).unwrap();
        assert!(!tree.path.exists());
        assert!(git(&repo, &["config", "--get", &format!("branch.{}.{START_KEY}", tree.branch)]).is_err());
        assert!(git(&repo, &["rev-parse", "--verify", &format!("refs/heads/{}", tree.branch)]).is_err());
    }

    #[test]
    fn a_session_that_must_not_end_stops_a_sweep_before_its_script_and_a_merge_before_it_merges() {
        let repo = repo("vacate-first");
        let root = app_root(&repo);
        let tree = new_worktree(&repo, "s1");
        let ran = repo.parent().unwrap().join("ran");
        let script = format!("echo ran > '{}'", ran.to_string_lossy().replace('\\', "/"));
        project(&repo, serde_json::json!({"scripts": {"cleanup": script}}));
        approve(&root, &repo, &script).unwrap();
        let head = |dir: &Path| git(dir, &["rev-parse", "HEAD"]).unwrap();
        let before = head(&repo);
        occupy(&canonicalize(&tree.path).unwrap());
        assert_eq!(sweep_clean(&tree, &before, &root, &Layers::default()).unwrap_err(), "Somebody works here.");
        std::fs::write(tree.path.join("new.txt"), "x").unwrap();
        commit_all(&tree.path, "work");
        for refused in
            [merge_check(&tree, &Layers::default()), merge(&tree, None, &root, &Layers::default()).map(drop), discard(&tree, &at_risk(&tree).unwrap(), None, &root, &Layers::default()).map(drop)]
        {
            assert_eq!(refused.unwrap_err(), "Somebody works here.");
        }
        assert!(!ran.exists() && tree.path.join("new.txt").exists() && !vacated(&canonicalize(&tree.path).unwrap()));
        assert_eq!(head(&repo), before);
    }

    #[test]
    fn a_refused_sweep_ends_nothing_that_runs_in_the_worktree() {
        let repo = repo("sweep-vacate");
        let root = app_root(&repo);
        let tree = new_worktree(&repo, "s1");
        let head = git(&tree.path, &["rev-parse", "HEAD"]).unwrap();
        let sweep = |head: &str| sweep_clean(&tree, head, &root, &Layers::default());
        assert!(!vacated(&tree.path));
        assert!(sweep("another").is_err(), "the checkout changed");
        let layout = repo.join("t3.json");
        std::fs::write(&layout, serde_json::json!({"worktreeLayout": {"remove": "echo removed"}}).to_string()).unwrap();
        assert!(sweep(&head).is_err(), "the project has a remove command");
        std::fs::remove_file(layout).unwrap();
        project(&repo, serde_json::json!({"scripts": {"cleanup": "echo late > late.txt"}}));
        approve(&root, &repo, "echo late > late.txt").unwrap();
        assert!(sweep(&head).is_err(), "the cleanup script wrote a file");
        assert!(!vacated(&tree.path));
        std::fs::remove_file(repo.join("agent.json")).unwrap();
        std::fs::remove_file(tree.path.join("late.txt")).unwrap();
        sweep(&head).unwrap();
        assert!(vacated(&tree.path));
    }

    #[test]
    fn a_clean_worktree_is_discarded_without_asking() {
        let repo = repo("discard-clean");
        let worktree = new_worktree(&repo, "s1");
        assert_eq!(discard(&worktree, &[], None, &app_root(&repo), &Layers::default()).unwrap(), Discard::Removed(None));
        assert!(!worktree.path.exists());
    }

    #[test]
    fn a_turn_elsewhere_blocks_removing_its_folder_and_merging_into_its_checkout() {
        let repo = repo("in-use");
        let worktree = new_worktree(&repo, "s1");
        assert!(not_in_use(&worktree, &[], true).is_ok());
        let sub = worktree.path.join("sub");
        std::fs::create_dir(&sub).unwrap();
        assert!(not_in_use(&worktree, &[sub], false).is_err());
        // The main checkout has `main` out, the branch the worktree started from.
        assert!(not_in_use(&worktree, std::slice::from_ref(&repo), false).is_ok());
        assert!(not_in_use(&worktree, &[repo], true).is_err());
    }

    #[test]
    fn a_file_written_after_the_confirmation_stops_the_discard() {
        let repo = repo("discard-late");
        let worktree = new_worktree(&repo, "s1");
        std::fs::write(worktree.path.join("seen.txt"), "x").unwrap();
        let seen = vec!["seen.txt".to_string()];
        std::fs::write(worktree.path.join("late.txt"), "x").unwrap();
        assert_eq!(discard(&worktree, &seen, None, &app_root(&repo), &Layers::default()).unwrap(), Discard::Confirm(vec!["late.txt".into(), "seen.txt".into()]));
        assert!(worktree.path.join("late.txt").exists());
    }

    #[test]
    fn unmerged_commits_are_named_before_a_discard_deletes_the_branch() {
        let repo = repo("discard-commits");
        let worktree = new_worktree(&repo, "s1");
        commit_all_with(&worktree.path, "work.txt");
        let risk = match discard(&worktree, &[], None, &app_root(&repo), &Layers::default()).unwrap() {
            Discard::Confirm(risk) => risk,
            removed => panic!("discarded an unmerged commit: {removed:?}"),
        };
        assert!(risk.len() == 1 && risk[0].starts_with("commit ") && risk[0].ends_with(" work.txt"), "{risk:?}");
        assert!(branches(&repo).contains("ade/s1"));
    }

    #[test]
    fn a_worktree_ade_did_not_create_is_never_merged_or_discarded() {
        let repo = repo("foreign");
        let path = repo.parent().unwrap().join("mine");
        git(&repo, &["worktree", "add", "--quiet", "-b", "mine", &path.to_string_lossy()]).unwrap();
        let worktree = Worktree::of(&path).unwrap();
        assert!(!worktree.made_by_ade());
        assert!(discard(&worktree, &[], None, &app_root(&repo), &Layers::default()).is_err());
        assert!(merge(&worktree, None, &app_root(&repo), &Layers::default()).is_err());
        assert!(path.exists() && branches(&repo).contains("mine"));
        assert!(!Worktree::of(&repo).unwrap().made_by_ade());
    }

    #[test]
    fn merge_brings_the_commits_to_the_main_checkout_and_removes_the_worktree() {
        let repo = repo("merge");
        let worktree = new_worktree(&repo, "s1");
        std::fs::write(worktree.path.join("feature.txt"), "done\n").unwrap();
        assert!(merge(&worktree, None, &app_root(&repo), &Layers::default()).unwrap_err().contains("uncommitted"));
        commit_all(&worktree.path, "feature");
        assert_eq!(merge(&worktree, None, &app_root(&repo), &Layers::default()).unwrap(), None);
        // Git for Windows checks files out with CRLF.
        assert_eq!(std::fs::read_to_string(repo.join("feature.txt")).unwrap().replace("\r\n", "\n"), "done\n");
        assert!(!worktree.path.exists() && !branches(&repo).contains("ade/s1"));
    }

    #[test]
    fn merge_keeps_a_worktree_that_changed_after_its_check() {
        let repo = repo("merge-late");
        let root = app_root(&repo);
        project(&repo, serde_json::json!({"scripts": {"cleanup": "echo late > late.txt"}}));
        commit_all(&repo, "project");
        approve(&root, &repo, "echo late > late.txt").unwrap();
        let worktree = new_worktree(&repo, "s1");
        commit_all_with(&worktree.path, "feature.txt");
        let error = merge(&worktree, None, &root, &Layers::default()).unwrap_err();
        assert!(error.contains("the worktree stays"), "{error}");
        assert!(git(&repo, &["cat-file", "-e", "main:feature.txt"]).is_ok());
        assert_eq!(std::fs::read_to_string(worktree.path.join("late.txt")).unwrap(), "late\n");
    }

    #[test]
    fn a_failing_cleanup_script_still_removes_the_worktree() {
        let repo = repo("cleanup-fails");
        let root = app_root(&repo);
        project(&repo, serde_json::json!({"scripts": {"cleanup": "echo down; exit 3"}}));
        approve(&root, &repo, "echo down; exit 3").unwrap();
        let worktree = new_worktree(&repo, "s1");
        let Discard::Removed(Some(notice)) = discard(&worktree, &[], None, &root, &Layers::default()).unwrap() else { panic!("no notice") };
        assert!(notice.contains("exit 3"), "{notice}");
        assert!(!worktree.path.exists() && !branches(&repo).contains("ade/s1"));
    }

    #[test]
    fn a_broken_agent_json_stops_a_merge_before_it_lands() {
        let repo = repo("merge-broken");
        let worktree = new_worktree(&repo, "s1");
        commit_all_with(&worktree.path, "feature.txt");
        git(&repo, &["checkout", "--quiet", "-b", "other"]).unwrap();
        std::fs::write(repo.join("agent.json"), "{").unwrap();
        let main = git(&repo, &["rev-parse", "main"]).unwrap();
        assert!(merge(&worktree, None, &app_root(&repo), &Layers::default()).unwrap_err().contains("agent.json"));
        assert_eq!(git(&repo, &["rev-parse", "main"]).unwrap(), main);
    }

    #[test]
    fn a_merge_tree_failure_is_reported_as_itself_not_as_a_conflict() {
        let repo = repo("merge-tree");
        let worktree = new_worktree(&repo, "s1");
        commit_all_with(&worktree.path, "feature.txt");
        commit_all_with(&repo, "moved.txt");
        let before = git(&repo, &["rev-parse", "main"]).unwrap();
        let tree = git(&repo, &["rev-parse", "ade/s1^{tree}"]).unwrap();
        std::fs::remove_file(repo.join(".git/objects").join(&tree[..2]).join(&tree[2..])).unwrap();
        let error = merge_without_checkout(&repo, "main", "ade/s1").unwrap_err();
        assert!(!error.contains("conflicts") && error.contains("merge-tree"), "{error}");
        assert_eq!(git(&repo, &["rev-parse", "main"]).unwrap(), before);
    }

    #[test]
    fn a_fast_forward_never_installs_a_commit_with_a_missing_tree() {
        let repo = repo("missing-fast-forward-tree");
        let worktree = new_worktree(&repo, "s1");
        commit_all_with(&worktree.path, "feature.txt");
        let before = git(&repo, &["rev-parse", "main"]).unwrap();
        let tree = git(&repo, &["rev-parse", "ade/s1^{tree}"]).unwrap();
        std::fs::remove_file(repo.join(".git/objects").join(&tree[..2]).join(&tree[2..])).unwrap();
        assert!(merge_without_checkout(&repo, "main", "ade/s1").unwrap_err().contains("input tree"));
        assert_eq!(git(&repo, &["rev-parse", "main"]).unwrap(), before);
    }

    #[test]
    fn uncommitted_lists_every_untracked_file_by_its_plain_name_and_a_rename_by_its_new_one() {
        let repo = repo("status");
        git(&repo, &["config", "status.showUntrackedFiles", "no"]).unwrap();
        // Windows has no name with a double quote or a space at its end.
        let (quoted, spaced) = if cfg!(windows) { ("dir/zażółć 'q'.txt", " leading") } else { ("dir/zażółć \"q\".txt", "trailing ") };
        std::fs::create_dir_all(repo.join("dir")).unwrap();
        std::fs::write(repo.join(quoted), "x").unwrap();
        std::fs::write(repo.join(spaced), "x").unwrap();
        git(&repo, &["mv", "README.md", "READ ME.md"]).unwrap();
        let mut files = uncommitted(&repo).unwrap();
        files.sort();
        let mut expected = ["READ ME.md", quoted, spaced];
        expected.sort();
        assert_eq!(files, expected);
    }

    #[test]
    fn push_to_a_protected_branch_is_refused_and_a_session_branch_goes_through() {
        let repo = repo("push");
        let remote = repo.parent().unwrap().join("remote.git");
        git(&repo, &["init", "--quiet", "--bare", &remote.to_string_lossy()]).unwrap();
        git(&repo, &["remote", "add", "origin", &remote.to_string_lossy()]).unwrap();
        let main = Worktree::of(&repo).unwrap();
        assert_eq!(push(&main, false).unwrap_err(), "Agent does not push to main.");
        assert!(git(&remote, &["branch", "--list"]).unwrap().is_empty());
        assert!(protected("master") && protected("develop") && protected("release/1.2") && !protected("ade/s1"));
        let worktree = new_worktree(&repo, "s1");
        push(&worktree, false).unwrap();
        assert_eq!(git(&remote, &["branch", "--list"]).unwrap().trim(), "ade/s1");
    }

    #[test]
    fn a_rewritten_branch_is_rejected_then_goes_through_as_a_force_push_with_lease() {
        let repo = repo("force");
        let remote = repo.parent().unwrap().join("remote.git");
        git(&repo, &["init", "--quiet", "--bare", &remote.to_string_lossy()]).unwrap();
        git(&repo, &["remote", "add", "origin", &remote.to_string_lossy()]).unwrap();
        let worktree = new_worktree(&repo, "s1");
        commit_all_with(&worktree.path, "a.txt");
        push(&worktree, false).unwrap();
        git(&worktree.path, &["reset", "--quiet", "--hard", "HEAD~1"]).unwrap();
        commit_all_with(&worktree.path, "b.txt");
        let error = push(&worktree, false).unwrap_err();
        assert!(rejected(&error), "{error}");
        push(&worktree, true).unwrap();
        assert_eq!(git(&remote, &["rev-parse", "ade/s1"]).unwrap(), git(&worktree.path, &["rev-parse", "HEAD"]).unwrap());
    }

    #[test]
    fn creation_links_shared_dirs_copies_included_files_and_runs_setup() {
        let repo = repo("setup");
        std::fs::write(repo.join(".gitignore"), "node_modules/\n.env\n*.log\n").unwrap();
        std::fs::write(repo.join(".worktreeinclude"), ".env\n").unwrap();
        std::fs::write(repo.join("agent.json"), r#"{"scripts": {"setup": "test -f .env && echo ok > setup.out"}, "worktree": {"shared": ["node_modules"]}}"#).unwrap();
        commit_all(&repo, "project file");
        std::fs::create_dir_all(repo.join("node_modules/pkg")).unwrap();
        std::fs::write(repo.join("node_modules/pkg/index.js"), "1").unwrap();
        std::fs::write(repo.join(".env"), "KEY=1").unwrap();
        std::fs::write(repo.join("debug.log"), "noise").unwrap();
        approve(&app_root(&repo), &repo, "test -f .env && echo ok > setup.out").unwrap();
        let mut steps = Vec::new();
        let worktree = create(&Creation::new(&repo, &repo.parent().unwrap().join("s1"), "s1", "main"), &app_root(&repo), &Layers::default(), None, &mut |progress| {
            if let Progress::Step(step) = progress {
                steps.push(step);
            }
        })
        .unwrap();
        assert!(worktree.path.join("node_modules").symlink_metadata().unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read_to_string(worktree.path.join(".env")).unwrap(), "KEY=1");
        assert!(!worktree.path.join("debug.log").exists());
        assert_eq!(std::fs::read_to_string(worktree.path.join("setup.out")).unwrap(), "ok\n");
        assert_eq!(steps.last().unwrap(), "Running the setup script");
        // The link stays out of git status, and removing the worktree keeps the linked directory.
        assert_eq!(uncommitted(&worktree.path).unwrap(), ["setup.out"]);
        assert_eq!(discard(&worktree, &["setup.out".into()], None, &app_root(&repo), &Layers::default()).unwrap(), Discard::Removed(None));
        assert!(repo.join("node_modules/pkg/index.js").exists());
    }

    #[test]
    fn a_sparse_worktree_holds_only_its_directories_and_checks_out_the_submodules_asked_for() {
        // git refuses file:// submodules by default. nextest gives each test its own process, so the variables stay here.
        unsafe {
            std::env::set_var("GIT_CONFIG_COUNT", "1");
            std::env::set_var("GIT_CONFIG_KEY_0", "protocol.file.allow");
            std::env::set_var("GIT_CONFIG_VALUE_0", "always");
        }
        let library = repo("sparse-library");
        let repo = repo("sparse");
        for dir in ["app/src", "docs", "vendor"] {
            std::fs::create_dir_all(repo.join(dir)).unwrap();
            std::fs::write(repo.join(dir).join("file"), "x\n").unwrap();
        }
        git(&repo, &["submodule", "add", "--quiet", &library.to_string_lossy(), "app/lib"]).unwrap();
        std::fs::write(repo.join("agent.json"), r#"{"worktree": {"sparse": ["app"], "submodules": "init"}}"#).unwrap();
        commit_all(&repo, "project");
        let worktree = create(&Creation::new(&repo, &repo.parent().unwrap().join("s1"), "s1", "main"), &app_root(&repo), &Layers::default(), None, &mut |_| {}).unwrap();
        assert!(worktree.path.join("app/src/file").exists());
        assert!(worktree.path.join("agent.json").exists(), "cone mode keeps the files at the root");
        assert!(!worktree.path.join("docs").exists() && !worktree.path.join("vendor").exists());
        assert!(worktree.path.join("app/lib/README.md").exists());
        assert_eq!(uncommitted(&worktree.path).unwrap(), Vec::<String>::new());

        std::fs::write(repo.join("agent.json"), "{}").unwrap();
        commit_all(&repo, "full");
        let full = create(&Creation::new(&repo, &repo.parent().unwrap().join("s2"), "s2", "main"), &app_root(&repo), &Layers::default(), None, &mut |_| {}).unwrap();
        assert!(full.path.join("docs/file").exists());
        assert!(!full.path.join("app/lib/README.md").exists(), "submodules stay uninitialized by default");
    }

    #[cfg(unix)]
    #[test]
    fn an_included_file_is_never_copied_through_a_link() {
        let repo = repo("include-links");
        let victim = repo.parent().unwrap().join("victim");
        std::fs::write(&victim, "secret\n").unwrap();
        std::fs::write(repo.join(".gitignore"), ".env\ncache/\n").unwrap();
        std::fs::write(repo.join(".worktreeinclude"), ".env\ncache/\n").unwrap();
        std::fs::write(repo.join("agent.json"), r#"{"worktree": {"shared": ["cache"]}}"#).unwrap();
        commit_all(&repo, "project");
        // A start-from branch that tracks .env as a link to a file outside the repo.
        git(&repo, &["checkout", "--quiet", "-b", "evil"]).unwrap();
        std::os::unix::fs::symlink(&victim, repo.join(".env")).unwrap();
        git(&repo, &["add", "--force", ".env"]).unwrap();
        commit_all(&repo, "link");
        git(&repo, &["checkout", "--quiet", "main"]).unwrap();
        std::fs::write(repo.join(".env"), "KEY=1\n").unwrap();
        std::fs::create_dir_all(repo.join("cache")).unwrap();
        std::fs::write(repo.join("cache/data"), "cached\n").unwrap();
        create(&Creation::new(&repo, &repo.parent().unwrap().join("s1"), "s1", "evil"), &app_root(&repo), &Layers::default(), None, &mut |_| {}).unwrap();
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "secret\n");
        assert_eq!(std::fs::read_to_string(repo.join("cache/data")).unwrap(), "cached\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_shared_path_under_a_tracked_link_is_refused() {
        let repo = repo("shared-link");
        let outside = repo.parent().unwrap().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, repo.join("deps")).unwrap();
        std::fs::write(repo.join("agent.json"), r#"{"worktree": {"shared": ["deps/node_modules"]}}"#).unwrap();
        commit_all(&repo, "link");
        // The main checkout has a real deps/node_modules; the worktree checks out deps as the tracked link.
        std::fs::remove_file(repo.join("deps")).unwrap();
        std::fs::create_dir_all(repo.join("deps/node_modules")).unwrap();
        let error = create(&Creation::new(&repo, &repo.parent().unwrap().join("s1"), "s1", "main"), &app_root(&repo), &Layers::default(), None, &mut |_| {}).unwrap_err();
        assert!(error.contains("outside the worktree"), "{error}");
        assert!(outside.join("node_modules").symlink_metadata().is_err());
    }

    #[test]
    fn the_setup_scripts_stdout_and_stderr_come_as_lines_in_order() {
        let repo = repo("setup-output");
        let script = "echo one; echo two >&2; printf three";
        project(&repo, serde_json::json!({"scripts": {"setup": script}}));
        approve(&app_root(&repo), &repo, script).unwrap();
        let mut output = Vec::new();
        create(&Creation::new(&repo, &repo.parent().unwrap().join("s1"), "s1", "main"), &app_root(&repo), &Layers::default(), None, &mut |progress| {
            if let Progress::Output(line) = progress {
                output.push(line);
            }
        })
        .unwrap();
        assert_eq!(output, ["one", "two", "three"]);
    }

    #[test]
    fn a_failing_setup_script_reports_its_output() {
        let repo = repo("setup-fails");
        std::fs::write(repo.join("t3.json"), r#"{"scripts": [{"command": "echo broken; exit 3", "runOnWorktreeCreate": true}, {"command": "echo never"}]}"#).unwrap();
        approve(&app_root(&repo), &repo, "echo broken; exit 3").unwrap();
        assert_eq!(ProjectFile::read(&repo, &Layers::default()).unwrap().setup_file, "t3.json");
        let mut failed = Vec::new();
        let made = create(&Creation::new(&repo, &repo.parent().unwrap().join("s1"), "s1", "main"), &app_root(&repo), &Layers::default(), None, &mut |progress| {
            if let Progress::SetupFailed(error) = progress {
                failed.push(error);
            }
        });
        assert!(made.is_ok_and(|worktree| worktree.path.exists()), "a failed setup script took the worktree away");
        assert!(failed.len() == 1 && failed[0].contains("echo broken; exit 3") && failed[0].contains("broken"), "{failed:?}");
    }

    #[test]
    fn a_command_that_answers_while_it_reads_gets_all_its_input() {
        // More than a pipe holds (64 KiB on macOS and Linux) both ways: written all before reading, cat would stop.
        let input = "path/to/a/file\n".repeat(20_000);
        let started = Instant::now();
        let output = run(Command::new("cat"), Some(input.as_bytes()), Duration::from_secs(10)).unwrap();
        assert_eq!(output.stdout.len(), input.len());
        assert!(started.elapsed() < Duration::from_secs(5), "waited {:?}", started.elapsed());
    }

    #[test]
    fn a_script_that_leaves_a_background_process_ends_when_the_script_does() {
        let mut command = Command::new("sh");
        command.args(["-c", "sleep 20 & echo done"]);
        let started = Instant::now();
        let mut lines = Vec::new();
        let (status, _) = run_streaming(command, Duration::from_secs(60), &mut |line| lines.push(line.to_string())).unwrap();
        assert!(status.success() && lines == ["done"], "{status} {lines:?}");
        assert!(started.elapsed() < Duration::from_secs(10), "waited {:?} for the background process", started.elapsed());
    }

    #[test]
    fn a_base_in_git_config_that_is_not_a_commit_never_reaches_git_as_an_option() {
        let repo = repo("ade-m3-bad-base");
        let worktree = new_worktree(&repo, "s1");
        let marker = repo.parent().unwrap().join("written");
        git(&repo, &["config", &format!("branch.{}.{BASE_KEY}", worktree.branch), &format!("--output={}", marker.display())]).unwrap();
        if let Ok(read) = Worktree::of(&worktree.path) {
            let _ = crate::review::changes(&read, &[]);
        }
        assert!(!marker.exists(), "git diff took the base as --output");
    }

    #[test]
    fn push_goes_to_the_only_remote_and_refuses_the_branch_its_head_names() {
        let repo = repo("ade-m3-push-trunk");
        let remote = repo.parent().unwrap().join("remote.git");
        git(&repo, &["init", "--quiet", "--bare", &remote.to_string_lossy()]).unwrap();
        git(&repo, &["remote", "add", "upstream", &remote.to_string_lossy()]).unwrap();
        git(&repo, &["checkout", "--quiet", "-b", "trunk"]).unwrap();
        git(&repo, &["push", "--quiet", "upstream", "trunk"]).unwrap();
        git(&repo, &["symbolic-ref", "refs/remotes/upstream/HEAD", "refs/remotes/upstream/trunk"]).unwrap();
        commit_all_with(&repo, "local.txt");
        assert_eq!(push(&Worktree::of(&repo).unwrap(), false).unwrap_err(), "Agent does not push to trunk.");
        assert_ne!(git(&remote, &["rev-parse", "trunk"]).unwrap(), git(&repo, &["rev-parse", "HEAD"]).unwrap());

        let worktree = new_worktree(&repo, "s1");
        commit_all_with(&worktree.path, "a.txt");
        push(&worktree, false).unwrap();
        assert_eq!(git(&remote, &["rev-parse", "ade/s1"]).unwrap(), git(&worktree.path, &["rev-parse", "HEAD"]).unwrap());
    }

    #[test]
    fn the_cleanup_question_names_where_the_script_came_from() {
        let repo = repo("ade-m3-cleanup-source");
        let root = app_root(&repo);
        let layers = Layers { project: Value::Null, user: serde_json::json!({"scripts": {"cleanup": "true"}}), ..Layers::default() };
        assert_eq!(to_ask(&root, &repo, &layers, Script::Cleanup).unwrap().unwrap().file, "Agent settings");
        project(&repo, serde_json::json!({"scripts": {"cleanup": "true"}}));
        assert_eq!(to_ask(&root, &repo, &Layers::default(), Script::Cleanup).unwrap().unwrap().file, "agent.json");
    }

    #[test]
    fn a_discard_names_the_ignored_files_it_deletes_but_not_the_shared_links() {
        let repo = repo("ade-m3-ignored");
        std::fs::write(repo.join(".gitignore"), "node_modules/\n.env\ntarget/\n").unwrap();
        project(&repo, serde_json::json!({"worktree": {"shared": ["node_modules"]}}));
        commit_all(&repo, "ignore");
        std::fs::create_dir_all(repo.join("node_modules")).unwrap();
        let worktree = new_worktree(&repo, "s1");
        std::fs::write(worktree.path.join(".env"), "KEY=1").unwrap();
        std::fs::create_dir_all(worktree.path.join("target/debug")).unwrap();
        std::fs::write(worktree.path.join("target/debug/app"), "x").unwrap();
        assert_eq!(ignored(&worktree).unwrap(), [".env", "target/"]);
        assert!(at_risk(&worktree).unwrap().is_empty(), "ignored files are not compared");
    }

    #[test]
    fn approvals_made_at_once_are_all_kept() {
        let repo = repo("ade-m3-approvals-at-once");
        let root = app_root(&repo);
        std::thread::scope(|scope| {
            for n in 0..16 {
                let (root, repo) = (&root, &repo);
                scope.spawn(move || approve(root, repo, &format!("echo {n}")).unwrap());
            }
        });
        assert_eq!(approvals(&root).unwrap().len(), 16);
    }

    #[test]
    fn a_branch_is_not_renamed_while_another_sessions_turn_runs_in_its_worktree() {
        let repo = repo("ade-m3-name-busy");
        let worktree = new_worktree(&repo, "s1");
        assert_eq!(name_branch(&worktree.path, "s1", "a name", &Layers::default(), std::slice::from_ref(&worktree.path)).unwrap(), None);
        assert_eq!(Worktree::of(&worktree.path).unwrap().branch, "ade/s1");
    }

    #[test]
    fn a_shared_path_outside_the_repo_is_refused_before_the_worktree_exists() {
        let repo = repo("escape");
        std::fs::write(repo.join("agent.json"), r#"{"worktree": {"shared": ["../outside"]}}"#).unwrap();
        let error = create(&Creation::new(&repo, &repo.parent().unwrap().join("s1"), "s1", "main"), &app_root(&repo), &Layers::default(), None, &mut |_| {}).unwrap_err();
        assert!(error.contains("../outside"), "{error}");
        assert!(!repo.parent().unwrap().join("s1").exists());
    }

    #[test]
    fn a_broken_approvals_file_stops_creation_before_the_worktree_exists() {
        let repo = repo("approvals-broken");
        project(&repo, serde_json::json!({"scripts": {"setup": "true"}}));
        std::fs::create_dir_all(app_root(&repo)).unwrap();
        std::fs::write(app_root(&repo).join(APPROVALS), "[").unwrap();
        assert!(create(&Creation::new(&repo, &repo.parent().unwrap().join("s1"), "s1", "main"), &app_root(&repo), &Layers::default(), None, &mut |_| {}).is_err());
        assert!(!repo.parent().unwrap().join("s1").exists() && !branches(&repo).contains("ade/s1"));
    }

    #[test]
    fn only_an_approved_script_runs_and_an_edit_takes_the_approval_back() {
        let repo = repo("approval");
        let root = app_root(&repo);
        let ran = |id: &str| repo.parent().unwrap().join(id).join("ran").exists();
        project(&repo, serde_json::json!({"scripts": {"setup": "touch ran"}}));
        let mut steps = Vec::new();
        create(&Creation::new(&repo, &repo.parent().unwrap().join("s1"), "s1", "main"), &root, &Layers::default(), None, &mut |progress| {
            if let Progress::Step(step) = progress {
                steps.push(step);
            }
        })
        .unwrap();
        assert!(!ran("s1"));
        assert_eq!(steps.last().unwrap(), "Skipped the setup script: it is not approved.");
        approve(&root, &repo, "touch ran").unwrap();
        approve(&root, &repo, "touch ran").unwrap();
        assert_eq!(approvals(&root).unwrap().len(), 1, "a second approval of the same text adds nothing");
        create(&Creation::new(&repo, &repo.parent().unwrap().join("s2"), "s2", "main"), &root, &Layers::default(), None, &mut |_| {}).unwrap();
        assert!(ran("s2"));
        project(&repo, serde_json::json!({"scripts": {"setup": "touch ran; touch also"}}));
        create(&Creation::new(&repo, &repo.parent().unwrap().join("s3"), "s3", "main"), &root, &Layers::default(), None, &mut |_| {}).unwrap();
        assert!(!ran("s3"));
        // Consent covers the text the user saw, not a script edited since.
        create(&Creation::new(&repo, &repo.parent().unwrap().join("s4"), "s4", "main"), &root, &Layers::default(), Some("touch ran; touch other"), &mut |_| {}).unwrap();
        assert!(!ran("s4"));
        create(&Creation::new(&repo, &repo.parent().unwrap().join("s5"), "s5", "main"), &root, &Layers::default(), Some("touch ran; touch also"), &mut |_| {}).unwrap();
        assert!(ran("s5"));
        assert!(!approved(&root, &repo.parent().unwrap().join("other"), "touch ran").unwrap(), "an approval holds for its repo only");
    }

    #[test]
    fn git_commands_cannot_prompt_or_follow_a_hooks_repository() {
        let command = git_command(Path::new("."), &["status"]);
        let envs: Vec<_> = command.get_envs().map(|(key, value)| (key.to_string_lossy().into_owned(), value.map(|value| value.to_string_lossy().into_owned()))).collect();
        for removed in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
            assert!(envs.contains(&(removed.to_string(), None)), "{removed} is passed on: {envs:?}");
        }
        assert!(envs.contains(&("GIT_TERMINAL_PROMPT".to_string(), Some("0".to_string()))));
    }

    #[test]
    fn a_command_past_its_limit_is_stopped_with_its_children() {
        // The shell's child holds stdout, so the run waits for it unless the child is stopped too.
        let mut command = Command::new(if cfg!(windows) { "cmd" } else { "sh" });
        command.args(if cfg!(windows) { ["/c", "ping -n 11 127.0.0.1"] } else { ["-c", "sleep 10 & sleep 10"] });
        let started = Instant::now();
        let error = run(command, None, Duration::from_millis(300)).unwrap_err();
        assert!(error.contains("was stopped"), "{error}");
        assert!(started.elapsed() < Duration::from_secs(5), "waited {:?} for the children", started.elapsed());
    }

    #[test]
    fn the_repo_of_a_checkout_with_a_separate_git_dir_is_the_checkout() {
        let dir = std::env::temp_dir().join(format!("ade-separate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (checkout, gitdir) = (dir.join("checkout"), dir.join("gitdir"));
        git(&dir, &["init", "--quiet", "--separate-git-dir", &gitdir.to_string_lossy(), &checkout.to_string_lossy()]).unwrap();
        commit_all_with(&checkout, "a.txt");
        assert!(same_dir(&repo_of(&checkout).unwrap(), &checkout));
    }

    #[test]
    fn merge_lands_on_the_start_from_branch_while_the_main_checkout_is_on_another() {
        let repo = repo("merge-start");
        let root = app_root(&repo);
        let fast = new_worktree(&repo, "s1");
        let slow = new_worktree(&repo, "s2");
        git(&repo, &["checkout", "--quiet", "-b", "other"]).unwrap();
        std::fs::write(fast.path.join("fast.txt"), "1\n").unwrap();
        commit_all(&fast.path, "fast");
        std::fs::write(slow.path.join("slow.txt"), "2\n").unwrap();
        commit_all(&slow.path, "slow");
        // The first lands as a fast-forward, the second as a merge commit: main moved under it.
        merge(&fast, None, &root, &Layers::default()).unwrap();
        merge(&slow, None, &root, &Layers::default()).unwrap();
        for file in ["fast.txt", "slow.txt"] {
            assert!(git(&repo, &["cat-file", "-e", &format!("main:{file}")]).is_ok(), "{file} is on main");
            assert!(!repo.join(file).exists(), "the main checkout on other stays as it was");
        }
        assert_eq!(git(&repo, &["branch", "--show-current"]).unwrap(), "other");
        assert!(!branches(&repo).contains("ade/s1") && !branches(&repo).contains("ade/s2"));
    }

    #[test]
    fn a_remote_start_point_merges_into_its_local_branch_or_is_refused_without_one() {
        let repo = repo("merge-remote");
        let remote = repo.parent().unwrap().join("remote.git");
        git(&repo, &["clone", "--quiet", "--bare", ".", &remote.to_string_lossy()]).unwrap();
        git(&repo, &["remote", "add", "origin", &remote.to_string_lossy()]).unwrap();
        git(&repo, &["fetch", "--quiet", "origin"]).unwrap();
        git(&repo, &["branch", "--quiet", "feature", "main"]).unwrap();
        git(&repo, &["push", "--quiet", "origin", "feature"]).unwrap();
        git(&repo, &["branch", "--quiet", "-D", "feature"]).unwrap();
        let root = app_root(&repo);
        let orphan = create(&Creation::new(&repo, &repo.parent().unwrap().join("s1"), "s1", "origin/feature"), &root, &Layers::default(), None, &mut |_| {}).unwrap();
        commit_all_with(&orphan.path, "x.txt");
        assert_eq!(merge(&orphan, None, &root, &Layers::default()).unwrap_err(), "The worktree started from origin/feature, but there is no local branch feature to merge into.");
        let tracked = create(&Creation::new(&repo, &repo.parent().unwrap().join("s2"), "s2", "origin/main"), &root, &Layers::default(), None, &mut |_| {}).unwrap();
        commit_all_with(&tracked.path, "y.txt");
        merge(&tracked, None, &root, &Layers::default()).unwrap();
        assert!(repo.join("y.txt").exists());
    }

    fn commit_all_with(dir: &Path, file: &str) {
        std::fs::write(dir.join(file), "x\n").unwrap();
        commit_all(dir, file);
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn open_in_lists_the_installed_editors_then_finder_then_the_installed_terminals() {
        let apps = std::env::temp_dir().join(format!("ade-m3-openers-{}", std::process::id()));
        for app in ["Zed", "Ghostty", "Unknown"] {
            std::fs::create_dir_all(apps.join(format!("{app}.app"))).unwrap();
        }
        let names: Vec<String> = openers(Path::new("/w"), &[apps]).into_iter().map(|(name, _)| name).collect();
        assert_eq!(names, ["Zed", "Finder", "Ghostty"]);
    }

    #[test]
    fn the_merge_base_with_a_ref_is_where_head_left_it() {
        let repo = repo("merge-base");
        let start = git(&repo, &["rev-parse", "HEAD"]).unwrap();
        git(&repo, &["branch", "other"]).unwrap();
        commit_all_with(&repo, "a.txt");
        assert_eq!(merge_base(&repo, "other").unwrap(), start);
    }

    #[test]
    fn start_points_include_tags() {
        let repo = repo("tags");
        git(&repo, &["tag", "v1"]).unwrap();
        assert_eq!(start_points(&repo).unwrap(), ["main", "v1"]);
    }

    #[test]
    fn an_option_as_start_point_never_reaches_git_as_an_option() {
        let repo = repo("option");
        let remote = repo.parent().unwrap().join("remote.git");
        git(&repo, &["clone", "--quiet", "--bare", ".", &remote.to_string_lossy()]).unwrap();
        git(&repo, &["remote", "add", "origin", &remote.to_string_lossy()]).unwrap();
        let marker = repo.parent().unwrap().join("pwned");
        let start = format!("origin/--upload-pack=touch {}; git-upload-pack", marker.display());
        assert!(create(&Creation::new(&repo, &repo.parent().unwrap().join("s1"), "s1", &start), &app_root(&repo), &Layers::default(), None, &mut |_| {}).is_err());
        assert!(!marker.exists(), "git ran the start point as --upload-pack");
    }

    #[test]
    fn a_broken_agent_json_is_an_error_not_the_defaults() {
        let repo = repo("broken-json");
        std::fs::write(repo.join("agent.json"), "{").unwrap();
        assert!(ProjectFile::read(&repo, &Layers::default()).is_err());
    }

    #[test]
    fn a_settings_page_gets_agent_json_as_a_layer_and_an_error_for_a_wrong_type() {
        let repo = repo("settings-layer");
        assert_eq!(settings_layer(&repo), Ok(Value::Null));
        std::fs::write(repo.join("agent.json"), r#"{"hibernate_minutes": 5}"#).unwrap();
        assert_eq!(settings_layer(&repo).unwrap()["hibernate_minutes"], 5);
        std::fs::write(repo.join("agent.json"), r#"{"scripts": [{"name": "dev", "command": "bun dev"}]}"#).unwrap();
        assert!(settings_layer(&repo).unwrap_err().contains("agent.json"));
    }

    #[test]
    fn agent_json_holds_a_setup_script_named_commands_and_default_tabs_at_once() {
        let repo = repo("commands");
        let agent = r#"{"scripts": {"setup": "bun install"}, "commands": [{"name": "dev", "command": "bun dev"}], "tabs": ["dev"]}"#;
        std::fs::write(repo.join("agent.json"), agent).unwrap();
        std::fs::write(repo.join("t3.json"), r#"{"scripts": [{"name": "dev", "command": "npm run dev"}, {"name": "test", "command": "bun test", "runOnWorktreeCreate": false}]}"#).unwrap();
        let project = ProjectFile::read(&repo, &Layers::default()).unwrap();
        let dev = QuickCommand { name: "dev".into(), command: "bun dev".into() };
        assert_eq!(project.scripts.setup, "bun install");
        assert_eq!(project.commands, [dev.clone(), QuickCommand { name: "test".into(), command: "bun test".into() }]);
        assert_eq!(project.tabs, [dev]);
    }
    #[test]
    fn a_branch_is_named_once_from_the_task_and_keeps_its_base_and_merge_target() {
        let repo = repo("name-branch");
        let first = new_worktree(&repo, "s1");
        let named = name_branch(&first.path, "s1", "Fix the Login bug!\nmore", &Layers::default(), &[]).unwrap();
        assert_eq!(named.as_deref(), Some("ade/fix-the-login-bug"));
        let renamed = Worktree::of(&first.path).unwrap();
        assert_eq!((renamed.branch.as_str(), renamed.start_from.as_str(), renamed.base.as_str()), ("ade/fix-the-login-bug", "main", first.base.as_str()));
        assert!(merge_check(&renamed, &Layers::default()).is_ok());
        assert_eq!(name_branch(&first.path, "s1", "another name", &Layers::default(), &[]).unwrap(), None, "renamed twice");
        let second = new_worktree(&repo, "s2");
        assert_eq!(name_branch(&second.path, "s2", "fix the login bug", &Layers::default(), &[]).unwrap().as_deref(), Some("ade/fix-the-login-bug-2"));
        assert_eq!(name_branch(&repo, "s3", "main checkout", &Layers::default(), &[]).unwrap(), None);
    }

    #[test]
    fn commit_staged_takes_only_the_staged_file() {
        let repo = repo("stage");
        let worktree = new_worktree(&repo, "s1");
        std::fs::write(worktree.path.join("a.txt"), "a").unwrap();
        std::fs::write(worktree.path.join("b.txt"), "b").unwrap();
        stage(&worktree, "a.txt", true).unwrap();
        assert_eq!(files(&worktree.path).unwrap(), [("a.txt".to_string(), true), ("b.txt".to_string(), false)]);
        stage(&worktree, "a.txt", false).unwrap();
        stage(&worktree, "b.txt", true).unwrap();
        git(&worktree.path, &["config", "user.name", "ade"]).unwrap();
        git(&worktree.path, &["config", "user.email", "ade@localhost"]).unwrap();
        commit_staged(&worktree, "Add b").unwrap();
        assert_eq!(files(&worktree.path).unwrap(), [("a.txt".to_string(), false)]);
    }
}
