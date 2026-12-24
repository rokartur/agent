//! The `providers` key of `settings.json`: the providers turned off, the local ACP commands and the failover policy.
//! Only the device's file and `policy.json` set it: a repository's `agent.json` or a project override never adds a
//! program to run or changes how a session moves between accounts.

use ade_core::store::Store;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{EnvVar, FailoverPolicy};

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Config {
    /// The ids of the providers turned off.
    pub disabled: Vec<String>,
    pub custom: Vec<Custom>,
    pub failover: FailoverPolicy,
    /// `showAll`: offer every agent the catalog knows, not only Agent and Antigravity.
    pub all: bool,
}

/// A local ACP command: T3's "Local ACP command", a program and its literal arguments, run without a shell.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Custom {
    #[serde(skip_serializing_if = "Instance::is_empty")]
    pub instance: Instance,
    pub name: String,
    pub command: Vec<String>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub credentials: std::collections::BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub registry: Option<super::registry::Registration>,
}

/// Overrides leave the original identity intact for already running sessions.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Instance {
    pub label: String,
    pub accent: String,
    pub args: Vec<String>,
    pub projects: std::collections::BTreeMap<String, bool>,
    pub env: std::collections::BTreeMap<String, String>,
}

impl Instance {
    fn is_empty(&self) -> bool {
        self == &Self::default()
    }
}

pub(super) fn validate_variable(name: &str, value: &str) -> Result<(), String> {
    let upper = name.to_ascii_uppercase();
    if !valid_name(name)
        || name.len() > 128
        || matches!(upper.as_str(), "PATH" | "HOME" | "SHELL" | "BASH_ENV" | "ENV" | "NODE_OPTIONS" | "NODE_PATH" | "PYTHONPATH" | "ZDOTDIR" | "RUSTC_WRAPPER" | "RUSTFLAGS")
        || ["DYLD_", "LD_", "GIT_", "TAURI_", "ADE_"].iter().any(|prefix| upper.starts_with(prefix))
    {
        return Err("Choose a valid agent environment variable. System launch variables cannot be overridden.".into());
    }
    if value.len() > 8192 || value.chars().any(char::is_control) || (reference(value).is_none() && (sensitive(name) || ade_core::log::redact(value) != value)) {
        return Err("Use a single-line value or a keychain: or op:// reference for credentials.".into());
    }
    Ok(())
}

/// Refuses to change provider `id` where the policy holds its settings, or while it is off.
pub(super) fn changeable(store: &Store, id: &str, name: &str) -> Result<(), String> {
    if !store.policy.allows_driver(id) || store.locked(&["providers"]) || store.locked(&["agents"]) {
        return Err(store.policy.manages(name));
    }
    if read(store).disabled.iter().any(|off| off == id) {
        return Err(format!("Turn {name} on first."));
    }
    Ok(())
}

/// The `providers` settings in effect: `policy.json`'s when it sets the key, else `settings.json`'s. Each part that
/// does not read keeps its default, as an unknown key would, so one broken part does not drop the others.
pub(super) fn read(store: &Store) -> Config {
    let layer = match store.policy.settings.get("providers") {
        Some(locked) if !locked.is_null() => locked.clone(),
        _ => store.layers("").user["providers"].clone(),
    };
    let mut config = of(&layer);
    if layer["museEnabled"] != true && !config.disabled.iter().any(|id| id == "muse") {
        config.disabled.push("muse".into());
    }
    // Most end-to-end suites reach the other agents through the window.
    config.all |= crate::onboarding::harness_var("ADE_ALL_PROVIDERS").as_deref() == Some("on");
    config
}

pub(super) fn of(layer: &Value) -> Config {
    let part = |key: &str| layer.get(key).cloned().unwrap_or(Value::Null);
    let disabled: Vec<Value> = serde_json::from_value(part("disabled")).unwrap_or_default();
    let custom: Vec<Value> = serde_json::from_value(part("custom")).unwrap_or_default();
    Config {
        disabled: disabled.iter().filter_map(Value::as_str).map(str::to_string).collect(),
        custom: custom.into_iter().filter_map(|entry| serde_json::from_value::<Custom>(entry).ok()).filter(|custom| !custom.name.is_empty() && !custom.command.is_empty()).collect(),
        failover: serde_json::from_value(part("failover")).unwrap_or_default(),
        all: part("showAll") == true,
    }
}

/// The variable `name` of an agent's settings as the page lists it: where its value comes from, never the value.
pub(super) fn listed(name: &str, value: &str) -> EnvVar {
    EnvVar { name: name.to_string(), source: reference(value).unwrap_or("value").to_string(), secret: sensitive(name) }
}

