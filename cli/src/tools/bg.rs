use serde_json::Value;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::agent::FollowUp;
use crate::tools::format_size;

/// pi's background-terminals limits.
const MAX_RUNNING: usize = 8;
const MAX_TITLE_CHARS: usize = 80;
const STATUS_TAIL: (u64, usize) = (16 * 1024, 400);
const STATUS_STDERR_TAIL: (u64, usize) = (8 * 1024, 200);
const RESULT_TAIL: (u64, usize) = (8 * 1024, 40);
const RESULT_STDERR_TAIL: (u64, usize) = (4 * 1024, 20);
// shortcut: the viewer rewraps the whole tail each time the log grows; past 1 MiB it points to the full log file.
const VIEW_TAIL: (u64, usize) = (1024 * 1024, 20_000);
const FORCE_KILL_AFTER: Duration = Duration::from_secs(2);
/// How long TaskStop waits for what it stopped to exit.
pub const STOP_TIMEOUT: Duration = Duration::from_secs(5);

/// The background terminals of one agent; shared with the UI for /tasks and the widget.
#[derive(Default)]
pub struct Terminals {
    pub list: Vec<Arc<Terminal>>,
    counter: u64,
}

pub struct Terminal {
    pub id: String,
    pub title: String,
    pub cwd: PathBuf,
    pub pid: u32,
    #[cfg(windows)]
    job: Option<crate::process::CommandJob>,
    /// The Bash call that started it, which takes the exit report as a late result; None for a Code script's Bash.
    pub call: Option<String>,
    started: Instant,
    stdout: PathBuf,
    stderr: PathBuf,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    exit: Option<(Status, String)>,
    settled: Option<Instant>,
    killed: bool,
    /// The model already saw the final state (TaskOutput or TaskStop), so no follow-up.
    reported: bool,
    /// Bytes of stdout and stderr that progress updates already sent.
    progress_sent: (u64, u64),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Status {
    Running,
    Done,
    Failed,
    Killed,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Running => "running",
            Status::Done => "done",
            Status::Failed => "failed",
            Status::Killed => "killed",
        }
    }
}

impl Terminals {
    pub fn status_of(&self, input: &Value, follow_ups: &Arc<Mutex<Vec<FollowUp>>>) -> Result<String, String> {
        let Some(id) = input["task_id"].as_str() else { return Ok(self.describe_all()) };
        let terminal = self.find(id)?;
        terminal.mark_reported(follow_ups);
        Ok(terminal.status_text())
    }

