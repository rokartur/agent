//! Custom status line: command-driven (Claude Code `statusLine` compatible) and built-in item list (`/statusline`).

use std::io::{Read, Write};
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde_json::Value;

pub const DEFAULT_ITEMS: &[&str] = &["cwd", "git", "model", "context", "cost"];
pub const TIMEOUT: Duration = Duration::from_secs(1);

/// Reads Claude Code's `statusLine.command` from `~/.claude/settings.json` when no agent `status_line` is configured.
pub fn claude_status_line_command(home: &Path) -> Option<String> {
    let text = std::fs::read_to_string(home.join(".claude/settings.json")).ok()?;
    let json: Value = serde_json::from_str(&text).ok()?;
    let sl = &json["statusLine"];
    if let Some(cmd) = sl["command"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        return Some(cmd.to_string());
    }
    sl.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

/// Runs a custom status-line command with JSON `payload` on stdin and a strict timeout.
/// Kills the process group on timeout so a hanging script never freezes the UI.
pub fn run_command(command: &str, cwd: &Path, payload: &Value, timeout: Duration) -> Result<Vec<String>, String> {
    let mut cmd = crate::process::Shell::active().command(command, true)?;
    let mut child = cmd.current_dir(cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| format!("Cannot start status_line command: {e}"))?;
    #[cfg(windows)]
    let job = crate::process::CommandJob::attach(&child);
    if let Some(mut stdin) = child.stdin.take() {
        let body = payload.to_string();
        std::thread::spawn(move || {
            let _ = stdin.write_all(body.as_bytes());
        });
    }
    let mut stdout = child.stdout.take().expect("stdout is piped");
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.by_ref().take(16 * 1024).read_to_end(&mut buf);
        buf
    });
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return Err(format!("status_line exited with {status}"));
                }
                let bytes = reader.join().unwrap_or_default();
                let text = String::from_utf8_lossy(&bytes);
                let lines: Vec<String> = text.lines().map(|l| strip_unsafe_escapes(l.trim_end_matches('\r'))).filter(|l| !l.trim().is_empty()).take(3).collect();
                return Ok(lines);
            }
            Ok(None) if Instant::now() >= deadline => {
                #[cfg(windows)]
                if let Some(ref j) = job {
                    j.terminate();
                }
                crate::process::signal_group(child.id(), crate::process::SIGKILL);
                let _ = child.wait();
                return Err("status_line timed out".into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(15)),
            Err(e) => return Err(format!("status_line wait failed: {e}")),
        }
    }
}

/// Strips ANSI/OSC escape sequences and control characters so external status scripts cannot corrupt the TUI.
fn strip_unsafe_escapes(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            match chars.peek() {
                Some('[') => {
                    chars.next();
                    for c in chars.by_ref() {
                        if ('@'..='~').contains(&c) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    chars.next();
                    while let Some(c) = chars.next() {
                        if c == '\x07' || (c == '\x1b' && chars.peek() == Some(&'\\')) {
                            if c == '\x1b' {
                                chars.next();
                            }
                            break;
                        }
                    }
                }
                _ => {}
            }
            continue;
        }
        if !ch.is_control() {
            out.push(ch);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use serde_json::json;

    #[test]
    #[cfg(unix)]
    fn runs_status_command_with_json_stdin_and_kills_hanging_scripts() {
        let payload = json!({"model": {"display_name": "opus"}, "git_branch": "main", "context_window": {"used_percentage": 42}});
        let cmd = r#"python3 -c 'import json,sys; d=json.load(sys.stdin); print(d["model"]["display_name"], "|", d["git_branch"], "|", str(d["context_window"]["used_percentage"]) + "%")'"#;
        let lines = run_command(cmd, Path::new("/tmp"), &payload, Duration::from_secs(2)).unwrap();
        assert_eq!(lines, ["opus | main | 42%"]);

        let err = run_command("sleep 10", Path::new("/tmp"), &payload, Duration::from_millis(120)).unwrap_err();
        assert!(err.contains("timed out"), "{err}");
    }

    #[test]
    fn reads_claude_code_status_line_setting() {
        let home = std::env::temp_dir().join(format!("agent-statusline-claude-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        std::fs::write(home.join(".claude/settings.json"), r#"{"statusLine":{"type":"command","command":"~/.claude/statusline.sh"}}"#).unwrap();
        assert_eq!(claude_status_line_command(&home).as_deref(), Some("~/.claude/statusline.sh"));
        let _ = std::fs::remove_dir_all(&home);
    }
}
