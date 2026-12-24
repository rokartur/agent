//! The terminal side of a session server: `agent` starts one per session and attaches to it, `agent attach`
//! returns to a running one. Each server is an `agent serve` process listening on `~/.agents/serve/<pid>.sock`;
//! `crate::tailnet` reaches the ones on other computers. A session starts and finds its managed sessions here too.

use std::io::{BufRead, BufReader, IsTerminal, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::agent::Session;
use crate::agent::peers::{self, Peer};
use crate::agent::permissions::Mode;
use crate::local_socket;
use crate::settings::Settings;
use crate::tailnet::{self, LOCAL, Reattach};
use crate::tui::{Ending, Place, Target};

/// Set on a session server a remote start began, and inherited by its subagents: the Tailscale name of the computer
/// the user's terminal is on.
pub const USER_DEVICE: &str = "AGENT_USER_DEVICE";

/// A session server this terminal reaches: its socket on this computer, or `agent serve --tailnet` on another one.
pub enum Stream {
    Local(local_socket::Stream),
    Remote(BufReader<TcpStream>, TcpStream),
}

/// A running session as `agent attach` lists it. One on a computer that does not answer is the one it had when it
/// last did, and cannot be attached to.
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub environment: String,
    pub session: String,
    pub title: String,
    pub cwd: String,
    pub busy: bool,
    pub reachable: bool,
    /// The address of the session that started it with StartSession, or empty.
    pub started_by: String,
    pub shown: Shown,
}

impl Listed {
    fn local(peer: Peer) -> Listed {
        Listed { environment: LOCAL.into(), session: peer.session, title: peer.title, cwd: peer.cwd, busy: peer.busy, reachable: true, started_by: peer.started_by, shown: Shown::default() }
    }
}

/// A crashed server's log stays this long for a bug report, then the next listing removes it.
const CRASH_LOG_AGE: Duration = Duration::from_secs(7 * 24 * 3600);
/// Startup downloads the mode rules when they are missing, so it can take a few seconds on a slow network.
const START_TIMEOUT: Duration = Duration::from_secs(60);
/// A woken laptop finds its host again within this long of the network coming back.
const MAX_RECONNECT_WAIT: Duration = Duration::from_secs(3);

fn dir(home: &Path) -> PathBuf {
    home.join(".agents").join("serve")
}

pub fn socket(home: &Path, pid: u32) -> PathBuf {
    dir(home).join(format!("{pid}.sock"))
}

fn successor_path(home: &Path, pid: u32) -> PathBuf {
    socket(home, pid).with_extension("reloaded")
}

/// Windows /reload: names the server that takes over from this one, for the terminals that lose it.
#[cfg(windows)]
pub fn hand_over_to(home: &Path, successor: u32) -> Result<(), String> {
    let path = successor_path(home, std::process::id());
    std::fs::write(&path, successor.to_string()).map_err(|e| format!("Cannot write {}: {e}", path.display()))
}

fn log(home: &Path, pid: u32) -> PathBuf {
    dir(home).join(format!("{pid}.log"))
}

fn shown_path(home: &Path, pid: u32) -> PathBuf {
    dir(home).join(format!("{pid}.json"))
}

/// What session lists on other computers show of a running session; its server writes it to `~/.agents/serve/<pid>.json`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    pub state: State,
    /// What `Waiting` asks or what `Background` runs; empty otherwise.
    pub detail: String,
    /// A turn ended while no terminal was attached.
    pub unseen: bool,
    /// Lines added and removed in the session's directory against HEAD, as of its last turn.
    pub added: u64,
    pub removed: u64,
    /// When `state` last changed, in ms since the epoch.
    pub since: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum State {
    #[default]
    Ready,
    Working,
    /// A permission prompt or a question waits for the user.
    Waiting,
    /// The turn ended while a background shell, subagent or workflow still runs.
    Background,
}

impl Shown {
    pub fn to_json(&self) -> Value {
        let state = match self.state {
            State::Ready => "ready",
            State::Working => "working",
            State::Waiting => "waiting",
            State::Background => "background",
        };
        json!({"state": state, "detail": self.detail, "unseen": self.unseen, "added": self.added, "removed": self.removed, "since": self.since})
    }

    /// Default for a server older than `Shown`, or one that has not written it yet.
    pub fn from_json(value: &Value) -> Shown {
        let state = match value["state"].as_str() {
            Some("working") => State::Working,
            Some("waiting") => State::Waiting,
            Some("background") => State::Background,
            _ => State::Ready,
        };
        let number = |key: &str| value[key].as_u64().unwrap_or(0);
        let detail = value["detail"].as_str().unwrap_or_default().to_string();
        Shown { state, detail, unseen: value["unseen"] == true, added: number("added"), removed: number("removed"), since: number("since") }
    }
}

pub fn write_shown(home: &Path, shown: &Shown) {
    let _ = std::fs::write(shown_path(home, std::process::id()), shown.to_json().to_string());
}

pub fn remove_shown(home: &Path) {
    let _ = std::fs::remove_file(shown_path(home, std::process::id()));
}

pub fn shown(home: &Path, pid: u32) -> Shown {
    let text = std::fs::read_to_string(shown_path(home, pid)).unwrap_or_default();
    Shown::from_json(&serde_json::from_str(&text).unwrap_or_default())
}

/// `agent serve`: no terminal reads its output, so stdout and stderr go to its log, which the client that
/// started it shows when it exits before listening.
pub fn redirect_output(home: &Path) -> Result<(), String> {
    std::fs::create_dir_all(home.join(".agents")).map_err(|e| format!("Cannot create {}: {e}", home.join(".agents").display()))?;
    crate::process::private_dir(&dir(home))?;
    let path = log(home, std::process::id());
    let file = crate::process::private_file().create(true).write(true).truncate(true).open(&path).map_err(|e| format!("Cannot open {}: {e}", path.display()))?;
    crate::process::redirect_output_to(file).map_err(|e| format!("Cannot write to {}: {e}", path.display()))
}