    pub fn describe_all(&self) -> String {
        if self.list.is_empty() {
            return "No background terminals.".into();
        }
        self.list.iter().map(|t| t.describe()).collect::<Vec<_>>().join("\n")
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn start(&mut self, input: &Value, cwd: &Path, call: Option<&str>, follow_ups: &Arc<Mutex<Vec<FollowUp>>>) -> Result<String, String> {
        self.start_with_sandbox(input, cwd, call, follow_ups, None)
    }

    pub fn start_with_sandbox(
        &mut self,
        input: &Value,
        cwd: &Path,
        call: Option<&str>,
        follow_ups: &Arc<Mutex<Vec<FollowUp>>>,
        sandbox: Option<(&super::sandbox::Config, &Path)>,
    ) -> Result<String, String> {
        let command = input["command"].as_str().unwrap_or_default().trim();
        if command.is_empty() {
            return Err("command must not be empty.".into());
        }
        if self.running() >= MAX_RUNNING {
            return Err(format!("Max {MAX_RUNNING} background terminals can run concurrently. Stop one with TaskStop before starting another."));
        }
        let label = input["description"].as_str().filter(|d| !d.trim().is_empty()).unwrap_or(command);
        let title: String = label.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_TITLE_CHARS).collect();
        let (stdout_file, stdout) = super::private_file("bg", "stdout")?;
        let (stderr_file, stderr) = super::private_file("bg", "stderr")?;
        #[cfg(unix)]
        let script = super::shell_snapshot::script(command);
        #[cfg(unix)]
        let (command, use_sh) = (script.as_str(), !super::shell_snapshot::active());
        #[cfg(windows)]
        let use_sh = true;
        let shell = crate::process::Shell::active();
        let mut runner = match sandbox {
            Some((cfg, home)) if cfg.enabled() => super::sandbox::wrap_shell(cfg, cwd, home, shell, command)?,
            _ => shell.command(command, use_sh)?,
        };
        let child = runner.current_dir(cwd).stdout(stdout_file).stderr(stderr_file).spawn().map_err(|e| format!("Cannot start shell: {e}"))?;
        let pid = child.id();
        self.counter += 1;
        let id = format!("bt-{}", self.counter);
        let call = call.map(String::from);
        let terminal = Arc::new(Terminal {
            #[cfg(windows)]
            job: crate::process::CommandJob::attach(&child),
            id,
            title,
            cwd: cwd.to_path_buf(),
            pid,
            call,
            started: Instant::now(),
            stdout,
            stderr,
            state: Mutex::default(),
        });
        self.list.push(terminal.clone());
        let (watched, follow_ups) = (terminal.clone(), follow_ups.clone());
        std::thread::spawn(move || watch(&watched, Some(child), &follow_ups));
        Ok(format!(
            "Started background terminal {id} \"{title}\" (pid {pid}, {cwd}).\nIt runs in the background with no stdin. You'll get a message when it exits, or use TaskOutput(task_id: \"{id}\") to peek, with block: true to wait for the exit, TaskStop to stop it, TaskOutput without task_id to see all.",
            id = terminal.id,
            title = terminal.title,
            pid = terminal.pid,
            cwd = terminal.cwd.display()
        ))
    }

