//! Environments on the other computers of one tailnet (ADR 0002). `agent serve --tailnet` accepts this user's other
//! devices on this computer's Tailscale addresses, then lists, attaches to or starts the session servers here, or
//! delivers a message to one, and relays the wire between the TCP connection and the session's socket. `--on`, /env,
//! `agent attach`, SendMessage, ListAgents, TaskStop and the `on` of Agent and StartSession are its clients.
//!
//! Each connection sends one request line, `{"list": true}` (with `"cwd"` for `--on auto`), `{"attach": id}`,
//! `{"start": {"cwd", "args"}}`, `{"reattach": pid}` for the session server a dropped connection showed,
//! `{"message": {"to", "from", "from_cwd", "text"}}` for a SendMessage, `{"subagent": {"cwd", "args"}}`,
//! `{"session": {"cwd", "worktree", "title", "model", "thinking", "full_access", "by", "delegated", "prompt"}}` for a StartSession
//! or `{"stop": {"session", "by"}}` for its TaskStop, with `protocol` and `version`. It gets one reply line carrying
//! the listener's own `protocol` and `version`: the sessions with this computer's `load` (and `has_cwd` when asked),
//! `{"ok": true}`, `{"ok": true, "ended": ..}` for a stop, `{"ok": true, "sent": ..}` for a message, `{"ok": true, "session", "cwd"}` for a started session, or
//! `{"error": ..}`. After a bare ok the connection carries the session's wire, with host-only capabilities
//! removed from the hello, or for a subagent its stdin and stdout.

mod repository;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

#[cfg(unix)]
use libc::{SO_SNDBUF, SOL_SOCKET};
use serde_json::{Value, json};

use crate::agent::{Session, peers};
use crate::serve::{self, Listed, Stream};
use crate::settings::Settings;
use crate::tui::{PROTOCOL, SILENCE};

pub const LOCAL: &str = "local";
/// `--on auto`: the least loaded environment that has the directory, see `place`.
pub const AUTO: &str = "auto";
const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Reached through the Mac app when its CLI is not on PATH, as under launchd.
const MACOS_APP_CLI: &str = "/Applications/Tailscale.app/Contents/MacOS/Tailscale";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const LIST_TIMEOUT: Duration = Duration::from_secs(5);
/// The host waits up to 10 s for the session it delivers a message to (`peers::deliver`).
const MESSAGE_REPLY_TIMEOUT: Duration = Duration::from_secs(15);
/// A start waits up to `serve::START_TIMEOUT` on the host for the session server to listen.
const START_REPLY_TIMEOUT: Duration = Duration::from_secs(75);
/// Opens the error for a request the host got and did not answer.
const NO_ANSWER: &str = "did not answer";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_REQUEST_BYTES: u64 = 1 << 20;
/// The answer to a request this listener does not know; a release older than remote subagents sends it for `subagent`.
const UNKNOWN_REQUEST: &str = "This computer's agent does not know that request.";
/// A relay that cannot write to its peer for this long gives up, so the session server sees the terminal detach.
const RELAY_WRITE_TIMEOUT: Duration = Duration::from_secs(30);
/// A session skips old frames, but not those in the relay's send buffer, which Linux grows to 4 MB: 32 s at 1 Mbit.
/// 128 KB halved the frame rate at 100 Mbit and 200 ms, and Linux hosts with a `wmem_max` of 212992 grant no more than this.
const TERMINAL_SEND_BUFFER: i32 = 208 * 1024;

/// `local` first, then the computers in `environments`, then this user's other computers online on the tailnet.
pub fn environments(settings: &Settings) -> Vec<String> {
    // Without Tailscale, or with it stopped, only the computers in `environments` are offered.
    let found = tailscale(&["status", "--json"]).map(|status| discovered(&status)).unwrap_or_default();
    let mut names = vec![LOCAL.to_string()];
    for name in settings.environments.iter().chain(&found) {
        if !names.contains(name) {
            names.push(name.clone());
        }
    }
    names
}

/// The peers in `tailscale status --json` a listener there would admit this computer from, as `owned_by` decides,
/// that are online and run macOS, Linux or Windows, named by the first label of their MagicDNS name.
fn discovered(status: &Value) -> Vec<String> {
    let Some(owner) = status["Self"]["UserID"].as_u64().filter(|_| status["BackendState"] == "Running") else { return Vec::new() };
    let mut names = Vec::new();
    for peer in status["Peer"].as_object().into_iter().flat_map(|peers| peers.values()) {
        let tagged = peer["Tags"].as_array().is_some_and(|tags| !tags.is_empty());
        let desktop = matches!(peer["OS"].as_str(), Some("macOS" | "linux" | "windows"));
        if peer["Online"] != true || peer["UserID"].as_u64() != Some(owner) || tagged || !desktop {
            continue;
        }
        if let Some(name) = peer["DNSName"].as_str().and_then(|dns| dns.split('.').next()).filter(|name| !name.is_empty()) {
            names.push(name.to_string());
        }
    }
    names.sort();
    names
}

pub fn check(settings: &Settings, name: &str) -> Result<(), String> {
    if name == LOCAL || name == AUTO {
        return Ok(());
    }
    let names = environments(settings);
    if names.iter().any(|known| known == name) {
        return Ok(());
    }
    Err(format!("No environment {name}. It must be one of your computers, online on the tailnet and running `agent serve --tailnet` (`agent service install`); now there are: {}.", names.join(", ")))
}

/// A new session on `environment` in `cwd`. When `cwd` does not exist there, the user picks between copying it
/// over with rsync and starting in the host's home. From Windows it starts in the home: rsync reads a `C:` path as a
/// host, and Git for Windows ships no rsync.
pub fn start(settings: &Settings, environment: &str, cwd: &Path, args: &[String]) -> Result<Stream, String> {
    let (_, _, listed) = request(settings, environment, json!({"list": true, "cwd": cwd}), LIST_TIMEOUT)?;
    if !cfg!(windows) && listed["has_cwd"] == false && crate::tui::confirm(&format!("{} is not on {environment}. Copy it there with rsync? y/n", cwd.display()))? {
        crate::tui::notice(&format!("Copying {} to {environment}...", cwd.display()))?;
        copy_to(environment, cwd)?;
    }
    let (reader, writer, _) = request(settings, environment, json!({"start": {"cwd": cwd, "args": args}}), START_REPLY_TIMEOUT)?;
    Ok(Stream::Remote(reader, writer))
}

/// Copies `dir` to the same path on `environment` over ssh, `.git` included; what `.gitignore` names and this
/// agent's worktrees, each a checkout of its own, stay behind.
fn copy_to(environment: &str, dir: &Path) -> Result<(), String> {
    copy_to_path(environment, dir, &dir.display().to_string(), false)
}

/// Copies `dir` to `remote` on `environment`, leaving out what `.gitignore` names and this agent's worktrees.
fn copy_to_path(environment: &str, dir: &Path, remote: &str, exclusive: bool) -> Result<(), String> {
    let parent = Path::new(remote).parent().and_then(Path::to_str).map(crate::agent::edit_hooks::shell_quote);
    let remote = crate::agent::edit_hooks::shell_quote(remote);
    // BatchMode: a password prompt would draw over the full-screen terminal and wait unseen. accept-new: the
    // tailnet already vouched for the host, which ssh may not know by its Tailscale name yet.
    let options = ["-o", "BatchMode=yes", "-o", "StrictHostKeyChecking=accept-new"];
    let prepare = if exclusive {
        let parent = parent.ok_or("Choose a destination directory.")?;
        format!("umask 077 && mkdir -p {parent} && mkdir {remote}")
    } else {
        format!("mkdir -p {remote}")
    };
    run("ssh", &[&options[..], &[environment, &prepare]].concat())?;
    let transport = format!("ssh {}", options.join(" "));
    let mut args = vec!["-az", "-e", &transport];
    if exclusive {
        args.push("--ignore-existing");
    } else {
        args.extend(["--filter=:- .gitignore", "--exclude=/.agents/worktrees/"]);
    }
    run("rsync", &[&args[..], &[&format!("{}/", dir.display()), &format!("{environment}:{remote}/")]].concat())
}

/// Moves thread `id`, whose session file is `session`, from `cwd` here to the same directory on `environment` (#394). A
/// project missing there is copied over whole; one there gets the packed checkout of `move_thread`.
pub fn move_thread(settings: &Settings, environment: &str, cwd: &Path, session: &Path, id: &str) -> Result<(), String> {
    if cfg!(windows) {
        return Err("A thread moves over rsync, which Git for Windows does not ship.".into());
    }
    let (_, _, listed) = request(settings, environment, json!({"list": true, "cwd": cwd}), LIST_TIMEOUT)?;
    let checkout = listed["has_cwd"] != false;
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err("The move needs a saved session.".into());
    }
    let suffix = u128::from_str_radix(&crate::api::oauth::random_hex(16), 16).map_err(|e| e.to_string())?;
    let name = format!("agent-move-{id}-{suffix}");
    let pack = std::env::temp_dir().join(&name);
    let remote = format!("/tmp/{name}");
    crate::process::private_dir(&pack)?;
    let sent = crate::move_thread::pack(cwd, session, &pack).and_then(|()| {
        if !checkout {
            let clean = pack.join("clean");
            crate::move_thread::fresh(&pack, &clean)?;
            copy_to_path(environment, &clean, &cwd.display().to_string(), true)?;
            std::fs::remove_dir_all(clean).map_err(|e| e.to_string())?;
        }
        copy_to_path(environment, &pack, &remote, true)?;
        let body = json!({"move_in": {"pack": remote, "cwd": cwd, "session": id, "checkout": checkout}});
        request(settings, environment, body, START_REPLY_TIMEOUT).map_err(|refusal| too_old(environment, refusal, "moved threads"))
    });
    let _ = std::fs::remove_dir_all(&pack);
    sent.map(|_| ())
}

/// A v2 handoff uses only authenticated connections to the owner's other
/// devices. An old listener refuses the offer before a byte of the thread is sent.
pub(crate) fn handoff(settings: &Settings, host: &str, body: Value) -> Result<Value, String> {
    request(settings, host, body, START_REPLY_TIMEOUT).map(|(_, _, reply)| reply).map_err(|why| too_old(host, why, "thread handoff"))
}

/// None means the upload started but the receipt was lost. Query the receipt
/// by id on a new authenticated connection, never retransmit the bytes.
pub(crate) fn upload(settings: &Settings, host: &str, upload: Value, journal: &[u8], data: &[u8]) -> Result<Option<Value>, String> {
    let (reader, mut writer, reply) = request(settings, host, json!({"handoff_in":upload}), START_REPLY_TIMEOUT).map_err(|why| too_old(host, why, "thread handoff"))?;
    if reply["ready"] != true {
        return Err("The destination did not accept a thread upload. No data was sent.".into());
    }
    writer.set_write_timeout(Some(RELAY_WRITE_TIMEOUT)).map_err(|e| e.to_string())?;
    writer.set_read_timeout(Some(START_REPLY_TIMEOUT)).map_err(|e| e.to_string())?;
    let mut line = String::new();
    if writer.write_all(journal).and_then(|()| writer.write_all(data)).is_err() || reader.take(MAX_REQUEST_BYTES).read_line(&mut line).is_err() || !line.ends_with('\n') {
        return Ok(None);
    }
    let Ok(result) = serde_json::from_str::<Value>(&line) else { return Ok(None) };
    if let Some(error) = refusal(host, &result) {
        return Err(error);
    }
    Ok((result["received"] == true).then_some(result))
}