/// The log of a server that exits cleanly holds nothing worth keeping.
pub fn remove_log(home: &Path) {
    let _ = std::fs::remove_file(log(home, std::process::id()));
}

/// A server ended by a signal leaves neither a socket nor a log; this process has neither when it is no server.
pub fn remove_files(home: &Path) {
    let _ = std::fs::remove_file(socket(home, std::process::id()));
    remove_shown(home);
    remove_log(home);
}

/// Starts `agent serve <args>` in `cwd` and connects once it listens. A `piped` stdin goes to the server, which reads
/// the message from it as `agent` always did. `user_device` names the computer of a remote start's terminal.
pub fn start(home: &Path, args: &[String], cwd: &Path, piped: bool, user_device: Option<&str>) -> Result<local_socket::Stream, String> {
    launch(home, args, cwd, piped, user_device).map(|(_, stream)| stream)
}

/// A session to start for another session, which then gets each of its answers (ADR 0004).
pub struct Managed<'a> {
    pub cwd: &'a Path,
    /// Starts it in a new git worktree of `cwd` by this name.
    pub worktree: Option<&'a str>,
    pub title: &'a str,
    pub model: &'a str,
    pub thinking: &'a str,
    pub mode: Mode,
    /// The caller started with --no-session. Do not retain the delegated prompt or title.
    pub private: bool,
    /// The starting session as this computer addresses it: its id, or `<computer>:<id>`.
    pub started_by: &'a str,
    /// delegate_task's one-off: it unloads when idle, where a StartSession session stays until it is stopped.
    pub delegated: bool,
    pub prompt: &'a str,
}

/// The orchestrator's reviewer refuses a StartSession call over 16000 characters unread, and Windows passes one
/// command line of at most 32767 with every quote doubled: a prompt this long fits both with its JSON escapes.
const MAX_PROMPT_BYTES: usize = 12_000;
const MAX_TITLE_CHARS: usize = 80;
const MAX_MANAGED: usize = 8;

/// Starts a session with no terminal. `managed.prompt` is its first prompt, typed as a subagent's task is, so its
/// reviewer has a request to judge calls against; later messages from its orchestrator stay follow-ups.
pub fn start_managed(home: &Path, managed: &Managed, user_device: Option<&str>) -> Result<Peer, String> {
    check_request(managed)?;
    // Local and remote orchestrators can launch concurrently. Serialize admission until the
    // new server has published its card, so two requests cannot claim the last slot.
    let agents = home.join(".agents");
    std::fs::create_dir_all(&agents).map_err(|e| format!("Cannot create {}: {e}", agents.display()))?;
    let admission = crate::process::private_file().write(true).create(true).truncate(false).open(agents.join("start-session.lock")).map_err(|e| format!("Cannot reserve a session: {e}"))?;
    admission.lock().map_err(|e| format!("Cannot reserve a session: {e}"))?;
    let running = live(home);
    if running.iter().filter(|peer| !peer.started_by.is_empty()).count() >= MAX_MANAGED {
        return Err(format!(
            "This computer already runs {MAX_MANAGED} sessions started by agents, the most it takes, and idle ones count. Stop one you started and no longer need with TaskStop; ListAgents marks yours. The user can end any of them from `agent attach`."
        ));
    }
    if let Some(max) = crate::settings::load(home)?.max_sessions
        && running.iter().filter(|peer| peer.started_by == managed.started_by).count() >= max
    {
        return Err(format!(
            "{max} sessions you started already run on this computer, the limit in subagents.max_sessions, and idle ones count. Stop one you no longer need with TaskStop first; ListAgents marks yours."
        ));
    }
    check_project(home, managed.cwd)?;
    let created = managed.worktree.map(|name| crate::worktree::create(managed.cwd, name)).transpose()?;
    let cwd = created.as_ref().map_or(managed.cwd, |created| &created.path);
    let started = launch(home, &managed_args(managed), cwd, false, user_device).and_then(|(pid, _)| listed_or_stop(home, pid));
    // Nothing runs in it: a server that fails to start or to list itself is stopped. A kept branch would refuse
    // the same name on a retry.
    if let (Err(error), Some(created)) = (&started, &created)
        && let Err(kept) = crate::worktree::discard(managed.cwd, created)
    {
        return Err(format!("{error} Its worktree {} stays: {kept}", created.path.display()));
    }
    started
}

/// What refuses a StartSession on any computer: the orchestrator's checks it before a project is copied to another.
pub fn check_request(managed: &Managed) -> Result<(), String> {
    // The session submits its first prompt as typed text, where `!` runs a shell command unasked and `/` a command.
    if managed.prompt.trim_start().starts_with(['!', '/']) {
        return Err("The prompt cannot start with ! or /: the new session would run it as a command.".into());
    }
    if managed.prompt.trim().is_empty() || managed.prompt.len() > MAX_PROMPT_BYTES {
        return Err(format!("The prompt must be 1 to {MAX_PROMPT_BYTES} bytes; put longer detail in a file and name it in the prompt."));
    }
    // The title is an option's value, which cannot start with a dash, and a line in every ListAgents.
    if managed.title.trim().is_empty() || managed.title.chars().count() > MAX_TITLE_CHARS || managed.title.starts_with('-') || managed.title.chars().any(char::is_control) {
        return Err(format!("The title must be one line of 1 to {MAX_TITLE_CHARS} characters that does not start with a dash."));
    }
    Ok(())
}

/// A session in `auto` edits inside its directory unreviewed, so that directory is in one git project, and not the
/// one a home directory under git makes of every directory in it.
pub fn check_project(home: &Path, cwd: &Path) -> Result<(), String> {
    if !cwd.is_dir() {
        return Err(format!("{} is not a directory on this computer.", cwd.display()));
    }
    let root = crate::agent::prompt::project_root(cwd);
    let home = crate::process::canonicalize(home).unwrap_or_else(|_| home.to_path_buf());
    if !root.join(".git").exists() || home.starts_with(&root) {
        return Err(format!("{} is not inside a git project of its own. A session edits its directory unreviewed, so name a project in `cwd`.", cwd.display()));
    }
    Ok(())
}