    /// Adopts an already-running foreground `Bash` child into background tracking (Ctrl+B), keeping its pipes alive.
    #[allow(clippy::too_many_arguments)]
    pub fn adopt_foreground(
        &mut self,
        command: &str,
        cwd: &Path,
        child: std::process::Child,
        #[cfg(windows)] job: Option<crate::process::CommandJob>,
        initial_output: &[u8],
        chunks: std::sync::mpsc::Receiver<Vec<u8>>,
        follow_ups: &Arc<Mutex<Vec<FollowUp>>>,
    ) -> Result<String, String> {
        use std::io::Write;
        let title: String = command.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_TITLE_CHARS).collect();
        let (mut stdout_file, stdout) = super::private_file("bg", "stdout")?;
        let (_stderr_file, stderr) = super::private_file("bg", "stderr")?;
        let _ = stdout_file.write_all(initial_output);
        let _ = stdout_file.flush();
        std::thread::spawn(move || {
            for chunk in chunks {
                if stdout_file.write_all(&chunk).is_err() {
                    break;
                }
                let _ = stdout_file.flush();
            }
        });
        let pid = child.id();
        self.counter += 1;
        let id = format!("bt-{}", self.counter);
        let terminal = Arc::new(Terminal {
            #[cfg(windows)]
            job,
            id,
            title,
            cwd: cwd.to_path_buf(),
            pid,
            call: None,
            started: Instant::now(),
            stdout,
            stderr,
            state: Mutex::default(),
        });
        self.list.push(terminal.clone());
        let (watched, follow_ups) = (terminal.clone(), follow_ups.clone());
        std::thread::spawn(move || watch(&watched, Some(child), &follow_ups));
        Ok(format!(
            "Moved foreground command to background as {id} \"{title}\" (pid {pid}). Use TaskOutput(task_id: \"{id}\") to read output or wait for exit, TaskStop to stop it.",
            id = terminal.id,
            title = terminal.title,
        ))
    }

    pub fn find(&self, id: &str) -> Result<Arc<Terminal>, String> {
        let found = self.list.iter().find(|t| t.id == id).cloned();
        found.ok_or_else(|| format!("Unknown terminal id \"{id}\". Known: {}.", self.known()))
    }

    fn known(&self) -> String {
        let ids: Vec<&str> = self.list.iter().map(|t| t.id.as_str()).collect();
        if ids.is_empty() { "none".into() } else { ids.join(", ") }
    }

    /// Process groups do not end with the agent, so quitting kills them, also the members that outlived their `sh`.
    pub fn kill_all(&self) {
        for terminal in &self.list {
            #[cfg(windows)]
            if terminal.job.as_ref().is_some_and(crate::process::CommandJob::terminate) {
                continue;
            }
            crate::process::signal_group(terminal.pid, crate::process::SIGKILL);
        }
    }

    pub fn running(&self) -> usize {
        self.list.iter().filter(|t| t.status() == Status::Running).count()
    }

    /// Running shells first, each group newest first.
    pub fn running_first(&mut self) {
        self.list.sort_by_key(|t| (t.status() != Status::Running, std::cmp::Reverse(t.started)));
    }

    /// /reload: the running terminals, for `adopt` in the server it execs. Their `sh` stays our child across exec.
    #[cfg(unix)]
    pub fn hand_over(&self) -> Value {
        let running = self.list.iter().filter(|t| t.status() == Status::Running).map(|t| {
            let state = t.state.lock().unwrap();
            serde_json::json!({
                "id": t.id, "title": t.title, "cwd": t.cwd, "pid": t.pid, "call": t.call, "elapsed_ms": t.started.elapsed().as_millis() as u64,
                "stdout": t.stdout, "stderr": t.stderr, "killed": state.killed, "reported": state.reported,
            })
        });
        serde_json::json!({"counter": self.counter, "list": running.collect::<Vec<_>>()})
    }

    #[cfg(unix)]
    pub fn adopt(&mut self, handed: &Value, follow_ups: &Arc<Mutex<Vec<FollowUp>>>) {
        self.counter = handed["counter"].as_u64().unwrap_or_default();
        for item in handed["list"].as_array().into_iter().flatten() {
            let path = |key: &str| PathBuf::from(item[key].as_str().unwrap_or_default());
            let elapsed = Duration::from_millis(item["elapsed_ms"].as_u64().unwrap_or_default());
            let state = State { killed: item["killed"] == true, reported: item["reported"] == true, ..State::default() };
            let terminal = Arc::new(Terminal {
                id: item["id"].as_str().unwrap_or_default().into(),
                title: item["title"].as_str().unwrap_or_default().into(),
                cwd: path("cwd"),
                pid: item["pid"].as_u64().unwrap_or_default() as u32,
                call: item["call"].as_str().map(String::from),
                started: Instant::now().checked_sub(elapsed).unwrap_or_else(Instant::now),
                stdout: path("stdout"),
                stderr: path("stderr"),
                state: Mutex::new(state),
            });
            self.list.push(terminal.clone());
            let follow_ups = follow_ups.clone();
            std::thread::spawn(move || watch(&terminal, None, &follow_ups));
        }
    }
}

/// Waits for the terminal's `sh` and records how it ended; `child` is None for one adopted after /reload.
fn watch(watched: &Terminal, child: Option<std::process::Child>, follow_ups: &Mutex<Vec<FollowUp>>) {
    // shortcut: every settled `sh` stays a zombie until the agent exits, so `stop` and `kill_all` never signal a
    // reused group; reap once the group is empty if a session starts thousands of terminals.
    let status = crate::process::wait_unreaped(watched.pid);
    // Held until here: on Windows its handle is all that keeps a fast `sh`'s pid from being reused before the wait opens one.
    drop(child);
    // follow_ups before state, the order TaskOutput and TaskStop use, so neither sees the exit before its report is queued.
    let mut queued = follow_ups.lock().unwrap();
    let mut state = watched.state.lock().unwrap();
    let exit = match status {
        Ok(status) if state.killed && !status.success() => (Status::Killed, exit_text(status.code(), crate::process::signal_of(status))),
        Ok(status) if status.success() => (Status::Done, "exit 0".to_string()),
        Ok(status) => (Status::Failed, exit_text(status.code(), crate::process::signal_of(status))),
        Err(e) => (Status::Failed, format!("wait failed: {e}")),
    };
    state.exit = Some(exit);
    state.settled = Some(Instant::now());
    let report = !state.reported;
    drop(state);
    if report {
        queued.push(FollowUp { source: watched.id.clone(), text: watched.result_text() });
    }
}