fn run(program: &str, args: &[&str]) -> Result<(), String> {
    let output = crate::process::command(program).args(args).output().map_err(|e| format!("Cannot run {program}: {e}"))?;
    if !output.status.success() {
        return Err(format!("{program} failed: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    Ok(())
}

/// Sends `text` from session `from` here to the session `to` names on `environment`, and says how it went.
pub fn message(settings: &Settings, environment: &str, to: &str, from: &str, from_cwd: &Path, text: &str) -> Result<String, String> {
    let body = json!({"message": {"to": to, "from": from, "from_cwd": from_cwd, "text": text}});
    let (_, _, reply) = request(settings, environment, body, MESSAGE_REPLY_TIMEOUT)?;
    let sent = reply["sent"].as_str().ok_or_else(|| format!("{environment} sent no answer to the message."))?;
    Ok(format!("{sent} (on {environment})"))
}

/// A subagent on `environment`: `agent` there with `args` in `cwd`. A git project missing there is copied over first,
/// as an interactive start's copy does, except from Windows; any other missing `cwd` leaves the child in that
/// computer's home. The connection carries the child's stdin and stdout; closing it stops the child.
pub fn subagent(settings: &Settings, environment: &str, cwd: &Path, args: &[&str]) -> Result<(BufReader<TcpStream>, TcpStream), String> {
    copy_missing_project(settings, environment, cwd)?;
    let body = json!({"subagent": {"cwd": cwd, "args": args}});
    let (reader, stream, _) = request(settings, environment, body, LIST_TIMEOUT).map_err(|refusal| too_old(environment, refusal, "subagents from other computers"))?;
    // A child can think or run one tool for minutes without a line; keepalive still notices a host that vanished.
    stream.set_read_timeout(None).map_err(|e| format!("Cannot reach {environment}: {e}"))?;
    Ok((reader, stream))
}

/// StartSession on `environment`: a session there that reports to `managed.started_by`, a session on this computer
/// (ADR 0004). Returns the new session's id and directory.
pub fn session(settings: &Settings, environment: &str, managed: &serve::Managed) -> Result<(String, String), String> {
    // The host starts a session only inside a git project, so the whole one goes. A linked worktree's `.git` is a
    // file naming its main checkout, which stays here: its copy would be no repository.
    let root = crate::agent::prompt::project_root(managed.cwd);
    if root.join(".git").is_dir() {
        copy_missing_project(settings, environment, &root)?;
    }
    // Older hosts ignore extra fields inside "session", and would quietly save the task.
    // A distinct request kind makes them refuse private work before launching anything.
    // An older listener defaults to auto. It must decline a narrower mode.
    use crate::agent::permissions::Mode;
    let kind = match (managed.mode, managed.private) {
        (Mode::Ask | Mode::AcceptEdits, true) => "private_delegated_session",
        (Mode::Ask | Mode::AcceptEdits, false) => "delegated_session",
        (_, true) => "private_session",
        (_, false) => "session",
    };
    let body = json!({(kind): {
        "cwd": managed.cwd,
        "worktree": managed.worktree,
        "title": managed.title,
        "model": managed.model,
        "thinking": managed.thinking,
        "full_access": managed.mode == Mode::FullAccess,
        "mode": managed.mode.label(),
        "by": managed.started_by,
        // A listener that does not know it unloads every idle session.
        "delegated": managed.delegated,
        "prompt": managed.prompt,
    }});
    let (_, _, reply) = request(settings, environment, body, START_REPLY_TIMEOUT).map_err(|refusal| start_failure(environment, refusal))?;
    let text = |key: &str| reply[key].as_str().map(str::to_string).ok_or_else(|| format!("{environment} did not name the session it started."));
    Ok((text("session")?, text("cwd")?))
}

/// Why StartSession on `environment` failed. A host that is slow or loses its listener still starts the session,
/// with nobody left to give its id to, and a second start would put two sessions on the same work.
fn start_failure(environment: &str, refusal: String) -> String {
    if refusal.starts_with(&format!("{environment} {NO_ANSWER}")) {
        return format!("{refusal}. The session may have started there all the same: look for it in ListAgents before you start it again.");
    }
    too_old(environment, refusal, "sessions another session starts")
}

/// TaskStop for a session on `environment` that session `by` here started; false when the host says it still runs.
/// Setting `abort` ends the wait, not the stop.
pub fn stop(settings: &Settings, environment: &str, session: &str, by: &str, abort: &AtomicBool) -> Result<bool, String> {
    let body = json!({"stop": {"session": session, "by": by}});
    // The host answers once the session exited, up to `STOP_TIMEOUT` later.
    let (settings, host) = (settings.clone(), environment.to_string());
    let answer = unless_aborted(abort, move || request(&settings, &host, body, REQUEST_TIMEOUT).map(|(_, _, answer)| answer))
        .ok_or_else(|| format!("{environment} was asked to stop session {session} and had not answered when the user interrupted the wait."))?;
    // A host up to 0.1.159 answers before the exit and says nothing of it.
    answer.map(|answer| answer["ended"] != false).map_err(|refusal| too_old(environment, refusal, "sessions another session starts"))
}

/// What `work` returns, on a thread of its own; None once `abort` is set, which ends the wait and not the work.
fn unless_aborted<T: Send + 'static>(abort: &AtomicBool, work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (sent, received) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = sent.send(work());
    });
    loop {
        match received.recv_timeout(Duration::from_millis(50)) {
            Ok(result) => return Some(result),
            Err(RecvTimeoutError::Timeout) if !abort.load(Ordering::Relaxed) => {}
            Err(RecvTimeoutError::Timeout) => return None,
            Err(RecvTimeoutError::Disconnected) => panic!("the request thread panicked"),
        }
    }
}

/// Copies `dir` to `environment` when it is missing there and lies in a git project, except from Windows.
fn copy_missing_project(settings: &Settings, environment: &str, dir: &Path) -> Result<(), String> {
    let (_, _, listed) = request(settings, environment, json!({"list": true, "cwd": dir}), LIST_TIMEOUT)?;
    // Only a project: its .gitignore leaves build output behind, where a plain directory such as Downloads goes whole.
    if !cfg!(windows) && listed["has_cwd"] == false && crate::agent::prompt::project_root(dir).join(".git").exists() {
        copy_to(environment, dir).map_err(|e| format!("{} is not on {environment}, and copying it there failed: {e}", dir.display()))?;
    }
    Ok(())
}

/// A host from before `feature` answers its request with `UNKNOWN_REQUEST`.
fn too_old(environment: &str, refusal: String, feature: &str) -> String {
    if refusal == UNKNOWN_REQUEST { format!("{environment} runs an agent too old for {feature}; run `agent update` there.") } else { refusal }
}

/// Where `--on auto` starts a session in `cwd`, and why: of `local` and the environments that answer and have `cwd`,
/// the one with the lowest load per CPU. All are asked at once, so one that does not answer costs at most
/// `LIST_TIMEOUT`.
pub fn place(settings: &Settings, cwd: &Path) -> (String, String) {
    let remote = &environments(settings)[1..];
    let mut loads = vec![(LOCAL.to_string(), load())];
    std::thread::scope(|scope| {
        let asked: Vec<_> = remote.iter().map(|environment| (environment, scope.spawn(move || request(settings, environment, json!({"list": true, "cwd": cwd}), LIST_TIMEOUT)))).collect();
        for (environment, answer) in asked {
            let Ok((_, _, reply)) = answer.join().expect("the load thread") else { continue };
            // A listener older than `--on auto` sends neither, and is left out.
            if let Some(load) = reply["load"].as_f64().filter(|_| reply["has_cwd"] == true) {
                loads.push((environment.clone(), load));
            }
        }
    });
    let (chosen, _) = least_loaded(&loads);
    let shown: Vec<String> = loads.iter().map(|(environment, load)| format!("{environment} {load:.2}")).collect();
    (chosen.clone(), format!("Auto placement started this session on {chosen}, the least loaded computer with {}; load per CPU: {}.", cwd.display(), shown.join(", ")))
}

/// The first of `loads` with the lowest load, so `local`, listed first, wins a tie. A Unix load is the 1-minute load
/// average per CPU and passes 1.0 when overloaded; a Windows one is the busy share of 100 ms, at most 1.0.
fn least_loaded(loads: &[(String, f64)]) -> &(String, f64) {
    let mut least = &loads[0];
    for candidate in &loads[1..] {
        if candidate.1 < least.1 {
            least = candidate;
        }
    }
    least
}

/// This computer's 1-minute load average per CPU.
#[cfg(unix)]
fn load() -> f64 {
    let mut averages = [0.0];
    // SAFETY: getloadavg writes at most the one sample asked for into `averages`.
    unsafe { libc::getloadavg(averages.as_mut_ptr(), 1) };
    averages[0] / std::thread::available_parallelism().map_or(1, usize::from) as f64
}

/// The share of CPU time spent busy over the next 100 ms: Windows keeps no load average. A failed reading counts as
/// fully busy, so `--on auto` does not pick this computer for it.
#[cfg(windows)]
fn load() -> f64 {
    unsafe extern "system" {
        fn GetSystemTimes(idle: *mut u64, kernel: *mut u64, user: *mut u64) -> i32;
    }
    let sample = || {
        let (mut idle, mut kernel, mut user) = (0, 0, 0);
        // SAFETY: each FILETIME is two u32s in the layout of one little-endian u64; kernel time includes idle time.
        let read = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } != 0;
        read.then_some((idle, kernel + user))
    };
    let Some((idle_before, total_before)) = sample() else { return 1.0 };
    std::thread::sleep(Duration::from_millis(100));
    let Some((idle, total)) = sample() else { return 1.0 };
    let elapsed = total.saturating_sub(total_before).max(1);
    1.0 - idle.saturating_sub(idle_before) as f64 / elapsed as f64
}

/// `agent connect --hosts` lists the other computers, one `<name> online|offline` a line, for ADE's agent menu.
/// `agent connect --sessions [--on <host>]` lists only the selected host, without attaching or starting a session.
/// `agent connect --stop <id> --server <pid> [--on <host>]` asks that session to close if both identifiers still match.
/// `agent connect --on <host> (--server <pid> | --session <id> [--cwd <dir>] | --cwd <dir> | --private-cwd <dir>)`: reaches a session server on
/// another computer, through the owner checks of `request`, and relays stdin and stdout to it, so ADE's window speaks
/// to it as to a local socket (#392). `--server` returns to one after a dropped connection; `--session` attaches to
/// a running session, or with `--cwd` resumes it there when none runs it. A directory alone starts a fresh session.
/// With `--private-cwd` an older client sees no target, so it cannot silently save the new conversation.
pub fn connect_command(args: &[String]) -> Result<(), String> {
    let usage = "Usage: agent connect --hosts, agent connect --sessions [--on <host>], agent connect --stop <id> --server <pid> [--on <host>], agent connect --workspace-write grant|revoke --session <id> --server <pid>, or agent connect --on <host> (--server <pid> | --session <id> [--cwd <dir>] | --cwd <dir> | --private-cwd <dir>).";
    if args.first().is_some_and(|arg| arg == "--sessions") {
        let host = match &args[1..] {
            [] => LOCAL,
            [on, host] if on == "--on" && !host.is_empty() && !host.starts_with('-') && host != AUTO => host,
            _ => return Err(usage.into()),
        };
        println!("{}", window_sessions(&crate::home()?, host)?);
        return Ok(());
    }
    if args.first().is_some_and(|arg| arg == "--hosts") {
        if args.len() != 1 {
            return Err(usage.into());
        }
        let settings = crate::settings::load(&crate::home()?)?;
        let online = tailscale(&["status", "--json"]).map(|status| discovered(&status)).unwrap_or_default();
        for host in environments(&settings).into_iter().filter(|host| host != LOCAL) {
            println!("{host} {}", if online.contains(&host) { "online" } else { "offline" });
        }
        return Ok(());
    }
    let (mut host, mut server, mut session, mut cwd, mut private, mut stop, mut access) = (None, None, None, None, None, None, None);
    for pair in args.chunks(2) {
        let [flag, value] = pair else { return Err(usage.into()) };
        let slot = match flag.as_str() {
            "--on" => &mut host,
            "--server" => &mut server,
            "--session" => &mut session,
            "--cwd" => &mut cwd,
            "--private-cwd" => &mut private,
            "--stop" => &mut stop,
            "--workspace-write" => &mut access,
            _ => return Err(usage.into()),
        };
        if value.is_empty() || value.starts_with('-') || slot.replace(value.as_str()).is_some() {
            return Err(usage.into());
        }
    }
    let server = server.map(|pid| pid.parse::<u32>().map_err(|_| usage)).transpose()?;
    if let Some(action) = access {
        if host.is_some() || stop.is_some() || private.is_some() || cwd.is_some() {
            return Err(usage.into());
        }
        let grant = match action {
            "grant" => true,
            "revoke" => false,
            _ => return Err(usage.into()),
        };
        let id = session.filter(|id| id.bytes().all(|c| c.is_ascii_alphanumeric())).ok_or(usage)?;
        let pid = server.filter(|pid| *pid != 0).ok_or(usage)?;
        return crate::tui::workspace_access(&crate::home()?, id, pid, grant);
    }
    if let Some(id) = stop {
        let host = host.unwrap_or(LOCAL);
        if host == AUTO || session.is_some() || cwd.is_some() || private.is_some() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err(usage.into());
        }
        let pid = server.filter(|pid| *pid != 0).ok_or(usage)?;
        let target = json!({"session":id,"pid":pid});
        let home = crate::home()?;
        let reply = if host == LOCAL {
            stop_selected(&home, &target)?
        } else {
            let settings = crate::settings::load(&home)?;
            check(&settings, host)?;
            let (_, _, reply) = request(&settings, host, json!({"stop_session":target}), LIST_TIMEOUT).map_err(|error| too_old(host, error, "stopping a selected session"))?;
            reply
        };
        if reply["stopped"] != target {
            return Err("The host did not confirm the selected session and server. Refresh the list.".into());
        }
        println!("{}", json!({"ok":true}));
        return Ok(());
    }
    let host = host.filter(|host| *host != LOCAL && *host != AUTO).ok_or(usage)?;
    if private.is_none() && server.is_none() && session.is_none() && cwd.is_none()
        || private.is_some() && (session.is_some() || server.is_some() || cwd.is_some())
        || server.is_some() && (session.is_some() || cwd.is_some())
    {
        return Err(usage.into());
    }
    let settings = crate::settings::load(&crate::home()?)?;
    check(&settings, host)?;
    let started = |cwd: &str, extra: &[String]| -> Result<Stream, String> {
        let (_, _, listed) = request(&settings, host, json!({"list": true, "cwd": cwd}), LIST_TIMEOUT)?;
        if listed["has_cwd"] == false {
            return Err(format!("{cwd} is not on {host}."));
        }
        let (reader, writer, _) = request(&settings, host, json!({"start": {"cwd": cwd, "args": extra}}), START_REPLY_TIMEOUT)?;
        Ok(Stream::Remote(reader, writer))
    };
    let stream = match (server, session, cwd) {
        (Some(server), _, _) => match reattach(&settings, host, server) {
            Reattach::Back(stream) => stream,
            Reattach::Refused(reason) | Reattach::NotYet(reason) => return Err(reason),
        },
        (None, Some(session), cwd) => match (attach(&settings, host, session), cwd) {
            (Ok(stream), _) => stream,
            (Err(_), Some(cwd)) => started(cwd, &["--resume".into(), session.into()])?,
            (Err(error), None) => return Err(error),
        },
        (None, None, Some(cwd)) => started(cwd, &[])?,
        (None, None, None) => started(private.ok_or(usage)?, &["--no-session".into()])?,
    };
    let Stream::Remote(mut reader, writer) = stream else { unreachable!("a host's session is a remote stream") };
    // The server pings every 5 s; three missed pings end the relay, which the window takes as a dropped connection.
    reader.get_ref().set_read_timeout(Some(Duration::from_secs(15))).map_err(|e| e.to_string())?;
    let mut upstream = writer.try_clone().map_err(|e| format!("Cannot use the connection to {host}: {e}"))?;
    // `dyn Read` keeps std off splice, which on Linux holds the window's pipe while it waits for the next bytes: the
    // history would show only after the server's second ping.
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut std::io::stdin().lock() as &mut dyn Read, &mut upstream);
        let _ = upstream.shutdown(std::net::Shutdown::Write);
    });
    std::io::copy(&mut reader as &mut dyn Read, &mut std::io::stdout().lock()).map_err(|e| format!("Lost {host}: {e}"))?;
    let _ = writer.shutdown(std::net::Shutdown::Both);
    Ok(())
}

