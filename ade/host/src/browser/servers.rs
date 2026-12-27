//! Discovery is broader than permission to stop. A listening socket alone
//! cannot distinguish an agent's own control port from a development server.
use super::LocalServer;
use crate::diagnostics::process::{Probe, ProcessSignal};
use std::path::Path;

fn development_server(command: &str) -> bool {
    let mut args = command.split_whitespace();
    let name = |word: &str| Path::new(word).file_name().and_then(|s| s.to_str()).unwrap_or_default().to_owned();
    let program = name(args.next().unwrap_or_default());
    match program.as_str() {
        name if matches!(name, "Python" | "python" | "python3") || name.strip_prefix("python3.").is_some_and(|v| v.parse::<u16>().is_ok()) => {
            args.next() == Some("-m") && args.next() == Some("http.server")
        }
        "node" | "bun" | "bunx" => {
            let script = name(args.next().unwrap_or_default());
            matches!(script.as_str(), "vite" | "vite.js" | "http-server" | "serve" | "webpack-dev-server") || (script == "next" && matches!(args.next(), Some("dev" | "start")))
        }
        "vite" | "http-server" | "webpack-dev-server" => true,
        _ => false,
    }
}

pub(super) fn list(folder: &Path) -> Vec<LocalServer> {
    let Ok(folder) = ade_core::workspace::canonicalize(folder) else { return vec![] };
    let listeners = ade_core::ports::listening(&folder);
    if listeners.is_empty() {
        return vec![];
    }
    let rows = if cfg!(any(target_os = "linux", target_os = "macos")) && folder.parent().is_some() { (Probe::system().table)().unwrap_or_default() } else { vec![] };
    let app = std::process::id();
    listeners
        .into_iter()
        .filter(|s| s.pid != app)
        .map(|s| {
            let identity = rows.iter().find(|r| r.pid == s.pid && r.pid > 1 && r.ppid != app && r.start_time_ms > 0 && development_server(&r.command));
            LocalServer { port: s.port, command: s.command, pid: identity.map(|r| r.pid), started: identity.map(|r| r.start_time_ms) }
        })
        .collect()
}

/// Recheck folder, socket, executable and process generation after confirmation.
/// Signal only this process, never its shell or process group.
pub(super) fn stop(folder: &Path, port: u16, pid: u32, started: u64) -> Result<(), String> {
    if !list(folder).iter().any(|s| s.port == port && s.pid == Some(pid) && s.started == Some(started)) {
        return Err("The selected server is no longer available. Refresh the server list.".into());
    }
    (Probe::system().signal)(pid, ProcessSignal::Sigint)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_dedicated_servers_offer_stop() {
        for command in ["agent serve", "node agent.js vite", "python3 agent.py -m http.server", "node next build", "ade-tauri", "node /bin/agent serve"] {
            assert!(!development_server(command));
        }
        for command in ["Python -m http.server 0", "python3.15 -m http.server 0", "/usr/bin/python3 -m http.server 8123", "node /project/node_modules/vite/bin/vite.js", "node /bin/next dev"] {
            assert!(development_server(command));
        }
    }

    #[test]
    fn stale_identity_cannot_stop_a_different_listener() {
        assert!(stop(Path::new("/nonexistent-ade-server-folder"), 8080, 0, 0).is_err());
    }
}