/// Why TaskStop answers for something that still runs.
pub fn still_running(abort: &AtomicBool) -> String {
    if abort.load(Ordering::Relaxed) { "before the user interrupted the wait".into() } else { format!("within {}s", STOP_TIMEOUT.as_secs()) }
}

/// TaskStop: SIGTERM to each group, SIGKILL after `FORCE_KILL_AFTER`, then the final states.
pub fn kill(terminals: &[Arc<Terminal>], follow_ups: &Arc<Mutex<Vec<FollowUp>>>, abort: &AtomicBool) -> String {
    let was_running: Vec<bool> = terminals.iter().map(|t| t.stop()).collect();
    let deadline = Instant::now() + STOP_TIMEOUT;
    while terminals.iter().any(|t| t.status() == Status::Running) && Instant::now() < deadline && !abort.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(50));
    }
    let mut lines = Vec::new();
    for (terminal, was_running) in terminals.iter().zip(was_running) {
        terminal.mark_reported(follow_ups);
        let (status, exit) = terminal.exit();
        let (id, title) = (&terminal.id, &terminal.title);
        lines.push(match status {
            Status::Running => format!("{id} \"{title}\" did not stop {}.", still_running(abort)),
            _ if !was_running => format!("{id} \"{title}\" was already {} ({exit}).", status.as_str()),
            Status::Killed => format!("Killed {id} \"{title}\" ({exit})."),
            _ => format!("{id} \"{title}\" exited on its own before the kill landed ({exit})."),
        });
    }
    lines.join("\n")
}

/// The prompt cache and a message thread end 5 minutes after the last reply: a wait past that makes the next request pay for the whole context again.
pub const BLOCK_AT_MOST: Duration = Duration::from_secs(270);

/// How long TaskOutput's `block` waits: the `timeout` asked for, `BLOCK_AT_MOST` at most.
pub fn block_timeout(input: &Value) -> Duration {
    Duration::from_millis(input["timeout"].as_u64().unwrap_or(30_000)).min(BLOCK_AT_MOST)
}

