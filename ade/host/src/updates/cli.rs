//! Updating the Agent CLI on `PATH`, a program beside the app's own agent, from the app: T3 Code's "Update server", as `agent update` does it.
//! The CLI keeps its own channel, download check and atomic replace (`cli/src/update.rs`); the app runs it, shows its
//! output and exit code, and can stop it. A stop leaves the installed binary: the CLI swaps it by one rename, at the end.
//!
//! The start answers at once: `agent --version` and the update run on a thread of the job, so a slow CLI never holds
//! the window. Each change counts `revision` up, so the window keeps the newest state in whatever order a command's
//! answer and the events arrive.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::tools;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum CliStatus {
    Idle,
    Running,
    Updated,
    UpToDate,
    Failed,
    Cancelled,
    /// No `agent` on the app's PATH.
    Missing,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct CliUpdate {
    pub status: CliStatus,
    /// The binary the update runs, as found on PATH.
    pub program: Option<String>,
    pub version_before: Option<String>,
    pub version_after: Option<String>,
    /// Its last lines of output, redacted.
    pub output: Vec<String>,
    pub exit_code: Option<i32>,
    pub message: Option<String>,
    /// One more on every change in this run of the app: the window keeps the highest it has seen, so a command's answer
    /// that arrives after a newer event cannot take it back.
    pub revision: u64,
}

impl CliUpdate {
    pub fn idle() -> CliUpdate {
        CliUpdate { status: CliStatus::Idle, program: None, version_before: None, version_after: None, output: Vec::new(), exit_code: None, message: None, revision: 0 }
    }
}

const KEPT_LINES: usize = 40;
/// How long the output may run on after the update exited.
const READERS_AFTER_EXIT: Duration = Duration::from_secs(5);

/// Gets each state the job's threads make.
pub type Changed = Arc<dyn Fn(&CliUpdate) + Send + Sync>;

/// `agent` on `path`, the first directory that has it.
pub fn find(path: &std::ffi::OsStr) -> Option<PathBuf> {
    let name = if cfg!(windows) { "agent.exe" } else { "agent" };
    std::env::split_paths(path).map(|dir| dir.join(name)).find(|candidate| candidate.is_file())
}

/// `agent --version` as `0.1.149`, within 10 s.
pub fn version(program: &Path) -> Option<String> {
    let out = printed(program, "--version")?;
    out.trim().strip_prefix("agent ").map(|version| version.trim().to_string()).filter(|version| !version.is_empty())
}

/// Nobody can answer a terminal question here, so a CLI that knows `--unattended` gets it: it then refuses sessions too
/// large to convert meanwhile and names the command for a terminal. An older one would refuse the word.
fn arguments(program: &Path) -> &'static [&'static str] {
    if printed(program, "--help").is_some_and(|help| help.contains("--unattended")) { &["update", "--unattended"] } else { &["update"] }
}

/// What `program argument` prints, within 10 s.
fn printed(program: &Path, argument: &str) -> Option<String> {
    let mut child = Command::new(program).arg(argument).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    // Read while it runs: the help is longer than a pipe holds on some systems.
    let mut pipe = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        let _ = std::io::Read::read_to_end(&mut pipe, &mut out);
        String::from_utf8_lossy(&out).into_owned()
    });
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if std::time::Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    reader.join().ok()
}

/// What `agent update --check` said of the CLI on the app's PATH.
#[derive(Clone, Debug, Default, PartialEq, Serialize, specta::Type)]
pub struct CliCheck {
    /// The CLI that would be updated, empty when there is none on PATH.
    pub current: String,
    /// The version its channel offers: empty when it has the newest, None when it could not say.
    pub latest: Option<String>,
    /// Why there is no answer.
    pub message: Option<String>,
}

/// How long the CLI may ask GitHub.
const CHECK_LIMIT: Duration = Duration::from_secs(30);

/// Installs nothing. A CLI from before `--check` refuses the argument, so it is offered without a version.
pub fn check(program: Option<&Path>) -> CliCheck {
    let Some(program) = program else {
        // The app has its own agent, so a computer without the CLI has nothing to update.
        return CliCheck { latest: Some(String::new()), ..CliCheck::default() };
    };
    let Some(current) = version(program) else {
        return CliCheck { message: Some(format!("{} does not answer --version.", program.display())), ..CliCheck::default() };
    };
    let answer = |latest, message| CliCheck { current: current.clone(), latest, message };
    let spawned = Command::new(program).args(["update", "--check"]).env("NO_COLOR", "1").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(error) => return answer(None, Some(format!("Cannot run {}: {error}", program.display()))),
    };
    let deadline = std::time::Instant::now() + CHECK_LIMIT;
    while matches!(child.try_wait(), Ok(None)) {
        if std::time::Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            return answer(None, Some("The agent CLI did not answer in time.".into()));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    match child.wait_with_output() {
        Ok(output) if output.status.success() => answer(crate::environments::ssh::offered(String::from_utf8_lossy(&output.stdout).trim()), None),
        Ok(output) => {
            let said = clean(String::from_utf8_lossy(&output.stderr).lines().rfind(|line| !line.trim().is_empty()).unwrap_or_default());
            // Its words for "I know no --check".
            answer(None, (!said.ends_with("Usage: agent update.")).then(|| said.trim_start_matches("error: ").to_string()))
        }
        Err(error) => answer(None, Some(error.to_string())),
    }
}

