//! Claude ACP launch options and the local guard for mode pickers.
use super::{ConfigOption, Event, Launch, Path, PathBuf, Value, json};
use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};

fn installed(root: &Path) -> bool {
    let extension = "Extensions/fcoeoabgfenejglbffodgkkbkcdhcgfn";
    root.join(extension).is_dir()
        || fs::read_dir(root).into_iter().flatten().flatten().any(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            (name == "Default" || name.strip_prefix("Profile ").is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))) && entry.path().join(extension).is_dir()
        })
}

fn chrome_installed(home: &Path) -> bool {
    let (base, roots): (_, &[&str]) = if cfg!(target_os = "macos") {
        (
            home.join("Library/Application Support"),
            &["Google/Chrome", "Google/Chrome Beta", "Google/Chrome Canary", "Chromium", "Microsoft Edge", "BraveSoftware/Brave-Browser", "Arc/User Data", "Vivaldi", "com.operasoftware.Opera"],
        )
    } else if cfg!(target_os = "windows") {
        let roaming = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| home.join("AppData/Roaming"));
        if installed(&roaming.join("Opera Software/Opera Stable")) {
            return true;
        }
        (
            std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| home.join("AppData/Local")),
            &[
                "Google/Chrome/User Data",
                "Google/Chrome Beta/User Data",
                "Google/Chrome SxS/User Data",
                "Chromium/User Data",
                "Microsoft/Edge/User Data",
                "BraveSoftware/Brave-Browser/User Data",
                "Vivaldi/User Data",
            ],
        )
    } else {
        (
            std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home.join(".config")),
            &["google-chrome", "google-chrome-beta", "google-chrome-unstable", "chromium", "microsoft-edge", "BraveSoftware/Brave-Browser", "vivaldi", "opera"],
        )
    };
    roots.iter().any(|name| installed(&base.join(name)))
}

#[derive(Default)]
pub(super) struct Policy {
    pub auto_blocked: bool,
    pub precompute_blocked: bool,
    unexpected_auto: AtomicBool,
    pub chrome: Option<bool>,
}
fn read(path: &Path) -> Value {
    let Ok(meta) = fs::symlink_metadata(path) else { return Value::Null };
    if !meta.is_file() || meta.len() > 2 << 20 {
        return Value::Null;
    }
    fs::read(path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

/// The stdio servers of the user's own Claude Code configuration that `launch` does not give or turn off itself. Given
/// to the session under the same name, a server takes the place of Claude Code's own start of it.
pub(super) fn own_servers(launch: &Launch) -> Vec<Value> {
    let dir = launch.var("CLAUDE_CONFIG_DIR").map(PathBuf::from).or_else(|| std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from)).or_else(std::env::home_dir);
    let file = fs::read(dir.unwrap_or_default().join(".claude.json")).ok().and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok()).unwrap_or_default();
    let given = |name: &str| launch.disabled_agent_mcp.iter().any(|off| off == name) || launch.mcp_templates.iter().chain(&launch.mcp_servers).any(|server| server["name"] == name);
    let servers = file["mcpServers"].as_object().into_iter().flatten().filter(|(name, server)| server["command"].is_string() && !given(name));
    servers
        .map(|(name, server)| {
            let env: Vec<Value> = server["env"].as_object().into_iter().flatten().map(|(name, value)| json!({"name": name, "value": value})).collect();
            let args = server["args"].as_array().cloned().unwrap_or_default();
            let server = json!({"name": name, "command": server["command"], "args": args, "env": env});
            super::super::mcp::resolve(server.clone(), &|name| launch.var(name).map(String::from).or_else(|| std::env::var(name).ok())).unwrap_or(server)
        })
        .collect()
}