/// TaskOutput with `block`: returns once the terminal exits, `timeout` passes or the user aborts.
pub fn wait_for_exit(terminal: &Terminal, timeout: Duration, abort: &AtomicBool) -> Result<(), String> {
    let deadline = Instant::now() + timeout;
    while terminal.status() == Status::Running && Instant::now() < deadline {
        if abort.load(Ordering::Relaxed) {
            return Err(crate::agent::ABORTED.into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

impl Terminal {
    pub fn status(&self) -> Status {
        self.exit().0
    }

    fn exit(&self) -> (Status, String) {
        let state = self.state.lock().unwrap();
        state.exit.clone().unwrap_or((Status::Running, "exit -".into()))
    }

    /// The model saw the final state, so the watcher's exit report is withdrawn or never queued.
    /// A call's report stays: it is the late result that ends the call, without which the model waits for it.
    /// Locks follow_ups before state, the order the watcher uses.
    fn mark_reported(&self, follow_ups: &Mutex<Vec<FollowUp>>) {
        let mut queued = follow_ups.lock().unwrap();
        let mut state = self.state.lock().unwrap();
        if state.exit.is_some() && self.call.is_none() {
            state.reported = true;
            queued.retain(|f| f.source != self.id);
        }
    }

    /// Sends SIGTERM to the whole group and escalates to SIGKILL later; false when its `sh` had already exited.
    /// Members that outlived the `sh` still get the signals.
    pub fn stop(&self) -> bool {
        let mut state = self.state.lock().unwrap();
        let was_running = state.exit.is_none();
        state.killed = true;
        drop(state);
        #[cfg(windows)]
        if self.job.as_ref().is_some_and(crate::process::CommandJob::terminate) {
            return was_running;
        }
        let group = self.pid;
        crate::process::signal_group(group, crate::process::SIGTERM);
        std::thread::spawn(move || {
            std::thread::sleep(FORCE_KILL_AFTER);
            crate::process::signal_group(group, crate::process::SIGKILL);
        });
        was_running
    }

    fn describe(&self) -> String {
        let (status, exit) = self.exit();
        let size = |path: &Path| format_size(std::fs::metadata(path).map_or(0, |m| m.len() as usize));
        format!(
            "{} [{}] \"{}\" (pid {}, {}, {exit}, {}, stdout {}, stderr {})",
            self.id,
            status.as_str(),
            self.title,
            self.pid,
            self.elapsed(),
            self.cwd.display(),
            size(&self.stdout),
            size(&self.stderr)
        )
    }

    pub fn elapsed(&self) -> String {
        let end = self.state.lock().unwrap().settled.unwrap_or_else(Instant::now);
        let seconds = end.duration_since(self.started).as_secs_f64().round() as u64;
        match seconds {
            0..60 => format!("{seconds}s"),
            60..3600 => format!("{}m{:02}s", seconds / 60, seconds % 60),
            _ => format!("{}h{:02}m", seconds / 3600, seconds / 60 % 60),
        }
    }

    /// When it started, in milliseconds since the epoch.
    pub fn started_ms(&self) -> u64 {
        crate::process::now_ms().saturating_sub(self.started.elapsed().as_millis() as u64)
    }

    /// Combined size of both logs; the /tasks viewer rereads `log` when it changes.
    pub fn log_size(&self) -> u64 {
        [&self.stdout, &self.stderr].iter().map(|path| std::fs::metadata(path).map_or(0, |m| m.len())).sum()
    }

    /// Both streams for the /tasks viewer; the `stdout:` label only when stderr has something to tell it from.
    pub fn log(&self) -> String {
        let stdout = section("stdout", &self.stdout, VIEW_TAIL);
        if !std::fs::metadata(&self.stderr).is_ok_and(|m| m.len() > 0) {
            return stdout.strip_prefix("stdout:\n").unwrap_or(&stdout).to_string();
        }
        format!("{stdout}\n\n{}", section("stderr", &self.stderr, VIEW_TAIL))
    }

    /// Output written since the last call, each stream's tail within `RESULT_TAIL`; None when there is none.
    pub fn new_output(&self) -> Option<String> {
        let size = |path: &Path| std::fs::metadata(path).map_or(0, |m| m.len());
        let mut state = self.state.lock().unwrap();
        let (stdout_from, stderr_from) = state.progress_sent;
        let (stdout_to, stderr_to) = (size(&self.stdout), size(&self.stderr));
        state.progress_sent = (stdout_to, stderr_to);
        let stdout = between(&self.stdout, stdout_from, stdout_to, RESULT_TAIL);
        let stderr = between(&self.stderr, stderr_from, stderr_to, RESULT_STDERR_TAIL);
        match (stdout.is_empty(), stderr.is_empty()) {
            (true, true) => None,
            (false, true) => Some(stdout),
            (true, false) => Some(format!("stderr:\n{stderr}")),
            (false, false) => Some(format!("{stdout}\n\nstderr:\n{stderr}")),
        }
    }

    fn status_text(&self) -> String {
        let stdout = section("stdout", &self.stdout, STATUS_TAIL);
        let stderr = section("stderr", &self.stderr, STATUS_STDERR_TAIL);
        format!("{}\n\n{stdout}\n\n{stderr}", self.describe())
    }

    fn result_text(&self) -> String {
        let (status, exit) = self.exit();
        let how = if status == Status::Killed { "was killed".to_string() } else { format!("exited ({exit})") };
        let mut text = format!("Background terminal {} \"{}\" {how} after {}.", self.id, self.title, self.elapsed());
        text.push_str(&format!("\n\n{}", section("stdout", &self.stdout, RESULT_TAIL)));
        if std::fs::metadata(&self.stderr).is_ok_and(|m| m.len() > 0) {
            text.push_str(&format!("\n\n{}", section("stderr", &self.stderr, RESULT_STDERR_TAIL)));
        }
        text
    }
}

fn exit_text(code: Option<i32>, signal: Option<i32>) -> String {
    match (code, signal) {
        (Some(code), _) => format!("exit {code}"),
        (None, Some(crate::process::SIGHUP)) => "SIGHUP".into(),
        (None, Some(2)) => "SIGINT".into(),
        (None, Some(6)) => "SIGABRT".into(),
        (None, Some(crate::process::SIGKILL)) => "SIGKILL".into(),
        (None, Some(11)) => "SIGSEGV".into(),
        (None, Some(13)) => "SIGPIPE".into(),
        (None, Some(crate::process::SIGTERM)) => "SIGTERM".into(),
        (None, Some(signal)) => format!("signal {signal}"),
        (None, None) => "exit ?".into(),
    }
}

/// The last `max_lines` lines within `max_bytes` of bytes `from..to` of `path`.
fn between(path: &Path, from: u64, to: u64, (max_bytes, max_lines): (u64, usize)) -> String {
    let start = from.max(to.saturating_sub(max_bytes)).min(to);
    let mut raw = Vec::new();
    if let Ok(mut file) = File::open(path) {
        let _ = file.seek(SeekFrom::Start(start));
        let _ = file.take(to - start).read_to_end(&mut raw);
    }
    let text = String::from_utf8_lossy(&raw);
    let lines: Vec<&str> = text.trim_end_matches('\n').split('\n').collect();
    lines[lines.len().saturating_sub(max_lines)..].join("\n").trim().to_string()
}

/// pi's output section: the stream's tail within `max_bytes` and `max_lines`, with a pointer to the full log.
fn section(label: &str, path: &Path, (max_bytes, max_lines): (u64, usize)) -> String {
    let total = std::fs::metadata(path).map_or(0, |m| m.len());
    if total == 0 {
        return format!("{label}: (empty)");
    }
    let mut raw = Vec::new();
    if let Ok(mut file) = File::open(path) {
        let _ = file.seek(SeekFrom::Start(total.saturating_sub(max_bytes)));
        let _ = file.take(max_bytes).read_to_end(&mut raw);
    }
    let text = String::from_utf8_lossy(&raw);
    let mut lines: Vec<&str> = text.trim_end_matches('\n').split('\n').collect();
    if total > max_bytes && lines.len() > 1 {
        lines.remove(0);
    }
    let kept = &lines[lines.len().saturating_sub(max_lines)..];
    let shown = kept.join("\n");
    let mut out = format!("{label}:\n{shown}");
    if shown.len() as u64 + 1 < total {
        out.push_str(&format!("\n[{label} truncated: showing last {} of {}. Full log: {}]", format_size(shown.len()), format_size(total as usize), path.display()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn exit_is_reported_once_unless_status_already_saw_it() {
        let dir = std::env::temp_dir();
        let follow_ups = Arc::default();
        let mut terminals = Terminals::default();
        let started = terminals.start(&json!({"command": "echo out; echo err >&2; exit 3", "description": "  a\nb "}), &dir, None, &follow_ups).unwrap();
        assert!(started.starts_with("Started background terminal bt-1 \"a b\""));
        wait_until(|| !follow_ups.lock().unwrap().is_empty());
        let text = follow_ups.lock().unwrap().first().expect("no exit report within 5s").text.clone();
        assert!(text.starts_with("Background terminal bt-1 \"a b\" exited (exit 3) after 0s.\n\nstdout:\nout\n\nstderr:\nerr"), "{text}");
        let status = terminals.status_of(&json!({"task_id": "bt-1"}), &follow_ups).unwrap();
        assert!(status.starts_with("bt-1 [failed] \"a b\""), "{status}");
        assert!(follow_ups.lock().unwrap().is_empty());
        assert_eq!(terminals.status_of(&json!({"task_id": "bt-9"}), &follow_ups).unwrap_err(), "Unknown terminal id \"bt-9\". Known: bt-1.");
    }

    #[test]
    fn a_calls_exit_report_stays_after_status_saw_it_since_it_ends_the_call() {
        let follow_ups = Arc::default();
        let mut terminals = Terminals::default();
        terminals.start(&json!({"command": "exit 0"}), &std::env::temp_dir(), Some("toolu_1"), &follow_ups).unwrap();
        wait_until(|| !follow_ups.lock().unwrap().is_empty());
        terminals.status_of(&json!({"task_id": "bt-1"}), &follow_ups).unwrap();
        assert_eq!(follow_ups.lock().unwrap().len(), 1);
    }

    #[test]
    fn new_output_holds_only_what_the_terminal_wrote_since_the_last_call() {
        let follow_ups = Arc::default();
        let mut terminals = Terminals::default();
        terminals.start(&json!({"command": "echo one; sleep 30"}), &std::env::temp_dir(), Some("toolu_1"), &follow_ups).unwrap();
        let terminal = terminals.find("bt-1").unwrap();
        wait_until(|| terminal.log_size() > 0);
        assert_eq!(terminal.new_output().as_deref(), Some("one"));
        assert_eq!(terminal.new_output(), None);
        kill(&[terminal], &follow_ups, &AtomicBool::new(false));
    }

    #[test]
    fn kill_reports_a_killed_terminal_once_without_a_follow_up() {
        let dir = std::env::temp_dir();
        let follow_ups = Arc::default();
        let mut terminals = Terminals::default();
        terminals.start(&json!({"command": "sleep 30 &\n sleep 30"}), &dir, None, &follow_ups).unwrap();
        let targets = [terminals.find("bt-1").unwrap()];
        let abort = AtomicBool::new(false);
        let how = if cfg!(windows) { "exit 1" } else { "SIGTERM" };
        assert_eq!(kill(&targets, &follow_ups, &abort), format!("Killed bt-1 \"sleep 30 & sleep 30\" ({how})."));
        assert!(follow_ups.lock().unwrap().is_empty());
        assert_eq!(kill(&targets, &follow_ups, &abort), format!("bt-1 \"sleep 30 & sleep 30\" was already killed ({how})."));
    }

    #[test]
    fn a_blocking_wait_ends_at_the_exit_the_timeout_or_an_abort() {
        let dir = std::env::temp_dir();
        let follow_ups = Arc::default();
        let mut terminals = Terminals::default();
        terminals.start(&json!({"command": "sleep 0.3"}), &dir, None, &follow_ups).unwrap();
        terminals.start(&json!({"command": "sleep 30"}), &dir, None, &follow_ups).unwrap();
        let (quick, slow) = (terminals.find("bt-1").unwrap(), terminals.find("bt-2").unwrap());
        let not_aborted = AtomicBool::new(false);
        wait_for_exit(&quick, Duration::from_secs(10), &not_aborted).unwrap();
        assert!(quick.status() == Status::Done);
        let started = Instant::now();
        wait_for_exit(&slow, Duration::from_millis(200), &not_aborted).unwrap();
        assert!(slow.status() == Status::Running && started.elapsed() < Duration::from_secs(5));
        assert_eq!(wait_for_exit(&slow, Duration::from_secs(10), &AtomicBool::new(true)).unwrap_err(), crate::agent::ABORTED);
        kill(&[slow], &follow_ups, &not_aborted);
    }

    #[test]
    fn a_blocking_wait_asks_for_less_than_the_prompt_cache_lives() {
        assert_eq!(block_timeout(&json!({"timeout": 600_000})), Duration::from_secs(270));
        assert_eq!(block_timeout(&json!({"timeout": 5_000})), Duration::from_secs(5));
        assert_eq!(block_timeout(&json!({})), Duration::from_secs(30));
    }

    #[test]
    fn a_terminal_that_exits_at_once_is_done() {
        let dir = std::env::temp_dir();
        let follow_ups = Arc::default();
        let mut terminals = Terminals::default();
        for _ in 0..5 {
            terminals.start(&json!({"command": "exit 0"}), &dir, None, &follow_ups).unwrap();
        }
        wait_until(|| follow_ups.lock().unwrap().len() == 5);
        for terminal in &terminals.list {
            assert!(terminal.status() == Status::Done, "{}", terminal.result_text());
        }
    }

    #[test]
    #[cfg(unix)]
    fn a_running_terminal_handed_over_reports_its_exit_once_adopted() {
        let dir = std::env::temp_dir();
        let follow_ups = Arc::default();
        let mut terminals = Terminals::default();
        terminals.start(&json!({"command": "exit 0"}), &dir, None, &follow_ups).unwrap();
        terminals.start(&json!({"command": "sleep 0.5; echo late", "description": "slow"}), &dir, None, &follow_ups).unwrap();
        wait_until(|| follow_ups.lock().unwrap().len() == 1);
        let handed = terminals.hand_over();
        let (adopted_follow_ups, mut adopted) = (Arc::default(), Terminals::default());
        adopted.adopt(&handed, &adopted_follow_ups);
        assert_eq!(adopted.list.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["bt-2"]);
        wait_until(|| !adopted_follow_ups.lock().unwrap().is_empty());
        let text = adopted_follow_ups.lock().unwrap().first().expect("no exit report within 5s").text.clone();
        assert!(text.starts_with("Background terminal bt-2 \"slow\" exited (exit 0)") && text.contains("late"), "{text}");
        adopted.start(&json!({"command": "exit 0"}), &dir, None, &adopted_follow_ups).unwrap();
        assert_eq!(adopted.list.last().unwrap().id, "bt-3");
    }

    #[test]
    #[cfg(unix)]
    fn kill_reaches_children_that_outlive_the_shell() {
        let dir = std::env::temp_dir();
        let follow_ups = Arc::default();
        let mut terminals = Terminals::default();
        terminals.start(&json!({"command": "sleep 30 & echo $!", "description": "orphan"}), &dir, None, &follow_ups).unwrap();
        let terminal = terminals.find("bt-1").unwrap();
        wait_until(|| terminal.status() != Status::Running);
        let child = std::fs::read_to_string(&terminal.stdout).unwrap().trim().to_string();
        assert_eq!(kill(&[terminal], &follow_ups, &AtomicBool::new(false)), "bt-1 \"orphan\" was already done (exit 0).");
        wait_until(|| !alive(&child));
        assert!(!alive(&child), "sleep {child} survived TaskStop");
    }

    #[test]
    #[cfg(unix)]
    fn kill_ends_a_shell_that_ignores_sigterm_after_two_seconds() {
        let follow_ups = Arc::default();
        let mut terminals = Terminals::default();
        let command = "trap '' TERM; echo ready; while :; do sleep 0.1; done";
        terminals.start(&json!({"command": command, "description": "stubborn"}), &std::env::temp_dir(), None, &follow_ups).unwrap();
        let terminal = terminals.find("bt-1").unwrap();
        wait_until(|| terminal.log_size() > 0);
        let started = Instant::now();
        assert_eq!(kill(std::slice::from_ref(&terminal), &follow_ups, &AtomicBool::new(true)), "bt-1 \"stubborn\" did not stop before the user interrupted the wait.");
        assert!(started.elapsed() < FORCE_KILL_AFTER, "{:?}", started.elapsed());
        assert_eq!(kill(&[terminal], &follow_ups, &AtomicBool::new(false)), "Killed bt-1 \"stubborn\" (SIGKILL).");
        assert!((FORCE_KILL_AFTER..STOP_TIMEOUT).contains(&started.elapsed()), "{:?}", started.elapsed());
    }

    fn wait_until(done: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !done() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[cfg(unix)]
    fn alive(pid: &str) -> bool {
        crate::process::alive(pid.parse().unwrap())
    }
}
