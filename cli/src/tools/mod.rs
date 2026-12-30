use serde_json::Value;
use std::collections::BTreeSet;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub mod ask;
pub mod bg;
pub mod conflicts;
pub mod cron;
pub mod goal;
pub mod guard;
pub mod hashline;
pub mod notebook;
pub mod page;
pub mod pdf;
pub mod plan;
pub mod rtk;
pub mod sandbox;
#[cfg(unix)]
pub mod shell_snapshot;
pub mod todo;
pub mod video;
pub mod web;
pub mod widgets;

use crate::process;
use hashline::{Anchors, resolve, str_arg};
use rtk::Rtk;

pub const MAX_LINES: usize = 2000;
pub const MAX_BYTES: usize = 50 * 1024;
const MAX_COLUMNS: usize = 500;
const SEARCH_ANCHOR_BUDGET: u32 = 10 * MAX_LINES as u32;

const SCHEMAS: &str = include_str!("tools.json");

/// Safety flags of one built-in tool. Plugin and MCP tools have none; each caller keeps its own default for them.
pub struct Facts {
    pub name: &'static str,
    /// `permissions::request_for` asks before it runs, in some mode. Read only by `asks_matches_request_for`, so a new
    /// tool cannot skip a permission arm unnoticed: an unlisted tool runs unasked.
    #[cfg_attr(not(test), allow(dead_code))]
    pub asks: bool,
    /// Plan mode refuses it: it can change files.
    pub plan_blocked: bool,
    /// The work tree is snapshotted around it, so a rewind can undo it.
    pub changes_files: bool,
    /// Hidden from subagents.
    pub root_only: bool,
    /// Hidden from one-shot runs, which have no UI to show it.
    pub needs_ui: bool,
}

#[rustfmt::skip]
const FACTS: [Facts; 43] = [
    Facts { name: "Read",             asks: false, plan_blocked: false, changes_files: false, root_only: false, needs_ui: false },
    Facts { name: "Bash",             asks: true,  plan_blocked: false, changes_files: true,  root_only: false, needs_ui: false },
    Facts { name: "Write",            asks: true,  plan_blocked: true,  changes_files: true,  root_only: false, needs_ui: false },
    Facts { name: "ReplaceLines",     asks: true,  plan_blocked: true,  changes_files: true,  root_only: false, needs_ui: false },
    Facts { name: "Edit",             asks: true,  plan_blocked: true,  changes_files: true,  root_only: false, needs_ui: false },
    Facts { name: "NotebookEdit",     asks: true,  plan_blocked: true,  changes_files: true,  root_only: false, needs_ui: false },
    Facts { name: "InsertLines",      asks: true,  plan_blocked: true,  changes_files: true,  root_only: false, needs_ui: false },
    Facts { name: "Todo",             asks: false, plan_blocked: false, changes_files: false, root_only: false, needs_ui: false },
    Facts { name: "Goal",             asks: false, plan_blocked: false, changes_files: false, root_only: false, needs_ui: false },
    Facts { name: "Agent",            asks: true,  plan_blocked: true,  changes_files: true,  root_only: true,  needs_ui: false },
    Facts { name: "Workflow",         asks: true,  plan_blocked: false, changes_files: false, root_only: true,  needs_ui: false },
    // Code asks nothing itself: each call its script makes is checked as a call of that tool.
    Facts { name: "Code",             asks: false, plan_blocked: false, changes_files: false, root_only: false, needs_ui: false },
    Facts { name: "WaitForAgents",    asks: false, plan_blocked: false, changes_files: false, root_only: true,  needs_ui: false },
    Facts { name: "SendMessage",      asks: false, plan_blocked: false, changes_files: false, root_only: false, needs_ui: false },
    Facts { name: "ListAgents",       asks: false, plan_blocked: false, changes_files: false, root_only: true,  needs_ui: false },
    // Not snapshotted: the session it starts edits after the call returns.
    Facts { name: "StartSession",     asks: true,  plan_blocked: true,  changes_files: false, root_only: true,  needs_ui: true  },
    Facts { name: "delegate_task",    asks: true,  plan_blocked: true,  changes_files: false, root_only: true,  needs_ui: true  },
    Facts { name: "TaskOutput",       asks: false, plan_blocked: false, changes_files: false, root_only: true,  needs_ui: false },
    Facts { name: "TaskStop",         asks: false, plan_blocked: false, changes_files: false, root_only: true,  needs_ui: false },
    Facts { name: "CronCreate",       asks: false, plan_blocked: false, changes_files: false, root_only: true,  needs_ui: true  },
    Facts { name: "CronDelete",       asks: false, plan_blocked: false, changes_files: false, root_only: true,  needs_ui: true  },
    Facts { name: "CronList",         asks: false, plan_blocked: false, changes_files: false, root_only: true,  needs_ui: true  },
    Facts { name: "ScheduleWakeup",   asks: false, plan_blocked: false, changes_files: false, root_only: true,  needs_ui: true  },
    Facts { name: "RequestHandoff",   asks: false, plan_blocked: false, changes_files: false, root_only: true,  needs_ui: true  },
    Facts { name: "PushNotification", asks: false, plan_blocked: false, changes_files: false, root_only: true,  needs_ui: true  },
    Facts { name: "Page",             asks: false, plan_blocked: false, changes_files: false, root_only: false, needs_ui: true  },
    Facts { name: "AskUserQuestion",  asks: false, plan_blocked: false, changes_files: false, root_only: true,  needs_ui: false },
    Facts { name: "Skill",            asks: false, plan_blocked: false, changes_files: false, root_only: false, needs_ui: false },
    Facts { name: "EnterPlanMode",    asks: false, plan_blocked: false, changes_files: false, root_only: true,  needs_ui: false },
    Facts { name: "EnterWorktree",    asks: true,  plan_blocked: true,  changes_files: false, root_only: true,  needs_ui: false },
    Facts { name: "ExitWorktree",     asks: true,  plan_blocked: true,  changes_files: false, root_only: true,  needs_ui: false },
    Facts { name: "Grep",             asks: false, plan_blocked: false, changes_files: false, root_only: false, needs_ui: false },
    Facts { name: "Glob",             asks: false, plan_blocked: false, changes_files: false, root_only: false, needs_ui: false },
    Facts { name: "LSP",              asks: false, plan_blocked: false, changes_files: false, root_only: false, needs_ui: false },
    Facts { name: "WebSearch",        asks: true,  plan_blocked: false, changes_files: false, root_only: false, needs_ui: false },
    Facts { name: "WebFetch",         asks: true,  plan_blocked: false, changes_files: false, root_only: false, needs_ui: false },
    Facts { name: "GetSearchContent", asks: false, plan_blocked: false, changes_files: false, root_only: false, needs_ui: false },
    Facts { name: "Video",            asks: true,  plan_blocked: false, changes_files: false, root_only: false, needs_ui: false },
    Facts { name: "ImageGenerate",    asks: true,  plan_blocked: true,  changes_files: true,  root_only: false, needs_ui: false },
    // A widget links to the session that set it, and a subagent's session is not one the user opens.
    Facts { name: "WidgetSet",        asks: false, plan_blocked: false, changes_files: false, root_only: true,  needs_ui: false },
    Facts { name: "WidgetList",       asks: false, plan_blocked: false, changes_files: false, root_only: true,  needs_ui: false },
    Facts { name: "WidgetDelete",     asks: false, plan_blocked: false, changes_files: false, root_only: true,  needs_ui: false },
    Facts { name: "ExitPlanMode",     asks: false, plan_blocked: false, changes_files: false, root_only: false, needs_ui: false },
];

/// None for a plugin or MCP tool.
pub fn facts(name: &str) -> Option<&'static Facts> {
    FACTS.iter().find(|tool| tool.name == name)
}

/// Every tool in tools.json order, the shell tool still as `Bash`: `Client` renames it on the way out; `Agent` carries the swarm prompt like jcode's `swarm`.
/// One fixed list: the tools head the cached prompt prefix, so changing it mid-session rewrites the whole cache.
/// `image_generate` is whether an account has an image model; without one ImageGenerate is left out. `code` is the `code_mode` setting.
/// The Home Screen widget tools come only with `AGENT_FEATURE_FLAGS=home_widgets` (`widgets::enabled`).
pub fn schemas(swarm_prompt: &str, image_generate: bool, code: bool) -> Value {
    let all: Vec<Value> = serde_json::from_str(SCHEMAS).expect("tools.json is valid JSON");
    let offered = |tool: &Value| match tool["name"].as_str() {
        Some("ImageGenerate") => image_generate,
        Some("Code") => code,
        Some(name) if widgets::NAMES.contains(&name) => widgets::enabled(),
        _ => true,
    };
    let mut tools: Vec<Value> = all.into_iter().filter(offered).collect();
    let shell = process::Shell::active();
    if shell != process::Shell::Bash {
        for tool in &mut tools {
            tool["description"] = if tool["name"] == "Bash" {
                format!("Run a command in the cwd. {} No stdin. A lone cd DIR moves the session. run_in_background returns a task id.", shell.instructions())
            } else {
                shell.named(tool["description"].as_str().unwrap_or_default())
            }
            .into();
        }
    }
    if let Some(tool) = tools.iter_mut().find(|tool| tool["name"] == "Agent") {
        let base = tool["description"].as_str().expect("tools.json describes Agent");
        tool["description"] = format!("{base}\n\nSwarm prompt (user-tunable via ~/.agents/swarm-prompt.md):\n{swarm_prompt}").into();
    }
    Value::Array(tools)
}

