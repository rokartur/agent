//! `devices.json` in the app's store: this computer's device settings and its SSH device hosts. They belong to this
//! device, not to a host, a project or a session. A key this version does not know stays as it is, and so does a
//! host entry it cannot read. Nothing here is a secret: SSH logs in with the user's own keys and agent.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use super::model::{HostConfig, LOCAL};

const FILE: &str = "devices.json";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Config {
    /// "Use devices". Off until the user turns it on: before, no device tool runs.
    pub enabled: bool,
    /// "Agents can use devices", apart from `enabled`: turning devices on grants agents nothing.
    pub agent_access: bool,
    pub onboarding_completed: bool,
    pub hosts: Vec<HostConfig>,
    /// Host entries this version cannot read, kept as they are.
    pub unreadable_hosts: Vec<Value>,
    /// Keys this version does not know.
    pub rest: Map<String, Value>,
}

pub fn path(root: &Path) -> PathBuf {
    root.join(FILE)
}

pub fn load(root: &Path) -> Result<Config, String> {
    let path = path(root);
    let document = match std::fs::read_to_string(&path) {
        Ok(text) => match serde_json::from_str::<Value>(&text) {
            Ok(Value::Object(map)) => map,
            Ok(_) => return Err(format!("{} is not a JSON object. Devices stay off until it is fixed or removed.", path.display())),
            Err(error) => return Err(format!("{} is broken: {error}. Devices stay off until it is fixed or removed.", path.display())),
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Map::new(),
        Err(error) => return Err(format!("Cannot read {}: {error}.", path.display())),
    };
    Ok(from_document(document))
}

fn from_document(mut document: Map<String, Value>) -> Config {
    let mut flag = |key: &str| document.remove(key).and_then(|value| value.as_bool()).unwrap_or(false);
    let (enabled, agent_access, onboarding_completed) = (flag("enabled"), flag("agent_access"), flag("onboarding_completed"));
    let mut hosts: Vec<HostConfig> = Vec::new();
    let mut unreadable_hosts = Vec::new();
    let listed = match document.remove("hosts") {
        Some(Value::Array(items)) => items,
        _ => Vec::new(),
    };
    for value in listed {
        match serde_json::from_value::<HostConfig>(value.clone()) {
            Ok(host) if validate_host(&host).is_ok() && !hosts.iter().any(|known| known.id() == host.id()) => hosts.push(host),
            _ => unreadable_hosts.push(value),
        }
    }
    Config { enabled, agent_access, onboarding_completed, hosts, unreadable_hosts, rest: document }
}

fn to_document(config: &Config) -> Value {
    let mut document = config.rest.clone();
    document.insert("enabled".into(), json!(config.enabled));
    document.insert("agent_access".into(), json!(config.agent_access));
    document.insert("onboarding_completed".into(), json!(config.onboarding_completed));
    let mut hosts: Vec<Value> = config.hosts.iter().filter_map(|host| serde_json::to_value(host).ok()).collect();
    hosts.extend(config.unreadable_hosts.iter().cloned());
    document.insert("hosts".into(), Value::Array(hosts));
    Value::Object(document)
}

pub fn save(root: &Path, config: &Config) -> Result<(), String> {
    std::fs::create_dir_all(root).map_err(|error| format!("Cannot create {}: {error}. Nothing was changed.", root.display()))?;
    write_private(&path(root), &format!("{:#}\n", to_document(config)))
}

/// A temp file beside the target, private before anything is written, then renamed over it: a reader sees the old
/// file or the new one.
fn write_private(path: &Path, text: &str) -> Result<(), String> {
    let temp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    let failed = |error: std::io::Error| format!("Cannot write {}: {error}. The file is unchanged.", path.display());
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut out = options.open(&temp).map_err(failed)?;
    out.write_all(text.as_bytes()).and_then(|()| out.sync_all()).and_then(|()| std::fs::rename(&temp, path)).map_err(|error| {
        let _ = std::fs::remove_file(&temp);
        failed(error)
    })
}

/// A host id names the host in commands and files: letters, digits, `_` and `-`, starting with a letter or digit.
pub fn valid_host_id(id: &str) -> Result<(), String> {
    let ok = !id.is_empty() && id.len() <= 64 && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-') && id.as_bytes()[0].is_ascii_alphanumeric();
    if !ok {
        return Err(format!("{id:?} is not a host id. Use letters, digits, - and _, starting with a letter or digit."));
    }
    if id == LOCAL {
        return Err("The id local names this machine. Pick another.".into());
    }
    Ok(())
}

pub fn valid_label(label: &str) -> Result<(), String> {
    if label.trim().is_empty() || label.chars().count() > 64 || label.chars().any(char::is_control) {
        return Err("A host's name is 1 to 64 characters on one line.".into());
    }
    Ok(())
}

/// What `ssh` takes as its destination: an alias or `user@host`, never something it could read as an option or a
/// shell could expand.
pub fn valid_ssh_target(target: &str) -> Result<(), String> {
    let ok = !target.is_empty()
        && target.len() <= 255
        && !target.starts_with('-')
        && target.chars().all(|c| !c.is_whitespace() && !c.is_control() && !matches!(c, '\'' | '"' | '`' | '$' | ';' | '&' | '|' | '<' | '>' | '(' | ')' | '\\' | '*' | '?' | '!'));
    if !ok {
        return Err(format!("{target:?} is not an SSH destination. Use an alias from ~/.ssh/config or user@host."));
    }
    Ok(())
}

pub fn valid_identity_file(file: &str) -> Result<(), String> {
    let ok = !file.is_empty() && file.len() <= 1024 && !file.chars().any(char::is_control) && !file.starts_with('-') && (file.starts_with("~/") || Path::new(file).is_absolute());
    if !ok {
        return Err(format!("{file:?} is not a key file path. Give the full path, such as ~/.ssh/id_ed25519."));
    }
    Ok(())
}

pub fn validate_host(host: &HostConfig) -> Result<(), String> {
    valid_host_id(host.id())?;
    valid_label(host.label())?;
    match host {
        HostConfig::Ssh { target, identity_file, port, .. } => {
            valid_ssh_target(target)?;
            if let Some(file) = identity_file {
                valid_identity_file(file)?;
            }
            if *port == Some(0) {
                return Err("The SSH port is 1 to 65535.".into());
            }
        }
    }
    Ok(())
}

/// A free id for a new host named `label`: its letters, then a number when taken.
pub fn new_host_id(label: &str, taken: &[&str]) -> String {
    let mut base: String = label
        .chars()
        .filter_map(|c| {
            if c.is_ascii_alphanumeric() {
                Some(c.to_ascii_lowercase())
            } else if c == ' ' || c == '-' || c == '_' {
                Some('-')
            } else {
                None
            }
        })
        .collect();
    base = base.trim_matches('-').chars().take(40).collect();
    if base.is_empty() || base == LOCAL || !base.as_bytes()[0].is_ascii_alphanumeric() {
        base = format!("host-{base}").trim_end_matches('-').to_string();
    }
    if !taken.contains(&base.as_str()) {
        return base;
    }
    (2..).map(|n| format!("{base}-{n}")).find(|id| !taken.contains(&id.as_str())).unwrap_or(base)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ssh(id: &str, target: &str) -> HostConfig {
        HostConfig::Ssh { id: id.into(), label: "Mac mini".into(), target: target.into(), identity_file: None, port: None }
    }

    #[test]
    fn settings_start_off_and_keep_what_this_version_does_not_know() {
        let dir = tempfile::tempdir().unwrap();
        let config = load(dir.path()).unwrap();
        assert!(!config.enabled && !config.agent_access && !config.onboarding_completed && config.hosts.is_empty());
        std::fs::write(
            path(dir.path()),
            r#"{"enabled": true, "future": {"x": 1}, "hosts": [{"kind": "ssh", "id": "mini", "label": "Mini", "target": "me@mini", "identity_file": null, "port": 22}, {"kind": "simlock", "id": "pool"}]}"#,
        )
        .unwrap();
        let mut config = load(dir.path()).unwrap();
        assert!(config.enabled && !config.agent_access && config.hosts.len() == 1 && config.unreadable_hosts.len() == 1);
        config.agent_access = true;
        save(dir.path(), &config).unwrap();
        let saved: Value = serde_json::from_str(&std::fs::read_to_string(path(dir.path())).unwrap()).unwrap();
        assert_eq!(saved["future"], json!({"x": 1}));
        assert_eq!(saved["agent_access"], json!(true));
        assert_eq!(saved["hosts"].as_array().unwrap().len(), 2, "a host this version cannot read stays in the file");
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(path(dir.path())).unwrap().permissions()) & 0o777, 0o600);
    }

    #[test]
    fn a_broken_file_is_an_error_and_a_load_never_rewrites_it() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(path(dir.path()), "{broken").unwrap();
        assert!(load(dir.path()).unwrap_err().contains("is broken"));
        assert_eq!(std::fs::read_to_string(path(dir.path())).unwrap(), "{broken");
    }

    #[test]
    fn host_fields_are_checked_before_anything_runs_or_is_saved() {
        assert!(validate_host(&ssh("mini", "me@mini.local")).is_ok());
        assert!(validate_host(&ssh("local", "me@mini")).is_err(), "local names this machine");
        assert!(validate_host(&ssh("-x", "me@mini")).is_err());
        for target in ["-oProxyCommand=evil", "me@mini;rm", "a b", "", "$(id)", "x`id`", "a\nb"] {
            assert!(validate_host(&ssh("mini", target)).is_err(), "{target:?}");
        }
        let keyed = |file: &str| HostConfig::Ssh { id: "mini".into(), label: "Mini".into(), target: "mini".into(), identity_file: Some(file.into()), port: Some(22) };
        assert!(validate_host(&keyed("~/.ssh/id_ed25519")).is_ok());
        assert!(validate_host(&keyed("id_ed25519")).is_err() && validate_host(&keyed("-i")).is_err());
        let portless = HostConfig::Ssh { id: "mini".into(), label: "Mini".into(), target: "mini".into(), identity_file: None, port: Some(0) };
        assert!(validate_host(&portless).is_err());
    }

    #[test]
    fn a_new_host_gets_a_free_id_from_its_name() {
        assert_eq!(new_host_id("Mac mini (office)", &[]), "mac-mini-office");
        assert_eq!(new_host_id("Mac mini", &["mac-mini"]), "mac-mini-2");
        assert_eq!(new_host_id("Local", &[]), "host-local");
        assert_eq!(new_host_id("Łódź", &[]), "d");
        assert_eq!(new_host_id("!!!", &[]), "host");
        assert!(valid_host_id(&new_host_id("!!!", &[])).is_ok());
    }
}