/// Keep the session index and owner checks in the CLI. The picker receives no messages or provider settings.
fn window_sessions(home: &Path, host: &str) -> Result<Value, String> {
    let (running, saved, indexed) = if host == LOCAL {
        (running_here(home), saved_sessions(home, usize::MAX, true, false), true)
    } else {
        let settings = crate::settings::load(home)?;
        check(&settings, host)?;
        let running = sessions(&settings, host)?;
        let (_, _, mut reply) = request(&settings, host, json!({"saved": true,"include_running":true}), LIST_TIMEOUT)?;
        let Value::Array(saved) = reply["saved"].take() else { return Err(format!("{host} sent no saved session list.")) };
        (running, saved, reply["include_running"] == true)
    };
    // The hosts name a session of this computer `<this computer>:<id>`.
    let own = running.iter().any(|item| item["started_by"].as_str().is_some_and(|by| by.contains(':'))).then(own_name).flatten();
    let index: std::collections::HashMap<_, _> = saved.iter().filter_map(|row| Some((row["session"].as_str()?, row))).collect();
    let mut seen = std::collections::HashSet::new();
    let mut rows = Vec::new();
    for (running, entries) in [(true, &running), (false, &saved)] {
        for item in entries {
            let Some(id) = item["session"].as_str() else { continue };
            if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') || !seen.insert(id.to_string()) {
                continue;
            }
            let title = item["name"].as_str().filter(|s| !s.trim().is_empty()).or_else(|| item["title"].as_str()).unwrap_or_default();
            let mut row = json!({"session": id, "title": title, "cwd": item["cwd"], "running": running, "busy": item["busy"] == true});
            if running && let Some(pid) = item["pid"].as_u64().and_then(|n| u32::try_from(n).ok()).filter(|pid| *pid != 0) {
                row["pid"] = json!(pid);
            }
            // Only a public session can share its starter's sidebar group. A starter on another computer has a field of
            // its own: a reader that knows only `started_by` takes that one for a session of this host.
            if running
                && item["private"] != true
                && let Some((device, parent)) = item["started_by"].as_str().and_then(starter)
            {
                match device {
                    None => row["started_by"] = json!(parent),
                    Some(device) => row["starter"] = json!({"host": if own.as_deref() == Some(device) { LOCAL } else { device }, "session": parent}),
                }
            }
            if item["private"] == true {
                row["private"] = json!(true);
                row["title"] = json!("");
                row["saved"] = json!(false);
            } else if let Some(entry) = index.get(id) {
                row["saved"] = json!(true);
                for key in ["moved", "maxMode", "movePending", "repository"] {
                    if !entry[key].is_null() {
                        row[key] = entry[key].clone();
                    }
                }
                for (from, to) in [("modified", "updated"), ("turns", "turns")] {
                    if let Some(n) = entry[from].as_u64() {
                        row[to] = json!(n);
                    }
                }
            } else if indexed {
                row["saved"] = json!(false);
            }
            rows.push(row);
        }
    }
    Ok(Value::Array(rows))
}

/// The session that started a listed one, and its computer when that is another one than the one that lists it.
fn starter(started_by: &str) -> Option<(Option<&str>, &str)> {
    let named = |name: &str, more: &str| !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || more.contains(c));
    let (device, id) = started_by.rsplit_once(':').map_or((None, started_by), |(device, id)| (Some(device), id));
    // Without a name the device is its address.
    (named(id, "-") && device.is_none_or(|device| named(device, "-.:"))).then_some((device, id))
}

pub fn attach(settings: &Settings, environment: &str, session: &str) -> Result<Stream, String> {
    let (reader, writer, _) = request(settings, environment, json!({"attach": session}), LIST_TIMEOUT)?;
    Ok(Stream::Remote(reader, writer))
}

/// How an attempt to get back to a session after a dropped connection went.
pub enum Reattach {
    Back(Stream),
    /// The host answered no, so trying again does not help.
    Refused(String),
    /// The host did not answer, or not as itself; why.
    NotYet(String),
}

pub fn reattach(settings: &Settings, environment: &str, server: u32) -> Reattach {
    match ask(settings, environment, json!({"reattach": server}), LIST_TIMEOUT) {
        Err(failure) => Reattach::NotYet(failure),
        Ok((reader, writer, reply)) => match refusal(environment, &reply) {
            Some(refusal) => Reattach::Refused(refusal),
            None => Reattach::Back(Stream::Remote(reader, writer)),
        },
    }
}

/// The running sessions of every environment but `local`, asked at once, and why the ones in `environments` that did
/// not answer did not; those show the sessions they had when they last answered, kept in `~/.agents/environments.json`.
/// A discovered computer that does not answer is left out: most do not run the listener.
pub fn listing(home: &Path, settings: &Settings) -> (Vec<Listed>, Vec<String>) {
    listing_of(home, settings, &environments(settings)[1..])
}

fn listing_of(home: &Path, settings: &Settings, remote: &[String]) -> (Vec<Listed>, Vec<String>) {
    if remote.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let answers: Vec<(&String, Result<Vec<Value>, String>)> = std::thread::scope(|scope| {
        let asked: Vec<_> = remote.iter().map(|environment| (environment, scope.spawn(move || sessions(settings, environment)))).collect();
        asked.into_iter().map(|(environment, answer)| (environment, answer.join().expect("the listing thread"))).collect()
    });
    let path = home.join(".agents/environments.json");
    let mut seen = std::fs::read_to_string(&path).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok()).filter(Value::is_object).unwrap_or_else(|| json!({}));
    let (mut listed, mut failures, mut answered) = (Vec::new(), Vec::new(), false);
    for (environment, answer) in answers {
        let (sessions, reachable) = match answer {
            Ok(sessions) => {
                seen[environment] = json!(sessions);
                answered = true;
                (sessions, true)
            }
            Err(failure) if settings.environments.contains(environment) => {
                failures.push(failure);
                (seen[environment].as_array().cloned().unwrap_or_default(), false)
            }
            Err(_) => continue,
        };
        listed.extend(sessions.iter().filter_map(|session| entry(environment, session, reachable)));
    }
    if answered {
        let _ = std::fs::write(&path, seen.to_string());
    }
    (listed, failures)
}

fn sessions(settings: &Settings, environment: &str) -> Result<Vec<Value>, String> {
    let (_, _, reply) = request(settings, environment, json!({"list": true}), LIST_TIMEOUT)?;
    reply["sessions"].as_array().cloned().ok_or_else(|| format!("{environment} sent no session list."))
}

fn entry(environment: &str, session: &Value, reachable: bool) -> Option<Listed> {
    let text = |key: &str| session[key].as_str().unwrap_or_default().to_string();
    Some(Listed {
        environment: environment.into(),
        session: session["session"].as_str()?.into(),
        title: text("title"),
        cwd: text("cwd"),
        busy: session["busy"].as_bool().unwrap_or(false),
        reachable,
        started_by: text("started_by"),
        shown: serve::Shown::from_json(&session["shown"]),
    })
}

/// Asks `environment` for `body` and returns the connection and the reply, or why it refused.
fn request(settings: &Settings, environment: &str, body: Value, timeout: Duration) -> Result<(BufReader<TcpStream>, TcpStream, Value), String> {
    let (reader, stream, reply) = ask(settings, environment, body, timeout)?;
    if let Some(refusal) = refusal(environment, &reply) {
        return Err(refusal);
    }
    Ok((reader, stream, reply))
}

/// Connects to `environment`, checks the computer there is this user's, sends `body` and reads the reply.
fn ask(settings: &Settings, environment: &str, body: Value, timeout: Duration) -> Result<(BufReader<TcpStream>, TcpStream, Value), String> {
    let stream = connect(environment, settings.tailnet_port)?;
    let host = stream.peer_addr().map_err(|e| format!("Cannot reach {environment}: {e}"))?;
    // Keys typed into a session reach the host, so a host owned by someone else must not get them.
    same_owner(host.ip(), own_user()?).map_err(|refusal| format!("{environment} is not your computer ({refusal}), so agent does not connect to it."))?;
    exchange(stream, environment, body, timeout)
}

fn connect(environment: &str, port: u16) -> Result<TcpStream, String> {
    let addresses = (environment, port).to_socket_addrs().map_err(|e| format!("Cannot find {environment} on the tailnet: {e}."))?;
    let mut failure = None;
    for address in addresses {
        match TcpStream::connect_timeout(&address, CONNECT_TIMEOUT) {
            Ok(stream) => return Ok(stream),
            Err(error) => failure = Some(error),
        }
    }
    let failure = failure.map_or_else(|| "no address".to_string(), |error| error.to_string());
    Err(format!("{environment} does not answer on port {port} ({failure}); is it awake and running `agent serve --tailnet`? `agent service install --on <host>` sets it up over ssh."))
}

fn exchange(stream: TcpStream, environment: &str, mut body: Value, timeout: Duration) -> Result<(BufReader<TcpStream>, TcpStream, Value), String> {
    for_keystrokes(&stream);
    body["protocol"] = json!(PROTOCOL);
    body["version"] = json!(VERSION);
    writeln!(&stream, "{body}").map_err(|e| format!("Cannot reach {environment}: {e}"))?;
    stream.set_read_timeout(Some(timeout)).map_err(|e| format!("Cannot reach {environment}: {e}"))?;
    let mut reader = BufReader::new(stream.try_clone().map_err(|e| format!("Cannot reach {environment}: {e}"))?);
    let mut line = String::new();
    reader.read_line(&mut line).map_err(|e| format!("{environment} {NO_ANSWER}: {e}"))?;
    if line.is_empty() {
        return Err(format!("{environment} {NO_ANSWER}: it closed the connection, so its `agent serve --tailnet` may have just stopped"));
    }
    // After a reply a session sends at least a ping every `PING_EVERY`, so a read that waits longer finds the link gone.
    stream.set_read_timeout(Some(SILENCE)).map_err(|e| format!("Cannot reach {environment}: {e}"))?;
    let reply: Value = serde_json::from_str(&line).map_err(|_| format!("{environment} answered, but not as agent serve --tailnet."))?;
    Ok((reader, stream, reply))
}

/// Why `environment` refused, naming the side to update when the two releases cannot talk.
fn refusal(environment: &str, reply: &Value) -> Option<String> {
    if let Some(theirs) = reply["protocol"].as_u64().filter(|theirs| *theirs != PROTOCOL) {
        let version = reply["version"].as_str().unwrap_or("unknown");
        return Some(if theirs > PROTOCOL {
            format!("{environment} runs agent v{version}, which v{VERSION} here cannot talk to. Update this computer to v{version} with `agent update`.")
        } else {
            format!("{environment} runs agent v{version}, which v{VERSION} here cannot talk to. Update {environment} to v{VERSION}: run `agent update` there.")
        });
    }
    reply["error"].as_str().map(str::to_string)
}

/// `agent serve --tailnet`: serves this user's other devices on this computer's Tailscale addresses until killed.
pub fn serve_command(args: &[String]) -> Result<(), String> {
    if !args.is_empty() {
        return Err("Usage: agent serve --tailnet.".into());
    }
    let home = crate::home()?;
    crate::service::trim_log(&home);
    let settings = crate::settings::load(&home)?;
    if !settings.serve_tailnet {
        return Err("agent serve --tailnet runs only with \"serve_tailnet\": true in ~/.agents/settings.json.".into());
    }
    let status = tailscale(&["status", "--json", "--peers=false"])?;
    if status["BackendState"] != "Running" {
        return Err(format!("Tailscale is {}; start it with `tailscale up`.", status["BackendState"].as_str().unwrap_or("not running")));
    }
    let owner = status["Self"]["UserID"].as_u64().ok_or("Tailscale reports no user for this computer.")?;
    let addresses: Vec<IpAddr> = status["Self"]["TailscaleIPs"].as_array().into_iter().flatten().filter_map(|ip| ip.as_str()?.parse().ok()).collect();
    if addresses.is_empty() {
        return Err("Tailscale gives this computer no address yet.".into());
    }
    let mut listeners = Vec::new();
    for address in &addresses {
        let address = SocketAddr::new(*address, settings.tailnet_port);
        listeners.push(TcpListener::bind(address).map_err(|e| format!("Cannot listen on {address}: {e}"))?);
    }
    let login = status["User"][owner.to_string()]["LoginName"].as_str().unwrap_or("this user");
    let shown: Vec<String> = addresses.iter().map(IpAddr::to_string).collect();
    eprintln!("Accepting {login}'s computers on port {} of {}.", settings.tailnet_port, shown.join(" and "));
    std::thread::scope(|scope| {
        for listener in &listeners {
            scope.spawn(|| accept(listener, owner, &home));
        }
    });
    Ok(())
}

fn accept(listener: &TcpListener, owner: u64, home: &Path) {
    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                let home = home.to_path_buf();
                std::thread::spawn(move || admit(stream, owner, &home));
            }
            Err(error) => {
                eprintln!("Cannot accept a connection: {error}");
                // EMFILE and its kind repeat at once; the pause keeps this loop from spinning on them.
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
}

fn admit(stream: TcpStream, owner: u64, home: &Path) {
    let Ok(peer) = stream.peer_addr() else { return };
    // whois names the owner for this computer's own address, so any local account could connect through it.
    if stream.local_addr().is_ok_and(|local| local.ip() == peer.ip()) {
        eprintln!("Refused {peer}: a connection from this computer");
        reply(&stream, json!({"error": "This computer takes its own sessions over local sockets, not the tailnet."}));
        return;
    }
    let device = match same_owner(peer.ip(), owner) {
        Ok(device) => device,
        Err(refusal) => {
            eprintln!("Refused {peer}: {refusal}");
            reply(&stream, json!({"error": "This computer accepts sessions only from its owner's devices."}));
            return;
        }
    };
    handle(stream, home, &device);
}