fn managed_args(managed: &Managed) -> Vec<String> {
    // Never above the orchestrator: full access only when it has it, auto for the rest (ADR 0004).
    let mode = match managed.mode {
        Mode::Ask => "--ask",
        Mode::AcceptEdits => "--accept-edits",
        Mode::Auto => "--auto",
        Mode::FullAccess => "--full-access",
    };
    // `--` keeps a prompt that starts with a dash from being read as an option.
    let mut args = ["--model", managed.model, "--thinking", managed.thinking, mode, "--started-by", managed.started_by, "--title", managed.title].map(String::from).to_vec();
    if managed.delegated {
        args.push("--delegated".into());
    }
    if managed.private {
        args.push("--no-session".into());
    }
    args.extend(["--".into(), managed.prompt.into()]);
    args
}

fn listed_or_stop(home: &Path, pid: u32) -> Result<Peer, String> {
    if let Some(peer) = live(home).into_iter().find(|peer| peer.pid == pid) {
        return Ok(peer);
    }
    let _ = stop(home, pid);
    Err("The session started but did not list itself, so it was stopped.".into())
}

/// The running session `id` names, when the session at `started_by` started it: a session stops only its own.
pub fn find_managed(home: &Path, id: &str, started_by: &str) -> Result<Peer, String> {
    let peer = find(home, id)?.ok_or_else(|| peers::not_running(home, id).unwrap_or_else(|| format!("No session {id} runs here.")))?;
    if peer.started_by != started_by {
        return Err(format!("Session {} was not started by this session, so TaskStop leaves it alone.", peer.session));
    }
    Ok(peer)
}

// A test process's current_exe is libtest. A single listener thread may substitute its private launcher.
#[cfg(all(test, unix))]
thread_local! {
    pub(crate) static TEST_AGENT: std::cell::OnceCell<PathBuf> = const { std::cell::OnceCell::new() };
}

pub(crate) fn executable() -> Result<PathBuf, String> {
    #[cfg(all(test, unix))]
    if let Some(exe) = TEST_AGENT.with(|path| path.get().cloned()) {
        return Ok(exe);
    }
    std::env::current_exe().map_err(|e| format!("Cannot find the agent binary: {e}"))
}

