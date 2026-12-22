//! /reload starts the binary on disk as this session's server (`reload_server` in main.rs). The old server lists what
//! the new one takes over in a file: scheduled tasks, queued follow-ups, and the id the sessions it started report to.
//! On Unix the new server is an exec on the same pid, so children stay ours and it also takes over background
//! terminals and subagents with their pipes. Windows has no exec: the new server gets a pid of its own, and the old
//! one's job ends its children, so /reload refuses while they run.

use serde_json::{Value, json};
use std::path::Path;
use std::process::Command;
use std::sync::Mutex;
#[cfg(unix)]
use std::time::{Duration, Instant};

#[cfg(unix)]
use crate::agent::subagent;
use crate::agent::subagent::Runs;
use crate::agent::{Agent, FollowUp};
use crate::settings::Settings;
#[cfg(unix)]
use crate::tools::bg::Status;
use crate::tools::bg::Terminals;
use crate::tools::cron::{self, Crons};

/// The path of the file the server before /reload wrote.
pub const ENV: &str = "AGENT_HANDOVER";
/// Windows: the pid of the server before /reload, which holds the session file until it exits.
#[cfg(windows)]
pub const PREVIOUS_ENV: &str = "AGENT_RELOADED_FROM";

/// Ends every child but the running terminals and subagents, then writes the file `command` finds through `ENV`.
/// Runs last before the new server starts: a subagent event read after it is lost.
pub fn prepare(home: &Path, mut command: Command, terminals: &Mutex<Terminals>, subagents: &Mutex<Runs>, crons: &Mutex<Crons>, follow_ups: &Mutex<Vec<FollowUp>>, first_session: &str) -> Command {
    #[cfg(unix)]
    end_other_children(terminals, subagents);
    #[allow(unused_mut, reason = "only Unix hands over terminals and subagents")]
    let mut handed = json!({
        "crons": crons.lock().unwrap().hand_over(),
        "follow_ups": follow_ups.lock().unwrap().iter().map(|f| json!({"source": f.source, "text": f.text})).collect::<Vec<_>>(),
        "first_session": first_session,
    });
    #[cfg(unix)]
    {
        handed["terminals"] = terminals.lock().unwrap().hand_over();
        handed["subagents"] = subagent::hand_over(&subagents.lock().unwrap());
    }
    // Not the spill dir: on Windows this server has exited before the new one reads the file, and a listing in
    // between sweeps a dead pid's spill dir.
    let path = crate::serve::socket(home, std::process::id()).with_extension("handover");
    let written = crate::process::private_file()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&path)
        .map_err(|e| e.to_string())
        .and_then(|mut file| std::io::Write::write_all(&mut file, handed.to_string().as_bytes()).map_err(|e| e.to_string()));
    match written {
        Ok(()) => _ = command.env(ENV, &path),
        // The new server would not know them, and nothing would stop them.
        Err(_) => {
            terminals.lock().unwrap().kill_all();
            subagents.lock().unwrap().stop_all();
        }
    }
    command
}

#[cfg(unix)]
fn end_other_children(terminals: &Mutex<Terminals>, subagents: &Mutex<Runs>) {
    let mut keep: Vec<u32> = terminals.lock().unwrap().list.iter().filter(|t| t.status() == Status::Running).map(|t| t.pid).collect();
    keep.extend(subagent::pids_here(&subagents.lock().unwrap()));
    // MCP servers, plugins and language servers run in sessions of their own, so closed pipes alone may not end them.
    let ended = crate::process::hang_up_children_except(&keep);
    // The new server knows none of them, so a child left unreaped would stay a zombie for the rest of the session.
    let deadline = Instant::now() + Duration::from_millis(500);
    let mut left = ended;
    while !left.is_empty() && Instant::now() < deadline {
        // SAFETY: waitpid with a null status pointer only reaps; it returns the pid once that child is gone.
        left.retain(|&pid| unsafe { libc::waitpid(pid as i32, std::ptr::null_mut(), libc::WNOHANG) } == 0);
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Windows: the server before /reload holds the session file until it exits, and a locked one would resume as a copy.
#[cfg(windows)]
pub fn wait_for_previous_server() {
    let Some(pid) = std::env::var(PREVIOUS_ENV).ok().and_then(|pid| pid.parse().ok()) else { return };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while crate::process::alive(pid) && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// Whether /reload just started this process, which has not yet run `adopt`.
pub fn pending() -> bool {
    std::env::var_os(ENV).is_some_and(|path| Path::new(&path).exists())
}

/// Takes over what `prepare` listed; a server not started by /reload has no `ENV`.
pub fn adopt(agent: &mut Agent, #[cfg_attr(windows, allow(unused_variables))] settings: &Settings) -> Result<(), String> {
    let Some(path) = std::env::var_os(ENV) else { return Ok(()) };
    // A second /reload on Unix reuses the path, so a missing file means this process already took it over.
    let Ok(text) = std::fs::read_to_string(&path) else { return Ok(()) };
    let _ = std::fs::remove_file(&path);
    let handed: Value = serde_json::from_str(&text).map_err(|e| format!("Cannot read what /reload handed over: {e}"))?;
    #[cfg(unix)]
    {
        agent.terminals.lock().unwrap().adopt(&handed["terminals"], &agent.follow_ups);
        subagent::adopt(&agent.subagents, &handed["subagents"], settings, &agent.follow_ups);
    }
    cron::adopt(&agent.crons, &handed["crons"], &agent.follow_ups);
    let queued = handed["follow_ups"].as_array().into_iter().flatten();
    agent.follow_ups.lock().unwrap().extend(queued.map(|f| FollowUp { source: f["source"].as_str().unwrap_or_default().into(), text: f["text"].as_str().unwrap_or_default().into() }));
    if let Some(first_session) = handed["first_session"].as_str() {
        agent.first_session = first_session.into();
    }
    Ok(())
}