impl Policy {
    pub fn load(launch: &Launch, cwd: &str) -> Self {
        if launch.claude_idle_compaction.is_none() {
            return Self::default();
        }
        let Some(home) = std::env::home_dir() else { return Self::default() };
        let config = launch.var("CLAUDE_CONFIG_DIR").map(PathBuf::from).or_else(|| std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from)).unwrap_or_else(|| home.join(".claude"));
        let managed = if cfg!(target_os = "macos") {
            "/Library/Application Support/ClaudeCode/managed-settings.json"
        } else if cfg!(target_os = "windows") {
            r"C:\Program Files\ClaudeCode\managed-settings.json"
        } else {
            "/etc/claude-code/managed-settings.json"
        };
        let mut policy = Self::default();
        for path in [config.join("remote-settings.json"), config.join("settings.json"), PathBuf::from(managed)] {
            policy.restrict(&read(&path));
        }
        for folder in Path::new(cwd).ancestors() {
            for name in [".claude/settings.json", ".claude/settings.local.json"] {
                policy.restrict(&read(&folder.join(name)));
            }
        }
        if launch.var("CLAUDE_CODE_ENABLE_CFC") == Some("0") || std::env::var("CLAUDE_CODE_ENABLE_CFC").as_deref() == Ok("0") {
            policy.chrome = Some(false)
        }
        if policy.chrome.is_none() {
            policy.chrome = launch.claude_chrome.or_else(|| (launch.detect_claude_chrome && chrome_installed(&home)).then_some(true));
        }
        policy
    }
    fn restrict(&mut self, settings: &Value) {
        self.precompute_blocked |= settings["precomputeCompactionEnabled"] == false || settings["autoCompactEnabled"] == false;
        if [&settings["disableAutoMode"], &settings["permissions"]["disableAutoMode"]].iter().any(|v| v.as_str() == Some("disable") || v.as_bool() == Some(true)) {
            self.auto_blocked = true;
        }
        if matches!(settings["env"]["CLAUDE_CODE_ENABLE_CFC"].as_str(), Some("0" | "false")) || settings["env"]["CLAUDE_CODE_ENABLE_CFC"].as_i64() == Some(0) {
            self.chrome = Some(false);
        }
    }
    pub fn require_allowed_mode(&self) -> Result<(), String> {
        if self.unexpected_auto.load(Ordering::Acquire) {
            return Err("Claude switched to a mode disabled by policy. Reconnect in a supervised mode.".into());
        }
        Ok(())
    }
    pub fn filter(&self, options: &mut [ConfigOption]) -> Result<(), String> {
        if self.auto_blocked {
            for option in options.iter_mut().filter(|o| o.category == "mode" || o.via_mode) {
                if option.current.eq_ignore_ascii_case("auto") {
                    self.unexpected_auto.store(true, Ordering::Release);
                    return Err("Claude settings disable Auto. Choose a supervised mode in Claude and reconnect.".into());
                }
                option.choices.retain(|c| !c.value.eq_ignore_ascii_case("auto"));
            }
        }
        Ok(())
    }
    pub fn event(&self, mut event: Event) -> Event {
        if self.auto_blocked {
            let refused = match &mut event {
                Event::Config { options } => self.filter(options).is_err(),
                Event::Mode { id } => id.eq_ignore_ascii_case("auto"),
                _ => false,
            };
            if refused {
                self.unexpected_auto.store(true, Ordering::Release);
                return Event::Notice { text: "Claude settings disable Auto. Check the mode in Claude before continuing.".into() };
            }
        }
        event
    }
}
/// Only a single eligible foreground call can be backgrounded by Claude's
/// steering extension. Never preempt generation or a different foreground tool.
#[derive(Default)]
pub(super) struct Foreground {
    approvals: std::collections::HashMap<String, (String, String)>,
    calls: std::collections::HashMap<String, Option<std::time::Instant>>,
}
impl Foreground {
    pub fn update(&mut self, update: &Value) {
        let Some(id) = update["toolCallId"].as_str() else { return };
        if matches!(update["status"].as_str(), Some("completed" | "failed" | "cancelled")) {
            self.calls.remove(id);
            return;
        }
        let meta = &update["_meta"]["claudeCode"];
        if update["sessionUpdate"] != "tool_call" || meta["parentToolUseId"].as_str().is_some_and(|s| !s.is_empty()) {
            return;
        }
        let eligible = matches!(meta["toolName"].as_str(), Some("Bash" | "Agent" | "Task")) && update["rawInput"]["run_in_background"] != true;
        self.calls.insert(id.into(), eligible.then(std::time::Instant::now));
    }
    /// Never steer a parent in response to an inline worker's request. Require both the
    /// session which owns the approval and an active top-level tool, as observed on the wire.
    pub fn permission(&mut self, request: &Value, params: &Value) {
        self.forget(request);
        let tool = &params["toolCall"];
        let (Some(session), Some(id)) = (params["sessionId"].as_str(), tool["toolCallId"].as_str()) else { return };
        if !session.is_empty() && !id.is_empty() && self.calls.contains_key(id) && tool["_meta"]["claudeCode"]["parentToolUseId"].as_str().is_none_or(str::is_empty) {
            self.approvals.insert(request.to_string(), (session.into(), id.into()));
        }
    }
    pub fn accepts_feedback(&self, session: &str, request: &Value) -> bool {
        self.approvals.get(&request.to_string()).is_some_and(|(owner, id)| owner == session && self.calls.contains_key(id))
    }
    pub fn forget(&mut self, request: &Value) {
        self.approvals.remove(&request.to_string());
    }
    pub fn target(&self) -> Option<(String, std::time::Instant)> {
        if self.calls.len() != 1 {
            return None;
        }
        let (id, started) = self.calls.iter().next()?;
        Some((id.clone(), (*started)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn permission_feedback_only_targets_a_known_top_level_call_in_its_own_session() {
        let mut running = Foreground::default();
        for (id, parent) in [("root", ""), ("nested", "root")] {
            running.update(&json!({"sessionUpdate":"tool_call","toolCallId":id,"_meta":{"claudeCode":{"parentToolUseId":parent,"toolName":"Write"}}}));
            running.permission(&json!(id), &json!({"sessionId":"own","toolCall":{"toolCallId":id}}));
        }
        assert!(running.accepts_feedback("own", &json!("root")));
        assert!(!running.accepts_feedback("other", &json!("root")));
        assert!(!running.accepts_feedback("own", &json!("nested")));
        running.update(&json!({"toolCallId":"root","status":"completed"}));
        assert!(!running.accepts_feedback("own", &json!("root")));
    }
    #[test]
    fn project_settings_can_only_restrict_the_device() {
        let mut p = Policy::default();
        p.restrict(&json!({"permissions":{"disableAutoMode":"disable"},"env":{"CLAUDE_CODE_ENABLE_CFC":"0"}}));
        p.restrict(&json!({"disableAutoMode":false,"env":{"CLAUDE_CODE_ENABLE_CFC":"1"}}));
        assert_eq!(p.chrome, Some(false));
        let mut options = super::super::config_options(&json!({"modes":{"availableModes":[{"id":"auto"},{"id":"default"}],"currentModeId":"default"}}));
        p.filter(&mut options).unwrap();
        assert_eq!(options[0].choices.len(), 1);
        assert_eq!(options[0].choices[0].value, "default");
        options[0].current = "auto".into();
        assert!(p.filter(&mut options).is_err());
    }
    #[test]
    fn a_rejected_live_update_cannot_silently_leave_auto_selected() {
        let mut p = Policy::default();
        p.restrict(&json!({"disableAutoMode":"disable"}));
        assert!(p.require_allowed_mode().is_ok());
        assert!(matches!(p.event(Event::Mode { id: "auto".into() }), Event::Notice { .. }));
        assert!(p.require_allowed_mode().is_err());
    }
    #[test]
    fn only_a_single_top_level_shell_or_subagent_is_a_steering_target() {
        let mut calls = Foreground::default();
        let start = |id: &str, tool: &str| json!({"sessionUpdate":"tool_call","toolCallId":id,"_meta":{"claudeCode":{"toolName":tool}}});
        calls.update(&start("a", "Bash"));
        assert_eq!(calls.target().unwrap().0, "a");
        calls.update(&start("b", "Agent"));
        assert!(calls.target().is_none());
        calls.update(&json!({"sessionUpdate":"tool_call_update","toolCallId":"a","status":"completed"}));
        assert_eq!(calls.target().unwrap().0, "b");
        calls.update(&json!({"sessionUpdate":"tool_call_update","toolCallId":"b","status":"failed"}));
        calls.update(&start("c", "Read"));
        assert!(calls.target().is_none());
    }
    #[test]
    fn detects_only_the_known_extension_under_a_browser_profile() {
        let tmp = std::env::temp_dir().join(format!("ade-acp-chrome-{}", std::process::id()));
        fs::create_dir(&tmp).unwrap();
        let id = "Extensions/fcoeoabgfenejglbffodgkkbkcdhcgfn";
        fs::create_dir_all(tmp.join("Profile other").join(id)).unwrap();
        assert!(!installed(&tmp));
        fs::create_dir_all(tmp.join("Profile 3").join(id)).unwrap();
        assert!(installed(&tmp));
        fs::remove_dir_all(tmp).unwrap();
    }
}