/// The error for a call naming parameters its built-in tool does not declare. Each tool reads only its own keys, so a
/// Claude Code habit like Grep's `head_limit` would otherwise do nothing, silently.
pub fn undeclared_params(schemas: &Value, name: &str, input: &Value) -> Option<String> {
    let tool = schemas.as_array()?.iter().find(|tool| tool["name"] == name)?;
    let mut undeclared = BTreeSet::new();
    collect_undeclared(input, &tool["input_schema"], "", &mut undeclared);
    // Grep's content rows always carry an anchor or a line number, so Claude Code's `-n` asks for what the call already returns.
    if name == "Grep" {
        undeclared.remove("-n");
    }
    if undeclared.is_empty() {
        return None;
    }
    let listed: Vec<String> = undeclared.iter().map(|path| format!("`{path}`")).collect();
    Some(format!("{} does not take {}.", process::Shell::active().offered(name), listed.join(", ")))
}

fn collect_undeclared(value: &Value, schema: &Value, at: &str, undeclared: &mut BTreeSet<String>) {
    if let Value::Array(items) = value {
        for item in items {
            collect_undeclared(item, &schema["items"], at, undeclared);
        }
        return;
    }
    // A schema without `properties`, like Workflow's `args` or Read's `paths` items, takes any keys.
    let (Value::Object(object), Some(properties)) = (value, schema["properties"].as_object()) else {
        return;
    };
    for (key, item) in object {
        let path = if at.is_empty() { key.clone() } else { format!("{at}.{key}") };
        match properties.get(key) {
            Some(property) => collect_undeclared(item, property, &path, undeclared),
            None => {
                undeclared.insert(path);
            }
        }
    }
}

pub fn read_files(input: &Value, cwd: &Path, anchors: &mut Anchors, successful: &mut Vec<PathBuf>) -> Result<String, String> {
    match input["file_path"].as_str().map(|path| hashline::resolve(cwd, path)).filter(|path| pdf::is_pdf(path)) {
        Some(path) => pdf::read(&path, input).inspect(|_| successful.push(path)),
        None => anchors.read_with_paths(cwd, input, successful),
    }
}

/// Runs one tool call. The bool is true when the result is an error. Setting `abort` kills a running bash or rg.
pub fn run(name: &str, input: &Value, cwd: &Path, anchors: &mut Anchors, rtk: &Rtk, abort: &AtomicBool) -> (String, bool) {
    let result = match name {
        "Read" => read_files(input, cwd, anchors, &mut Vec::new()),
        "Bash" => bash(input, cwd, rtk, abort, None),
        "Write" => write(input, cwd, anchors),
        "ReplaceLines" => anchors.replace(input),
        "Edit" => anchors.replace_match(cwd, input),
        "NotebookEdit" => notebook::edit(input, cwd, anchors),
        "InsertLines" => anchors.insert(input),
        "Grep" => rg(input, cwd, anchors, abort),
        "Glob" => glob(input, cwd, abort),
        _ => Err(format!("Tool {name} not found")),
    };
    match result {
        Ok(text) => (text, false),
        Err(text) => (text, true),
    }
}

/// The directory a Bash command that is only `cd DIR` names: that command moves the session instead of running.
pub fn cd_target(command: &str) -> Option<&str> {
    let command = command.trim();
    if command == "cd" {
        return Some("~");
    }
    let arg = command.strip_prefix("cd ")?.trim();
    let quoted = arg.len() >= 2 && ((arg.starts_with('"') && arg.ends_with('"')) || (arg.starts_with('\'') && arg.ends_with('\'')));
    let dir = if quoted { &arg[1..arg.len() - 1] } else { arg };
    // Anything the shell would expand or chain stays a real command.
    let native = process::Shell::active() != process::Shell::Bash;
    let plain = !dir.is_empty()
        && dir != "-"
        && !(if native { dir.contains(['%', '(', ')', '^']) } else { dir.contains('\\') })
        && !dir.contains(['$', '`', '"', '\'', ';', '&', '|', '<', '>', '\n', '*', '?'])
        && (quoted || !dir.contains(' '));
    plain.then_some(dir)
}

/// Claude Code's default: a command stuck in a loop costs two minutes, not the rest of the turn.
const DEFAULT_BASH_TIMEOUT_MS: f64 = 120_000.0;

pub enum Killed {
    Timeout,
    Aborted,
}

/// An editor's terminal, where a foreground Bash command runs so the user watches it (ACP's terminal methods).
pub trait EditorTerminal: Send + Sync {
    /// Runs `script` with `bash -c` in `cwd` for tool call `call`, killing it once `abort` is set or `deadline` passes:
    /// its output, exit code, and why it was killed.
    fn run(&self, call: &str, script: &str, cwd: &Path, abort: &AtomicBool, deadline: Option<Instant>) -> Result<(String, i32, Option<Killed>), String>;
}

/// Runs a foreground Bash command that can be detached to `terminals` mid-run via `background` (Ctrl+B).
#[allow(clippy::too_many_arguments)]
pub fn bash_foreground(
    input: &Value,
    cwd: &Path,
    rtk: &Rtk,
    abort: &AtomicBool,
    background: &AtomicBool,
    terminals: &std::sync::Mutex<bg::Terminals>,
    follow_ups: &std::sync::Arc<std::sync::Mutex<Vec<crate::agent::FollowUp>>>,
    sandbox: Option<(&sandbox::Config, &Path)>,
    progress: &mut dyn FnMut(String),
) -> (String, bool) {
    match bash_impl(input, cwd, rtk, abort, None, Some((background, terminals, follow_ups)), sandbox, progress) {
        Ok(text) => (text, false),
        Err(text) => (text, true),
    }
}

/// Bash call `call` in the editor's terminal; the model gets the same text as from `run`.
pub fn bash_in_terminal(terminal: &dyn EditorTerminal, call: &str, input: &Value, cwd: &Path, rtk: &Rtk, abort: &AtomicBool) -> (String, bool) {
    match bash(input, cwd, rtk, abort, Some((terminal, call))) {
        Ok(text) => (text, false),
        Err(text) => (text, true),
    }
}

/// Runs a foreground Bash call, in the editor's `terminal` when one is given. Touches no session state, so a Code script's calls run it side by side.
pub fn bash(input: &Value, cwd: &Path, rtk: &Rtk, abort: &AtomicBool, terminal: Option<(&dyn EditorTerminal, &str)>) -> Result<String, String> {
    bash_impl(input, cwd, rtk, abort, terminal, None, None, &mut |_| {})
}

type BackgroundHandoff<'a> = (&'a AtomicBool, &'a std::sync::Mutex<bg::Terminals>, &'a std::sync::Arc<std::sync::Mutex<Vec<crate::agent::FollowUp>>>);

#[allow(clippy::too_many_arguments)]
fn bash_impl(
    input: &Value,
    cwd: &Path,
    rtk: &Rtk,
    abort: &AtomicBool,
    terminal: Option<(&dyn EditorTerminal, &str)>,
    bg_handoff: Option<BackgroundHandoff<'_>>,
    sandbox: Option<(&sandbox::Config, &Path)>,
    progress: &mut dyn FnMut(String),
) -> Result<String, String> {
    let shell = process::Shell::active();
    let raw = str_arg(input, "command")?;
    let command = if shell == process::Shell::Bash { rtk.rewrite(raw) } else { raw.to_owned() };
    #[cfg(unix)]
    shell_snapshot::wait(abort)?;
    let timeout = input["timeout"].as_f64().filter(|ms| *ms > 0.0).unwrap_or(DEFAULT_BASH_TIMEOUT_MS);
    // A timeout too large for an Instant is no timeout.
    let deadline = Instant::now().checked_add(Duration::try_from_secs_f64(timeout / 1000.0).unwrap_or(Duration::MAX));
    #[cfg(unix)]
    let command = shell_snapshot::script(&command);
    let script = if shell == process::Shell::Bash { format!("exec 2>&1; {command}") } else { command };
    let mut capture = Capture { keep: KEEP_BYTES.max(rtk.max_bytes), ..Capture::default() };
    // ACP only carries argv. cmd.exe needs a raw command line to preserve its inner quotes.
    let (code, killed) = match terminal.filter(|_| shell != process::Shell::Cmd) {
        Some((terminal, call)) => {
            let (output, code, killed) = terminal.run(call, &script, cwd, abort, deadline)?;
            capture.push(output.as_bytes());
            (code, killed)
        }
        None => {
            let mut runner = match sandbox {
                Some((cfg, home)) if cfg.enabled() => sandbox::wrap_shell(cfg, cwd, home, shell, &script)?,
                _ => shell.command(&script, false)?,
            };
            if shell != process::Shell::Bash {
                runner.stderr(Stdio::piped());
            }
            let child = runner.current_dir(cwd).stdout(Stdio::piped()).spawn().map_err(|e| format!("Cannot start {shell:?}: {e}"))?;
            let bg_flag = bg_handoff.map(|(flag, _, _)| flag);
            let mut shown: Option<Instant> = None;
            let sink = |chunk: &[u8]| {
                capture.push(chunk);
                if shown.is_none_or(|at| at.elapsed() >= PROGRESS_EVERY) {
                    shown = Some(Instant::now());
                    progress(progress_tail(&capture.text));
                }
            };
            match wait_streaming_bg(child, abort, bg_flag, deadline, sink)? {
                WaitResult::Finished(status, killed) => (exit_code(status), killed),
                WaitResult::Backgrounded {
                    child,
                    #[cfg(windows)]
                    job,
                    chunks,
                } => {
                    let (_, terminals, follow_ups) = bg_handoff.expect("bg_flag implies bg_handoff");
                    return terminals.lock().unwrap().adopt_foreground(
                        raw,
                        cwd,
                        child,
                        #[cfg(windows)]
                        job,
                        &capture.text,
                        chunks,
                        follow_ups,
                    );
                }
            }
        }
    };
    let output = truncate_tail(rtk.strip(String::from_utf8_lossy(&capture.text).into_owned()), rtk.max_bytes, rtk.max_lines, capture.spilled());
    match killed {
        Some(Killed::Timeout) => return Err(append_status(&output, &format!("Command timed out after {timeout} ms. Pass a larger `timeout` for a long build or test, or `run_in_background: true`."))),
        Some(Killed::Aborted) => return Err(append_status(&output, "Command aborted")),
        None => {}
    }
    if code != 0 {
        let mut msg = append_status(&output, &format!("Command exited with code {code}"));
        if let Some((cfg, _)) = sandbox
            && let Some(hint) = sandbox::denial_hint(cfg, &output, cwd)
        {
            msg.push('\n');
            msg.push_str(&hint);
        }
        return Err(msg);
    }
    Ok(if output.is_empty() { "(no output)".into() } else { output })
}