/// Text a terminal would draw: escape sequences and carriage-return redraws dropped, secrets redacted.
pub fn clean(line: &str) -> String {
    let line = line.rsplit('\r').find(|part| !part.trim().is_empty()).unwrap_or("");
    let mut text = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for c in chars.by_ref() {
                    if ('@'..='~').contains(&c) {
                        break;
                    }
                }
            }
        } else if !c.is_control() {
            text.push(c);
        }
    }
    ade_core::log::redact(text.trim_end())
}

/// The `agent update` of the app, shared by the command that starts it, the one that stops it and its threads.
#[derive(Default)]
pub struct CliJob(Mutex<Job>);

#[derive(Default)]
struct Job {
    state: Option<CliUpdate>,
    process: Process,
}

/// Where the job's `agent update` is.
#[derive(Default)]
enum Process {
    #[default]
    Idle,
    /// `agent --version` and `--help` run first, for the start that answered with this revision; a stop now keeps the update from
    /// starting, and a later start is told apart from this one.
    Starting(u64),
    Running(Child),
    /// It exited; the job reads the version it left, then settles.
    Exited,
}

impl Job {
    /// The state after `change`, one revision on.
    fn change(&mut self, change: impl FnOnce(&mut CliUpdate)) -> CliUpdate {
        let state = self.state.get_or_insert_with(CliUpdate::idle);
        change(state);
        state.revision += 1;
        state.clone()
    }

    /// A new state for a new start, one revision on from the last.
    fn replace(&mut self, next: CliUpdate) -> CliUpdate {
        self.change(|state| *state = CliUpdate { revision: state.revision, ..next })
    }

    fn running(&self) -> bool {
        self.state.as_ref().is_some_and(|state| state.status == CliStatus::Running)
    }
}

impl CliJob {
    pub fn snapshot(&self) -> CliUpdate {
        self.0.lock().unwrap().state.clone().unwrap_or_else(CliUpdate::idle)
    }

    /// Starts `program update` unless one runs and answers at once with its state; `changed` gets every later one.
    pub fn start(self: &Arc<Self>, program: Option<PathBuf>, changed: Changed) -> CliUpdate {
        let mut job = self.0.lock().unwrap();
        if job.running() {
            return job.state.clone().unwrap_or_else(CliUpdate::idle);
        }
        let Some(program) = program else {
            return job.replace(CliUpdate {
                status: CliStatus::Missing,
                message: Some("Agent cannot find the agent CLI on its PATH, so there is nothing to update. Install it with the command in the README, then try again.".into()),
                ..CliUpdate::idle()
            });
        };
        let running = job.replace(CliUpdate { status: CliStatus::Running, program: Some(program.to_string_lossy().into_owned()), ..CliUpdate::idle() });
        let start = running.revision;
        job.process = Process::Starting(start);
        drop(job);
        let this = Arc::clone(self);
        if let Err(error) = std::thread::Builder::new().name("ade-cli-update".into()).spawn(move || this.run(program, start, changed)) {
            let mut job = self.0.lock().unwrap();
            job.process = Process::Idle;
            return job.change(|state| {
                state.status = CliStatus::Failed;
                state.message = Some(format!("Agent could not start the CLI update ({error}). The installed CLI stays as it was; try again."));
            });
        }
        running
    }

