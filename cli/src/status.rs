//! `agent status <text>`: puts a short status on the ADE sidebar row of each session whose folder holds the current
//! one, as a checkpoint an agent or a script posts from its worktree. ADE listens on `AGENT_SOCKET`, or on
//! `~/.agents/app/ade.sock` for a process it did not start itself.

use std::io::Write;
use std::path::{Path, PathBuf};

use crate::local_socket;

/// A longer status is cut here: it is one line of a sidebar row.
const MAX_CHARS: usize = 200;

pub fn command(args: &[String]) -> Result<(), String> {
    let text = args.join(" ");
    if text.trim().is_empty() {
        return Err("Usage: agent status <text>".into());
    }
    let socket = std::env::var_os("AGENT_SOCKET").map(PathBuf::from).or_else(|| std::env::home_dir().map(|home| home.join(".agents/app/ade.sock")));
    let socket = socket.ok_or("No home folder to find ADE's socket in.")?;
    let cwd = std::env::current_dir().map_err(|error| format!("Cannot read the current folder: {error}"))?;
    send(&socket, &cwd, &text)
}

fn send(socket: &Path, cwd: &Path, text: &str) -> Result<(), String> {
    let text: String = text.lines().next().unwrap_or_default().chars().take(MAX_CHARS).collect();
    let line = serde_json::json!({"status": text, "cwd": cwd}).to_string() + "\n";
    let mut stream = local_socket::connect(socket).map_err(|error| format!("ADE is not running ({}: {error}).", socket.display()))?;
    stream.write_all(line.as_bytes()).map_err(|error| format!("Cannot reach ADE: {error}"))
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;

    #[test]
    fn a_status_reaches_the_socket_with_the_folder_on_one_line() {
        let dir = std::env::temp_dir().join(format!("agent-status-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let socket = dir.join("ade.sock");
        let _ = std::fs::remove_file(&socket);
        let listener = local_socket::bind(&socket).unwrap();
        send(&socket, Path::new("/repo/wt"), &format!("tests pass\nsecond line{}", "x".repeat(300))).unwrap();
        let mut stream = listener.incoming().next().unwrap().unwrap();
        let mut line = String::new();
        stream.read_to_string(&mut line).unwrap();
        // The wire format ADE's `terminal::read_hooks` reads; change both together.
        assert_eq!(line, "{\"cwd\":\"/repo/wt\",\"status\":\"tests pass\"}\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn without_ade_the_status_says_so() {
        let error = send(Path::new("/nonexistent/ade.sock"), Path::new("/"), "hi").unwrap_err();
        assert!(error.starts_with("ADE is not running"), "{error}");
    }
}