const PROGRESS_EVERY: Duration = Duration::from_millis(100);
const PROGRESS_LINES: usize = 5;

/// The last non-blank `PROGRESS_LINES` lines of a running command's output as a terminal shows them: a `\r` progress bar keeps its last redraw.
fn progress_tail(output: &[u8]) -> String {
    let text = rtk::strip_ansi(&String::from_utf8_lossy(&output[output.len().saturating_sub(4096)..]));
    let lines: Vec<&str> = text.lines().map(|line| line.rsplit_once('\r').map_or(line, |(_, last)| last)).filter(|line| !line.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(PROGRESS_LINES)..].join("\n")
}

fn exit_code(status: ExitStatus) -> i32 {
    status.code().unwrap_or_else(|| 128 + process::signal_of(status).expect("no exit code means a signal ended it"))
}

/// How long output may keep arriving after the command exits, so `server &` cannot hold the call.
const DRAIN_AFTER_EXIT: Duration = Duration::from_millis(500);
/// Chunks between a command and its reader: a command faster than the disk waits instead of piling up in memory.
const QUEUE: usize = 16;
/// Reads a command leaves behind at most: the queue, and for each pipe the one its reader holds and 1 MB, to which a Linux command may grow it.
const LEFT_BEHIND: usize = QUEUE + 2 * (1 + 16);

enum WaitResult {
    Finished(ExitStatus, Option<Killed>),
    Backgrounded {
        child: Child,
        #[cfg(windows)]
        job: Option<process::CommandJob>,
        chunks: mpsc::Receiver<Vec<u8>>,
    },
}

/// Feeds `child`'s stdout to `sink` until the child exits, or kills its process group once `abort` is set or `deadline` passes.
fn wait_streaming(child: Child, abort: &AtomicBool, deadline: Option<Instant>, sink: impl FnMut(&[u8])) -> Result<(ExitStatus, Option<Killed>), String> {
    match wait_streaming_bg(child, abort, None, deadline, sink)? {
        WaitResult::Finished(status, killed) => Ok((status, killed)),
        WaitResult::Backgrounded { .. } => unreachable!("background flag is None"),
    }
}

/// Feeds `child`'s stdout to `sink` until the child exits, detaches to background when `background` is set,
/// or kills its process group once `abort` is set or `deadline` passes.
fn wait_streaming_bg(mut child: Child, abort: &AtomicBool, background: Option<&AtomicBool>, deadline: Option<Instant>, mut sink: impl FnMut(&[u8])) -> Result<WaitResult, String> {
    const POLL: Duration = Duration::from_millis(10);
    #[cfg(windows)]
    let job = process::CommandJob::attach(&child);
    let kill = |pid| {
        #[cfg(windows)]
        if job.as_ref().is_some_and(process::CommandJob::terminate) {
            return;
        }
        process::signal_group(pid, process::SIGKILL);
    };
    let (sender, chunks) = mpsc::sync_channel(QUEUE);
    if let Some(stderr) = child.stderr.take() {
        read_chunks(stderr, sender.clone());
    }
    read_chunks(child.stdout.take().expect("stdout is piped"), sender);
    let killed = loop {
        match chunks.recv_timeout(POLL) {
            Ok(chunk) => sink(&chunk),
            Err(mpsc::RecvTimeoutError::Disconnected) => std::thread::sleep(POLL),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if background.is_some_and(|flag| flag.swap(false, Ordering::Relaxed)) {
            return Ok(WaitResult::Backgrounded {
                child,
                #[cfg(windows)]
                job,
                chunks,
            });
        }
        if abort.load(Ordering::Relaxed) {
            break Some(Killed::Aborted);
        }
        if deadline.is_some_and(|d| Instant::now() >= d) {
            break Some(Killed::Timeout);
        }
        match child.try_wait() {
            Ok(Some(_)) => break None,
            Ok(None) => {}
            Err(e) => {
                kill(child.id());
                let _ = child.wait();
                return Err(e.to_string());
            }
        }
    };
    if killed.is_some() {
        // The child is not reaped yet, so its pid cannot have been reused for another group.
        kill(child.id());
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let drain_until = Instant::now() + DRAIN_AFTER_EXIT;
    // Only waiting uses up `patience`: a slow disk still gets all that was left behind, and a job that writes on cannot hold the call.
    let (mut owed, mut patience) = (LEFT_BEHIND, DRAIN_AFTER_EXIT);
    while owed > 0 || Instant::now() < drain_until {
        let asked = Instant::now();
        let Ok(chunk) = chunks.recv_timeout(patience) else { break };
        patience = patience.saturating_sub(asked.elapsed());
        owed = owed.saturating_sub(1);
        sink(&chunk);
    }
    Ok(WaitResult::Finished(status, killed))
}

/// Reads `pipe` on its own thread until EOF. It keeps reading after the receiver is gone, so a background job that
/// still writes there does not die of SIGPIPE.
fn read_chunks(mut pipe: impl Read + Send + 'static, sender: mpsc::SyncSender<Vec<u8>>) {
    std::thread::spawn(move || {
        let mut buffer = vec![0; 64 * 1024];
        loop {
            match pipe.read(&mut buffer) {
                Ok(0) => return,
                Ok(read) => {
                    let _ = sender.send(buffer[..read].to_vec());
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => return,
            }
        }
    });
}

/// Bash keeps at least this much output in memory; beyond its `keep` the whole stream goes to a spill file.
const KEEP_BYTES: usize = 4 * MAX_BYTES;

/// A command's output: all of it, or at least its last `keep` bytes once it outgrew them.
#[derive(Default)]
struct Capture {
    text: Vec<u8>,
    keep: usize,
    dropped_lines: usize,
    spill: Option<SpillFile>,
}

impl Capture {
    fn push(&mut self, chunk: &[u8]) {
        self.text.extend_from_slice(chunk);
        match &mut self.spill {
            Some(spill) => spill.write(chunk),
            None if self.text.len() > self.keep => {
                let mut spill = SpillFile::create("bash");
                spill.write(&self.text);
                self.spill = Some(spill);
            }
            None => return,
        }
        // Cutting at each 64 KB chunk would move a script's 64 MB each time.
        let cut = self.text.len().saturating_sub(self.keep);
        if cut < self.keep / 4 {
            return;
        }
        self.dropped_lines += self.text[..cut].iter().filter(|&&byte| byte == b'\n').count();
        self.text.drain(..cut);
    }

    fn spilled(&self) -> Option<Spilled> {
        let spill = self.spill.as_ref()?;
        Some(Spilled { lines: self.dropped_lines, path: spill.path.clone() })
    }
}

/// The part of a stream that Capture let go of: its line count, and the file with the whole stream.
struct Spilled {
    lines: usize,
    path: String,
}

fn append_status(output: &str, status: &str) -> String {
    if output.is_empty() { status.to_string() } else { format!("{output}\n\n{status}") }
}

fn write(input: &Value, cwd: &Path, anchors: &mut Anchors) -> Result<String, String> {
    let path = resolve(cwd, str_arg(input, "file_path")?);
    let content = str_arg(input, "content")?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("Cannot create {}: {e}", parent.display()))?;
    }
    check_target(&path)?;
    let before = match anchors.editor.as_deref().filter(|editor| editor.serves(&path)) {
        Some(editor) => {
            editor.write(&path, content)?;
            None // The editor already receives and records this write through fs/write_text_file.
        }
        None => {
            let before = hashline::before_write(&path);
            hashline::replace_file(&path, content.as_bytes())?;
            before
        }
    };
    // An editor may keep a new file as an unsaved buffer, which canonicalize cannot find on disk.
    let path = crate::process::canonicalize(&path).unwrap_or(path);
    anchors.wrote = before.and_then(|old| hashline::write_mark(&path, &old, content));
    // No echo of the content: it is already in the call, and every later turn would pay for it twice.
    Ok(format!("Wrote {} lines to {}.", content.lines().count(), path.display()))
}

/// Refuses a file a write must not replace: one that is not a regular file, or one the user cannot read.
pub(crate) fn check_target(path: &Path) -> Result<(), String> {
    // Reading a FIFO blocks and /dev/zero never ends; abort cannot stop either.
    if path.exists() && !path.is_file() {
        return Err(format!("{} is not a regular file.", path.display()));
    }
    // The rename in replace_file would succeed over a file the user cannot even read.
    if let Err(e) = std::fs::File::open(path)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        return Err(format!("Cannot read {}: {e}", path.display()));
    }
    Ok(())
}