    /// Reads the version, starts the update unless a stop came first, follows its output and settles its end.
    fn run(self: Arc<Self>, program: PathBuf, start: u64, changed: Changed) {
        let before = version(&program);
        let arguments = arguments(&program);
        let mut command = Command::new(&program);
        // Its own process group, so a stop reaches whatever it started too.
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        command.args(arguments).env("NO_COLOR", "1").env("TERM", "dumb").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        // Started under the lock: a stop either came first, and nothing starts, or finds the child to stop.
        let (pipes, started) = {
            let mut job = self.0.lock().unwrap();
            if !matches!(job.process, Process::Starting(started) if started == start) {
                return;
            }
            match command.spawn() {
                Ok(mut child) => {
                    let pipes: Vec<Box<dyn std::io::Read + Send>> =
                        [child.stdout.take().map(|pipe| Box::new(pipe) as Box<dyn std::io::Read + Send>), child.stderr.take().map(|pipe| Box::new(pipe) as Box<dyn std::io::Read + Send>)]
                            .into_iter()
                            .flatten()
                            .collect();
                    job.process = Process::Running(child);
                    (pipes, job.change(|state| state.version_before = before))
                }
                Err(error) => {
                    job.process = Process::Idle;
                    let failed = job.change(|state| {
                        state.version_before = before;
                        state.status = CliStatus::Failed;
                        state.message = Some(format!("Cannot run {} update: {error}. The installed CLI stays as it was.", program.display()));
                    });
                    (Vec::new(), failed)
                }
            }
        };
        changed(&started);
        if started.status != CliStatus::Running {
            return;
        }
        let readers: Vec<_> = pipes
            .into_iter()
            .map(|pipe| {
                let job = Arc::clone(&self);
                let changed = Arc::clone(&changed);
                std::thread::spawn(move || {
                    for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                        let line = clean(&line);
                        if line.is_empty() {
                            continue;
                        }
                        let snapshot = job.0.lock().unwrap().change(|state| {
                            state.output.push(line);
                            let excess = state.output.len().saturating_sub(KEPT_LINES);
                            state.output.drain(..excess);
                        });
                        changed(&snapshot);
                    }
                })
            })
            .collect();
        self.wait(&program, readers, &changed);
    }

    fn wait(&self, program: &Path, readers: Vec<std::thread::JoinHandle<()>>, changed: &Changed) {
        let code = loop {
            {
                let mut job = self.0.lock().unwrap();
                let exited = match &mut job.process {
                    Process::Running(child) => match child.try_wait() {
                        Ok(Some(status)) => Some(status.code()),
                        Ok(None) => None,
                        Err(_) => Some(None),
                    },
                    _ => Some(None),
                };
                if let Some(code) = exited {
                    job.process = Process::Exited;
                    break code;
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        // Its output to the end, unless something it left behind holds the pipes open: the end is settled all the same.
        let deadline = std::time::Instant::now() + READERS_AFTER_EXIT;
        while readers.iter().any(|reader| !reader.is_finished()) && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        let after = version(program);
        let settled = {
            let mut job = self.0.lock().unwrap();
            job.process = Process::Idle;
            job.change(|state| {
                if state.status == CliStatus::Cancelled {
                    state.version_after = after;
                } else {
                    *state = settle(state.clone(), code, after);
                }
            })
        };
        changed(&settled);
    }

    /// Stops a running update. The CLI replaces its binary by one rename at the end, so the installed one stays whole.
    /// A stop before the update started keeps it from starting; once it exited, its own end stands.
    pub fn cancel(&self) -> CliUpdate {
        let mut job = self.0.lock().unwrap();
        match std::mem::take(&mut job.process) {
            Process::Running(mut child) => {
                stop_tree(&mut child);
                // The wait reaps it and settles.
                job.process = Process::Running(child);
            }
            // Left idle, so `run` never starts it.
            Process::Starting(_) => {}
            ended @ (Process::Idle | Process::Exited) => {
                job.process = ended;
                return job.state.clone().unwrap_or_else(CliUpdate::idle);
            }
        }
        job.change(|state| {
            state.status = CliStatus::Cancelled;
            state.message = Some("The CLI update was stopped. The installed agent CLI stays as it was; start the update again when you are ready.".into());
        })
    }
}

/// Kills the update and whatever it started: its process group with the system's kill, its tree with taskkill.
fn stop_tree(child: &mut Child) {
    let id = child.id();
    let stopped = if cfg!(windows) {
        tools::tool("taskkill.exe").map(|taskkill| taskkill.sealed().args(["/T", "/F", "/PID", &id.to_string()]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status())
    } else {
        tools::tool("kill").map(|kill| kill.sealed().args(["-KILL", "--", &format!("-{id}")]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status())
    };
    if !matches!(stopped, Ok(Ok(status)) if status.success()) {
        let _ = child.kill();
    }
}

/// The finished update's state from its exit code and the version the binary reports after it.
pub fn settle(mut state: CliUpdate, code: Option<i32>, after: Option<String>) -> CliUpdate {
    state.exit_code = code;
    state.version_after = after.clone();
    match code {
        Some(0) if after.is_some() && after != state.version_before => {
            state.status = CliStatus::Updated;
            state.message = Some(format!(
                "Updated the agent CLI from {} to {}. Running agent serve sessions keep their version until they restart.",
                state.version_before.as_deref().unwrap_or("an unknown version"),
                after.unwrap_or_default()
            ));
        }
        Some(0) => {
            state.status = CliStatus::UpToDate;
            state.message = Some(format!("The agent CLI {} is up to date.", state.version_before.as_deref().unwrap_or("")).replace("  ", " "));
        }
        _ => {
            state.status = CliStatus::Failed;
            let reason = state.output.iter().rev().find(|line| !line.trim().is_empty()).cloned().unwrap_or_else(|| "it printed no reason".into());
            let code = code.map_or("was stopped by a signal".to_string(), |code| format!("exited with {code}"));
            state.message = Some(format!("agent update {code}: {reason}. The installed CLI stays as it was; fix the cause and try again."));
        }
    }
    state
}