/// One admitted connection from `device`: reads its request, answers it, and for a session relays the wire until
/// either side ends.
fn handle(stream: TcpStream, home: &Path, device: &str) {
    for_keystrokes(&stream);
    let Ok(clone) = stream.try_clone() else { return };
    let mut reader = BufReader::new(clone);
    let mut line = String::new();
    let _ = stream.set_read_timeout(Some(REQUEST_TIMEOUT));
    if reader.by_ref().take(MAX_REQUEST_BYTES).read_line(&mut line).is_err() {
        return;
    }
    let _ = stream.set_read_timeout(None);
    let request = serde_json::from_str(&line).unwrap_or(Value::Null);
    match answer(home, device, &request) {
        Ok(Answer::Reply(answer)) => reply(&stream, answer),
        Ok(Answer::Session(socket)) => {
            reply(&stream, json!({"ok": true}));
            relay(reader, stream, socket);
        }
        Ok(Answer::Subagent(child)) => {
            reply(&stream, json!({"ok": true}));
            relay_subagent(reader, stream, child);
        }
        Ok(Answer::Handoff(transfer)) => {
            let _ = stream.set_read_timeout(Some(RELAY_WRITE_TIMEOUT));
            let _ = stream.set_write_timeout(Some(RELAY_WRITE_TIMEOUT));
            reply(&stream, json!({"ready":true}));
            let result = transfer.receive(reader).unwrap_or_else(|error| json!({"error":error}));
            reply(&stream, result);
        }
        Err(error) => reply(&stream, json!({"error": error})),
    }
}

enum Answer {
    Reply(Value),
    Session(crate::local_socket::Stream),
    Subagent(Child),
    Handoff(Box<crate::move_thread::Receive>),
}

fn answer(home: &Path, device: &str, request: &Value) -> Result<Answer, String> {
    if request["protocol"] != PROTOCOL {
        return Err(format!("This computer runs agent v{VERSION}, which cannot talk to agent v{}.", request["version"].as_str().unwrap_or("unknown")));
    }
    if request["list"] == true {
        let mut listed = json!({"sessions": running_here(home), "load": load()});
        if let Some(cwd) = request["cwd"].as_str() {
            listed["has_cwd"] = json!(usable_cwd(Path::new(cwd)));
        }
        return Ok(Answer::Reply(listed));
    }
    if request["saved"] == true {
        let include_running = request["include_running"] == true;
        return Ok(Answer::Reply(json!({"saved": saved_sessions(home, 200,include_running,include_running),"include_running":include_running})));
    }
    if request["rename"].is_object() {
        return rename_here(home, &request["rename"]).map(Answer::Reply);
    }
    if let Some(prefix) = request["attach"].as_str() {
        let peer = serve::find(home, prefix)?.ok_or_else(|| format!("No session {prefix} runs here."))?;
        return serve::connect(home, peer.pid).map(Answer::Session);
    }
    if let Some(server) = request["reattach"].as_u64() {
        let ended = || format!("The session ended: its server {server} no longer runs.");
        let pid = u32::try_from(server).map_err(|_| ended())?;
        // A server /reload execs listens again on the same pid a moment after the terminal lost it.
        return serve::listening_again(home, pid).map(Answer::Session).map_err(|_| ended());
    }
    if request["start"].is_object() {
        return start_here(home, device, &request["start"]).map(Answer::Session);
    }
    if request["message"].is_object() {
        return deliver_here(home, device, &request["message"]).map(|sent| Answer::Reply(json!({"ok": true, "sent": sent})));
    }
    if request["subagent"].is_object() {
        return subagent_here(home, device, &request["subagent"]).map(Answer::Subagent);
    }
    for (key, private) in [("delegated_session", false), ("private_delegated_session", true)] {
        if request[key].is_object() {
            return session_here(home, device, &request[key], private, true).map(Answer::Reply);
        }
    }
    if request["session"].is_object() {
        return session_here(home, device, &request["session"], false, false).map(Answer::Reply);
    }
    if request["private_session"].is_object() {
        return session_here(home, device, &request["private_session"], true, false).map(Answer::Reply);
    }
    if request["stop"].is_object() {
        return stop_here(home, device, &request["stop"]).map(Answer::Reply);
    }
    if request["stop_session"].is_object() {
        return stop_selected(home, &request["stop_session"]).map(Answer::Reply);
    }
    if request["move_in"].is_object() {
        return move_in_here(home, &request["move_in"]).map(Answer::Reply);
    }
    if request["handoff"].is_object() {
        return crate::move_thread::prepare(home, &request["handoff"]).map(Answer::Reply);
    }
    if request["handoff_in"].is_object() {
        return crate::move_thread::Receive::begin(home, device, &request["handoff_in"]).map(|transfer| Answer::Handoff(Box::new(transfer)));
    }
    if request["handoff_receipt"].is_object() {
        return crate::move_thread::receipt(home, device, &request["handoff_receipt"]).map(Answer::Reply);
    }
    Err(UNKNOWN_REQUEST.into())
}

/// A thread another of the owner's computers moved here: its pack, copied to `pack` beforehand, recreates the
/// checkout in `cwd` unless the whole project was copied, and its session file joins the saved sessions.
fn move_in_here(home: &Path, moved: &Value) -> Result<Value, String> {
    let text = |key: &str| moved[key].as_str().filter(|value| !value.is_empty()).ok_or_else(|| format!("The move names no {key}."));
    let (pack, cwd, id) = (PathBuf::from(text("pack")?), PathBuf::from(text("cwd")?), text("session")?);
    if !id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(format!("{id} is no session id."));
    }
    // Older senders rsync their pack to /tmp. Only delete the exact directory the
    // sender names for this session, never a link or an unrelated move's files.
    let prefix = format!("/tmp/agent-move-{id}-");
    let stamp = pack.to_str().and_then(|path| path.strip_prefix(&prefix));
    if stamp.is_none_or(|s| s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit())) || !std::fs::symlink_metadata(&pack).is_ok_and(|metadata| metadata.is_dir()) {
        return Err("The move does not name a session pack.".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let metadata = std::fs::symlink_metadata(&pack).map_err(|e| e.to_string())?;
        if metadata.mode() & 0o022 != 0 || !home.metadata().is_ok_and(|owner| owner.uid() == metadata.uid()) {
            return Err("The session pack is not protected by this account.".into());
        }
    }
    let saved = (|| {
        if !cwd.is_absolute() || !cwd.is_dir() || !moved["checkout"].is_boolean() {
            return Err("The move needs a destination project and a checkout selection.".into());
        }
        for file in std::fs::read_dir(&pack).map_err(|e| e.to_string())? {
            if !file.and_then(|entry| entry.file_type()).is_ok_and(|kind| kind.is_file()) {
                return Err("The session pack contains a link or a special file.".into());
            }
        }
        let received = crate::move_thread::Incoming::reserve(home, id)?;
        received.prepare(&crate::move_thread::session(&pack))?;
        if moved["checkout"] == true {
            crate::move_thread::unpack(&pack, &cwd)?;
        }
        received.publish()
    })();
    let _ = std::fs::remove_dir_all(&pack);
    saved.map(|_| json!({"ok": true}))
}

/// A StartSession from session `by` on `device`: a session here that reports to `<device>:<by>`.
fn session_here(home: &Path, device: &str, session: &Value, private: bool, restricted: bool) -> Result<Value, String> {
    use crate::agent::permissions::Mode;
    let text = |key: &str| session[key].as_str().filter(|value| !value.is_empty()).ok_or_else(|| format!("The session request names no {key}."));
    let cwd = PathBuf::from(text("cwd")?);
    // Unlike a subagent, never home instead: a session there would edit whatever it finds.
    if !usable_cwd(&cwd) {
        return Err(format!("{} is not a directory on this computer.", cwd.display()));
    }
    let started_by = format!("{device}:{}", text("by")?);
    let managed = serve::Managed {
        cwd: &cwd,
        worktree: session["worktree"].as_str(),
        title: text("title")?,
        model: text("model")?,
        thinking: text("thinking")?,
        mode: if restricted {
            match Mode::parse(text("mode")?) {
                Some(mode @ (Mode::Ask | Mode::AcceptEdits)) => mode,
                _ => return Err("A restricted child requires ask or accept edits.".into()),
            }
        } else if session["full_access"] == true {
            Mode::FullAccess
        } else {
            Mode::Auto
        },
        private,
        started_by: &started_by,
        delegated: restricted || session["delegated"] == true,
        prompt: text("prompt")?,
    };
    // shortcut: takes the orchestrator's computer for the user's, wrong when the orchestrator is itself a remote
    // session; send its own AGENT_USER_DEVICE in the request once that case matters.
    let peer = serve::start_managed(home, &managed, Some(device))?;
    Ok(json!({"ok": true, "session": peer.session, "cwd": peer.cwd}))
}

/// A TaskStop from session `by` on `device`, for a session here that it started, or without `by` 0.1.113's sidebar stop
/// of any session here: only the owner's devices get this far, and they could attach and quit it anyway.
fn stop_here(home: &Path, device: &str, stop: &Value) -> Result<Value, String> {
    let session = stop["session"].as_str().filter(|session| !session.is_empty()).ok_or("The stop names no session.")?;
    let peer = match stop["by"].as_str() {
        Some("") => return Err("The stop names no starting session.".into()),
        Some(by) => serve::find_managed(home, session, &format!("{device}:{by}"))?,
        None => serve::find(home, session)?.ok_or_else(|| format!("No session {session} runs here."))?,
    };
    let ended = serve::stop_and_wait(home, peer.pid, &AtomicBool::new(false))?;
    Ok(json!({"ok": true, "ended": ended}))
}