/// pi file-search's rg argv as JSON events: the pattern after `--`, counts clamped.
fn rg_args(input: &Value) -> Result<Vec<String>, String> {
    let first = match input["output_mode"].as_str() {
        Some("files_with_matches") => "--files-with-matches",
        Some("count") => "--count",
        _ => "--json",
    };
    let mut args = vec![first.to_string()];
    args.push(if input["-i"].as_bool() == Some(true) { "--ignore-case" } else { "--smart-case" }.into());
    if input["fixed_strings"].as_bool() == Some(true) {
        args.push("--fixed-strings".into());
    }
    for (flag, rg_flag) in [("-C", "--context"), ("-A", "--after-context"), ("-B", "--before-context")] {
        if !input[flag].is_null() {
            args.extend([rg_flag.into(), clamped(&input[flag], 0, 0, MAX_CONTEXT_LINES)]);
        }
    }
    args.extend(file_filters(input));
    args.extend(["--max-count".into(), clamped(&input["limit"], DEFAULT_MATCHES, 1, MAX_MATCHES)]);
    args.extend(["--".into(), str_arg(input, "pattern")?.into()]);
    args.extend(search_path(input));
    Ok(args)
}

/// The flags that pick which files a Grep reads.
fn file_filters(input: &Value) -> Vec<String> {
    let mut args = Vec::new();
    if input["hidden"].as_bool() == Some(true) {
        args.push("--hidden".into());
    }
    if let Some(glob) = input["glob"].as_str().filter(|g| !g.is_empty()) {
        args.extend(["--glob".into(), glob.into()]);
    }
    if let Some(file_type) = input["type"].as_str().filter(|t| !t.is_empty()) {
        args.extend(["--type".into(), file_type.into()]);
    }
    args
}

/// The files a Grep with this input reads in the folder `root`, one path relative to it per line.
pub fn grep_files(input: &Value, root: &Path) -> Result<String, String> {
    let args: Vec<String> = ["--files".to_string()].into_iter().chain(file_filters(input)).collect();
    search("rg", &args, root, &AtomicBool::new(false), RG_OK)
}

fn clamped(value: &Value, default: u64, min: u64, max: u64) -> String {
    let number = value.as_f64().map_or(default, |n| n.floor().max(0.0) as u64);
    number.clamp(min, max).to_string()
}

/// The `path` argument with pi's normalization: a leading `@` dropped, `~` expanded.
fn search_path(input: &Value) -> Option<String> {
    let path = input["path"].as_str()?.trim();
    let path = path.strip_prefix('@').unwrap_or(path);
    // Without HOME `~` stays literal, so the search fails instead of running on `/`.
    let home = std::env::var("HOME");
    let path = match (path.strip_prefix('~'), home) {
        (Some(""), Ok(home)) => home,
        (Some(rest), Ok(home)) if rest.starts_with('/') => format!("{home}{rest}"),
        _ => path.to_string(),
    };
    (!path.is_empty()).then_some(path)
}

fn rg(input: &Value, cwd: &Path, anchors: &mut Anchors, abort: &AtomicBool) -> Result<String, String> {
    let args = rg_args(input)?;
    let output = search("rg", &args, cwd, abort, RG_OK)?;
    // rg refuses --json next to --files-with-matches or --count, so those modes return its plain rows.
    let rows = if args[0] == "--json" { rg_rows(&output, cwd, anchors)? } else { output };
    Ok(if rows.is_empty() { "No matches found".into() } else { truncate_search(rows, "rg") })
}

/// Fast glob file matching via `rg --files --glob`, sorted by modification time (newest first).
fn glob(input: &Value, cwd: &Path, abort: &AtomicBool) -> Result<String, String> {
    let pattern = str_arg(input, "pattern")?;
    if pattern.trim().is_empty() {
        return Err("Glob pattern must not be empty.".into());
    }
    let dir = match input["path"].as_str().map(str::trim).filter(|p| !p.is_empty()) {
        Some(path) => resolve(cwd, path),
        None => cwd.to_path_buf(),
    };
    // rg matches a pattern with a `/` against paths from its own directory, not from the one it searches, so it runs there.
    // A path that is no directory stays an argument, for rg to say what is wrong with it.
    let (run_in, target) = if dir.is_dir() { (dir.as_path(), ".".into()) } else { (cwd, dir.display().to_string()) };
    let args = vec!["--files".into(), "--glob".into(), pattern.to_string(), target];
    let output = search("rg", &args, run_in, abort, RG_OK)?;
    if output.trim().is_empty() {
        return Ok("No files found.".into());
    }
    let mut entries: Vec<(std::time::SystemTime, String)> = output
        .lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let full = run_in.join(Path::new(line).strip_prefix(".").unwrap_or(Path::new(line)));
            let mtime = std::fs::metadata(&full).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
            let shown = full.strip_prefix(cwd).unwrap_or(&full).display().to_string();
            (mtime, shown)
        })
        .collect();
    entries.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let rows = entries.into_iter().map(|(_, path)| path).collect::<Vec<_>>().join("\n");
    Ok(truncate_search(rows, "glob"))
}

/// rg's JSON events as `path:anchor│line` rows, `path-anchor│line` for context, so an edit can follow without a read.
/// A file the anchors cannot track (binary, not UTF-8) shows line numbers instead, and so does every file past the
/// MAX_LINES rows the page shows, so anchoring them costs nothing. Past SEARCH_ANCHOR_BUDGET new anchors in one call
/// the rest show line numbers too: anchors are never freed, and 2000 hit files of 2000 lines would use up the session's.
fn rg_rows(json: &str, cwd: &Path, anchors: &mut Anchors) -> Result<String, String> {
    let mut rows = Vec::new();
    let mut tracked: Option<PathBuf> = None;
    let minted_before = anchors.minted();
    for line in json.lines() {
        let event: Value = serde_json::from_str(line).map_err(|e| format!("Cannot parse rg output: {e}"))?;
        let data = &event["data"];
        let path = data["path"]["text"].as_str().unwrap_or("[path is not UTF-8]");
        let separator = match event["type"].as_str() {
            Some("begin") => {
                let in_budget = rows.len() < MAX_LINES && anchors.minted() - minted_before < SEARCH_ANCHOR_BUDGET;
                tracked = if in_budget { crate::process::canonicalize(cwd.join(path)).ok().filter(|file| anchors.track(file, MAX_LINES).is_ok()) } else { None };
                continue;
            }
            Some("match") => ':',
            Some("context") => '-',
            _ => continue,
        };
        let number = data["line_number"].as_u64().ok_or("rg event without line_number")? as usize;
        let mark = match tracked.as_deref().and_then(|file| anchors.line_anchor(file, number)) {
            Some(anchor) => format!("{anchor}│"),
            None => format!("{number}{separator}"),
        };
        let text = data["lines"]["text"].as_str().map_or("[line is not UTF-8]", |text| text.trim_end_matches(['\n', '\r']));
        rows.push(format!("{path}{separator}{mark}{}", cut_columns(text)));
    }
    Ok(rows.join("\n"))
}

/// rg ignores --max-columns in JSON mode, so long lines are cut here, the way its preview cuts them.
fn cut_columns(text: &str) -> String {
    match text.char_indices().nth(MAX_COLUMNS) {
        Some((end, _)) => format!("{} [... omitted end of long line]", &text[..end]),
        None => text.to_string(),
    }
}

/// rg exits 1 for "no matches", and 2 when a path failed even after printing matches for the others.
const RG_OK: &[i32] = &[0, 1, 2];
const MAX_CONTEXT_LINES: u64 = 20;
const DEFAULT_MATCHES: u64 = 100;
const MAX_MATCHES: u64 = 1000;

