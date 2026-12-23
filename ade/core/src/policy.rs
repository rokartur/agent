//! The managed policy file an administrator installs where the user cannot write: it locks settings and caps the
//! permission mode of every session.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;

#[cfg(target_os = "macos")]
pub const PATH: &str = "/Library/Application Support/Agent/policy.json";
/// Not `%ProgramData%`: the user sets that variable, and could point it at a policy of their own.
#[cfg(windows)]
pub const PATH: &str = r"C:\ProgramData\Agent\policy.json";
#[cfg(target_os = "linux")]
pub const PATH: &str = "/etc/agent/policy.json";

/// The policy file this process reads. A debug build, which is never shipped, takes another one from `ADE_POLICY_FILE`,
/// so a test of the built app installs a policy without writing to the system's folders.
pub fn file() -> PathBuf {
    #[cfg(debug_assertions)]
    if let Some(path) = std::env::var_os("ADE_POLICY_FILE") {
        return path.into();
    }
    PATH.into()
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Policy {
    #[serde(skip)]
    pub organization: String,
    #[serde(skip)]
    pub clients: Option<Vec<String>>,
    #[serde(skip)]
    pub allowed_drivers: Option<Vec<String>>,
    #[serde(skip)]
    pub updates: UpdateLimits,
    #[serde(skip)]
    pub browser_cookie_import: Option<bool>,
    #[serde(skip)]
    pub support_url: Option<String>,
    #[serde(skip)]
    pub defaults: Value,
    /// The loosest permission mode a session may run in, such as `ask`; empty leaves the mode free.
    pub max_mode: String,
    #[serde(rename = "worktreeLayoutCommands")]
    pub worktree_layout_commands: Option<bool>,
    /// A managed denial takes precedence over device settings.
    #[serde(rename = "previewTunnel")]
    pub preview_tunnel: Option<bool>,
    /// A managed denial prevents receiving and running webhook tasks, including queued deliveries.
    #[serde(rename = "webhookTasks")]
    pub webhook_tasks: Option<bool>,
    /// Settings in the shape of `settings.json`; each key set here wins over every other layer and cannot be changed.
    pub settings: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Managed {
    schema_version: u32,
    organization: String,
    support_url: Option<String>,
    #[serde(default)]
    settings: std::collections::BTreeMap<String, Entry>,
    #[serde(default)]
    limits: Limits,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    value: Value,
    locked: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateMode {
    Auto,
    Off,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct UpdateLimits {
    pub mode: Option<UpdateMode>,
    pub allow_nightly: Option<bool>,
    pub feed_url: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
struct ProviderLimits {
    allowed_drivers: Option<Vec<String>>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
struct Limits {
    max_runtime_mode: String,
    providers: ProviderLimits,
    updates: UpdateLimits,
    browser_cookie_import: Option<bool>,
    clients: Option<Vec<String>>,
    webhook_tasks: Option<bool>,
    preview_tunnel: Option<bool>,
    worktree_layout_commands: Option<bool>,
    linked_environments: Option<bool>,
    telemetry: Option<bool>,
}

impl Policy {
    pub fn allows(&self, client: &str) -> bool {
        self.clients.as_ref().is_none_or(|list| list.iter().any(|name| name == client))
    }

    pub fn allows_driver(&self, id: &str) -> bool {
        self.allowed_drivers.as_ref().is_none_or(|drivers| drivers.iter().any(|driver| driver == id))
    }

    /// Who set the policy, as every refusal names them: the organization with its support page, or the file.
    pub fn owner(&self) -> String {
        if self.organization.is_empty() {
            return file().display().to_string();
        }
        match &self.support_url {
            Some(url) => format!("{} ({url})", self.organization),
            None => self.organization.clone(),
        }
    }

    /// The refusal of a change to something the policy sets.
    pub fn manages(&self, what: &str) -> String {
        format!("{} manages {what}.", self.owner())
    }
}

fn managed(doc: Managed) -> Result<Policy, String> {
    if doc.schema_version != 1 || doc.organization.trim().is_empty() || doc.organization.contains(char::is_control) {
        return Err("Expected schemaVersion 1 and a non-empty organization".into());
    }
    if let Some(raw) = &doc.support_url {
        let url = url::Url::parse(raw).map_err(|_| "Invalid supportUrl")?;
        if url.scheme() != "https" || url.host_str().is_none() || !url.username().is_empty() || url.password().is_some() || raw.contains(char::is_control) {
            return Err("supportUrl must be an HTTPS URL without credentials".into());
        }
    }
    let mut limits = doc.limits;
    if let Some(raw) = &mut limits.updates.feed_url {
        let url = url::Url::parse(raw).map_err(|_| "Invalid updates.feedUrl")?;
        if url.scheme() != "https"
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || raw.contains(char::is_control)
            || raw.contains(['{', '}', '[', ']', '\\'])
        {
            return Err("updates.feedUrl must be an HTTPS directory without credentials, query or fragment".into());
        }
        *raw = format!("{}/", url.as_str().trim_end_matches('/'));
    }
    if let Some(clients) = &limits.clients
        && clients.iter().any(|c| !matches!(c.as_str(), "desktop" | "local-browser" | "remote"))
    {
        return Err("Unknown client in limits.clients".into());
    }
    if let Some(drivers) = &limits.providers.allowed_drivers
        && drivers.iter().any(|id| id.is_empty() || id.len() > 64 || !id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-'))
    {
        return Err("Invalid driver ID in limits.providers.allowedDrivers".into());
    }
    let mut policy = Policy {
        allowed_drivers: limits.providers.allowed_drivers,
        updates: limits.updates,
        browser_cookie_import: limits.browser_cookie_import,
        clients: limits.clients,
        organization: doc.organization,
        support_url: doc.support_url,
        max_mode: match limits.max_runtime_mode.as_str() {
            "approval-required" => "ask".into(),
            "auto-accept-edits" => "accept-edits".into(),
            _ => limits.max_runtime_mode,
        },
        webhook_tasks: limits.webhook_tasks,
        preview_tunnel: limits.preview_tunnel,
        worktree_layout_commands: limits.worktree_layout_commands,
        ..Default::default()
    };
    for (key, entry) in doc.settings {
        if key == "observability" {
            return Err("Policy cannot set observability endpoints".into());
        }
        let layer = if entry.locked { &mut policy.settings } else { &mut policy.defaults };
        layer[key] = entry.value;
    }
    if limits.telemetry == Some(false) {
        policy.settings["telemetry"] = Value::Bool(false);
    }
    if limits.linked_environments == Some(false) {
        policy.settings["linked_environments"] = Value::Bool(false);
    }
    Ok(policy)
}

pub fn parse(value: Value) -> Result<Policy, String> {
    let policy: Policy =
        if value.get("schemaVersion").is_some() { managed(serde_json::from_value(value).map_err(|e| e.to_string())?)? } else { serde_json::from_value(value).map_err(|e| e.to_string())? };
    if !policy.max_mode.is_empty() && !crate::event::mode_within(&policy.max_mode, "full-access") {
        return Err(format!("max_mode {} is not a permission mode", policy.max_mode));
    }
    let keys = serde_json::to_value(crate::store::Settings::default()).map_err(|e| e.to_string())?;
    for (locked, layer) in [(true, &policy.settings), (false, &policy.defaults)] {
        if layer.is_null() {
            continue;
        }
        for (key, value) in layer.as_object().ok_or("settings must be an object")? {
            let valid = match key.as_str() {
                "providers" | "worktreeCleanup" | "observability" | "background_activity" => value.is_object() && locked,
                "agent_feedback" => locked && matches!(value.as_str(), Some("auto" | "off" | "on-request")),
                "attachedFolders" => locked && value.is_array(),
                "disabledSkills" => locked && (value.is_array() || value.is_object()),
                "permission_mode" => locked && value.as_str().is_some_and(|mode| crate::event::mode_within(mode, "full-access")),
                "permissions" => locked && value.is_object(),
                "fastWorktreeCheckout" => value.is_boolean(),
                "telemetry" | "worktreeLayoutCommands" | "linked_environments" | "previewTunnel" => value.is_boolean() && locked,
                _ => keys.get(key).is_some() && !value.is_null(),
            };
            if !valid {
                return Err(format!("Unknown or invalid policy setting: {key}"));
            }
        }
        crate::store::resolve(&[layer])?;
    }
    Ok(policy)
}

// A plain Value silently keeps the last occurrence. Reject ambiguity before decoding
// either policy schema, including objects inside settings arrays.
struct Document(Value);

impl<'de> Deserialize<'de> for Document {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = Document;

            fn expecting(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                out.write_str("a policy document without duplicate keys")
            }
            fn visit_map<M: serde::de::MapAccess<'de>>(self, mut source: M) -> Result<Document, M::Error> {
                let mut object = serde_json::Map::new();
                while let Some(key) = source.next_key::<String>()? {
                    if object.contains_key(&key) {
                        return Err(serde::de::Error::custom("duplicate policy key"));
                    }
                    object.insert(key, source.next_value::<Document>()?.0);
                }
                Ok(Document(Value::Object(object)))
            }
            fn visit_seq<S: serde::de::SeqAccess<'de>>(self, mut source: S) -> Result<Document, S::Error> {
                let mut values = Vec::new();
                while let Some(item) = source.next_element::<Document>()? {
                    values.push(item.0);
                }
                Ok(Document(Value::Array(values)))
            }
            fn visit_unit<E>(self) -> Result<Document, E> {
                Ok(Document(Value::Null))
            }
            fn visit_bool<E>(self, value: bool) -> Result<Document, E> {
                Ok(Document(value.into()))
            }
            fn visit_str<E>(self, value: &str) -> Result<Document, E> {
                Ok(Document(value.into()))
            }
            fn visit_i64<E>(self, value: i64) -> Result<Document, E> {
                Ok(Document(value.into()))
            }
            fn visit_u64<E>(self, value: u64) -> Result<Document, E> {
                Ok(Document(value.into()))
            }
            fn visit_f64<E>(self, value: f64) -> Result<Document, E> {
                Ok(Document(value.into()))
            }
        }
        deserializer.deserialize_any(Visitor)
    }
}

/// Read the same JSON for policy check, template generation and application startup.
pub fn read_document(path: &Path) -> Result<Option<Value>, String> {
    let doc = crate::store::read_json::<Document>(path)?;
    if doc.is_none() && path.symlink_metadata().is_ok_and(|info| info.is_symlink()) {
        return Err(format!("{}: policy link has no readable target", path.display()));
    }
    Ok(doc.map(|document| document.0))
}

#[cfg(target_os = "macos")]
fn native() -> Result<Option<Value>, String> {
    const FILE: &str = "/Library/Managed Preferences/com.rokartur.agent.plist";
    managed_preferences(Path::new(FILE))
}

#[cfg(target_os = "macos")]
fn managed_preferences(path: &Path) -> Result<Option<Value>, String> {
    let source = path.display();
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && !path.is_symlink() => return Ok(None),
        Err(e) => return Err(format!("{source}: {e}")),
    };
    let prefs = plist::Value::from_reader(file).map_err(|e| format!("{source}: {e}"))?;
    let Some(raw) = prefs.as_dictionary().ok_or("Expected managed preferences dictionary")?.get("Policy") else { return Ok(None) };
    serde_json::from_str::<Document>(raw.as_string().ok_or("Managed Policy must contain JSON text")?).map(|doc| Some(doc.0)).map_err(|e| format!("{source}: {e}"))
}
#[cfg(windows)]
fn native() -> Result<Option<Value>, String> {
    registry(windows_registry::LOCAL_MACHINE, r"SOFTWARE\Policies\Rokartur\Agent")
}

#[cfg(windows)]
fn registry(root: &windows_registry::Key, path: &str) -> Result<Option<Value>, String> {
    let value = root.open(path).and_then(|k| k.get_string("Policy"));
    match value {
        Ok(s) => serde_json::from_str::<Document>(&s).map(|doc| Some(doc.0)).map_err(|e| format!("Registry Policy: {e}")),
        Err(e) if e.code().0 as u32 == 0x80070002 => Ok(None),
        Err(e) => Err(format!("Registry Policy: {e}")),
    }
}
#[cfg(target_os = "linux")]
fn native() -> Result<Option<Value>, String> {
    Ok(None)
}

fn select(file: Option<Value>, native: Option<Value>) -> Result<Option<(String, Value)>, String> {
    match (file, native) {
        (Some(_), Some(_)) => Err("Both native policy and a policy file are installed. Choose one source.".into()),
        (Some(doc), None) => Ok(Some((self::file().display().to_string(), doc))),
        (None, Some(doc)) => Ok(Some(("managed preferences / registry".into(), doc))),
        _ => Ok(None),
    }
}
pub fn installed() -> Result<Option<(String, Value)>, String> {
    select(read_document(&file())?, native()?)
}
pub fn read(path: &Path) -> Result<Policy, String> {
    let doc = if path == file() { installed()?.map(|(_, doc)| doc) } else { read_document(path)? };
    doc.map(parse).transpose().map(Option::unwrap_or_default).map_err(|e| format!("{}: {e}", path.display()))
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
        std::fs::write(&path, r#"{"webhookTasks":false,"worktreeLayoutCommands":false}"#).unwrap();
        assert_eq!(read(&path).unwrap().webhook_tasks, Some(false));
        assert_eq!(read(&path).unwrap().worktree_layout_commands, Some(false));
        std::fs::write(&path, r#"{"max_mode": "ask", "settings": {"keep_awake": false}}"#).unwrap();
        assert_eq!(read(&path).unwrap().max_mode, "ask");
        std::fs::write(&path, r#"{"max_mode": "yolo"}"#).unwrap();
        assert!(read(&path).is_err());
        std::fs::write(&path, r#"{"settings": {"keep_awake": "no"}}"#).unwrap();
        assert!(read(&path).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ambiguous_json_and_unreadable_sources_never_become_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("policy.json");
        assert!(read(dir.path()).is_err());
        for text in [
            r#"{"max_mode":"ask","max_mode":"full-access"}"#,
            r#"{"settings":{"keep_awake":true,"keep_\u0061wake":false}}"#,
            r#"{"settings":{"attachedFolders":[{"name":"one","name":"two"}]}}"#,
            r#"{"schemaVersion":1,"organization":"Org","limits":{"clients":[],"clients":["desktop"]}}"#,
        ] {
            std::fs::write(&path, text).unwrap();
            assert!(read(&path).unwrap_err().contains("duplicate policy key"));
        }
        std::fs::write(&path, "{").unwrap();
        assert!(read(&path).is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.path().join("missing"), dir.path().join("linked")).unwrap();
            assert!(read(&dir.path().join("linked")).is_err());
        }
    }

    #[test]
    fn the_tighter_limit_wins() {
        assert_eq!(tighter("", "ask"), "ask");
        assert_eq!(tighter("full-access", "ask"), "ask");
        assert_eq!(tighter("ask", "auto"), "ask");
        assert_eq!(tighter("", ""), "");
    }
}

#[cfg(test)]
mod managed_tests {
    use super::*;
    use serde_json::json;
    #[cfg(target_os = "macos")]
    #[test]
    fn managed_preferences_accept_only_one_unambiguous_json_document() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("com.rokartur.agent.plist");
        assert!(managed_preferences(&file).unwrap().is_none());
        let write = |policy: plist::Value| {
            let mut fields = plist::Dictionary::new();
            fields.insert("Policy".into(), policy);
            plist::Value::Dictionary(fields).to_file_binary(&file).unwrap();
        };
        write(plist::Value::Boolean(false));
        assert!(managed_preferences(&file).is_err());
        write(plist::Value::String(r#"{"settings":{},"settings":{}}"#.into()));
        assert!(managed_preferences(&file).is_err());
        let doc = json!({"schemaVersion":1,"organization":"Org","supportUrl":"https://example.org/help"});
        write(plist::Value::String(doc.to_string()));
        assert!(select(Some(doc.clone()), managed_preferences(&file).unwrap()).is_err());
        let (_, selected) = select(None, managed_preferences(&file).unwrap()).unwrap().unwrap();
        assert_eq!(parse(selected).unwrap().owner(), "Org (https://example.org/help)");
    }

    /// `native` reads the same key under HKEY_LOCAL_MACHINE; a value there would reach every other test's store.
    #[cfg(windows)]
    #[test]
    fn a_registry_policy_is_one_unambiguous_json_text() {
        let path = format!(r"Software\Rokartur\AgentPolicyTest-{}", std::process::id());
        let root = windows_registry::CURRENT_USER;
        assert_eq!(registry(root, &path).unwrap(), None, "no key");
        let key = root.create(&path).unwrap();
        assert_eq!(registry(root, &path).unwrap(), None, "a key without the value");
        let doc = json!({"schemaVersion":1,"organization":"Org","supportUrl":"https://example.org/help"});
        key.set_string("Policy", doc.to_string()).unwrap();
        let read = registry(root, &path).unwrap();
        assert!(select(Some(doc), read.clone()).is_err(), "a file beside it");
        assert_eq!(parse(select(None, read).unwrap().unwrap().1).unwrap().owner(), "Org (https://example.org/help)");
        for text in ["{", r#"{"settings":{},"settings":{}}"#] {
            key.set_string("Policy", text).unwrap();
            assert!(registry(root, &path).unwrap_err().starts_with("Registry Policy: "), "{text}");
        }
        key.set_u32("Policy", 1).unwrap();
        assert!(registry(root, &path).is_err(), "not text");
        root.remove_tree(&path).unwrap();
    }

    #[test]
    fn rejects_ambiguous_sources_and_unknown_limits() {
        assert!(select(Some(json!({})), Some(json!({}))).is_err());
        for doc in [
            json!({"settings":{"keep_awke":true}}),
            json!({"schemaVersion":1,"organization":"A","limits":{"unknown":false}}),
            json!({"schemaVersion":1,"organization":"A","supportUrl":"javascript:alert(1)"}),
            json!({"schemaVersion":1}),
        ] {
            assert!(parse(doc).is_err())
        }
    }
    #[test]
    fn managed_updates_accept_only_a_fixed_https_directory_and_known_modes() {
        let load = |updates: Value| parse(json!({"schemaVersion":1,"organization":"Org","limits":{"updates":updates}}));
        let policy = load(json!({"mode":"auto","allowNightly":false,"feedUrl":"https://example.org/agent"})).unwrap();
        assert_eq!(policy.updates.feed_url.as_deref(), Some("https://example.org/agent/"));
        assert_eq!(policy.updates.allow_nightly, Some(false));
        assert_eq!(policy.updates.mode, Some(UpdateMode::Auto));
        for url in ["file:///tmp", "http://example.org", "https://name@example.org", "https://example.org/?q=a", "https://example.org/#a"] {
            assert!(load(json!({"feedUrl":url})).is_err());
        }
        assert!(load(json!({"mode":"unknown"})).is_err());
    }

    #[test]
    fn desktop_only_policy_rejects_other_clients() {
        let policy = parse(json!({"schemaVersion":1,"organization":"Org","limits":{"clients":["desktop"]}})).unwrap();
        assert!(policy.allows("desktop") && !policy.allows("remote") && !policy.allows("local-browser"));
        assert!(parse(json!({"schemaVersion":1,"organization":"Org","limits":{"clients":["unknown"]}})).is_err());
    }

    #[test]
    fn locks_are_distinct_from_recommended_defaults() {
        let policy=parse(json!({"schemaVersion":1,"organization":"Org","supportUrl":"https://example.org/help","limits":{"maxRuntimeMode":"approval-required","linkedEnvironments":false},"settings":{"keep_awake":{"value":true,"locked":false},"enter_sends":{"value":false,"locked":true}}})).unwrap();
        assert_eq!(policy.owner(), "Org (https://example.org/help)");
        assert_eq!(policy.max_mode, "ask");
        assert_eq!(policy.settings["linked_environments"], false);
        let user = json!({"keep_awake":false,"enter_sends":true});
        let settings = crate::store::resolve(&[&policy.settings, &user, &policy.defaults]).unwrap();
        assert!(!settings.keep_awake && !settings.enter_sends);
        assert!(crate::store::resolve(&[&policy.defaults]).unwrap().keep_awake);
    }
}