/// The kind of secret reference `value` is, as `agents::secrets` reads it at the agent's start.
pub(super) fn reference(value: &str) -> Option<&'static str> {
    if value.starts_with("keychain:") && value.len() > "keychain:".len() {
        Some("keychain")
    } else if value.starts_with("op://") && value.len() > "op://".len() {
        Some("1password")
    } else {
        None
    }
}

/// A variable whose name says it holds a secret: its value is taken only as a reference, so the secret stays in the
/// Keychain or 1Password and never lands in `settings.json`.
pub(crate) fn sensitive(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    ["KEY", "TOKEN", "SECRET", "PASSWORD", "PASSWD", "CREDENTIAL", "AUTH", "COOKIE"].iter().any(|word| upper.contains(word))
}

/// `text` with the home folder written `~`, as the page and its diagnostics show paths.
pub(super) fn tilde(text: &str) -> String {
    let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_default();
    tilde_in(text, &home)
}

fn tilde_in(text: &str, home: &str) -> String {
    let home = home.trim_end_matches(['/', '\\']);
    if home.is_empty() {
        return text.to_string();
    }
    if text == home {
        return "~".to_string();
    }
    text.replace(&format!("{home}/"), "~/").replace(&format!("{home}\\"), "~\\")
}

/// A variable name a shell and every platform take: a letter or `_`, then letters, digits and `_`.
pub(super) fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|first| first.is_ascii_alphabetic() || first == '_') && chars.all(|next| next.is_ascii_alphanumeric() || next == '_') && name.len() <= 128
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn each_part_reads_on_its_own_and_a_broken_one_keeps_its_default() {
        let read = of(&json!({
            "disabled": ["gemini", 3, "kiro"],
            "custom": [{"name": "Devin", "command": ["dsh", "acp"]}, {"name": "", "command": ["x"]}, {"name": "Empty", "command": []}, "junk"],
            "failover": {"mode": "auto", "when_all_limited": "fallback", "resume": true, "fallback": "codex"}
        }));
        assert_eq!(read.disabled, ["gemini", "kiro"]);
        assert_eq!(read.custom, [Custom { instance: Default::default(), credentials: Default::default(), registry: None, name: "Devin".into(), command: vec!["dsh".into(), "acp".into()] }]);
        assert_eq!(read.failover.mode, super::super::FailoverMode::Auto);
        assert!(read.failover.resume);
        assert_eq!(read.failover.fallback, "codex");
        let broken = of(&json!({"disabled": "gemini", "failover": {"mode": "sideways"}, "custom": {"name": "x"}}));
        assert_eq!(broken, Config::default());
        assert_eq!(of(&Value::Null), Config::default());
    }

    #[test]
    fn a_variable_shows_where_its_value_comes_from_and_never_the_value() {
        assert_eq!(listed("OPENAI_API_KEY", "keychain:openai"), EnvVar { name: "OPENAI_API_KEY".into(), source: "keychain".into(), secret: true });
        assert_eq!(listed("GH_TOKEN", "op://vault/gh/token").source, "1password");
        assert_eq!(listed("HTTP_PROXY", "http://proxy:3128"), EnvVar { name: "HTTP_PROXY".into(), source: "value".into(), secret: false });
        // A bare prefix is not a reference.
        assert_eq!(reference("keychain:"), None);
        assert_eq!(reference("op://"), None);
    }

    #[test]
    fn the_home_folder_is_written_as_a_tilde() {
        assert_eq!(tilde_in("/Users/dev/.local/bin/codex", "/Users/dev"), "~/.local/bin/codex");
        assert_eq!(tilde_in("/Users/dev", "/Users/dev/"), "~");
        assert_eq!(tilde_in("/Users/developer/x", "/Users/dev"), "/Users/developer/x");
        assert_eq!(tilde_in("cannot read /Users/dev/a and /Users/dev/b", "/Users/dev"), "cannot read ~/a and ~/b");
        assert_eq!(tilde_in(r"C:\Users\dev\bin\codex.cmd", r"C:\Users\dev"), r"~\bin\codex.cmd");
        assert_eq!(tilde_in("/x", ""), "/x");
    }

    #[test]
    fn names_that_hold_secrets_and_names_a_shell_takes() {
        for name in ["ANTHROPIC_API_KEY", "github_token", "Client_Secret", "DB_PASSWORD", "AWS_CREDENTIALS", "AUTH_HEADER"] {
            assert!(sensitive(name), "{name}");
        }
        for name in ["HTTP_PROXY", "CODEX_HOME", "NODE_OPTIONS"] {
            assert!(!sensitive(name), "{name}");
        }
        for name in ["A", "_X", "OPENAI_API_KEY", "x1"] {
            assert!(valid_name(name), "{name}");
        }
        for name in ["", "1X", "A-B", "A B", "A=B", "Ä", &"X".repeat(129)] {
            assert!(!valid_name(name), "{name}");
        }
    }
}