fn search(program: &str, args: &[String], cwd: &Path, abort: &AtomicBool, ok_codes: &[i32]) -> Result<String, String> {
    // A shim can print partial results before retrying rg on exit 2. Buffer each
    // attempt separately so Grep and Glob never see the same matches twice.
    let deadline = Instant::now().checked_add(Duration::from_secs(120));
    let mut blood = cfg!(unix) && program == "rg" && std::env::var_os("BLOOD_SHIM_OFF").as_deref() != Some(std::ffi::OsStr::new("1"));
    let (code, stdout, stderr) = loop {
        let mut cmd = process::tool_command(if blood { "bgrep" } else { program });
        if cfg!(unix) && !blood {
            cmd.env("BLOOD_SHIM_OFF", "1");
        }
        let mut child = match cmd.args(args).current_dir(cwd).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() {
            Ok(child) => child,
            Err(_) if blood => {
                blood = false;
                continue;
            }
            Err(e) => return Err(format!("Cannot run {program}: {e}")),
        };
        let mut stderr = child.stderr.take().expect("stderr is piped");
        let stderr = std::thread::spawn(move || {
            let mut text = Vec::new();
            let _ = stderr.read_to_end(&mut text);
            String::from_utf8_lossy(&text).trim().to_string()
        });
        let mut stdout = Vec::new();
        let (status, killed) = wait_streaming(child, abort, deadline, |chunk| stdout.extend_from_slice(chunk))?;
        match killed {
            Some(Killed::Timeout) => return Err(format!("{program} timed out after 120s")),
            Some(Killed::Aborted) => return Err(format!("{program} aborted")),
            None => {}
        }
        let code = exit_code(status);
        if blood && code == 2 {
            blood = false;
            continue;
        }
        break (code, stdout, stderr);
    };
    let stdout = String::from_utf8_lossy(&stdout).trim_end_matches('\n').to_string();
    // rg exits 2 when any path failed; with --json it still prints a summary event, so only a match makes it a partial success.
    let matched = if args.iter().any(|arg| arg == "--json") { stdout.contains("\"type\":\"match\"") } else { !stdout.is_empty() };
    if !ok_codes.contains(&code) || (code == 2 && !matched) {
        let stderr = stderr.join().expect("the stderr reader does not panic");
        return Err(format!("{program} failed: {}", if stderr.is_empty() { format!("exit code {code}") } else { stderr }));
    }
    Ok(stdout)
}

/// pi file-search's page: the first MAX_LINES / MAX_BYTES, with the full output in a temp file.
fn truncate_search(text: String, label: &str) -> String {
    let Some(head) = cut_head(&text, label) else { return text };
    let content = &text[..head.bytes];
    format!(
        "{content}\n\n[Output truncated: {} of {} lines ({} of {}). Full output saved to: {}. Read it with offset={} to continue.]",
        head.lines,
        head.total,
        format_size(content.len()),
        format_size(text.len()),
        head.path,
        head.lines + 1
    )
}

/// Keeps the first MAX_LINES / MAX_BYTES of `text`; the full text goes to a temp file named after `label`.
pub fn truncate_head(text: String, label: &str) -> String {
    let Some(head) = cut_head(&text, label) else { return text };
    format!("{}\n\n[Showing lines 1-{} of {}. Full output: {}]", &text[..head.bytes], head.lines, head.total, head.path)
}

struct Head {
    bytes: usize,
    lines: usize,
    total: usize,
    path: String,
}

/// The longest head of `text` within MAX_LINES / MAX_BYTES, or None when it all fits; spills the full text.
/// A first line over MAX_BYTES is cut, so the head is never empty.
fn cut_head(text: &str, label: &str) -> Option<Head> {
    let total = text.lines().count();
    if total <= MAX_LINES && text.len() <= MAX_BYTES {
        return None;
    }
    let path = spill(text, label);
    let (lines, bytes) = fit(text.split_inclusive('\n'), MAX_BYTES, MAX_LINES);
    if lines == 0 {
        return Some(Head { bytes: text.floor_char_boundary(MAX_BYTES), lines: 1, total, path });
    }
    Some(Head { bytes: text[..bytes].strip_suffix('\n').map_or(bytes, str::len), lines, total, path })
}

/// How many of `lines`, at most `max_lines`, fit whole in `max_bytes`, and their bytes.
fn fit<'a>(lines: impl Iterator<Item = &'a str>, max_bytes: usize, max_lines: usize) -> (usize, usize) {
    let (mut count, mut bytes) = (0, 0);
    for line in lines.take(max_lines) {
        if bytes + line.len() > max_bytes {
            break;
        }
        bytes += line.len();
        count += 1;
    }
    (count, bytes)
}

/// The tail a direct Bash call shows, for a script's Bash whose whole output went to the script.
pub fn shown_tail(text: String) -> String {
    truncate_tail(text, MAX_BYTES, MAX_LINES, None)
}

/// Keeps the last `max_lines` / `max_bytes` of `text`, like pi's bash tool. `spilled` is the part of the stream
/// before `text` that was already let go of.
fn truncate_tail(text: String, max_bytes: usize, max_lines: usize, spilled: Option<Spilled>) -> String {
    let body = text.trim_end_matches('\n');
    let dropped_lines = spilled.as_ref().map_or(0, |spilled| spilled.lines);
    let total = dropped_lines + body.lines().count();
    if spilled.is_none() && total <= max_lines && text.len() <= max_bytes {
        return text;
    }
    let path = match spilled {
        Some(spilled) => spilled.path,
        None => spill(&text, "bash"),
    };
    let (kept, bytes) = fit(body.split_inclusive('\n').rev(), max_bytes, max_lines);
    if kept == 0 {
        let start = body.ceil_char_boundary(body.len().saturating_sub(max_bytes));
        return format!("{}\n\n[Showing the last {} of line {total}. Full output: {path}]", &body[start..], format_size(body.len() - start));
    }
    format!("{}\n\n[Showing lines {}-{total} of {total}. Full output: {path}]", &body[body.len() - bytes..], total - kept + 1)
}

/// Saves `text` to its own spill file and returns the path, or why it could not be saved.
fn spill(text: &str, label: &str) -> String {
    let mut file = SpillFile::create(label);
    file.write(text.as_bytes());
    file.path
}

/// An owner-only temp file for output too long to show; `path` says why it is missing when it could not be written.
struct SpillFile {
    file: Option<File>,
    path: String,
}

impl SpillFile {
    fn create(label: &str) -> Self {
        match private_file(label, "log") {
            Ok((file, path)) => Self { file: Some(file), path: path.display().to_string() },
            Err(e) => Self { file: None, path: format!("(not saved: {e})") },
        }
    }

    fn write(&mut self, bytes: &[u8]) {
        let Some(file) = &mut self.file else { return };
        if let Err(e) = file.write_all(bytes) {
            self.file = None;
            self.path = format!("(not saved: {e})");
        }
    }
}

pub(crate) fn spill_dir() -> PathBuf {
    spill_dir_of(std::process::id())
}

pub(crate) fn spill_dir_of(pid: u32) -> PathBuf {
    std::env::temp_dir().join(format!("agent-{pid}"))
}

/// A new owner-only `{stem}-{n}.{extension}` in this run's spill dir.
pub(crate) fn private_file(stem: &str, extension: &str) -> Result<(File, PathBuf), String> {
    static CREATED: AtomicUsize = AtomicUsize::new(0);
    let dir = spill_dir();
    crate::process::private_dir(&dir)?;
    loop {
        let path = dir.join(format!("{stem}-{}.{extension}", CREATED.fetch_add(1, Ordering::Relaxed)));
        match crate::process::private_file().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((file, path)),
            // /reload keeps the dir and its terminals' logs, and the server it execs counts from 0 again.
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("Cannot create {}: {e}", path.display())),
        }
    }
}

/// Spill files are only for this run, so quitting removes them.
pub fn remove_spills() {
    // First: a login shell still running would write its files into the dir again.
    #[cfg(unix)]
    shell_snapshot::cleanup();
    let _ = std::fs::remove_dir_all(spill_dir());
}

