//! Lifecycle hooks compatible with Claude Code and Codex (`PreToolUse`, `PostToolUse`, `UserPromptSubmit`,
//! `Stop`, `SubagentStop`, `SessionStart`, `SessionEnd`, `PreCompact`, `Notification`).

use std::io::{self, Read, Write};
#[cfg(unix)]
use std::os::fd::AsRawFd as AsPipe;
#[cfg(windows)]
use std::os::windows::io::AsRawHandle as AsPipe;
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

pub const EVENTS: &[&str] = &["PreToolUse", "PostToolUse", "UserPromptSubmit", "Stop", "SubagentStop", "SessionStart", "SessionEnd", "PreCompact", "Notification"];
const DEFAULT_TIMEOUT_SECS: u64 = 60;
const MAX_OUTPUT_BYTES: usize = 16 * 1024;

#[derive(Clone, Debug)]
pub struct HookEntry {
    pub event: String,
    pub matcher: String,
    pub command: String,
    pub timeout_secs: u64,
    pub source: &'static str,
    pub skipped_untrusted: bool,
}

#[derive(Clone, Debug, Default)]
pub struct HookConfig {
    pub entries: Vec<HookEntry>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HookOutcome {
    /// Non-empty when a hook blocked the action (exit code 2 or JSON `decision: "block"` / `permissionDecision: "deny"`).
    pub blocked: Option<String>,
    /// Context strings returned by hooks to inject into the prompt or tool result.
    pub additional_context: Vec<String>,
    /// True if a `PreToolUse` hook explicitly returned `permissionDecision: "allow"`.
    pub allow: bool,
}

impl HookConfig {
    /// Loads hooks from global settings, `~/.claude/settings.json`, and (when trusted) project `.agents/settings.json`
    /// and `.claude/settings.json`. Untrusted project hooks are included with `skipped_untrusted = true` for `/hooks`.
    pub fn load(home: &Path, cwd: &Path, trusted: bool, settings_hooks: &Value) -> Self {
        let mut entries = Vec::new();
        parse_hooks_value(settings_hooks, "settings", false, &mut entries);
        if let Some(claude_global) = read_json(&home.join(".claude/settings.json")) {
            parse_hooks_value(&claude_global["hooks"], "claude-global", false, &mut entries);
        }
        let project = super::prompt::project_root(cwd);
        if let Some(proj_agents) = read_json(&project.join(".agents/settings.json")) {
            parse_hooks_value(&proj_agents["hooks"], "project", !trusted, &mut entries);
        }
        if let Some(proj_claude) = read_json(&project.join(".claude/settings.json")) {
            parse_hooks_value(&proj_claude["hooks"], "claude-project", !trusted, &mut entries);
        }
        Self { entries }
    }

    pub fn has_active(&self, event: &str) -> bool {
        self.entries.iter().any(|e| !e.skipped_untrusted && e.event == event)
    }

    /// The hooks `run` starts for `event` (and `matcher_target` when provided), in order.
    pub fn matching(&self, event: &str, matcher_target: Option<&str>) -> impl Iterator<Item = &HookEntry> {
        self.entries.iter().filter(move |e| !e.skipped_untrusted && e.event == event && matches_target(&e.matcher, matcher_target))
    }

