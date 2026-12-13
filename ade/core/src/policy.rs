//! The managed policy file an administrator installs where the user cannot write: it locks settings and caps the
//! permission mode of every session.

use std::path::Path;

use serde::Deserialize;
use serde_json::Value;

#[cfg(target_os = "macos")]
pub const PATH: &str = "/Library/Application Support/Agent/policy.json";
/// Not `%ProgramData%`: the user sets that variable, and could point it at a policy of their own.
#[cfg(windows)]
pub const PATH: &str = r"C:\ProgramData\Agent\policy.json";
#[cfg(target_os = "linux")]
pub const PATH: &str = "/etc/agent/policy.json";

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Policy {
    /// The loosest permission mode a session may run in, such as `ask`; empty leaves the mode free.
    pub max_mode: String,
    /// Settings in the shape of `settings.json`; each key set here wins over every other layer and cannot be changed.
    pub settings: Value,
}

/// The policy at `path`, the empty one when there is no file. A broken file is an error: a policy the window cannot
/// read must not leave sessions free.
pub fn read(path: &Path) -> Result<Policy, String> {
    let Some(policy) = crate::store::read_json::<Policy>(path)? else { return Ok(Policy::default()) };
    if !policy.max_mode.is_empty() && !crate::event::mode_within(&policy.max_mode, "full-access") {
        return Err(format!("{}: max_mode {} is not a permission mode", path.display(), policy.max_mode));
    }
    crate::store::resolve(&[&policy.settings]).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(policy)
}

/// The tighter of two limits, either empty for none.
pub fn tighter(first: &str, second: &str) -> String {
    match (first.is_empty(), second.is_empty()) {
        (true, _) => second.to_string(),
        (_, true) => first.to_string(),
        _ if crate::event::mode_within(first, second) => first.to_string(),
        _ => second.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_policy_and_rejects_an_unknown_mode() {
        let dir = std::env::temp_dir().join(format!("ade-m15-policy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("policy.json");
        assert_eq!(read(&path).unwrap(), Policy::default());
        std::fs::write(&path, r#"{"max_mode": "ask", "settings": {"keep_awake": false}}"#).unwrap();
        assert_eq!(read(&path).unwrap().max_mode, "ask");
        std::fs::write(&path, r#"{"max_mode": "yolo"}"#).unwrap();
        assert!(read(&path).is_err());
        std::fs::write(&path, r#"{"settings": {"keep_awake": "no"}}"#).unwrap();
        assert!(read(&path).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_tighter_limit_wins() {
        assert_eq!(tighter("", "ask"), "ask");
        assert_eq!(tighter("full-access", "ask"), "ask");
        assert_eq!(tighter("ask", "auto"), "ask");
        assert_eq!(tighter("", ""), "");
    }
}