fn launch(home: &Path, args: &[String], cwd: &Path, piped: bool, user_device: Option<&str>) -> Result<(u32, local_socket::Stream), String> {
    let exe = executable()?;
    let pid = start_server(&exe, args, cwd, piped, user_device)?;
    let (socket, log) = (socket(home, pid), log(home, pid));
    let deadline = Instant::now() + START_TIMEOUT;
    loop {
        if let Ok(stream) = local_socket::connect(&socket) {
            return Ok((pid, stream));
        }
        if !crate::process::alive(pid) {
            let output = std::fs::read_to_string(&log).unwrap_or_default();
            let _ = std::fs::remove_file(&log);
            let output = output.trim();
            return Err(if output.is_empty() { "The session server stopped before it listened.".into() } else { output.trim_start_matches("error: ").to_string() });
        }
        if Instant::now() > deadline {
            // Left running, it would listen later and work on its prompt with nothing attached to it.
            let _ = crate::process::signal_process(pid, crate::process::SIGTERM);
            return Err(format!("The session server {pid} did not listen within {} s and was stopped; its output is in {}.", START_TIMEOUT.as_secs(), log.display()));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// sh starts the server in the background and exits, so the server is no child of ours: on SIGHUP, closing the
/// terminal, `process::hang_up_children` would end it. An async list's stdin is /dev/null unless redirected.
#[cfg(unix)]
fn start_server(exe: &Path, args: &[String], cwd: &Path, piped: bool, user_device: Option<&str>) -> Result<u32, String> {
    let mut command = crate::process::command("sh");
    command.args(["-c", r#""$0" serve "$@" <&0 >/dev/null 2>&1 & echo $!"#]).arg(exe).args(args).current_dir(cwd).stdout(Stdio::piped()).stderr(Stdio::null());
    if piped {
        command.stdin(Stdio::inherit());
    }
    if let Some(device) = user_device {
        command.env(USER_DEVICE, device);
    }
    let output = command.output().map_err(|e| format!("Cannot start the session server: {e}"))?;
    String::from_utf8_lossy(&output.stdout).trim().parse().map_err(|_| format!("Cannot start the session server: sh exited with {}.", output.status))
}

/// The server leaves this terminal's job, so closing the terminal does not end it, and runs on a hidden console.
#[cfg(windows)]
fn start_server(exe: &Path, args: &[String], cwd: &Path, piped: bool, user_device: Option<&str>) -> Result<u32, String> {
    let mut command = crate::process::command(exe);
    command.arg("serve").args(args).current_dir(cwd).stdout(Stdio::null()).stderr(Stdio::null());
    if piped {
        command.stdin(Stdio::inherit());
    }
    if let Some(device) = user_device {
        command.env(USER_DEVICE, device);
    }
    let child = crate::process::spawn_detached(&mut command).map_err(|e| format!("Cannot start the session server: {e}"))?;
    Ok(child.id())
}

/// Removes leftover serve and peer files for a dead server whose pid may have been reused.
pub fn remove_stale(home: &Path, pid: u32) {
    let _ = std::fs::remove_file(socket(home, pid));
    let _ = std::fs::remove_file(shown_path(home, pid));
    let log_path = log(home, pid);
    let remove_log = log_path.metadata().is_ok_and(|metadata| metadata.len() == 0 || metadata.modified().is_ok_and(|modified| modified.elapsed().is_ok_and(|age| age > CRASH_LOG_AGE)));
    if remove_log {
        let _ = std::fs::remove_file(log_path);
    }
    peers::remove_files(home, pid);
    if !crate::process::alive(pid) {
        let _ = std::fs::remove_dir_all(crate::tools::spill_dir_of(pid));
    }
}

fn is_stale_socket_error(error: &std::io::Error) -> bool {
    let basic = matches!(error.kind(), std::io::ErrorKind::ConnectionRefused | std::io::ErrorKind::NotFound);
    #[cfg(unix)]
    {
        basic || error.raw_os_error() == Some(libc::ENOTSOCK)
    }
    #[cfg(not(unix))]
    {
        basic
    }
}

pub fn connect(home: &Path, pid: u32) -> Result<local_socket::Stream, String> {
    local_socket::connect(&socket(home, pid)).map_err(|e| format!("Cannot reach session server {pid}: {e}"))
}

/// Connects to session server `pid`, or removes its stale serve/peers files and returns `Ok(None)` when nothing listens.
pub fn try_connect(home: &Path, pid: u32) -> Result<Option<local_socket::Stream>, String> {
    match local_socket::connect(&socket(home, pid)) {
        Ok(stream) => Ok(Some(stream)),
        Err(error) if is_stale_socket_error(&error) => {
            remove_stale(home, pid);
            Ok(None)
        }
        Err(error) => Err(format!("Cannot reach session server {pid}: {error}")),
    }
}

/// Stops the session server `pid`. On Unix it ends its turn and children on SIGTERM (`process::exit_on_signal`);
/// Windows terminates it, and its job object ends the children.
pub fn stop(home: &Path, pid: u32) -> Result<(), String> {
    // A server killed without cleanup leaves its socket while its pid may already be another program's: only one
    // still accepting on that socket is signalled.
    connect(home, pid)?;
    crate::process::signal_process(pid, crate::process::SIGTERM).map_err(|e| e.to_string())
}

/// `stop`, then waits for the process to exit; false when it is still running after `STOP_TIMEOUT` or once Esc sets
/// `abort`.
pub fn stop_and_wait(home: &Path, pid: u32, abort: &AtomicBool) -> Result<bool, String> {
    stop(home, pid)?;
    let deadline = Instant::now() + crate::tools::bg::STOP_TIMEOUT;
    while crate::process::alive(pid) {
        if Instant::now() >= deadline || abort.load(Ordering::Relaxed) {
            return Ok(false);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(true)
}

/// Shows the session until it ends or this terminal detaches, then prints what the server said goodbye with. /env
/// leaves it for a new session in another environment, which this terminal then shows. A remote session whose
/// connection drops stays on screen while this terminal reconnects to it.
/// `connect` runs in raw mode: keys typed meanwhile would otherwise reach the session cooked, Enter as the LF that
/// raw mode reads as Ctrl+J, a newline in the editor.
pub fn show(home: &Path, environment: &str, connect: impl FnOnce() -> Result<Stream, String>) -> Result<(), String> {
    let fullscreen = crate::tui::Fullscreen::enter()?;
    if environment != LOCAL {
        crate::tui::notice(&format!("Connecting to {environment}..."))?;
    }
    let (mut environment, mut stream) = (environment.to_string(), connect()?);
    loop {
        // Read again each time: /env in a session on another computer may have removed a saved environment here.
        let settings = &crate::settings::load(home)?;
        let place = Place { environment: environment.clone(), environments: tailnet::environments(settings), saved: settings.environments.clone() };
        let ending = match stream {
            Stream::Local(socket) => crate::tui::attach(socket.try_clone().map_err(|e| format!("Cannot use the session socket: {e}"))?, socket, &place)?,
            Stream::Remote(reader, writer) => crate::tui::attach(reader, writer, &place)?,
        };
        let (next, private) = match ending {
            Ending::Exit(text) => {
                drop(fullscreen);
                print!("{text}");
                return Ok(());
            }
            Ending::Switch { environment, private } => (environment, private),
            Ending::Attach(server) if environment == LOCAL => {
                stream = Stream::Local(self::connect(home, server)?);
                continue;
            }
            Ending::Attach(server) => {
                stream = match tailnet::reattach(settings, &environment, server) {
                    Reattach::Back(stream) => stream,
                    Reattach::Refused(reason) | Reattach::NotYet(reason) => return Err(reason),
                };
                continue;
            }
            Ending::Goto { environment: named, target, from } => {
                let next = seen_from_here(&named, &environment, tailnet::own_name().as_deref());
                match goto(home, settings, &next, &target) {
                    Ok(reached) => {
                        (environment, stream) = (next, reached);
                        continue;
                    }
                    Err(error) => {
                        crate::tui::notice(&error)?;
                        std::thread::sleep(Duration::from_secs(3));
                        let Some(from) = from else { return Err(error) };
                        stream = if environment == LOCAL {
                            Stream::Local(self::connect(home, from)?)
                        } else {
                            match tailnet::reattach(settings, &environment, from) {
                                Reattach::Back(stream) => stream,
                                Reattach::Refused(reason) | Reattach::NotYet(reason) => return Err(reason),
                            }
                        };
                        continue;
                    }
                }
            }
            // The server drops a terminal that stops reading for 5 s, e.g. behind a locked screen, and runs on.
            Ending::Lost(Some(server)) if environment == LOCAL => {
                stream = Stream::Local(listening_again(home, server)?);
                continue;
            }
            Ending::Lost(None) if environment == LOCAL => return Err("The session server stopped.".into()),
            Ending::Lost(Some(server)) => {
                let Some(back) = reconnect(settings, &environment, server)? else {
                    drop(fullscreen);
                    println!("Left the session on {environment}. It keeps running there, and `agent attach` returns to it.");
                    return Ok(());
                };
                stream = back;
                continue;
            }
            Ending::Lost(None) => return Err(format!("Lost the connection to {environment}. If {environment} is up, the session runs on there and `agent attach` returns to it.")),
        };
        tailnet::check(settings, &next)?;
        let cwd = std::env::current_dir().map_err(|e| format!("Cannot read the working directory: {e}"))?;
        let args = if private { vec!["--no-session".to_string()] } else { Vec::new() };
        stream = if next == LOCAL { Stream::Local(start(home, &args, &cwd, false, None)?) } else { tailnet::start(settings, &next, &cwd, &args)? };
        environment = next;
    }
}

/// The computer the session that sent a goto names `named`, as this terminal names it: the session's own `local` is
/// the one this terminal shows it on, `shown_on`, and this terminal's own computer, `own_name` on the tailnet, is
/// `local` here.
fn seen_from_here(named: &str, shown_on: &str, own_name: Option<&str>) -> String {
    if named == LOCAL {
        return shown_on.to_string();
    }
    if own_name == Some(named) {
        return LOCAL.to_string();
    }
    named.to_string()
}

fn goto(home: &Path, settings: &Settings, environment: &str, target: &Target) -> Result<Stream, String> {
    match (environment == LOCAL, target) {
        (true, Target::Session(id)) => {
            let peer = find(home, id)?.ok_or_else(|| format!("Session {id} has just ended."))?;
            let stream = try_connect(home, peer.pid)?.ok_or_else(|| format!("Session {id} has just ended."))?;
            Ok(Stream::Local(stream))
        }
        (true, Target::New(cwd)) => Ok(Stream::Local(start(home, &[], Path::new(cwd), false, None)?)),
        (false, Target::Session(id)) => tailnet::attach(settings, environment, id),
        (false, Target::New(cwd)) => tailnet::start(settings, environment, Path::new(cwd), &[]),
        (true, Target::Resume { id, cwd }) => Ok(Stream::Local(start(home, &["--resume".into(), id.clone()], Path::new(cwd), false, None)?)),
        (false, Target::Resume { id, cwd }) => tailnet::start(settings, environment, Path::new(cwd), &["--resume".into(), id.clone()]),
    }
}

/// /reload execs the server on the same pid, which listens again once the new binary has started. On Windows the
/// new server runs on a pid of its own, which the old one names in `successor_path` before it exits.
pub fn listening_again(home: &Path, mut server: u32) -> Result<local_socket::Stream, String> {
    let deadline = Instant::now() + START_TIMEOUT;
    loop {
        if let Ok(stream) = connect(home, server) {
            return Ok(stream);
        }
        if let Some(successor) = std::fs::read_to_string(successor_path(home, server)).ok().and_then(|pid| pid.trim().parse().ok()) {
            server = successor;
        }
        if !crate::process::alive(server) || Instant::now() > deadline {
            return Err(format!("The session server stopped; its output is in {}.", log(home, server).display()));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Tries `server` on `environment` again until it answers or refuses; None when the user leaves with Ctrl+C.
fn reconnect(settings: &Settings, environment: &str, server: u32) -> Result<Option<Stream>, String> {
    let leaving = "Ctrl+C leaves; the session keeps running there.";
    crate::tui::notice(&format!("Reconnecting to {environment}... {leaving}"))?;
    let mut wait = Duration::from_secs(1);
    loop {
        let reason = match tailnet::reattach(settings, environment, server) {
            Reattach::Back(stream) => return Ok(Some(stream)),
            Reattach::Refused(refusal) => return Err(refusal),
            Reattach::NotYet(reason) => reason,
        };
        crate::tui::notice(&format!("Reconnecting to {environment}. {leaving} {reason}"))?;
        if crate::tui::ctrl_c_within(wait) {
            return Ok(None);
        }
        wait = (wait * 2).min(MAX_RECONNECT_WAIT);
    }
}

/// Sessions a terminal can attach to: the cross-session cards of live processes that also listen for terminals.
pub fn live(home: &Path) -> Vec<Peer> {
    sweep(home);
    peers::list(home).into_iter().filter(|peer| socket(home, peer.pid).exists()).collect()
}

/// The live session whose id starts with `prefix`, if any. The whole id of a live or saved session names only that one.
pub fn find(home: &Path, prefix: &str) -> Result<Option<Peer>, String> {
    let mut matches: Vec<Peer> = live(home).into_iter().filter(|peer| peer.session.starts_with(prefix)).collect();
    if matches.iter().any(|peer| peer.session == prefix) || Session::saved(&home.join(".agents/sessions"), prefix) {
        matches.retain(|peer| peer.session == prefix);
    }
    if matches.len() > 1 {
        return Err(format!("{prefix} matches {} running sessions; use a longer id:\n{}", matches.len(), list(&matches.into_iter().map(Listed::local).collect::<Vec<_>>())));
    }
    Ok(matches.pop())
}

/// `agent attach [id]`: a running session here or in an environment, or with an id that none has, the saved one here,
/// like `agent -r <id>`.
pub fn attach_command(args: &[String]) -> Result<(), String> {
    if !(std::io::stdin().is_terminal() && std::io::stdout().is_terminal()) {
        return Err("agent attach needs a terminal.".into());
    }
    let home = crate::home()?;
    let settings = crate::settings::load(&home)?;
    let listed = match args {
        [] => pick(listing(&home, &settings))?,
        [id] if !id.starts_with('-') => match find_anywhere(&home, &settings, id)? {
            Some(listed) => listed,
            None => {
                let cwd = std::env::current_dir().map_err(|e| format!("Cannot read the working directory: {e}"))?;
                return show(&home, LOCAL, || Ok(Stream::Local(start(&home, &["--resume".to_string(), id.clone()], &cwd, false, None)?)));
            }
        },
        _ => return Err("Usage: agent attach [session id].".into()),
    };
    show(&home, &listed.environment, || {
        if listed.environment != LOCAL {
            return tailnet::attach(&settings, &listed.environment, &listed.session);
        }
        let peer = find(&home, &listed.session)?.ok_or_else(|| format!("Session {} has just ended.", listed.session))?;
        let stream = try_connect(&home, peer.pid)?.ok_or_else(|| format!("Session {} has just ended.", listed.session))?;
        Ok(Stream::Local(stream))
    })
}

/// Running sessions here, then in each environment; the reasons environments did not answer go to stderr.
fn listing(home: &Path, settings: &Settings) -> Vec<Listed> {
    let mut sessions: Vec<Listed> = live(home).into_iter().map(Listed::local).collect();
    let (remote, failures) = tailnet::listing(home, settings);
    for failure in failures {
        eprintln!("{DIM}{failure}{RESET}");
    }
    sessions.extend(remote);
    sessions
}

/// The session whose id starts with `prefix`: here first, so a local one does not wait on asleep computers.
fn find_anywhere(home: &Path, settings: &Settings, prefix: &str) -> Result<Option<Listed>, String> {
    if let Some(peer) = find(home, prefix)? {
        return Ok(Some(Listed::local(peer)));
    }
    let (remote, _) = tailnet::listing(home, settings);
    let (mut reachable, unreachable): (Vec<Listed>, Vec<Listed>) = remote.into_iter().filter(|listed| listed.session.starts_with(prefix)).partition(|listed| listed.reachable);
    if reachable.len() > 1 {
        return Err(format!("{prefix} matches {} running sessions; use a longer id:\n{}", reachable.len(), list(&reachable)));
    }
    if let Some(gone) = unreachable.first().filter(|_| reachable.is_empty()) {
        return Err(format!("Session {} ran on {}, which does not answer now.", gone.session, gone.environment));
    }
    Ok(reachable.pop())
}

fn pick(sessions: Vec<Listed>) -> Result<Listed, String> {
    let mut reachable: Vec<Listed> = sessions.iter().filter(|listed| listed.reachable).cloned().collect();
    if reachable.is_empty() {
        let offline = if sessions.is_empty() { String::new() } else { format!("\n{}", list(&sessions)) };
        return Err(format!("No session is running. Start one with `agent`, or open a saved one with `agent -r`.{offline}"));
    }
    if sessions.len() == 1 {
        return Ok(reachable.remove(0));
    }
    eprint!("{}\nAttach to [1-{}]: ", list(&sessions), reachable.len());
    let _ = std::io::stderr().flush();
    let mut answer = String::new();
    std::io::stdin().lock().read_line(&mut answer).map_err(|e| format!("Cannot read the answer: {e}"))?;
    let index = answer.trim().parse::<usize>().ok().filter(|n| (1..=reachable.len()).contains(n)).ok_or_else(|| format!("{} is not on the list.", answer.trim()))?;
    Ok(reachable.remove(index - 1))
}

const DIM: &str = "\x1b[2m";
const RESET: &str = "\x1b[0m";

/// Numbers the sessions `pick` takes and greys out the rest; the environment column shows once one is remote.
fn list(sessions: &[Listed]) -> String {
    let tagged = sessions.iter().any(|listed| listed.environment != LOCAL);
    let width = sessions.iter().map(|listed| listed.environment.chars().count()).max().unwrap_or(0);
    let mut lines = Vec::new();
    let mut number = 0;
    for listed in sessions {
        let state = if !listed.reachable {
            "offline"
        } else if listed.busy {
            "working"
        } else {
            "idle"
        };
        let title: String = listed.title.chars().filter(|c| !c.is_control()).collect();
        let cwd: String = listed.cwd.chars().filter(|c| !c.is_control()).collect();
        let session: String = listed.session.chars().filter(|c| !c.is_control()).collect();
        let environment = if tagged { format!("{:<width$}  ", listed.environment) } else { String::new() };
        let row = format!("{environment}{session}  {state:<7}  {cwd}  {title}");
        if listed.reachable {
            number += 1;
            lines.push(format!("{number:>3}  {row}"));
        } else {
            lines.push(format!("{DIM}     {row}{RESET}"));
        }
    }
    lines.join("\n")
}

/// Drops the sockets of servers that died without cleaning up, and their logs once they are old.
fn sweep(home: &Path) {
    let Ok(entries) = std::fs::read_dir(dir(home)) else { return };
    for path in entries.map_while(Result::ok).map(|entry| entry.path()) {
        let Some(pid) = path.file_stem().and_then(|stem| stem.to_str()).and_then(|stem| stem.parse::<u32>().ok()) else { continue };
        if crate::process::alive(pid) {
            continue;
        }
        // A server ended by TerminateProcess or SIGKILL never ran the cleanup that removes its tool outputs.
        let _ = std::fs::remove_dir_all(crate::tools::spill_dir_of(pid));
        let old = path.metadata().and_then(|metadata| metadata.modified()).is_ok_and(|modified| modified.elapsed().is_ok_and(|age| age > CRASH_LOG_AGE));
        if path.extension().is_some_and(|ext| ext == "sock" || ext == "json") || old {
            let _ = std::fs::remove_file(&path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_goto_names_the_computer_as_this_terminal_sees_it() {
        assert_eq!(seen_from_here(LOCAL, "studio", Some("macbook")), "studio", "the session's own computer");
        assert_eq!(seen_from_here("macbook", "studio", Some("macbook")), LOCAL, "this terminal's computer");
        assert_eq!(seen_from_here("pi", "studio", Some("macbook")), "pi");
    }

    #[test]
    fn a_dead_server_loses_its_socket_now_and_its_log_after_a_week() {
        let home = std::env::temp_dir().join(format!("agent-serve-sweep-{}", std::process::id()));
        std::fs::create_dir_all(dir(&home)).unwrap();
        // Above every pid_max, so no process has it.
        let dead = 999_999_999;
        let (socket, log, shown) = (socket(&home, dead), log(&home, dead), shown_path(&home, dead));
        let (live_socket, old_log) = (super::socket(&home, std::process::id()), super::log(&home, dead + 1));
        for path in [&socket, &log, &shown, &live_socket, &old_log] {
            std::fs::write(path, "").unwrap();
        }
        std::fs::File::options().write(true).open(&old_log).unwrap().set_modified(std::time::SystemTime::now() - CRASH_LOG_AGE * 2).unwrap();
        let spills = crate::tools::spill_dir_of(dead);
        std::fs::create_dir_all(&spills).unwrap();
        std::fs::write(spills.join("out.txt"), "tool output").unwrap();
        sweep(&home);
        assert_eq!([socket.exists(), log.exists(), shown.exists(), live_socket.exists(), old_log.exists(), spills.exists()], [false, true, false, true, false, false]);
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn esc_ends_the_wait_for_a_session_that_does_not_exit() {
        let home = std::env::temp_dir().join(format!("agent-serve-stop-esc-{}", std::process::id()));
        std::fs::create_dir_all(dir(&home)).unwrap();
        let ready = home.join("ready");
        let mut server = crate::process::command("sh").args(["-c", "trap '' TERM; : > \"$0\"; while :; do sleep 0.1; done"]).arg(&ready).spawn().unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        while !ready.exists() {
            assert!(Instant::now() < deadline, "sh did not start");
            std::thread::sleep(Duration::from_millis(10));
        }
        let _listener = local_socket::bind(&socket(&home, server.id())).unwrap();
        let started = Instant::now();
        assert_eq!(stop_and_wait(&home, server.id(), &AtomicBool::new(true)), Ok(false));
        assert!(started.elapsed() < Duration::from_secs(1), "{:?}", started.elapsed());
        crate::process::signal_group(server.id(), crate::process::SIGKILL);
        server.wait().unwrap();
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_lost_terminal_waits_for_its_reloaded_server_to_listen_again() {
        let home = std::env::temp_dir().join(format!("agent-serve-reload-{}", std::process::id()));
        std::fs::create_dir_all(dir(&home)).unwrap();
        let path = socket(&home, std::process::id());
        let listener = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            local_socket::bind(&path).unwrap()
        });
        let reconnected = listening_again(&home, std::process::id());
        let _listener = listener.join().unwrap();
        assert!(reconnected.is_ok(), "{:?}", reconnected.err());
        assert!(listening_again(&home, 999_999_999).unwrap_err().starts_with("The session server stopped"));
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_lost_terminal_follows_a_windows_reload_to_the_new_pid() {
        let home = std::env::temp_dir().join(format!("agent-serve-successor-{}", std::process::id()));
        std::fs::create_dir_all(dir(&home)).unwrap();
        let _listener = local_socket::bind(&socket(&home, std::process::id())).unwrap();
        // Above every pid_max, so no process has it.
        std::fs::write(successor_path(&home, 999_999_999), std::process::id().to_string()).unwrap();
        let reconnected = listening_again(&home, 999_999_999);
        assert!(reconnected.is_ok(), "{:?}", reconnected.err());
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn stopping_a_server_whose_socket_is_a_leftover_signals_nothing() {
        let home = std::env::temp_dir().join(format!("agent-serve-leftover-{}", std::process::id()));
        std::fs::create_dir_all(dir(&home)).unwrap();
        // This test's own pid stands for a pid reused by an unrelated program: a signal would end the test run.
        let pid = std::process::id();
        std::fs::write(socket(&home, pid), "").unwrap();
        let error = stop(&home, pid).unwrap_err();
        assert!(error.starts_with("Cannot reach session server"), "{error}");
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn a_session_starts_at_most_max_sessions_and_finds_only_its_own() {
        let home = std::env::temp_dir().join(format!("agent-serve-managed-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(dir(&home)).unwrap();
        std::fs::create_dir_all(peers::dir(&home)).unwrap();
        let max_sessions = 3;
        std::fs::write(crate::settings::path(&home), serde_json::json!({"subagents": {"max_sessions": max_sessions}}).to_string()).unwrap();
        fn managed<'a>(cwd: &'a Path, prompt: &'a str, title: &'a str, full_access: bool) -> Managed<'a> {
            Managed {
                cwd,
                worktree: None,
                title,
                model: "m",
                thinking: "high",
                mode: if full_access { Mode::FullAccess } else { Mode::Auto },
                private: false,
                started_by: "orch1",
                delegated: false,
                prompt,
            }
        }
        let start = |prompt: &str, title: &str| start_managed(&home, &managed(&home, prompt, title, false), None).map(|peer| peer.session).unwrap_err();
        // The mode follows the orchestrator's, never the model's input.
        assert_eq!(managed_args(&managed(&home, "fix it", "t", false))[4], "--auto");
        assert_eq!(managed_args(&managed(&home, "fix it", "t", true))[4], "--full-access");
        let one_off = |delegated| crate::parse_args(managed_args(&Managed { delegated, ..managed(&home, "task", "title", false) })).unwrap().delegated;
        assert_eq!((one_off(true), one_off(false)), (true, false));
        let private = Managed { private: true, ..managed(&home, "--text", "t", false) };
        for mode in [Mode::Ask, Mode::AcceptEdits] {
            let child = Managed { mode, ..managed(&home, "task", "title", false) };
            assert_eq!(crate::parse_args(managed_args(&child)).unwrap().permission_mode, Some(mode));
        }
        let options = crate::parse_args(managed_args(&private)).unwrap();
        assert!(!options.save);
        assert_eq!(options.prompt.as_deref(), Some("--text"));
        let long = "x".repeat(MAX_PROMPT_BYTES + 1);
        let long_title = "t".repeat(MAX_TITLE_CHARS + 1);
        for (prompt, title, refusal) in [
            ("!rm -rf ~", "t", "The prompt cannot start"),
            (" /quit", "t", "The prompt cannot start"),
            ("  ", "t", "The prompt must be"),
            (&long, "t", "The prompt must be"),
            ("fix it", " ", "The title must be"),
            ("fix it", "--full-access", "The title must be"),
            ("fix it", "a\nb", "The title must be"),
            ("fix it", &long_title, "The title must be"),
        ] {
            assert!(start(prompt, title).starts_with(refusal), "{prompt:.20}: {}", start(prompt, title));
        }

        // Sleeping children stand for running sessions: a card needs a live pid of its own.
        let mut sleepers: Vec<_> = (0..max_sessions).map(|_| crate::process::command("sleep").arg("30").spawn().unwrap()).collect();
        let card = |n: usize, pid: u32, started_by: &str| {
            std::fs::write(peers::dir(&home).join(format!("{pid}.json")), serde_json::json!({"pid": pid, "session": format!("s{n}"), "started_by": started_by}).to_string()).unwrap();
            std::fs::write(socket(&home, pid), "").unwrap();
        };
        for (n, sleeper) in sleepers.iter().enumerate() {
            card(n, sleeper.id(), if n == 0 { "orch2" } else { "orch1" });
        }
        let owned = |id: &str| find_managed(&home, id, "orch1").map(|peer| peer.pid);
        assert_eq!(owned("s1"), Ok(sleepers[1].id()));
        assert_eq!(owned("s0").unwrap_err(), "Session s0 was not started by this session, so TaskStop leaves it alone.");
        assert_eq!(owned("zz").unwrap_err(), "No session zz runs here.");
        // `agent --on local --resume s` opens the saved session `s`, not a running one whose id goes on from it.
        assert!(find(&home, "s").err().unwrap().starts_with("s matches 3 running sessions"));
        let sessions = home.join(".agents/sessions");
        std::fs::create_dir_all(&sessions).unwrap();
        std::fs::write(sessions.join("s.jsonl"), "").unwrap();
        assert!(find(&home, "s").unwrap().is_none());
        assert_eq!(find(&home, "s1").unwrap().map(|peer| peer.pid), Some(sleepers[1].id()));
        // One short of the cap leaves room: at the cap the next start is refused before anything starts.
        card(0, sleepers[0].id(), "orch1");
        assert_eq!(
            start("fix it", "t"),
            "3 sessions you started already run on this computer, the limit in subagents.max_sessions, and idle ones count. Stop one you no longer need with TaskStop first; ListAgents marks yours."
        );

        // A different orchestrator cannot bypass the computer limit. Ordinary interactive
        // sessions do not consume a slot, even when the per-orchestrator limit is unlimited.
        std::fs::write(crate::settings::path(&home), "{}").unwrap();
        for n in max_sessions..MAX_MANAGED {
            let child = crate::process::command("sleep").arg("30").spawn().unwrap();
            card(n, child.id(), "remote:orch2");
            sleepers.push(child);
        }
        let full = "This computer already runs 8 sessions started by agents, the most it takes, and idle ones count. Stop one you started and no longer need with TaskStop; ListAgents marks yours. The user can end any of them from `agent attach`.";
        assert_eq!(start("fix it", "t"), full);
        card(0, sleepers[0].id(), "");
        assert_eq!(start("fix it", "t"), check_project(&home, &home).unwrap_err());

        for sleeper in &mut sleepers {
            sleeper.kill().unwrap();
            sleeper.wait().unwrap();
        }
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_session_starts_only_inside_a_git_project_whose_root_is_not_the_home_directory() {
        let home = std::env::temp_dir().join(format!("agent-serve-project-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join("repo/.git")).unwrap();
        std::fs::create_dir_all(home.join("repo/src")).unwrap();
        std::fs::create_dir_all(home.join("plain")).unwrap();
        assert_eq!(check_project(&home, &home.join("repo/src")), Ok(()));
        assert!(check_project(&home, &home.join("plain")).unwrap_err().contains("is not inside a git project of its own"));
        assert!(check_project(&home, &home.join("repo/gone")).unwrap_err().ends_with("is not a directory on this computer."));
        // A home directory under git would make a project of every directory in it.
        std::fs::create_dir_all(home.join(".git")).unwrap();
        assert!(check_project(&home, &home.join("plain")).is_err());
        assert!(check_project(&home, &home).is_err());
        assert_eq!(check_project(&home, &home.join("repo")), Ok(()));
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn try_connect_removes_stale_files_when_reused_pid_is_not_listening() {
        let home = std::env::temp_dir().join(format!("agent-serve-stale-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(dir(&home)).unwrap();
        std::fs::create_dir_all(peers::dir(&home)).unwrap();
        // This process's own pid is alive, standing in for a reused pid whose old server died.
        let pid = std::process::id();
        let serve_sock = socket(&home, pid);
        let serve_shown = shown_path(&home, pid);
        let serve_log = log(&home, pid);
        let peer_card = peers::dir(&home).join(format!("{pid}.json"));
        let peer_sock = peers::dir(&home).join(format!("{pid}.sock"));
        for path in [&serve_sock, &serve_shown, &serve_log, &peer_card, &peer_sock] {
            std::fs::write(path, "").unwrap();
        }
        assert!(try_connect(&home, pid).unwrap().is_none());
        assert_eq!([serve_sock.exists(), serve_shown.exists(), serve_log.exists(), peer_card.exists(), peer_sock.exists()], [false, false, false, false, false]);

        // A live listener still connects and keeps its files.
        let _listener = local_socket::bind(&serve_sock).unwrap();
        std::fs::write(&peer_card, "{}").unwrap();
        assert!(try_connect(&home, pid).unwrap().is_some());
        assert!(serve_sock.exists() && peer_card.exists());
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn the_list_strips_control_characters_from_cards() {
        let peer = Peer {
            pid: 1,
            session: "abc".into(),
            title: "t\x1b]0;x\x07".into(),
            private: false,
            cwd: "/p".into(),
            busy: true,
            started_by: String::new(),
            first_session: String::new(),
            socket: PathBuf::new(),
        };
        assert_eq!(list(&[Listed::local(peer)]), "  1  abc  working  /p  t]0;x");
    }

    #[test]
    fn remote_sessions_are_tagged_and_offline_ones_greyed_out_without_a_number() {
        let listed = |environment: &str, session: &str, reachable| Listed {
            environment: environment.into(),
            session: session.into(),
            title: "t".into(),
            cwd: "/p".into(),
            busy: false,
            reachable,
            started_by: String::new(),
            shown: Shown::default(),
        };
        let rows = list(&[listed(LOCAL, "a", true), listed("studio", "b", false), listed("studio", "c", true)]);
        assert_eq!(rows, format!("  1  local   a  idle     /p  t\n{DIM}     studio  b  offline  /p  t{RESET}\n  2  studio  c  idle     /p  t"));
    }
}