/// Removes the spill and web store dirs of agents no longer running: a stop on Windows is TerminateProcess, so no
/// agent there cleans up after itself.
#[cfg(windows)]
pub fn remove_dead_agents_spills() {
    let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let pid = name.to_str().and_then(|name| name.strip_prefix("agent-web-").or(name.strip_prefix("agent-"))).and_then(|pid| pid.parse().ok());
        if let Some(pid) = pid
            && !crate::process::alive(pid)
        {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

pub fn format_size(bytes: usize) -> String {
    match bytes {
        b if b < 1024 => format!("{b}B"),
        // Under 1023.95KB, which `{:.1}` would print as 1024.0KB.
        b if b < 1024 * 1024 - 51 => format!("{:.1}KB", b as f64 / 1024.0),
        b => format!("{:.1}MB", b as f64 / (1024.0 * 1024.0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Arc;

    #[test]
    fn every_built_in_tool_states_its_facts() {
        let schemas: Vec<Value> = serde_json::from_str(SCHEMAS).unwrap();
        let mut tools: Vec<&str> = schemas.iter().map(|tool| tool["name"].as_str().unwrap()).collect();
        tools.push("ExitPlanMode");
        tools.sort();
        let mut listed: Vec<&str> = FACTS.iter().map(|facts| facts.name).collect();
        listed.sort();
        assert_eq!(listed, tools);
    }

    #[test]
    fn asks_matches_request_for() {
        let probe = json!({"source": "https://x", "includeContent": true});
        for facts in &FACTS {
            let asks = crate::agent::permissions::request_for(facts.name, &probe, &[]).is_some();
            assert_eq!(asks, facts.asks, "{}", facts.name);
        }
    }

    #[test]
    fn only_a_plain_cd_names_a_directory() {
        let moves = [("cd", "~"), ("cd ../api", "../api"), ("  cd ~/x  ", "~/x"), ("cd \"My Dir\"", "My Dir"), ("cd '/a b'", "/a b")];
        for (command, dir) in moves {
            assert_eq!(cd_target(command), Some(dir), "{command}");
        }
        let runs = ["cd x && ls", "cd x; ls", "cd $HOME", "cd -", "cd a b", "cd My\\ Dir", "cd *", "cdx", "ls", "cd x\nls", "cd \"x"];
        for command in runs {
            assert_eq!(cd_target(command), None, "{command}");
        }
    }

    fn run_bash(input: Value, abort: &Arc<AtomicBool>) -> (String, bool) {
        run("Bash", &input, &std::env::temp_dir(), &mut Anchors::new("t"), &Rtk::OFF, abort)
    }

    #[test]
    fn widgets_are_offered_only_behind_their_flag() {
        let offered = schemas("", false, false);
        for name in widgets::NAMES {
            assert_eq!(offered.as_array().unwrap().iter().any(|tool| tool["name"] == name), widgets::enabled(), "{name}");
        }
    }

    #[test]
    fn image_generate_and_code_are_offered_only_when_asked() {
        let offers = |images: bool, code: bool, name: &str| schemas("", images, code).as_array().unwrap().iter().any(|tool| tool["name"] == name);
        assert!(offers(true, false, "ImageGenerate"));
        assert!(!offers(false, true, "ImageGenerate"));
        assert!(offers(false, true, "Code"));
        assert!(!offers(true, false, "Code"));
    }

    #[test]
    fn parameters_a_schema_lacks_are_named_at_any_depth() {
        let tools = schemas("", false, false);
        let undeclared = |name: &str, input: Value| undeclared_params(&tools, name, &input);
        assert_eq!(undeclared("Grep", json!({"pattern": "x", "head_limit": 5, "-n": true})).unwrap(), "Grep does not take `head_limit`.");
        assert_eq!(undeclared("Grep", json!({"pattern": "x", "-n": true})), None);
        assert_eq!(undeclared("TaskOutput", json!({"task_id": "bt-1", "block": true, "timeout": 300000})), None);
        assert_eq!(undeclared("TaskOutput", json!({"task_id": "bt-1", "tail": 5})).unwrap(), "TaskOutput does not take `tail`.");
        let edits = json!({"file_path": "a", "edits": [{"old_string": "a", "new_string": "b", "bogus_opt": true}, {"old_string": "c", "new_string": "d", "bogus_opt": true}]});
        assert_eq!(undeclared("Edit", edits).unwrap(), "Edit does not take `edits.bogus_opt`.");
        assert_eq!(undeclared("Edit", json!({"file_path": "a", "old_string": "a", "new_string": "b", "replace_all": true})), None);
        assert_eq!(undeclared("Agent", json!({"tasks": [{"description": "a", "prompt": "x", "bogus_field": "Explore"}]})).unwrap(), "Agent does not take `tasks.bogus_field`.");
        assert_eq!(undeclared("ListAgents", json!({"all": true})).unwrap(), "ListAgents does not take `all`.");
    }

    #[test]
    fn declared_parameters_free_form_values_and_other_tools_pass() {
        let tools = schemas("", false, false);
        let undeclared = |name: &str, input: Value| undeclared_params(&tools, name, &input);
        assert_eq!(undeclared("Grep", json!({"pattern": "x", "-C": 2, "-A": 3, "-B": 1, "output_mode": "count"})), None);
        assert_eq!(undeclared("TaskStop", json!({"task_id": "bt-1"})), None);
        assert_eq!(undeclared("Workflow", json!({"script": "x", "args": {"any": {"key": 1}}})), None);
        assert_eq!(undeclared("Read", json!({"paths": [{"file_path": "a", "offset": 2}, "b"]})), None);
        assert_eq!(undeclared("mcp__server__tool", json!({"anything": 1})), None);
    }

    #[test]
    fn bash_reports_exit_code_and_merged_output() {
        let (out, err) = run_bash(json!({"command": "echo out; echo err >&2; exit 3"}), &Arc::default());
        assert!(err);
        assert_eq!(out, "out\nerr\n\n\nCommand exited with code 3");
    }

    #[cfg(windows)]
    #[test]
    fn abort_stops_powershell_and_its_child() {
        let script = "$p = Start-Process powershell.exe -ArgumentList '-NoProfile -Command Start-Sleep 30' -NoNewWindow -PassThru; Write-Output $p.Id; $p.WaitForExit()";
        let child = process::Shell::WindowsPs51.command(script, false).unwrap().stdout(Stdio::piped()).spawn().unwrap();
        let abort = AtomicBool::new(false);
        let mut bytes = Vec::new();
        let mut pid = None;
        let (_, killed) = wait_streaming(child, &abort, Some(Instant::now() + Duration::from_secs(15)), |chunk| {
            bytes.extend_from_slice(chunk);
            if pid.is_none() && bytes.contains(&b'\n') {
                pid = String::from_utf8_lossy(&bytes).lines().next().unwrap().trim().parse::<u32>().ok();
                abort.store(true, Ordering::Relaxed);
            }
        })
        .unwrap();
        assert!(matches!(killed, Some(Killed::Aborted)));
        let pid = pid.unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while process::alive(pid) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!process::alive(pid));
    }

    #[test]
    fn bash_timeout_kills_the_command() {
        let (out, err) = run_bash(json!({"command": "echo start; sleep 30", "timeout": 500}), &Arc::default());
        assert!(err);
        assert_eq!(out, "start\n\n\nCommand timed out after 500 ms. Pass a larger `timeout` for a long build or test, or `run_in_background: true`.");
    }

    #[test]
    fn bash_commands_cannot_take_over_the_terminal() {
        // `zsh -i` from a command took the tty's foreground group, and the TUI stopped on its next read.
        let (out, _) = run_bash(json!({"command": "if : </dev/tty; then echo tty; else echo no tty; fi"}), &Arc::default());
        assert!(out.ends_with("no tty\n"), "{out}");
    }

    #[test]
    fn abort_kills_a_running_command() {
        let abort = Arc::new(AtomicBool::new(false));
        let setter = abort.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            setter.store(true, Ordering::Relaxed);
        });
        let started = Instant::now();
        let (out, err) = run_bash(json!({"command": "echo start; sleep 30"}), &abort);
        assert!(err && started.elapsed() < Duration::from_secs(5));
        assert_eq!(out, "start\n\n\nCommand aborted");
    }

    #[test]
    fn tail_truncation_keeps_the_end() {
        let text: String = (1..=2500).map(|i| format!("{i}\n")).collect();
        let out = truncate_tail(text, MAX_BYTES, MAX_LINES, None);
        assert!(out.starts_with("501\n"));
        assert!(out.contains("[Showing lines 501-2500 of 2500."));
    }

    #[test]
    fn tail_truncation_cuts_one_long_line_on_a_char_boundary() {
        let out = truncate_tail(format!("{}x", "é".repeat(10)), 6, MAX_LINES, None);
        assert!(out.starts_with("ééx\n\n[Showing the last 5B of line 1."), "{out}");
    }

    #[test]
    fn tail_truncation_ignores_trailing_blank_lines_and_carriage_returns() {
        let out = truncate_tail(format!("{}\n\n", "a".repeat(13_000)), 12_000, MAX_LINES, None);
        assert!(out.starts_with(&"a".repeat(12_000)), "{}", &out[..40]);
        let out = truncate_tail(format!("{}\nok\n\n\n", "é".repeat(10)), 6, MAX_LINES, None);
        assert!(out.starts_with("ok\n\n[Showing lines 2-2 of 2."), "{out}");
        let out = truncate_tail("éé\r\n".repeat(3000), 12_000, MAX_LINES, None);
        assert!(out.starts_with("éé\r\n") && out.contains("[Showing lines 1001-3000 of 3000."), "{}", &out[out.len() - 120..]);
    }

    #[test]
    fn tail_of_a_spilled_stream_counts_the_lines_it_dropped() {
        let spilled = Spilled { lines: 7000, path: "/tmp/full.log".into() };
        let out = truncate_tail("x\ny\n".into(), MAX_BYTES, MAX_LINES, Some(spilled));
        assert_eq!(out, "x\ny\n\n[Showing lines 7001-7002 of 7002. Full output: /tmp/full.log]");
    }

    #[test]
    fn head_truncation_keeps_whole_lines_of_crlf_text_and_part_of_an_overlong_first_line() {
        let out = truncate_head("éé\r\n".repeat(2500), "test");
        assert!(out.starts_with("éé\r\n") && out.contains("[Showing lines 1-2000 of 2500."), "{}", &out[out.len() - 120..]);
        let out = truncate_head(format!("{}\nb\n", "a".repeat(60_000)), "test");
        assert!(out.starts_with(&"a".repeat(MAX_BYTES)) && out.contains("[Showing lines 1-1 of 2."), "{}", &out[out.len() - 120..]);
    }

    #[test]
    #[cfg(unix)]
    fn spills_get_their_own_owner_only_files() {
        use std::os::unix::fs::PermissionsExt;
        let (first, second) = (spill("one", "test"), spill("two", "test"));
        assert_ne!(first, second);
        assert_eq!(std::fs::read_to_string(&first).unwrap(), "one");
        assert_eq!(std::fs::metadata(&second).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn bash_does_not_wait_for_background_jobs_or_panic_on_a_huge_timeout() {
        let started = Instant::now();
        let (out, err) = run_bash(json!({"command": "sleep 3 & echo started", "timeout": 1e20}), &Arc::default());
        assert!(!err && started.elapsed() < Duration::from_secs(2), "{out}");
        assert_eq!(out, "started\n");
    }

    #[test]
    #[cfg(unix)]
    fn a_background_job_that_never_stops_writing_cannot_hold_the_call() {
        for script in ["(for i in $(seq 50); do echo x; sleep 0.1; done) &", "head -c 1000000000 /dev/zero &"] {
            let child = process::Shell::Bash.command(script, false).unwrap().stdout(Stdio::piped()).spawn().unwrap();
            let started = Instant::now();
            wait_streaming(child, &AtomicBool::new(false), None, |_| std::thread::sleep(Duration::from_millis(1))).unwrap();
            assert!(started.elapsed() < Duration::from_secs(3), "{script} held the call for {:?}", started.elapsed());
        }
    }

    #[test]
    fn bash_output_over_the_memory_cap_streams_to_the_full_log() {
        let (out, err) = run_bash(json!({"command": "seq 1 100000"}), &Arc::default());
        assert!(!err && out.contains("[Showing lines 98001-100000 of 100000. Full output: "), "{}", &out[out.len() - 160..]);
        let path = out.rsplit("Full output: ").next().unwrap().trim_end_matches(']');
        let full = std::fs::read_to_string(path).unwrap();
        assert_eq!(full.lines().count(), 100_000);
        assert!(full.starts_with("1\n2\n") && full.ends_with("\n100000\n"));
    }

    #[test]
    fn a_command_faster_than_its_reader_waits_and_loses_nothing() {
        // On CI's Ubuntu 26.04 `head` grows each pipe to 1 MB, so far more than the queue is left behind there.
        let script = "head -c 1500000 /dev/zero >&2 & head -c 1500000 /dev/zero; wait";
        let child = process::Shell::Bash.command(script, false).unwrap().stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let mut read = 0;
        wait_streaming(child, &AtomicBool::new(false), None, |chunk| {
            read += chunk.len();
            std::thread::sleep(Duration::from_nanos(chunk.len() as u64 * 600));
        })
        .unwrap();
        assert_eq!(read, 3_000_000);
    }

    #[test]
    #[cfg(unix)]
    fn a_background_job_keeps_writing_after_the_call_ends_with_a_full_queue() {
        let done = std::env::temp_dir().join(format!("agent-full-queue-{}", std::process::id()));
        let _ = std::fs::remove_file(&done);
        let script = format!("head -c 5000000 /dev/zero && touch '{}' &", done.display());
        let child = process::Shell::Bash.command(&script, false).unwrap().stdout(Stdio::piped()).spawn().unwrap();
        wait_streaming(child, &AtomicBool::new(false), None, |_| std::thread::sleep(Duration::from_millis(50))).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !done.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(done.exists());
        std::fs::remove_file(&done).unwrap();
    }

    #[test]
    fn rg_keeps_matches_when_another_path_fails() {
        let dir = std::env::temp_dir().join(format!("agent-rg-partial-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "needle\n").unwrap();
        let rows = search("rg", &["needle".into(), "a.txt".into(), "missing.txt".into()], &dir, &Arc::default(), RG_OK).unwrap();
        assert_eq!(rows, "a.txt:needle");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rg_files_and_count_modes_skip_anchors() {
        let dir = std::env::temp_dir().join(format!("agent-rg-modes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "needle\nneedle\n").unwrap();
        let mut anchors = Anchors::new("t");
        let abort = AtomicBool::new(false);
        assert_eq!(rg(&json!({"pattern": "needle", "output_mode": "files_with_matches"}), &dir, &mut anchors, &abort).unwrap(), "a.txt");
        assert_eq!(rg(&json!({"pattern": "needle", "output_mode": "count"}), &dir, &mut anchors, &abort).unwrap(), "a.txt:2");
        assert_eq!(anchors.minted(), 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rg_reports_a_missing_path_instead_of_no_matches() {
        let error = rg(&json!({"pattern": "needle", "path": "/nonexistent-agent-path"}), &std::env::temp_dir(), &mut Anchors::new("t"), &AtomicBool::new(false)).unwrap_err();
        assert!(error.starts_with("rg failed"), "{error}");
    }

    #[test]
    fn long_bash_output_keeps_its_end_and_saves_the_full_log() {
        // About 68 KB in 1500 lines: under the line cap, over the 50 KB byte cap.
        let pad = "x".repeat(32);
        let command = format!("awk 'BEGIN {{ for (i = 1; i <= 1500; i++) print \"line\", i, \"{pad}\" }}'");
        let (out, _) = run("Bash", &json!({ "command": command }), &std::env::temp_dir(), &mut Anchors::new("t"), &Rtk::ON, &Arc::default());
        assert!(out.contains(&format!("\nline 1500 {pad}\n")), "{}", &out[out.len().saturating_sub(300)..]);
        let path = out.rsplit("Full output: ").next().unwrap().trim_end_matches(']');
        assert_eq!(std::fs::read_to_string(path).unwrap(), (1..=1500).map(|i| format!("line {i} {pad}\n")).collect::<String>());
    }

    #[test]
    fn rg_hits_in_a_long_file_show_line_numbers_and_mint_no_anchors() {
        let dir = std::env::temp_dir().join(format!("agent-rg-long-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("long.txt"), format!("needle\n{}", "x\n".repeat(MAX_LINES))).unwrap();
        let found = rg(&json!({"pattern": "needle"}), &dir, &mut Anchors::new("t"), &AtomicBool::new(false)).unwrap();
        assert_eq!(found, "long.txt:1:needle");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn one_rg_call_stops_minting_anchors_past_its_budget() {
        let dir = std::env::temp_dir().join(format!("agent-rg-budget-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file_lines = MAX_LINES - 1;
        let files = SEARCH_ANCHOR_BUDGET as usize / file_lines + 2;
        for index in 0..files {
            std::fs::write(dir.join(format!("{index}.txt")), format!("needle\n{}", "x\n".repeat(file_lines - 1))).unwrap();
        }
        let found = rg(&json!({"pattern": "needle"}), &dir, &mut Anchors::new("t"), &AtomicBool::new(false)).unwrap();
        assert_eq!(found.lines().filter(|row| row.ends_with(":1:needle")).count(), 1, "{found}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn grep_respects_ignore_rules_literal_tokens_case_and_context() {
        let dir = std::env::temp_dir().join(format!("agent-grep-modes-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::write(dir.join(".gitignore"), "private.txt\n").unwrap();
        std::fs::write(dir.join("private.txt"), "A.B\n").unwrap();
        std::fs::write(dir.join("notes.txt"), "before\nA.B\na-b\na.b\nafter\n").unwrap();
        let mut anchors = Anchors::new("");
        let abort = AtomicBool::new(false);
        let mut search = |input: Value| rg(&input, &dir, &mut anchors, &abort).unwrap();
        let literal = search(json!({"pattern":"a.b", "fixed_strings":true}));
        assert_eq!(literal.lines().count(), 2, "{literal}");
        assert!(literal.contains("│A.B") && literal.contains("│a.b") && !literal.contains("private.txt"));
        let upper = search(json!({"pattern":"A.B", "fixed_strings":true, "-B":1}));
        assert_eq!(upper.lines().count(), 2, "{upper}");
        assert!(upper.contains("│before") && !upper.contains("│a-b"));
        let insensitive = search(json!({"pattern":"A.B", "-i":true, "-A":1}));
        assert_eq!(insensitive.lines().count(), 4, "{insensitive}");
        assert!(insensitive.contains("│a-b") && insensitive.contains("│after") && !insensitive.contains("│before"));
        assert_eq!(search(json!({"pattern":"absent"})), "No matches found");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rg_rows_carry_anchors_that_replace_accepts_without_a_read() {
        let dir = std::env::temp_dir().join(format!("agent-rg-anchors-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "alpha\nbeta\ngamma\n").unwrap();
        let mut anchors = Anchors::new("");
        let abort = Arc::new(AtomicBool::new(false));
        let (found, is_error) = run("Grep", &json!({"pattern": "beta", "-C": 1}), &dir, &mut anchors, &Rtk::OFF, &abort);
        assert!(!is_error, "{found}");
        let rows: Vec<&str> = found.lines().collect();
        assert_eq!(rows.len(), 3, "{found}");
        assert!(rows[0].starts_with("a.txt-") && rows[0].ends_with("│alpha"), "{found}");
        let anchor = rows[1].strip_prefix("a.txt:").and_then(|row| row.strip_suffix("│beta")).expect(&found);
        let (replaced, is_error) = run("ReplaceLines", &json!({"remove_from": anchor, "remove_to": anchor, "text": "BETA"}), &dir, &mut anchors, &Rtk::OFF, &abort);
        assert!(!is_error, "{replaced}");
        assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "alpha\nBETA\ngamma\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn write_reports_the_line_count_without_echoing_the_content() {
        let dir = std::env::temp_dir().join(format!("agent-write-echo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut anchors = Anchors::new("");
        let (text, is_error) = run("Write", &json!({"file_path": "a.txt", "content": "alpha\nbeta\n"}), &dir, &mut anchors, &Rtk::OFF, &Arc::new(AtomicBool::new(false)));
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(!is_error && text.contains("2 lines") && !text.contains("alpha"), "{text}");
    }

    #[test]
    #[cfg(unix)]
    fn write_refuses_to_replace_a_file_it_cannot_read() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("agent-write-unreadable-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("locked.txt");
        std::fs::write(&file, "keep").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
        let mut anchors = Anchors::new("");
        let (text, is_error) = run("Write", &json!({"file_path": file, "content": "lost"}), &dir, &mut anchors, &Rtk::OFF, &Arc::new(AtomicBool::new(false)));
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        let kept = std::fs::read_to_string(&file).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(is_error && text.starts_with("Cannot read"), "{text}");
        assert_eq!(kept, "keep");
    }

    #[test]
    fn search_arguments_match_pi_file_search() {
        let rg = rg_args(&json!({"pattern": "-x", "path": "@src", "-C": 50, "limit": 5000, "-i": true, "glob": "*.rs"})).unwrap();
        assert_eq!(rg.join(" "), "--json --ignore-case --context 20 --glob *.rs --max-count 1000 -- -x src");
        let rg = rg_args(&json!({"pattern": "x", "-A": 3, "-B": 1})).unwrap();
        assert!(rg.join(" ").contains("--after-context 3 --before-context 1"), "{rg:?}");
    }

    #[test]
    #[cfg(unix)]
    fn ctrl_b_moves_running_foreground_command_to_background_without_killing_it() {
        let abort = AtomicBool::new(false);
        let bg_flag = std::sync::Arc::new(AtomicBool::new(false));
        let terminals = std::sync::Mutex::new(bg::Terminals::default());
        let follow_ups = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let trigger = bg_flag.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(80));
            trigger.store(true, Ordering::Relaxed);
        });
        let (msg, is_error) = bash_foreground(&json!({"command": "sleep 0.3 && echo bg_done"}), Path::new("/tmp"), &Rtk::OFF, &abort, &bg_flag, &terminals, &follow_ups, None, &mut |_| {});
        assert!(!is_error && msg.contains("Moved foreground command to background as bt-1"), "{msg}");
        // Wait for the backgrounded child to finish and confirm its output arrived intact.
        let term = terminals.lock().unwrap().find("bt-1").unwrap();
        bg::wait_for_exit(&term, Duration::from_secs(5), &abort).unwrap();
        let out = term.log();
        assert!(out.contains("bg_done"), "{out}");
    }

    #[test]
    fn a_foreground_command_reports_its_output_while_it_runs() {
        let (abort, bg_flag) = (AtomicBool::new(false), AtomicBool::new(false));
        let (terminals, follow_ups) = (std::sync::Mutex::default(), Arc::default());
        let mut seen = Vec::new();
        let (out, is_error) =
            bash_foreground(&json!({"command": "echo one; sleep 0.3; echo two"}), &std::env::temp_dir(), &Rtk::OFF, &abort, &bg_flag, &terminals, &follow_ups, None, &mut |text| seen.push(text));
        assert!(!is_error && out.trim_end() == "one\ntwo", "{out:?}");
        assert_eq!(seen.first().map(String::as_str), Some("one"), "{seen:?}");
    }

    #[test]
    fn progress_shows_the_last_lines_as_a_terminal_draws_them() {
        assert_eq!(progress_tail(b"a\nb\n\nc\nd\ne\nf\n"), "b\nc\nd\ne\nf");
        assert_eq!(progress_tail(b"\x1b[32mok\x1b[0m\r\n 10%\r 50%\r100%"), "ok\n100%");
    }

    #[test]
    fn glob_matches_from_its_path_newest_first_and_skips_ignored_folders() {
        let root = std::env::temp_dir().join(format!("agent-glob-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("project");
        for (name, age) in [("src/old.rs", 60), ("src/new.rs", 0), ("src/deep/a.rs", 30), ("src/b.txt", 0), ("built/out.rs", 0), ("../other/src/c.rs", 0)] {
            let file = dir.join(name);
            std::fs::create_dir_all(dir.join("src/deep")).unwrap();
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, "text").unwrap();
            let time = std::time::SystemTime::now() - Duration::from_secs(age);
            std::fs::File::options().write(true).open(&file).unwrap().set_modified(time).unwrap();
        }
        std::fs::create_dir(dir.join(".git")).unwrap();
        std::fs::write(dir.join(".gitignore"), "built/").unwrap();
        let mut anchors = Anchors::new("s");
        let abort = AtomicBool::new(false);
        let mut glob = |input: Value| run("Glob", &input, &dir, &mut anchors, &Rtk::OFF, &abort);
        let rows = |paths: &[&str]| (paths.join("\n").replace('/', std::path::MAIN_SEPARATOR_STR), false);
        let all = glob(json!({"pattern": "**/*.rs"}));
        let nested = [glob(json!({"pattern": "src/*.rs"})), glob(json!({"pattern": "deep/*.rs", "path": "src"})), glob(json!({"pattern": "/*.rs", "path": "src"}))];
        let outside = glob(json!({"pattern": "src/*.rs", "path": root.join("other")}));
        let none = glob(json!({"pattern": "*.md"}));
        let missing = glob(json!({"pattern": "*.rs", "path": "absent"}));
        let empty = glob(json!({"pattern": " "}));
        let shown = root.join("other").join("src").join("c.rs").display().to_string();
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(all, rows(&["src/new.rs", "src/deep/a.rs", "src/old.rs"]));
        assert_eq!(nested, [rows(&["src/new.rs", "src/old.rs"]), rows(&["src/deep/a.rs"]), rows(&["src/new.rs", "src/old.rs"])]);
        assert_eq!(outside, (shown, false));
        assert_eq!(none, ("No files found.".into(), false));
        assert!(missing.1 && missing.0.contains("absent"), "{missing:?}");
        assert_eq!(empty, ("Glob pattern must not be empty.".into(), true));
    }

    #[test]
    fn tool_compatibility_fixtures_cover_edit_stale_anchors_grep_and_bash_guards() {
        let dir = std::env::temp_dir().join(format!("agent-tool-compat-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("sample.txt");
        std::fs::write(&file, "alpha\nbeta\nalpha\n").unwrap();
        let mut anchors = Anchors::new("compat");
        let abort = AtomicBool::new(false);

        // 1. Read returns anchored lines.
        let (read_out, is_err) = run("Read", &json!({"file_path": file}), &dir, &mut anchors, &Rtk::OFF, &abort);
        assert!(!is_err && read_out.contains("│alpha"), "{read_out}");
        let first_anchor = read_out.lines().find_map(|l| l.split_once('│').map(|(a, _)| a.trim().to_string())).expect("anchor");

        // 2. Ambiguous Edit without replace_all fails; with replace_all succeeds.
        let (ambig, is_err) = run("Edit", &json!({"file_path": file, "old_string": "alpha", "new_string": "gamma"}), &dir, &mut anchors, &Rtk::OFF, &abort);
        assert!(is_err, "expected non-unique Edit failure, got: {ambig}");
        let (rep_all, is_err) = run("Edit", &json!({"file_path": file, "old_string": "alpha", "new_string": "gamma", "replace_all": true}), &dir, &mut anchors, &Rtk::OFF, &abort);
        assert!(!is_err, "{rep_all}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "gamma\nbeta\ngamma\n");

        // 3. Stale anchor edit is refused after the file was modified.
        let (stale, is_err) = run("ReplaceLines", &json!({"file_path": file, "replace_from": first_anchor, "replace_to": first_anchor, "new_text": "stale"}), &dir, &mut anchors, &Rtk::OFF, &abort);
        assert!(is_err, "expected stale anchor refusal, got: {stale}");

        // 4. Grep validates missing pattern and matches updated content.
        assert!(rg_args(&json!({})).is_err());
        let (grep_out, is_err) = run("Grep", &json!({"pattern": "gamma", "path": file}), &dir, &mut anchors, &Rtk::OFF, &abort);
        assert!(!is_err && grep_out.contains("gamma"), "{grep_out}");

        // 5. Bash guard rejects destructive root deletion before execution.
        let (guard_out, is_err) = run("Bash", &json!({"command": "rm -rf /"}), &dir, &mut anchors, &Rtk::OFF, &abort);
        assert!(is_err && !guard_out.is_empty(), "expected guard refusal: {guard_out}");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