    /// Runs every active hook matching `event` (and `matcher_target` when provided) in order.
    pub fn run(&self, event: &str, matcher_target: Option<&str>, payload: &Value, cwd: &Path) -> HookOutcome {
        let mut outcome = HookOutcome::default();
        for entry in self.matching(event, matcher_target) {
            let mut full_payload = payload.clone();
            if let Some(obj) = full_payload.as_object_mut() {
                obj.insert("hook_event_name".into(), json!(event));
                obj.insert("cwd".into(), json!(cwd));
            }
            match run_one(entry, &full_payload, cwd) {
                OneResult::Pass { additional_context, allow } => {
                    if let Some(ctx) = additional_context {
                        outcome.additional_context.push(ctx);
                    }
                    if allow {
                        outcome.allow = true;
                    }
                }
                // The call already ran: the reason only goes to the model, and the hooks after this one still run.
                OneResult::Block(reason) if event == "PostToolUse" => outcome.additional_context.push(reason),
                OneResult::Block(reason) => {
                    outcome.blocked = Some(reason);
                    return outcome;
                }
            }
        }
        outcome
    }
}

enum OneResult {
    Pass { additional_context: Option<String>, allow: bool },
    Block(String),
}

// A descendant can inherit stdin too. A blocking write of a large payload would leave
// a thread behind even after we stopped reading the hook's output.
fn input_pipe() -> io::Result<(io::PipeReader, io::PipeWriter)> {
    let (reader, writer) = io::pipe()?;
    #[cfg(unix)]
    // SAFETY: this is the fresh write end of our pipe, with no other status flags to keep.
    let ready = unsafe { libc::fcntl(writer.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) != -1 };
    #[cfg(windows)]
    let ready = {
        use std::ptr::null;
        unsafe extern "system" {
            fn SetNamedPipeHandleState(pipe: std::os::windows::io::RawHandle, mode: *const u32, count: *const u32, timeout: *const u32) -> i32;
        }
        const PIPE_NOWAIT: u32 = 1;
        // SAFETY: writer is open for writing, the mode is valid and both optional inputs are null.
        unsafe { SetNamedPipeHandleState(writer.as_raw_handle(), &PIPE_NOWAIT, null(), null()) != 0 }
    };
    if ready { Ok((reader, writer)) } else { Err(io::Error::last_os_error()) }
}

// We own the only reader, so once bytes are ready no other read can take them.
#[cfg(unix)]
fn try_read(pipe: &mut (impl AsPipe + Read), buf: &mut [u8]) -> io::Result<usize> {
    let mut fd = libc::pollfd { fd: pipe.as_raw_fd(), events: libc::POLLIN, revents: 0 };
    // SAFETY: fd describes one open pipe for the duration of poll.
    match unsafe { libc::poll(&mut fd, 1, 0) } {
        -1 => Err(io::Error::last_os_error()),
        0 => Err(io::ErrorKind::WouldBlock.into()),
        _ => pipe.read(buf),
    }
}

#[cfg(windows)]
fn try_read(pipe: &mut (impl AsPipe + Read), buf: &mut [u8]) -> io::Result<usize> {
    use std::os::windows::io::RawHandle;
    use std::ptr::null_mut;
    unsafe extern "system" {
        fn PeekNamedPipe(pipe: RawHandle, buffer: *mut std::ffi::c_void, size: u32, read: *mut u32, available: *mut u32, left: *mut u32) -> i32;
    }
    let mut available = 0;
    // SAFETY: the pipe stays open, available is writable and the other outputs are optional.
    if unsafe { PeekNamedPipe(pipe.as_raw_handle(), null_mut(), 0, null_mut(), &mut available, null_mut()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if available == 0 { Err(io::ErrorKind::WouldBlock.into()) } else { pipe.read(buf) }
}

fn drain(pipe: &mut Option<impl AsPipe + Read>, output: &mut Vec<u8>) {
    let Some(reader) = pipe else { return };
    let mut buf = [0; 4096];
    while output.len() < MAX_OUTPUT_BYTES {
        let size = buf.len().min(MAX_OUTPUT_BYTES - output.len());
        match try_read(reader, &mut buf[..size]) {
            Ok(0) => break,
            Ok(n) => output.extend_from_slice(&buf[..n]),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => return,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    *pipe = None;
}

fn run_one(entry: &HookEntry, payload: &Value, cwd: &Path) -> OneResult {
    let Ok(mut cmd) = crate::process::Shell::active().command(&entry.command, true) else {
        return OneResult::Pass { additional_context: None, allow: false };
    };
    let (reader, writer) = match input_pipe() {
        Ok(pipe) => pipe,
        Err(e) => return OneResult::Block(format!("Cannot open stdin for {} hook: {e}", entry.event)),
    };
    // The session may work in a subfolder: a hook finds its scripts from the project's root, as in Claude Code.
    let project = super::prompt::project_root(cwd);
    let Ok(mut child) = cmd.current_dir(cwd).env("AGENT_PROJECT_DIR", &project).env("CLAUDE_PROJECT_DIR", &project).stdin(reader).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() else {
        return OneResult::Pass { additional_context: None, allow: false };
    };
    drop(cmd); // Close our copy of the input reader.
    #[cfg(windows)]
    let job = crate::process::CommandJob::attach(&child);
    let deadline = Instant::now() + Duration::from_secs(entry.timeout_secs.max(1));
    let mut stdin = Some(writer);
    let body = payload.to_string();
    let mut input = body.as_bytes();
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let status = loop {
        if let Some(writer) = &mut stdin {
            match writer.write(input) {
                Ok(n) if n < input.len() => input = &input[n..],
                Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) => {}
                _ => stdin = None, // EOF for the hook as soon as the payload is complete.
            }
        }
        // A background job can keep the pipes open after the shell exits. Finish sending
        // the payload and read any buffered decision, all within the original deadline.
        let status = child.try_wait();
        drain(&mut child.stdout, &mut stdout);
        drain(&mut child.stderr, &mut stderr);
        let left = deadline.saturating_duration_since(Instant::now());
        match status {
            Ok(Some(status)) if left.is_zero() || (stdin.is_none() && child.stdout.is_none() && child.stderr.is_none()) => break Some(status),
            Ok(None) if left.is_zero() => {
                #[cfg(windows)]
                if let Some(ref j) = job {
                    j.terminate();
                }
                crate::process::signal_group(child.id(), crate::process::SIGKILL);
                let _ = child.wait();
                break None;
            }
            Ok(_) => {
                // A large tool response may need many writes before the hook can start.
                let poll = Duration::from_millis(if stdin.is_some() { 1 } else { 15 });
                std::thread::sleep(left.min(poll));
            }
            Err(_) => break None,
        }
    };
    let stdout = String::from_utf8_lossy(&stdout).replace("\r\n", "\n");
    let stderr = String::from_utf8_lossy(&stderr).replace("\r\n", "\n");
    let Some(status) = status else {
        return OneResult::Block(format!("Hook `{}` timed out after {}s.", entry.command, entry.timeout_secs));
    };
    let code = status.code().unwrap_or(-1);
    // Exit code 2 is Claude Code's canonical blocking signal (stderr is fed back to the model).
    if code == 2 {
        let reason = stderr.trim();
        return OneResult::Block(if reason.is_empty() { format!("Blocked by {} hook `{}`.", entry.event, entry.command) } else { reason.to_string() });
    }
    if code != 0 {
        return OneResult::Pass { additional_context: None, allow: false };
    }
    let trimmed = stdout.trim();
    if trimmed.is_empty() {
        return OneResult::Pass { additional_context: None, allow: false };
    }
    if let Ok(json) = serde_json::from_str::<Value>(trimmed) {
        let specific = &json["hookSpecificOutput"];
        let decision = json["decision"].as_str().unwrap_or_default();
        let perm = specific["permissionDecision"].as_str().or_else(|| json["permissionDecision"].as_str()).unwrap_or_default();
        if decision.eq_ignore_ascii_case("block") || perm.eq_ignore_ascii_case("deny") || json["continue"] == false {
            let reason = json["reason"]
                .as_str()
                .or_else(|| specific["permissionDecisionReason"].as_str())
                .or_else(|| json["stopReason"].as_str())
                .filter(|s| !s.trim().is_empty())
                .map(String::from)
                .unwrap_or_else(|| format!("Blocked by {} hook `{}`.", entry.event, entry.command));
            return OneResult::Block(reason);
        }
        let ctx = specific["additionalContext"].as_str().or_else(|| json["additionalContext"].as_str()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        let allow = perm.eq_ignore_ascii_case("allow");
        return OneResult::Pass { additional_context: ctx, allow };
    }
    // Plain stdout on UserPromptSubmit is treated as additional context (matches Claude Code).
    if entry.event == "UserPromptSubmit" {
        return OneResult::Pass { additional_context: Some(trimmed.to_string()), allow: false };
    }
    OneResult::Pass { additional_context: None, allow: false }
}

fn matches_target(matcher: &str, target: Option<&str>) -> bool {
    let m = matcher.trim();
    if m.is_empty() || m == "*" {
        return true;
    }
    let Some(target) = target else { return true };
    m.split('|').any(|part| {
        let p = part.trim();
        if p.is_empty() || p == "*" {
            return true;
        }
        if let Some(prefix) = p.strip_suffix('*') { target.starts_with(prefix) } else { target == p }
    })
}

fn parse_hooks_value(value: &Value, source: &'static str, skipped_untrusted: bool, out: &mut Vec<HookEntry>) {
    let Some(map) = value.as_object() else { return };
    for (event, groups) in map {
        if !EVENTS.contains(&event.as_str()) {
            continue;
        }
        for group in groups.as_array().into_iter().flatten() {
            let matcher = group["matcher"].as_str().unwrap_or_default().to_string();
            for hook in group["hooks"].as_array().into_iter().flatten() {
                let kind = hook["type"].as_str().unwrap_or("command");
                if kind != "command" {
                    continue;
                }
                let Some(command) = hook["command"].as_str().map(str::trim).filter(|s| !s.is_empty()) else { continue };
                let timeout_secs = hook["timeout"].as_u64().unwrap_or(DEFAULT_TIMEOUT_SECS);
                out.push(HookEntry { event: event.clone(), matcher: matcher.clone(), command: command.to_string(), timeout_secs, source, skipped_untrusted });
            }
        }
    }
}

fn read_json(path: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(unix)]
    fn a_background_writer_cannot_hold_a_hook_open_past_its_timeout() {
        // Waiting for EOF would let the late line spoil the JSON and allow the call.
        let command = r#"(sleep 3; echo late) & echo '{"decision":"block","reason":"denied"}'"#;
        let hooks = json!({"PreToolUse":[{"hooks":[{"command":command,"timeout":1}]}]});
        let cwd = std::env::temp_dir();
        let cfg = HookConfig::load(Path::new("/nonexistent"), &cwd, false, &hooks);
        assert_eq!(cfg.run("PreToolUse", Some("Bash"), &json!({}), &cwd).blocked.as_deref(), Some("denied"));
    }

    #[test]
    #[cfg(unix)]
    fn a_foreground_hook_receives_the_end_of_a_payload_larger_than_a_pipe() {
        let command = "grep -q payload-end || exit 1; echo denied >&2; exit 2";
        let hooks = json!({"PreToolUse":[{"hooks":[{"command":command,"timeout":5}]}]});
        let cwd = std::env::temp_dir();
        let cfg = HookConfig::load(Path::new("/nonexistent"), &cwd, false, &hooks);
        let payload = json!({"input": format!("{}payload-end", "x".repeat(256 * 1024))});
        assert_eq!(cfg.run("PreToolUse", Some("Bash"), &payload, &cwd).blocked.as_deref(), Some("denied"));
    }

    #[test]
    #[cfg(unix)]
    fn pre_tool_use_exit_2_blocks_and_stop_and_user_prompt_submit_honor_json() {
        let cfg_json = json!({
            "PreToolUse": [{
                "matcher": "Bash|Edit",
                "hooks": [{"type": "command", "command": "echo 'blocked by policy' >&2; exit 2", "timeout": 5}]
            }],
            "UserPromptSubmit": [{
                "matcher": "",
                "hooks": [{"type": "command", "command": "echo '{\"additionalContext\":\"extra context\"}'", "timeout": 5}]
            }],
            "Stop": [{
                "matcher": "",
                "hooks": [{"type": "command", "command": "echo '{\"decision\":\"block\",\"reason\":\"run cargo test first\"}'", "timeout": 5}]
            }]
        });
        let cfg = HookConfig::load(Path::new("/nonexistent"), Path::new("/tmp"), true, &cfg_json);

        // PreToolUse matches Bash and blocks with stderr.
        let pre = cfg.run("PreToolUse", Some("Bash"), &json!({"tool_name": "Bash"}), Path::new("/tmp"));
        assert_eq!(pre.blocked.as_deref(), Some("blocked by policy"));
        // Read does not match Bash|Edit.
        let pre_read = cfg.run("PreToolUse", Some("Read"), &json!({"tool_name": "Read"}), Path::new("/tmp"));
        assert_eq!(pre_read.blocked, None);

        // UserPromptSubmit injects additionalContext.
        let ups = cfg.run("UserPromptSubmit", None, &json!({"prompt": "hi"}), Path::new("/tmp"));
        assert_eq!(ups.additional_context, ["extra context"]);

        // Stop hook with decision: block returns reason.
        let stop = cfg.run("Stop", None, &json!({}), Path::new("/tmp"));
        assert_eq!(stop.blocked.as_deref(), Some("run cargo test first"));
    }

    #[test]
    fn a_hook_gets_the_projects_root_even_when_the_session_works_in_a_subfolder() {
        let dir = crate::process::canonicalize(std::env::temp_dir()).unwrap().join(format!("agent-hooks-dir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let sub = dir.join("packages/web");
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::create_dir_all(&sub).unwrap();
        // Plain output of this event comes back as context, so the test reads what the hook saw.
        let hook = |name: &str| json!({"UserPromptSubmit":[{"hooks":[{"type":"command","command":format!("echo \"${name}\"")}]}]});
        for name in ["AGENT_PROJECT_DIR", "CLAUDE_PROJECT_DIR"] {
            let cfg = HookConfig::load(Path::new("/nonexistent"), &sub, true, &hook(name));
            assert_eq!(cfg.run("UserPromptSubmit", None, &json!({}), &sub).additional_context, [dir.display().to_string()], "{name}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn untrusted_project_hooks_are_listed_as_skipped_and_never_run() {
        let dir = std::env::temp_dir().join(format!("agent-hooks-trust-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::create_dir_all(dir.join(".claude")).unwrap();
        std::fs::write(dir.join(".claude/settings.json"), r#"{"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"exit 2"}]}]}}"#).unwrap();
        let cfg = HookConfig::load(Path::new("/nonexistent"), &dir, false, &json!({}));
        assert_eq!(cfg.entries.len(), 1);
        assert!(cfg.entries[0].skipped_untrusted);
        assert_eq!(cfg.run("PreToolUse", Some("Bash"), &json!({}), &dir).blocked, None);
        std::fs::create_dir_all(dir.join(".agents")).unwrap();
        std::fs::rename(dir.join(".claude/settings.json"), dir.join(".agents/settings.json")).unwrap();
        let active = |trusted| HookConfig::load(Path::new("/nonexistent"), &dir, trusted, &json!({})).has_active("PreToolUse");
        assert_eq!([active(false), active(true)], [false, true]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