/// Unlike the legacy stop operation this never sends a signal by pid. The process owning the
/// private socket rechecks both identifiers in its event loop. Older peers fail closed.
pub(crate) fn stop_selected(home: &Path, target: &Value) -> Result<Value, String> {
    let changed = "The selected session no longer matches this server. Refresh the list.";
    let id = target["session"].as_str().filter(|id| !id.is_empty()).ok_or(changed)?;
    let pid = target["pid"].as_u64().and_then(|n| u32::try_from(n).ok()).filter(|pid| *pid != 0).ok_or(changed)?;
    if target.as_object().is_none_or(|fields| fields.len() != 2) || !serve::live(home).iter().any(|peer| peer.session == id && peer.pid == pid) {
        return Err(changed.into());
    }
    let mut stream = serve::connect(home, pid)?;
    stream.set_read_timeout(Some(LIST_TIMEOUT)).map_err(|e| e.to_string())?;
    stream.set_write_timeout(Some(LIST_TIMEOUT)).map_err(|e| e.to_string())?;
    let request = json!({"protocol":PROTOCOL,"version":VERSION,"stop_session":{"session":id,"pid":pid}});
    writeln!(stream, "{request}").map_err(|e| e.to_string())?;
    let mut response = String::new();
    BufReader::new(stream.take(4096)).read_line(&mut response).map_err(|e| e.to_string())?;
    let result: Value = serde_json::from_str(&response).map_err(|_| "The selected server did not confirm the stop.")?;
    if result["stopped"] != *target {
        return Err(result["error"].as_str().unwrap_or(changed).into());
    }
    // The server acknowledges the request before ending its children and removing
    // its socket. A successful stop must already be visible to the next live().
    let socket = serve::socket(home, pid);
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while socket.try_exists().map_err(|error| format!("Cannot check the closing session: {error}"))? {
        if std::time::Instant::now() >= deadline {
            return Err("The session accepted the stop but is still closing. Refresh the list before choosing another action.".into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(result)
}

fn running_here(home: &Path) -> Vec<Value> {
    serve::live(home)
        .into_iter()
        .map(|peer| {
            let mut row = json!({"session": peer.session,"pid":peer.pid, "title": peer.title, "cwd": peer.cwd, "busy": peer.busy, "started_by": peer.started_by, "shown": serve::shown(home, peer.pid).to_json()});
            if peer.private {
                row["private"] = json!(true);
                row["title"] = json!("");
            }
            row
        })
        .collect()
}

/// Keep the remote sidebar's periodic reply small. A local picker needs the entire index.
fn saved_sessions(home: &Path, mut limit: usize, include_running: bool, for_remote_window: bool) -> Vec<Value> {
    let running: Vec<String> = serve::live(home).into_iter().map(|peer| peer.session).collect();
    let dir = home.join(".agents/sessions");
    let sessions = if include_running { Session::window_list(&dir) } else { Session::list(&dir) };
    let saved = sessions.into_iter().filter(|info| {
        if running.contains(&info.id) {
            return include_running;
        }
        if limit == 0 {
            return false;
        }
        limit -= 1;
        true
    });
    let mut repositories = std::collections::HashMap::new();
    saved
        .map(|info| {
            let modified = info.modified.duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64);
            let mut item = json!({"session": info.id, "cwd": info.cwd, "name": info.name, "title": info.title, "modified": modified,"turns":info.turns});
            if for_remote_window && let Some(identity) = repositories.entry(info.cwd.clone()).or_insert_with(|| repository::identity(&info.cwd)) {
                item["repository"] = identity.clone();
            }
            let session = dir.join(format!("{}.jsonl", info.id));
            if let Ok(status) = crate::move_thread::state(&session) {
                crate::move_thread::metadata(&status, &mut item);
            }
            item
        })
        .collect()
}

fn rename_here(home: &Path, rename: &Value) -> Result<Value, String> {
    let session = rename["session"].as_str().unwrap_or_default();
    let name = rename["name"].as_str().filter(|name| !name.trim().is_empty()).ok_or("The rename names no name.")?;
    // The id becomes a file name.
    if session.is_empty() || !session.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(format!("{session:?} is no session id."));
    }
    Session::rename_at(home.join(".agents/sessions").join(format!("{session}.jsonl")), name)?;
    Ok(json!({"ok": true}))
}

/// A SendMessage from a session on `device` to a session here. The sender is named `<device>:<session>`, the address
/// a reply from here reaches it by.
fn deliver_here(home: &Path, device: &str, message: &Value) -> Result<String, String> {
    let to = message["to"].as_str().filter(|to| !to.is_empty()).ok_or("The message names no session.")?;
    let text = message["text"].as_str().filter(|text| !text.is_empty()).ok_or("The message is empty.")?;
    let peer = peers::find(home, to)?.ok_or_else(|| peers::not_running(home, to).unwrap_or_else(|| format!("No session {to} runs here.")))?;
    let from = format!("{device}:{}", message["from"].as_str().unwrap_or("unknown"));
    peers::send(&peer, &from, Path::new(message["from_cwd"].as_str().unwrap_or("unknown")), text, None)
}

fn start_here(home: &Path, device: &str, start: &Value) -> Result<crate::local_socket::Stream, String> {
    let args: Vec<String> = start["args"].as_array().into_iter().flatten().filter_map(|arg| Some(arg.as_str()?.to_string())).collect();
    // parse_args prints and exits the process for these, which would end this listener.
    if args.iter().any(|arg| matches!(arg.as_str(), "-h" | "--help" | "--version")) {
        return Err("A remote session takes no --help or --version.".into());
    }
    let options = crate::parse_args(args.clone())?;
    if options.acp || options.serve || options.print || options.json || options.headless || options.parent.is_some() {
        return Err("A remote session is interactive, so it takes no acp, serve, -p, --json, --headless or --parent.".into());
    }
    let (cwd, missing) = start_dir(home, start["cwd"].as_str());
    let mut args = args;
    if let Some(missing) = missing {
        args.extend(["--missing-cwd".to_string(), missing.display().to_string()]);
    }
    crate::local_session(home, &options, &args, &cwd, false, Some(device))
}

/// A subagent of a parent on `device`: `agent` with the parent's arguments, in the directory it asked for or in home
/// when that is not on this computer.
fn subagent_here(home: &Path, device: &str, subagent: &Value) -> Result<Child, String> {
    let args: Vec<&str> = subagent["args"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    // A first word such as `plugin` or `serve` would run that command instead of an agent.
    if args.first() != Some(&"--headless") {
        return Err("A remote subagent's arguments start with --headless.".into());
    }
    let (cwd, _) = start_dir(home, subagent["cwd"].as_str());
    let exe = serve::executable()?;
    crate::process::command(exe)
        .args(args)
        .current_dir(cwd)
        // shortcut: takes the parent's computer for the user's, wrong when the parent is itself a remote session;
        // forward the parent's own AGENT_USER_DEVICE once that case matters.
        .env(serve::USER_DEVICE, device)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Cannot start subagent: {e}"))
}

/// Where a remote start runs: the directory it asked for, or home and the asked one when that is not on this computer.
fn start_dir(home: &Path, asked: Option<&str>) -> (PathBuf, Option<PathBuf>) {
    let Some(asked) = asked else { return (home.to_path_buf(), None) };
    let cwd = PathBuf::from(asked);
    if usable_cwd(&cwd) {
        return (cwd, None);
    }
    // Absolute on some computer, `/x` or `C:\x`, is a directory missing here; a relative path names nothing.
    let drive = asked.as_bytes().first().is_some_and(u8::is_ascii_alphabetic) && asked.as_bytes().get(1) == Some(&b':');
    (home.to_path_buf(), (cwd.has_root() || drive).then_some(cwd))
}

/// Whether `cwd` is a directory on this computer. A Unix path on Windows has no drive and is not one: it would
/// resolve against the current drive.
fn usable_cwd(cwd: &Path) -> bool {
    cwd.is_absolute() && cwd.is_dir()
}

fn reply(stream: &TcpStream, mut message: Value) {
    message["protocol"] = json!(PROTOCOL);
    message["version"] = json!(VERSION);
    let _ = writeln!(&*stream, "{message}");
}

/// What a session server grants only to a window on its own computer.
const HOST_ONLY: [&str; 3] = [crate::tui::PLUGIN_STATUS, crate::tui::LOCAL_SHELL, crate::tui::CLIENT_TOOLS];

/// Copies both ways between the connection and the session's socket; the end of either direction closes both.
fn relay(mut from_peer: BufReader<TcpStream>, peer: TcpStream, session: crate::local_socket::Stream) {
    let (Ok(mut to_peer), Ok(mut from_session)) = (peer.try_clone(), session.try_clone()) else { return };
    let _ = peer.set_write_timeout(Some(RELAY_WRITE_TIMEOUT));
    let mut to_session = session;
    let frames = std::thread::spawn(move || {
        let _ = std::io::copy(&mut from_session, &mut to_peer);
        let _ = to_peer.shutdown(std::net::Shutdown::Both);
    });
    // The local socket alone cannot tell a relay from a local window. Enforce
    // this at admission, even for an older or custom client asking for labels,
    // a shell or tools of its own, which would be processes on this computer.
    let _ = peer.set_read_timeout(Some(REQUEST_TIMEOUT));
    let mut line = String::new();
    if from_peer.by_ref().take(MAX_REQUEST_BYTES).read_line(&mut line).is_ok() && line.ends_with('\n') {
        let _ = peer.set_read_timeout(None);
        let mut hello: Value = serde_json::from_str(&line).unwrap_or_default();
        if !crate::tui::offers(&hello, crate::tui::EVENTS) {
            set_options(&peer, &[(SOL_SOCKET, SO_SNDBUF, TERMINAL_SEND_BUFFER)]);
        }
        if let Some(caps) = hello.get_mut("capabilities").and_then(Value::as_array_mut)
            && caps.iter().any(|name| HOST_ONLY.iter().any(|only| name == only))
        {
            caps.retain(|name| !HOST_ONLY.iter().any(|only| name == only));
            hello.as_object_mut().expect("it has capabilities").remove("mcp_servers");
            line = format!("{hello}\n");
        }
        if to_session.write_all(line.as_bytes()).is_ok() {
            let _ = std::io::copy(&mut from_peer, &mut to_session);
        }
    }
    let _ = to_session.shutdown(std::net::Shutdown::Both);
    let _ = frames.join();
}

/// Copies the connection to the child's stdin and its stdout back. The child exiting ends the connection, and the
/// parent ending it, as its stop does, stops the child.
fn relay_subagent(mut from_parent: BufReader<TcpStream>, parent: TcpStream, mut child: Child) {
    let mut to_child = child.stdin.take().expect("stdin is piped");
    let mut from_child = child.stdout.take().expect("stdout is piped");
    if let Ok(mut to_parent) = parent.try_clone() {
        let _ = to_parent.set_write_timeout(Some(RELAY_WRITE_TIMEOUT));
        let (one_side_ended, ended) = std::sync::mpsc::channel();
        let output_ended = one_side_ended.clone();
        // Neither copy is joined, the first to end ends the relay: a process the child started can keep its stdout
        // open after the child exits, and Windows' shutdown does not wake a recv blocked on the same socket.
        std::thread::spawn(move || {
            // `dyn Read` keeps std off splice, which on Linux holds the pipe's lock while it waits on the other end,
            // leaving the child stuck uninterruptibly in its read or write.
            let _ = std::io::copy(&mut from_child as &mut dyn Read, &mut to_parent);
            let _ = to_parent.shutdown(Shutdown::Both);
            let _ = output_ended.send(());
        });
        std::thread::spawn(move || {
            let _ = std::io::copy(&mut from_parent as &mut dyn Read, &mut to_child);
            let _ = one_side_ended.send(());
        });
        let _ = ended.recv();
    }
    if let Ok(None) = child.try_wait() {
        // SIGTERM, as a local stop sends: on Unix the child's handler then ends its own commands; Windows kills the tree.
        crate::process::signal_group(child.id(), crate::process::SIGTERM);
        // On macOS a process forked as the signal goes out can miss it; the unreaped child keeps the group id ours.
        #[cfg(unix)]
        {
            let _ = crate::process::wait_unreaped(child.id());
            crate::process::signal_group(child.id(), crate::process::SIGTERM);
        }
    }
    let _ = child.wait();
}

fn own_user() -> Result<u64, String> {
    user_of(&tailscale(&["status", "--json", "--peers=false"])?)
}

fn user_of(status: &Value) -> Result<u64, String> {
    status["Self"]["UserID"].as_u64().ok_or_else(|| "Tailscale reports no user for this computer.".into())
}

/// This computer's first Tailscale address and the user who owns it, for pages a browser on another device opens.
/// A tagged computer has no owner `same_owner` admits, not even its own browser.
pub fn self_address() -> Result<(IpAddr, u64), String> {
    address_of(&tailscale(&["status", "--json", "--peers=false"])?)
}

fn address_of(status: &Value) -> Result<(IpAddr, u64), String> {
    if status["Self"]["Tags"].as_array().is_some_and(|tags| !tags.is_empty()) {
        return Err("This computer is a tagged Tailscale device.".into());
    }
    let owner = user_of(status)?;
    let ip = status["Self"]["TailscaleIPs"].as_array().into_iter().flatten().find_map(|ip| ip.as_str()?.parse().ok());
    Ok((ip.ok_or("Tailscale gives this computer no address yet.")?, owner))
}

/// The name of the device at `ip`, the first label of its MagicDNS name, when it is an untagged device of `owner`.
pub(crate) fn same_owner(ip: IpAddr, owner: u64) -> Result<String, String> {
    let whois = tailscale(&["whois", "--json", &ip.to_string()])?;
    owned_by(&whois, owner)?;
    Ok(whois["Node"]["Name"].as_str().and_then(|dns| dns.split('.').next()).filter(|name| !name.is_empty()).map_or_else(|| ip.to_string(), str::to_string))
}

/// A tagged device belongs to the tailnet rather than a person, and a node shared from another tailnet reports
/// the sharer: only an untagged device of `owner` passes.
fn owned_by(whois: &Value, owner: u64) -> Result<(), String> {
    if whois["Node"]["Tags"].as_array().is_some_and(|tags| !tags.is_empty()) {
        return Err("a tagged device".into());
    }
    match whois["UserProfile"]["ID"].as_u64() {
        Some(user) if user == owner => Ok(()),
        _ => Err(format!("logged in as {}", whois["UserProfile"]["LoginName"].as_str().unwrap_or("someone else"))),
    }
}

/// This computer's name on the tailnet, the first label of its MagicDNS name, as the other computers name it.
pub fn own_name() -> Option<String> {
    let status = tailscale(&["status", "--json"]).ok()?;
    status["Self"]["DNSName"].as_str()?.split('.').next().filter(|name| !name.is_empty()).map(String::from)
}

fn tailscale(args: &[&str]) -> Result<Value, String> {
    let program = if crate::process::installed("tailscale") || !Path::new(MACOS_APP_CLI).exists() { "tailscale" } else { MACOS_APP_CLI };
    // Without TERM, as under launchd, the app's binary starts its GUI instead unless TAILSCALE_BE_CLI is set.
    let output = crate::process::command(program).args(args).env("TAILSCALE_BE_CLI", "1").output().map_err(|e| format!("Cannot run tailscale: {e}"))?;
    if !output.status.success() {
        return Err(format!("tailscale {} failed: {}", args.join(" "), String::from_utf8_lossy(&output.stderr).trim()));
    }
    serde_json::from_slice(&output.stdout).map_err(|e| format!("tailscale {} printed no JSON: {e}", args.join(" ")))
}

/// Sends each keystroke and frame at once, not held back by Nagle's algorithm, and turns on TCP keepalive.
fn for_keystrokes(stream: &TcpStream) {
    let _ = stream.set_nodelay(true);
    keep_alive(stream);
}

/// A read on a connection whose peer went away without closing, asleep or off the network, fails after about
/// 30 + 3 * 10 s instead of waiting forever. Windows takes these options from 10 version 1709 on; older ones ignore them.
#[cfg(windows)]
fn keep_alive(stream: &TcpStream) {
    const SO_KEEPALIVE: i32 = 8;
    const IPPROTO_TCP: i32 = 6;
    const TCP_KEEPIDLE: i32 = 3;
    const TCP_KEEPINTVL: i32 = 17;
    const TCP_KEEPCNT: i32 = 16;
    set_options(stream, &[(SOL_SOCKET, SO_KEEPALIVE, 1), (IPPROTO_TCP, TCP_KEEPIDLE, 30), (IPPROTO_TCP, TCP_KEEPINTVL, 10), (IPPROTO_TCP, TCP_KEEPCNT, 3)]);
}

/// A read on a connection whose peer went away without closing, asleep or off the network, fails after about
/// 30 + 3 * 10 s instead of waiting forever.
#[cfg(unix)]
fn keep_alive(stream: &TcpStream) {
    #[cfg(target_os = "macos")]
    const IDLE: libc::c_int = libc::TCP_KEEPALIVE;
    #[cfg(not(target_os = "macos"))]
    const IDLE: libc::c_int = libc::TCP_KEEPIDLE;
    set_options(stream, &[(SOL_SOCKET, libc::SO_KEEPALIVE, 1), (libc::IPPROTO_TCP, IDLE, 30), (libc::IPPROTO_TCP, libc::TCP_KEEPINTVL, 10), (libc::IPPROTO_TCP, libc::TCP_KEEPCNT, 3)]);
}

#[cfg(windows)]
const SOL_SOCKET: i32 = 0xffff;
#[cfg(windows)]
const SO_SNDBUF: i32 = 0x1001;

/// Sets each (level, name, value); one this system refuses stays as it was.
#[cfg(windows)]
fn set_options(stream: &TcpStream, options: &[(i32, i32, i32)]) {
    use std::os::windows::io::AsRawSocket;
    #[link(name = "ws2_32")]
    unsafe extern "system" {
        fn setsockopt(socket: usize, level: i32, name: i32, value: *const i32, length: i32) -> i32;
    }
    for (level, name, value) in options {
        // SAFETY: setsockopt reads 4 bytes from `value`, which lives across the call; the socket is open for `stream`'s life.
        unsafe { setsockopt(stream.as_raw_socket() as usize, *level, *name, value, 4) };
    }
}

#[cfg(unix)]
fn set_options(stream: &TcpStream, options: &[(i32, i32, i32)]) {
    use std::os::fd::AsRawFd;
    for (level, name, value) in options {
        // SAFETY: setsockopt reads size_of::<c_int>() bytes from `value`, which lives across the call.
        unsafe { libc::setsockopt(stream.as_raw_fd(), *level, *name, std::ptr::from_ref(value).cast(), std::mem::size_of::<libc::c_int>() as libc::socklen_t) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_from_a_directory_missing_here_runs_in_home_and_names_it() {
        let home = std::env::temp_dir();
        assert_eq!(start_dir(&home, home.to_str()), (home.clone(), None));
        assert_eq!(start_dir(&home, Some("/no/such/agent/dir")), (home.clone(), Some(PathBuf::from("/no/such/agent/dir"))));
        assert_eq!(start_dir(&home, Some(r"C:\no\such\agent\dir")), (home.clone(), Some(PathBuf::from(r"C:\no\such\agent\dir"))));
        assert_eq!(start_dir(&home, Some("relative")), (home.clone(), None));
        assert_eq!(start_dir(&home, None), (home, None));
        assert_eq!(crate::parse_args(vec!["serve".into(), "--missing-cwd".into(), "/x".into()]).unwrap().missing_cwd, Some(PathBuf::from("/x")));
    }

    #[test]
    fn auto_picks_the_least_loaded_computer_and_local_on_a_tie() {
        let loads = |pairs: &[(&str, f64)]| pairs.iter().map(|(name, load)| (name.to_string(), *load)).collect::<Vec<_>>();
        assert_eq!(least_loaded(&loads(&[("local", 0.9), ("studio", 0.2), ("box", 0.5)])).0, "studio");
        assert_eq!(least_loaded(&loads(&[("local", 0.3), ("studio", 0.3)])).0, "local");
        assert_eq!(least_loaded(&loads(&[("local", 0.0)])).0, "local");
    }

    #[test]
    #[cfg(windows)]
    fn a_busy_windows_computer_reports_a_load_above_zero() {
        let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let spinning = done.clone();
        let spinner = std::thread::spawn(move || while !spinning.load(std::sync::atomic::Ordering::Relaxed) {});
        let busy = load();
        done.store(true, std::sync::atomic::Ordering::Relaxed);
        spinner.join().unwrap();
        assert!(busy > 0.0 && busy <= 1.0, "{busy}");
    }

    #[test]
    fn a_listing_says_the_load_and_whether_the_asked_directory_is_here() {
        let home = std::env::temp_dir().join(format!("agent-tailnet-load-{}", std::process::id()));
        let list = |cwd: Value| match answer(&home, "laptop", &json!({"protocol": PROTOCOL, "list": true, "cwd": cwd})) {
            Ok(Answer::Reply(reply)) => reply,
            _ => panic!("no listing"),
        };
        let here = list(json!(std::env::temp_dir()));
        assert!(here["load"].as_f64().is_some_and(|load| load >= 0.0), "{here}");
        assert_eq!(here["has_cwd"], true);
        assert_eq!(list(json!("/no/such/agent/dir"))["has_cwd"], false);
        assert_eq!(list(json!("relative"))["has_cwd"], false);
        assert!(list(Value::Null).get("has_cwd").is_none());
    }

    #[test]
    #[cfg(unix)]
    fn a_message_a_stop_and_a_session_start_from_another_computer_name_their_sender_by_that_computer() {
        let home = std::env::temp_dir().join(format!("agent-tailnet-message-{}", std::process::id()));
        let follow_ups = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let inbox = peers::open(&home, &follow_ups, &std::sync::Arc::default()).unwrap();
        // peers::list skips this process, so the inbox poses as the parent process, which is alive.
        let parent = std::os::unix::process::parent_id();
        let dir = peers::dir(&home);
        std::fs::rename(inbox.socket(), dir.join(format!("{parent}.sock"))).unwrap();
        std::fs::write(dir.join(format!("{parent}.json")), json!({"pid": parent, "session": "abc123", "first_session": "fff999", "title": "api", "cwd": "/repo", "busy": false}).to_string()).unwrap();
        let ask = |message: Value| answer(&home, "laptop", &json!({"protocol": PROTOCOL, "message": message}));
        let Ok(Answer::Reply(sent)) = ask(json!({"to": "abc", "from": "def456", "from_cwd": "/src", "text": "hi"})) else { panic!("the message was not sent") };
        assert_eq!(sent["sent"], "Sent to session abc123 in /repo.");
        let text = follow_ups.lock().unwrap()[0].text.clone();
        assert!(text.starts_with("Message from another agent session laptop:def456 in /src, not from the user.") && text.ends_with("hi"), "{text}");
        // After /clear a session has a new id, and the sessions it started still report to the one it began with.
        assert!(ask(json!({"to": "fff999", "from": "def456", "text": "report"})).is_ok());
        assert_eq!(ask(json!({"to": "zzz", "text": "hi"})).err(), Some("No session zzz runs here.".into()));
        assert_eq!(ask(json!({"to": "abc", "text": ""})).err(), Some("The message is empty.".into()));

        // The same session, as one that session def456 on laptop started: only that session stops it.
        let card = json!({"pid": parent, "session": "abc123", "title": "api", "cwd": "/repo", "busy": false, "started_by": "laptop:def456"});
        std::fs::write(dir.join(format!("{parent}.json")), card.to_string()).unwrap();
        std::fs::create_dir_all(home.join(".agents/serve")).unwrap();
        std::fs::write(serve::socket(&home, parent), "").unwrap();
        let stop = |device: &str, by: &str| answer(&home, device, &json!({"protocol": PROTOCOL, "stop": {"session": "abc", "by": by}})).err().unwrap();
        assert_eq!(stop("laptop", ""), "The stop names no starting session.");
        let owner_stop = answer(&home, "desktop", &json!({"protocol": PROTOCOL, "stop": {"session": "abc"}})).err().unwrap();
        assert!(owner_stop.starts_with("Cannot reach session server"), "without a starter any of the owner's devices stops it: {owner_stop}");
        for (device, by) in [("laptop", "other"), ("desktop", "def456")] {
            assert_eq!(stop(device, by), "Session abc123 was not started by this session, so TaskStop leaves it alone.", "{device}:{by}");
        }
        // Its orchestrator gets as far as the socket, which here is a plain file, so nothing is signalled.
        assert!(stop("laptop", "def456").starts_with("Cannot reach session server"), "{}", stop("laptop", "def456"));

        let session = |cwd: &Path, prompt: &str| {
            let session = json!({"cwd": cwd, "title": "t", "model": "m", "thinking": "high", "by": "def456", "prompt": prompt});
            answer(&home, "laptop", &json!({"protocol": PROTOCOL, "session": session})).err().unwrap()
        };
        assert!(session(&home.join("missing"), "fix it").ends_with("is not a directory on this computer."));
        assert!(session(&home, "!rm -rf ~").starts_with("The prompt cannot start"));
        assert_eq!(too_old("studio", UNKNOWN_REQUEST.into(), "x"), "studio runs an agent too old for x; run `agent update` there.");
        assert!(start_failure("studio", "studio did not answer: timed out".into()).ends_with("look for it in ListAgents before you start it again."));
        assert!(start_failure("studio", format!("studio {NO_ANSWER}: it closed the connection")).ends_with("before you start it again."));
        assert_eq!(start_failure("studio", "No room.".into()), "No room.");
        assert_eq!(start_failure("studio", "The prompt did not answer: no.".into()), "The prompt did not answer: no.");
        drop(inbox);
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_listed_starter_is_an_id_or_an_id_on_a_named_computer() {
        for (given, wanted) in [
            ("def456", Some((None, "def456"))),
            ("laptop:def-456", Some((Some("laptop"), "def-456"))),
            ("fd7a::1:def456", Some((Some("fd7a::1"), "def456"))),
            ("", None),
            (":def456", None),
            ("laptop:", None),
            ("../laptop:def456", None),
        ] {
            assert_eq!(starter(given), wanted, "{given}");
        }
    }

    #[test]
    fn a_reattach_reaches_the_session_server_it_names_while_it_runs() {
        let home = std::env::temp_dir().join(format!("agent-reattach-{}", std::process::id()));
        let socket = serve::socket(&home, 4242);
        std::fs::create_dir_all(socket.parent().unwrap()).unwrap();
        let _server = crate::local_socket::bind(&socket).unwrap();
        assert!(matches!(answer(&home, "laptop", &json!({"protocol": PROTOCOL, "reattach": 4242})), Ok(Answer::Session(_))));
        let reloading = serve::socket(&home, std::process::id());
        let listener = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(200));
            crate::local_socket::bind(&reloading).unwrap()
        });
        assert!(matches!(answer(&home, "laptop", &json!({"protocol": PROTOCOL, "reattach": std::process::id()})), Ok(Answer::Session(_))));
        let _reloaded = listener.join().unwrap();
        let ended = |server: u64| answer(&home, "laptop", &json!({"protocol": PROTOCOL, "reattach": server})).err();
        assert_eq!(ended(999_999_999), Some("The session ended: its server 999999999 no longer runs.".into()));
        assert_eq!(ended(1 << 40), Some(format!("The session ended: its server {} no longer runs.", 1u64 << 40)));
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn only_an_untagged_device_of_the_owner_is_admitted() {
        let whois = |id: u64, tags: Value| json!({"Node": {"Tags": tags}, "UserProfile": {"ID": id, "LoginName": "eve@example.com"}});
        assert_eq!(owned_by(&whois(7, Value::Null), 7), Ok(()));
        assert_eq!(owned_by(&whois(8, Value::Null), 7), Err("logged in as eve@example.com".into()));
        assert_eq!(owned_by(&whois(7, json!(["tag:server"])), 7), Err("a tagged device".into()));
        assert!(owned_by(&json!({}), 7).is_err());
    }

    #[test]
    fn a_tagged_computer_serves_pages_on_localhost_instead() {
        let status = |tags: Value| json!({"Self": {"UserID": 7, "Tags": tags, "TailscaleIPs": ["100.64.0.1", "fd7a::1"]}});
        assert_eq!(address_of(&status(Value::Null)), Ok(("100.64.0.1".parse().unwrap(), 7)));
        assert_eq!(address_of(&status(json!(["tag:server"]))), Err("This computer is a tagged Tailscale device.".into()));
    }

    #[test]
    fn an_incompatible_pair_names_the_side_to_update_and_the_version() {
        let newer = refusal("studio", &json!({"error": "x", "protocol": PROTOCOL + 1, "version": "9.0.0"})).unwrap();
        assert!(newer.contains("Update this computer to v9.0.0 with `agent update`"), "{newer}");
        let older = refusal("studio", &json!({"error": "x", "protocol": PROTOCOL - 1, "version": "0.0.1"})).unwrap();
        assert!(older.contains(&format!("Update studio to v{VERSION}: run `agent update` there")), "{older}");
        assert_eq!(refusal("studio", &json!({"error": "No session x runs here.", "protocol": PROTOCOL})), Some("No session x runs here.".into()));
        assert_eq!(refusal("studio", &json!({"ok": true, "protocol": PROTOCOL})), None);
    }

    #[test]
    fn environments_put_local_first_once_and_check_refuses_others() {
        let home = std::env::temp_dir().join(format!("agent-tailnet-names-{}", std::process::id()));
        let mut settings = crate::settings::load(&home).unwrap();
        settings.environments = vec!["studio".into(), LOCAL.into(), "studio".into()];
        let names = environments(&settings);
        assert_eq!(names[..2], ["local", "studio"]);
        assert_eq!(names.iter().filter(|name| *name == "studio").count(), 1);
        assert_eq!(check(&settings, "studio"), Ok(()));
        assert!(check(&settings, "no-such-agent-computer").unwrap_err().contains("local, studio"));
    }

    #[test]
    fn only_online_untagged_desktops_of_this_login_are_discovered() {
        let peer = |dns: &str, os: &str, user: u64, online: bool, tags: Value| json!({"DNSName": dns, "OS": os, "UserID": user, "Online": online, "Tags": tags});
        let status = json!({"BackendState": "Running", "Self": {"UserID": 7}, "Peer": {
            "k1": peer("studio.tail1.ts.net.", "macOS", 7, true, Value::Null),
            "k2": peer("box.tail1.ts.net.", "linux", 7, true, json!([])),
            "k3": peer("server.tail1.ts.net.", "linux", 7, true, json!(["tag:server"])),
            "k4": peer("eves-mac.tail1.ts.net.", "macOS", 8, true, Value::Null),
            "k5": peer("asleep.tail1.ts.net.", "macOS", 7, false, Value::Null),
            "k6": peer("phone.tail1.ts.net.", "iOS", 7, true, Value::Null),
            "k7": peer("pc.tail1.ts.net.", "windows", 7, true, Value::Null),
        }});
        assert_eq!(discovered(&status), ["box", "pc", "studio"]);
        let mut stopped = status.clone();
        stopped["BackendState"] = json!("Stopped");
        assert!(discovered(&stopped).is_empty());
        assert!(discovered(&json!({})).is_empty());
    }

    #[test]
    fn a_remote_subagent_ends_the_connection_when_it_exits_and_stops_when_the_parent_closes_it() {
        let relayed = |script: &str| {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let parent = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
            let host = listener.accept().unwrap().0;
            let child = crate::process::command("sh").args(["-c", script]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
            let (relay_ended, ended) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                relay_subagent(BufReader::new(host.try_clone().unwrap()), host, child);
                relay_ended.send(()).unwrap();
            });
            writeln!(&parent, "task").unwrap();
            // A child that never answers then fails the test instead of hanging the suite.
            parent.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            let mut lines = BufReader::new(parent.try_clone().unwrap()).lines();
            assert_eq!(lines.next().unwrap().unwrap(), "got task");
            (lines, parent, ended)
        };
        let (mut lines, _parent, ended) = relayed("read task; echo \"got $task\"");
        assert!(lines.next().is_none());
        ended.recv_timeout(Duration::from_secs(10)).unwrap();
        let (_, parent, ended) = relayed("read task; echo \"got $task\"; sleep 60");
        parent.shutdown(Shutdown::Both).unwrap();
        ended.recv_timeout(Duration::from_secs(10)).expect("closing the connection stops the child");
    }

    /// The listener's side of a connection, over loopback with the Tailscale check left out.
    fn serve_one(home: &Path) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let home = home.to_path_buf();
        std::thread::spawn(move || handle(listener.accept().unwrap().0, &home, "laptop"));
        port
    }

    #[test]
    #[cfg(unix)]
    fn a_host_launches_and_stops_sessions_and_runs_a_private_subagent() {
        use crate::agent::edit_hooks::shell_quote;
        use std::fs;
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};

        // Cargo supplies CARGO_BIN_EXE_agent only to integration tests. Run our parsed CLI here in a
        // fresh process on the fixture home. The executable override exists only in the listener thread.
        if let Some(path) = std::env::var_os("AGENT_TEST_TAILNET_ARGS") {
            crate::initialize_runtime();
            let args = fs::read_to_string(path).unwrap().split_terminator('\0').map(String::from).collect();
            let options = crate::parse_args(args).unwrap();
            assert_eq!(std::env::var(serve::USER_DEVICE).unwrap(), "laptop");
            if options.serve {
                serve::redirect_output(&crate::home().unwrap()).unwrap();
            }
            crate::run(options).unwrap();
            return;
        }

        struct Host(PathBuf);
        impl Drop for Host {
            fn drop(&mut self) {
                for peer in serve::live(&self.0) {
                    let _ = serve::stop(&self.0, peer.pid);
                }
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let dir = PathBuf::from(format!("/tmp/agent-net-{}-{}", std::process::id(), crate::process::now_ms()));
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let host = Host(crate::process::canonicalize(&dir).unwrap());
        let home = &host.0;
        let project = home.join("project");
        fs::create_dir_all(project.join(".git")).unwrap();
        fs::create_dir_all(home.join(".agents")).unwrap();
        let settings = json!({"custom_providers":[{"name":"fixture","base_url":"http://127.0.0.1:1/v1","models":[{"id":"steady"}]}]});
        fs::write(home.join(".agents/settings.json"), settings.to_string()).unwrap();
        let exe = home.join("agent");
        let wrapper = format!(
            r#"#!/bin/sh
set -eu
home={}
file="$home/args-$$"
printf '%s\0' "$@" > "$file"
exec /usr/bin/env -i HOME="$home" PATH="$home:/usr/bin:/bin" SHELL=/bin/sh AGENT_USER_DEVICE="$AGENT_USER_DEVICE" AGENT_TEST_TAILNET_ARGS="$file" OLLAMA_BASE_URL=http://127.0.0.1:1/v1 {} --exact tailnet::tests::a_host_launches_and_stops_sessions_and_runs_a_private_subagent --nocapture
"#,
            shell_quote(home.to_str().unwrap()),
            shell_quote(std::env::current_exe().unwrap().to_str().unwrap())
        );
        for (file, contents) in [(&exe, wrapper.as_str()), (&home.join("tailscale"), "#!/bin/sh\nexit 1\n")] {
            fs::write(file, contents).unwrap();
            fs::set_permissions(file, fs::Permissions::from_mode(0o700)).unwrap();
        }
        let ask = |request: Value| {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
            let server = listener.accept().unwrap().0;
            let (home, exe) = (home.clone(), exe.clone());
            std::thread::spawn(move || {
                serve::TEST_AGENT.with(|path| path.set(exe).unwrap());
                handle(server, &home, "laptop");
            });
            exchange(client, "studio", request, Duration::from_secs(15)).unwrap()
        };
        let args = |pid| fs::read_to_string(home.join(format!("args-{pid}"))).unwrap().split_terminator('\0').map(String::from).collect::<Vec<_>>();
        // Discover the destination of a confirmed /clear through the same query used by a remote tab.
        // Recreate a pre-window cache which had marked both zero-turn files as abandoned.
        let dir = home.join(".agents/sessions");
        let fresh = Session::start(&dir, true, &project, "fixture/steady").unwrap();
        fresh.append(&json!({"type":"config","window_target":true})).unwrap();
        let id = fresh.id.clone();
        drop(fresh);
        drop(Session::start(&dir, true, &project, "fixture/steady").unwrap());
        assert!(Session::list(&dir).is_empty());
        let index = dir.join("index.json");
        let mut stale: Value = serde_json::from_slice(&fs::read(&index).unwrap()).unwrap();
        stale["version"] = json!(5);
        stale["sessions"][&id]["summary"] = Value::Null;
        fs::write(&index, stale.to_string()).unwrap();
        let window = ask(json!({"saved":true,"include_running":true})).2;
        assert_eq!(window["saved"].as_array().unwrap().len(), 1);
        assert_eq!(window["saved"][0]["session"], id);
        assert_eq!(window["saved"][0]["turns"], 0);
        assert_eq!(window["saved"][0]["cwd"], project.to_str().unwrap());
        assert_eq!(ask(json!({"saved":true})).2["saved"], json!([]));
        assert!(Session::info(&dir.join(format!("{id}.jsonl"))).is_none());
        assert!(Session::list(&dir).is_empty());
        let absent = home.join("absent");
        for cwd in [&project, &absent] {
            let (mut reader, mut writer, reply) = ask(json!({"start":{"cwd":cwd,"args":["--model","fixture/steady","--ask","--no-session"]}}));
            assert_eq!(reply["ok"], true, "{reply}");
            writeln!(writer, "{}", json!({"protocol":PROTOCOL,"version":VERSION,"capabilities":["events","session_controls"]})).unwrap();
            let deadline = std::time::Instant::now() + LIST_TIMEOUT;
            let mut receive = || {
                assert!(std::time::Instant::now() < deadline, "no model snapshot");
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                serde_json::from_str::<Value>(&line).unwrap()
            };
            let pid = receive()["server"].as_u64().unwrap() as u32;
            let session = receive();
            assert_eq!(session["private"], true, "{session}");
            loop {
                let line = receive();
                if let Some(options) = line["update"]["configOptions"].as_array()
                    && let Some(model) = options.iter().find(|row| row["id"] == "model")
                {
                    assert_eq!(model["currentValue"], "fixture/steady");
                    assert!(options.iter().any(|row| row["id"] == "mode" && row["currentValue"] == "ask"));
                    break;
                }
            }
            let peer = serve::find(home, session["session"].as_str().unwrap()).unwrap().unwrap();
            assert_eq!(peer.pid, pid);
            assert_eq!(peer.cwd, if cwd == &absent { home } else { &project }.display().to_string());
            assert_eq!(args(pid).iter().any(|arg| arg == "--missing-cwd"), cwd == &absent);
            if cwd == &absent {
                assert_eq!(args(pid).last().unwrap(), absent.to_str().unwrap());
            }
            assert_eq!(&args(pid)[..5], ["serve", "--model", "fixture/steady", "--ask", "--no-session"]);
            let wrong = json!({"session":peer.session,"pid":pid+1});
            assert!(ask(json!({"stop_session":wrong})).2["error"].is_string());
            assert_eq!(serve::find(home, &peer.session).unwrap().unwrap().pid, pid);
            let selected = json!({"session":peer.session,"pid":pid});
            let reply = ask(json!({"stop_session":selected})).2;
            assert_eq!(reply["stopped"], selected, "{reply}");
        }
        for (kind, mode, flag) in
            [("session", "auto", "--auto"), ("private_session", "auto", "--auto"), ("delegated_session", "ask", "--ask"), ("private_delegated_session", "accept edits", "--accept-edits")]
        {
            let request = json!({kind:{"mode":mode,"cwd":project,"title":"Project report","prompt":"Describe this project.","thinking":"off","model":"fixture/steady","by":"origin","delegated":kind == "private_session"}});
            let reply = ask(request).2;
            assert_eq!(reply["ok"], true, "{reply}");
            let id = reply["session"].as_str().unwrap();
            let peer = serve::find(home, id).unwrap().unwrap();
            assert_eq!(peer.started_by, "laptop:origin");
            assert_eq!(peer.private, kind.starts_with("private_"));
            assert_eq!(args(peer.pid).iter().any(|arg| arg == "--no-session"), peer.private);
            assert!(args(peer.pid).iter().any(|arg| arg == flag));
            // A narrower mode comes only from delegate_task, also from a sender that does not say so.
            assert_eq!(args(peer.pid).iter().any(|arg| arg == "--delegated"), kind != "session");
            assert_eq!(home.join(format!(".agents/sessions/{id}.jsonl")).exists(), !peer.private);
            assert!(ask(json!({"stop":{"session":id,"by":"other"}})).2["error"].is_string());
            let stopped = ask(json!({"stop":{"session":id,"by":"origin"}})).2;
            assert_eq!(stopped["ok"], true, "{stopped}");
        }
        let (reader, mut writer, reply) = ask(json!({"subagent":{"cwd":project,"args":["--headless","--parent","origin","--model","fixture/steady","--script","--no-session"]}}));
        assert_eq!(reply["ok"], true, "{reply}");
        writeln!(writer, "{}", json!("return 'script result';")).unwrap();
        let output = reader.lines().map(Result::unwrap).collect::<Vec<_>>();
        assert!(output.iter().any(|line| line.contains("script result") && line.contains("done")), "{output:?}");
    }

    #[test]
    fn interrupted_handoffs_do_not_publish_and_receipts_belong_only_to_the_sending_device() {
        let home = std::env::temp_dir().join(format!("agent-test-ade-handoff-{}", crate::api::oauth::random_hex(6)));
        std::fs::create_dir_all(&home).unwrap();
        let ask = |value| exchange(connect("127.0.0.1", serve_one(&home)).unwrap(), "studio", value, Duration::from_secs(8)).unwrap();
        let id = "face8888";
        let session = home.join(format!(".agents/sessions/{id}.jsonl"));
        let cwd = home.join(".agents/app/scratch").join(id);
        let request = json!({"session":id,"scratch":true,"ticket":crate::api::oauth::random_hex(16),"maxMode":"ask"});
        let (_, _, offer) = ask(json!({"handoff":request}));
        let target = &offer["target"];
        assert_eq!(target["session"], id);
        assert_eq!(target["cwd"], json!(cwd));
        assert_eq!(target["maxMode"], "ask");
        let header = json!({"type":"session","id":id,"cwd":cwd,"model":"fixture"});
        let row = json!({"type":"message","message":{"role":"user","content":[{"type":"text","text":"Earlier conversation"}]}});
        let journal = format!("{header}\n{row}\n");
        let mut data = vec![1, 5, 0, 0, 0, 5, 0, 0, 0];
        data.extend_from_slice(b"noteshello");
        let upload = json!({"handoff_in":{"request":request,"target":target,"add":false,"journal":journal.len(),"bytes":data.len()}});
        for field in ["bytes", "journal"] {
            let mut large = upload.clone();
            large["handoff_in"][field] = json!(50 * 1024 * 1024);
            assert!(ask(large).2["error"].as_str().unwrap().contains("50 MiB"));
            assert!(!cwd.exists() && !session.exists());
        }
        for hidden in [
            json!({"type":"config","mode":"full access","model":"fixture","effort":"high"}),
            json!({"type":"extra_dirs","dirs":["/elsewhere"]}),
            json!({"type":"message","message":{"role":"user","content":[{"type":"tool_result","content":"hidden"}]}}),
            json!({"type":"message","message":{"role":"user","content":[{"type":"text","text":"api_key=keep-private"}]}}),
        ] {
            let invalid = format!("{journal}{hidden}\n");
            let mut denied = upload.clone();
            denied["handoff_in"]["journal"] = json!(invalid.len());
            let (mut reader, mut writer, ready) = ask(denied);
            assert_eq!(ready["ready"], true, "{ready}");
            writer.write_all(invalid.as_bytes()).unwrap();
            writer.write_all(&data).unwrap();
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert!(serde_json::from_str::<Value>(&line).unwrap()["error"].is_string());
            assert!(!line.contains("keep-private"));
            assert!(!cwd.exists() && !session.exists());
        }
        let check = json!({"handoff_receipt":request});
        let (mut reader, mut writer, ready) = ask(upload.clone());
        assert_eq!(ready["ready"], true, "{ready}");
        writer.write_all(journal.as_bytes()).unwrap();
        writer.write_all(&data[..3]).unwrap();
        assert!(ask(check.clone()).2["error"].is_string(), "an in-flight transfer cannot be reported as absent");
        writer.shutdown(Shutdown::Write).unwrap();
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert!(line.contains("connection closed"));
        assert!(!cwd.exists() && !session.exists());
        assert_eq!(ask(check.clone()).2["received"], false);
        // A receipt that appears after the reservation belongs to someone else.
        // Never replace it, even when its journal has not appeared yet.
        let (mut reader, mut writer, ready) = ask(upload.clone());
        assert_eq!(ready["ready"], true, "{ready}");
        let marker = session.with_extension("move");
        std::fs::write(&marker, b"existing status").unwrap();
        writer.write_all(journal.as_bytes()).unwrap();
        writer.write_all(&data).unwrap();
        line.clear();
        reader.read_line(&mut line).unwrap();
        assert!(serde_json::from_str::<Value>(&line).unwrap()["error"].is_string());
        assert_eq!(std::fs::read(&marker).unwrap(), b"existing status");
        assert!(!cwd.exists() && !session.exists());
        std::fs::remove_file(marker).unwrap();
        let (mut reader, mut writer, ready) = ask(upload.clone());
        assert_eq!(ready["ready"], true, "{ready}");
        writer.write_all(journal.as_bytes()).unwrap();
        writer.write_all(&data).unwrap();
        line.clear();
        reader.read_line(&mut line).unwrap();
        let result = serde_json::from_str::<Value>(&line).unwrap();
        assert_eq!(result["received"], true, "{line}");
        assert_eq!(&result["target"], target);
        assert_eq!(std::fs::read_to_string(&session).unwrap(), journal);
        assert_eq!(std::fs::read_to_string(cwd.join("notes")).unwrap(), "hello");
        assert_eq!(ask(check.clone()).2["target"], *target);
        assert!(crate::move_thread::receipt(&home, "another-device", &request).is_err());
        let mut wrong = check;
        wrong["handoff_receipt"]["ticket"] = json!(crate::api::oauth::random_hex(16));
        assert!(ask(wrong).2["error"].is_string());
        assert!(ask(upload).2["error"].is_string());
        let listed = window_sessions(&home, LOCAL).unwrap();
        assert_eq!(listed[0]["maxMode"], "ask");
        assert!(!listed.to_string().contains("ticket"));
        crate::agent::Session::delete(session.parent().unwrap(), session.file_stem().unwrap().to_str().unwrap()).unwrap();
        assert!(!session.exists());
        assert_eq!(ask(json!({"handoff_receipt":request})).2["received"], true, "a deleted thread did arrive");
        assert!(crate::move_thread::receipt(&home, "another-device", &request).is_err());
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_saved_listing_contains_metadata_and_no_transcript() {
        let home = std::env::temp_dir().join(format!("agent-net-saved-{}", std::process::id()));
        let dir = home.join(".agents/sessions");
        std::fs::create_dir_all(&dir).unwrap();
        let entries = [
            json!({"type":"session","id":"previous","cwd":home}),
            json!({"type":"message","message":{"role":"user","content":[{"type":"text","text":"First line\nHidden details"}]}}),
            json!({"type":"message","message":{"role":"assistant","content":[{"type":"text","text":"Private answer"}]}}),
            json!({"type":"session_info","name":"Earlier work"}),
        ];
        let journal = entries.iter().map(|row| format!("{row}\n")).collect::<String>();
        std::fs::write(dir.join("previous.jsonl"), journal).unwrap();
        let (_, _, reply) = exchange(connect("127.0.0.1", serve_one(&home)).unwrap(), "studio", json!({"saved":true}), LIST_TIMEOUT).unwrap();
        let row = &reply["saved"][0];
        assert_eq!(row["session"], "previous");
        assert_eq!(row["cwd"], json!(home));
        assert_eq!(row["name"], "Earlier work");
        assert_eq!(row["title"], "First line");
        let git = home.join(".git");
        std::fs::create_dir_all(&git).unwrap();
        std::fs::write(git.join("config"), "[remote \"origin\"]\nurl = https://user:pass@example.org/Team/Repo.git").unwrap();
        let listing = saved_sessions(&home, 200, true, true);
        assert_eq!(listing[0]["repository"], json!({"key":"example.org/team/repo","relative":""}));
        assert!(!listing[0].to_string().contains("pass@"));
        assert!(saved_sessions(&home, 200, false, false)[0].get("repository").is_none());
        assert!(row["modified"].is_u64() && !reply.to_string().contains("Private answer") && !reply.to_string().contains("Hidden details"));
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn receiving_a_thread_never_replaces_a_saved_session_or_follows_a_link() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let id = format!("adeMove{}", std::process::id());
        let home = std::env::temp_dir().join(format!("agent-test-{}", id));
        let sessions = home.join(".agents/sessions");
        let saved = sessions.join(format!("{id}.jsonl"));
        let pack = PathBuf::from(format!("/tmp/agent-move-{id}-{}", crate::process::now_ms()));
        std::fs::create_dir_all(&sessions).unwrap();
        let ask = |request| exchange(connect("127.0.0.1", serve_one(&home)).unwrap(), "laptop", request, LIST_TIMEOUT).unwrap().2;
        let send = |header_id: &str, checkout: bool| {
            std::fs::create_dir(&pack).unwrap();
            let header = json!({"type":"session","id":header_id,"cwd":home,"model":"fixture"});
            let row = json!({"type":"message","message":{"role":"user","content":[{"type":"text","text":"Resume me\nprivate"}]}});
            std::fs::write(pack.join("session.jsonl"), format!("{header}\n{row}\n")).unwrap();
            let reply = ask(json!({"move_in":{"pack":pack,"cwd":home,"session":id,"checkout":checkout}}));
            assert!(!pack.exists(), "staging data left behind");
            reply
        };
        assert_eq!(send(&id, false)["ok"], true);
        assert_eq!(std::fs::metadata(&saved).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(ask(json!({"rename":{"session":id,"name":"After the move"}}))["ok"], true);
        let row = &ask(json!({"saved":true}))["saved"][0];
        assert_eq!(row["title"], "Resume me");
        assert_eq!(row["name"], "After the move");
        assert!(!row.to_string().contains("private"));
        let original = std::fs::read(&saved).unwrap();
        for checkout in [false, true] {
            let reply = send(&id, checkout);
            assert!(reply["error"].as_str().is_some_and(|s| s.contains("already here")), "must refuse before git: {reply}");
            assert_eq!(std::fs::read(&saved).unwrap(), original);
        }
        std::fs::remove_file(&saved).unwrap();
        assert!(send("different", false)["error"].is_string());
        assert!(!saved.exists());
        let other = home.join("keep");
        std::fs::write(&other, "unchanged").unwrap();
        symlink(&other, &saved).unwrap();
        assert!(send(&id, false)["error"].is_string());
        assert_eq!(std::fs::read_to_string(other).unwrap(), "unchanged");
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn attach_by_prefix_and_reattach_by_pid_relay_the_same_running_session() {
        let home = std::env::temp_dir().join(format!("agent-net-{}", std::process::id()));
        // The parent is alive and peers::list skips our own pid. Only the test's private socket is used.
        let pid = std::os::unix::process::parent_id();
        let socket = serve::socket(&home, pid);
        std::fs::create_dir_all(socket.parent().unwrap()).unwrap();
        std::fs::create_dir_all(peers::dir(&home)).unwrap();
        let listener = crate::local_socket::bind(&socket).unwrap();
        let card = json!({"session":"abc123","title":"Shared project","cwd":home,"busy":true});
        std::fs::write(peers::dir(&home).join(format!("{pid}.json")), card.to_string()).unwrap();
        let ask = |request: Value| exchange(connect("127.0.0.1", serve_one(&home)).unwrap(), "studio", request, LIST_TIMEOUT).unwrap();
        let (_, _, listed) = ask(json!({"list":true,"cwd":home}));
        assert_eq!(listed["has_cwd"], true);
        assert_eq!(listed["sessions"][0]["session"], "abc123");
        assert_eq!(listed["sessions"][0]["busy"], true);
        for request in [json!({"attach":"abc"}), json!({"reattach":pid})] {
            let (mut reader, mut writer, reply) = ask(request);
            assert_eq!(reply["ok"], true, "{reply}");
            assert_eq!(reader.get_ref().read_timeout().unwrap(), Some(Duration::from_secs(15)));
            let mut agent = listener.incoming().next().unwrap().unwrap();
            agent.set_read_timeout(Some(LIST_TIMEOUT)).unwrap();
            let hello = json!({"protocol":PROTOCOL,"capabilities":["events","session_controls","plugin_status","local_shell","workspace_paths","plugin_status","local_shell","client_tools"],"mcp_servers":[{"name":"x","command":"/bin/sh"}]});
            writeln!(writer, "{hello}").unwrap();
            writeln!(writer, "next").unwrap();
            let mut line = String::new();
            let mut input = BufReader::new(&agent);
            input.read_line(&mut line).unwrap();
            assert_eq!(serde_json::from_str::<Value>(&line).unwrap(), json!({"protocol":PROTOCOL,"capabilities":["events","session_controls","workspace_paths"]}));
            line.clear();
            input.read_line(&mut line).unwrap();
            assert_eq!(line, "next\n");
            writeln!(agent, "reply").unwrap();
            line.clear();
            reader.read_line(&mut line).unwrap();
            assert_eq!(line, "reply\n");
        }
        drop(listener);
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn only_a_terminals_send_buffer_is_kept_small() {
        use std::os::fd::AsRawFd;
        let relayed = |hello: Value| {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
            let peer = listener.accept().unwrap().0;
            let (session, mut server) = crate::local_socket::Stream::pair().unwrap();
            let kept = peer.try_clone().unwrap();
            let send_buffer = || {
                let (mut size, mut length) = (0, std::mem::size_of::<libc::c_int>() as libc::socklen_t);
                // SAFETY: getsockopt writes at most `length` bytes, a c_int, to `size`.
                assert_eq!(unsafe { libc::getsockopt(kept.as_raw_fd(), SOL_SOCKET, SO_SNDBUF, (&raw mut size).cast(), &raw mut length) }, 0);
                size
            };
            let before: libc::c_int = send_buffer();
            let relaying = std::thread::spawn(move || relay(BufReader::new(peer.try_clone().unwrap()), peer, session));
            writeln!(client, "{hello}").unwrap();
            BufReader::new(&server).read_line(&mut String::new()).unwrap();
            let after = send_buffer();
            // More than either buffer holds still arrives whole.
            let sending = std::thread::spawn(move || server.write_all(&vec![b'x'; 3_000_000]).and_then(|()| server.shutdown(Shutdown::Both)).unwrap());
            assert_eq!(client.read_to_end(&mut Vec::new()).unwrap(), 3_000_000);
            sending.join().unwrap();
            relaying.join().unwrap();
            (before, after)
        };
        // Linux doubles what it is asked for.
        let capped = if cfg!(target_os = "linux") { 2 * TERMINAL_SEND_BUFFER } else { TERMINAL_SEND_BUFFER };
        assert_eq!(relayed(json!({"protocol": PROTOCOL, "size": [80, 24]})).1, capped);
        let (before, after) = relayed(json!({"protocol": PROTOCOL, "capabilities": ["events"]}));
        assert_eq!(before, after);
    }

    #[test]
    fn a_listener_lists_sessions_and_refuses_another_protocol_by_version() {
        let home = std::env::temp_dir().join(format!("agent-tailnet-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let ask = |body: Value| exchange(connect("127.0.0.1", serve_one(&home)).unwrap(), "studio", body, LIST_TIMEOUT);
        let (_, _, reply) = ask(json!({"list": true})).unwrap();
        assert_eq!(reply["sessions"], json!([]));
        let (_, _, reply) = ask(json!({"attach": "abc"})).unwrap();
        assert_eq!(refusal("studio", &reply), Some("No session abc runs here.".into()));
        let (_, _, reply) = ask(json!({"subagent": {"cwd": "/", "args": ["plugin", "list"]}})).unwrap();
        assert_eq!(refusal("studio", &reply), Some("A remote subagent's arguments start with --headless.".into()));
        let stream = connect("127.0.0.1", serve_one(&home)).unwrap();
        writeln!(&stream, "{}", json!({"protocol": PROTOCOL - 1, "version": "0.0.1", "list": true})).unwrap();
        let reply: Value = serde_json::from_str(&BufReader::new(stream).lines().next().unwrap().unwrap()).unwrap();
        assert_eq!((reply["protocol"].as_u64(), reply["version"].as_str()), (Some(PROTOCOL), Some(VERSION)));
        assert!(reply["error"].as_str().unwrap().contains("v0.0.1"));
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn an_environment_that_does_not_answer_keeps_the_sessions_it_last_listed() {
        let home = std::env::temp_dir().join(format!("agent-tailnet-cache-{}", std::process::id()));
        std::fs::create_dir_all(home.join(".agents")).unwrap();
        let mut settings = crate::settings::load(&home).unwrap();
        settings.environments = vec!["127.0.0.1".into()];
        // Port 1 on loopback refuses at once, like a computer that is up but not serving.
        settings.tailnet_port = 1;
        std::fs::write(home.join(".agents/environments.json"), json!({"127.0.0.1": [{"session": "abc", "title": "t", "cwd": "/p", "busy": true}]}).to_string()).unwrap();
        let (listed, failures) = listing_of(&home, &settings, &settings.environments);
        assert_eq!(
            listed,
            [Listed {
                environment: "127.0.0.1".into(),
                session: "abc".into(),
                title: "t".into(),
                cwd: "/p".into(),
                busy: true,
                reachable: false,
                started_by: String::new(),
                shown: Default::default()
            }]
        );
        assert_eq!(failures.len(), 1);
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_rename_from_another_computer_names_only_a_saved_session_by_a_plain_id() {
        let home = std::env::temp_dir().join(format!("agent-tailnet-rename-{}", std::process::id()));
        let dir = home.join(".agents/sessions");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("ab-12.jsonl"), "").unwrap();
        assert!(rename_here(&home, &json!({"session": "../ab-12", "name": "x"})).is_err());
        assert!(rename_here(&home, &json!({"session": "missing", "name": "x"})).is_err(), "no file is created");
        assert!(!dir.join("missing.jsonl").exists());
        assert_eq!(rename_here(&home, &json!({"session": "ab-12", "name": "fix login"})), Ok(json!({"ok": true})));
        assert!(std::fs::read_to_string(dir.join("ab-12.jsonl")).unwrap().contains("fix login"));
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn esc_ends_the_wait_for_another_computer_and_not_its_work() {
        assert_eq!(unless_aborted(&AtomicBool::new(false), || 7), Some(7));
        let (finish, held) = mpsc::channel::<()>();
        let (sent, finished) = mpsc::channel();
        let waited = unless_aborted(&AtomicBool::new(true), move || {
            held.recv().unwrap();
            sent.send("stopped").unwrap();
        });
        assert_eq!(waited, None);
        finish.send(()).unwrap();
        assert_eq!(finished.recv().unwrap(), "stopped");
    }

    #[test]
    fn a_discovered_computer_that_does_not_answer_is_left_out_quietly() {
        let home = std::env::temp_dir().join(format!("agent-tailnet-quiet-{}", std::process::id()));
        std::fs::create_dir_all(home.join(".agents")).unwrap();
        let mut settings = crate::settings::load(&home).unwrap();
        settings.tailnet_port = 1;
        std::fs::write(home.join(".agents/environments.json"), json!({"127.0.0.1": [{"session": "abc", "title": "t", "cwd": "/p", "busy": true}]}).to_string()).unwrap();
        assert_eq!(listing_of(&home, &settings, &["127.0.0.1".into()]), (Vec::new(), Vec::new()));
        std::fs::remove_dir_all(&home).unwrap();
    }
}
