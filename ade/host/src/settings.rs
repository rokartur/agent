//! The settings page's commands (#511): the keys generated from `Settings` with their values across the layers, and a
//! write to this device's `settings.json` or a project's override. Both files keep the format of 0.1.138 and older.

use std::path::Path;
use std::sync::Mutex;

use ade_core::event::SECRET;
use ade_core::log::redact;
use ade_core::settings_page::{Key, Layer, choices, marker, mcp_server, parse, schema, set, text};
use ade_core::store::{Layers, Settings, Store};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use crate::shell::State;

#[derive(Debug, Serialize, specta::Type)]
pub struct SettingsView {
    /// The generated pages, then Environment, and Appearance at device scope.
    pub pages: Vec<SettingsGroup>,
    /// Project path, setting path and safe scalar display value, in project order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub project_overrides: Vec<(String, Vec<String>, String)>,
    /// The MCP servers every session gets, as the scope sees them.
    pub mcp_servers: Vec<McpEntry>,
    pub diagnostics: Diagnostics,
    /// Where a change goes, in words.
    pub notice: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct SettingsGroup {
    pub title: String,
    pub note: Option<String>,
    pub fields: Vec<SettingField>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct McpEntry {
    pub name: String,
    /// Its http URL, or its command line.
    pub target: String,
}

#[derive(Debug, Serialize, specta::Type)]
pub struct Diagnostics {
    /// The app's version, OS and architecture.
    pub version: String,
    /// The mode cap `policy.json` sets, in words.
    pub policy: String,
    pub log: String,
    /// The log's last lines.
    pub tail: String,
}

/// A triage session made and the prompt that starts it.
#[derive(Debug, Serialize, specta::Type)]
pub struct Triage {
    pub id: String,
    pub prompt: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    Switch,
    Number,
    /// A number without a fraction.
    Whole,
    Choice,
    /// A string, a comma list or `KEY=value` pairs, typed as text.
    Text,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct SettingField {
    pub path: Vec<String>,
    pub label: String,
    pub kind: FieldKind,
    pub choices: Vec<String>,
    /// The value in effect: the first layer that sets it, else the default.
    pub value: Value,
    /// The scope's own value as text, for a text field; empty when the scope does not set it.
    pub own: String,
    /// Whether the scope itself sets the key, so it can go back to the layers under it.
    pub set_here: bool,
    /// Where the value comes from: "Overrides settings.json", "120, from settings.json".
    pub marker: String,
    pub locked: bool,
}

/// Host totals only, without collecting process names or paths.
#[derive(Debug, Serialize)]
pub struct MachineLoad {
    /// Percent of all cores together.
    pub cpu: Option<f32>,
    pub cores: usize,
    pub memory: Option<Space>,
    pub disk: Option<Space>,
}

/// Bytes in use out of all there are.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Space {
    pub used: u64,
    pub total: u64,
}

fn machine_load() -> MachineLoad {
    let space = |used: u64, total: u64| (total != 0).then(|| Space { used: used.min(total), total });
    let mut system = sysinfo::System::new();
    system.refresh_cpu_usage();
    system.refresh_memory();
    let memory = space(system.used_memory(), system.total_memory());
    let disks = sysinfo::Disks::new_with_refreshed_list();
    let root = std::env::current_dir().ok().and_then(|path| path.ancestors().last().map(std::path::Path::to_path_buf));
    let disk = disks.list().iter().find(|disk| Some(disk.mount_point()) == root.as_deref()).and_then(|disk| space(disk.total_space().saturating_sub(disk.available_space()), disk.total_space()));
    std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
    system.refresh_cpu_usage();
    let cpu = (!system.cpus().is_empty()).then(|| system.global_cpu_usage().clamp(0.0, 100.0));
    MachineLoad { cpu, cores: system.cpus().len(), memory, disk }
}

/// Queried only while a visible details panel asks for machine load.
pub async fn thread_machine_load() -> Result<MachineLoad, String> {
    crate::shell::task::spawn_blocking(machine_load).await.map_err(|error| error.to_string())
}

#[cfg(test)]
#[test]
fn thread_machine_load_reports_host_totals_only() {
    let load = machine_load();
    assert!(load.cores > 0 && load.cpu.is_some_and(|cpu| (0.0..=100.0).contains(&cpu)));
    for space in [&load.memory, &load.disk].into_iter().flatten() {
        assert!(space.used <= space.total && space.total > 0);
    }
    assert!(load.memory.is_some());
}

/// Who manages this computer, for every place the policy locks. Without a policy there is none.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct ManagedPolicy {
    /// The organization, or the policy file when it names none.
    pub owner: String,
    pub support_url: Option<String>,
    /// The update channels a user may pick; none while updates are off.
    pub channels: Vec<crate::updates::Channel>,
}

fn managed(policy: &ade_core::policy::Policy) -> Option<ManagedPolicy> {
    (*policy != ade_core::policy::Policy::default()).then(|| ManagedPolicy {
        owner: if policy.organization.is_empty() { policy.owner() } else { policy.organization.clone() },
        support_url: policy.support_url.clone(),
        channels: crate::updates::allowed_channels(&policy.updates),
    })
}

pub fn managed_policy(store: State<Mutex<Store>>) -> Option<ManagedPolicy> {
    managed(&store.lock().unwrap().policy)
}

/// The generated pages for `project`'s override, or for `settings.json` when None.
pub fn settings_view(store: State<Mutex<Store>>, project: Option<String>) -> SettingsView {
    view(&store.lock().unwrap(), project.as_deref())
}

/// The pages as this window and a linked computer (`linked_hosts/settings.rs`) read them.
pub(crate) fn view(store: &Store, project: Option<&str>) -> SettingsView {
    let defaults = serde_json::to_value(Settings::default()).expect("Settings serialize");
    let layers = layers(store, project, &defaults);
    let group = |title: String, note: Option<&str>, keys: &[Key]| SettingsGroup { title, note: note.map(str::to_string), fields: keys.iter().map(|key| field(store, key, &layers)).collect() };
    let mut pages: Vec<SettingsGroup> = schema(&defaults).into_iter().map(|(title, keys)| group(title, None, &keys)).collect();
    // By name, whether serde_json sorts an object's keys or, as another crate of the tree may ask it to, keeps their order.
    pages.iter_mut().for_each(|page| page.fields.sort_by(|a, b| a.path.cmp(&b.path)));
    if project.is_some() {
        for page in &mut pages {
            page.fields.retain(|field| project_key(&field.path));
        }
    }
    let general = pages.iter_mut().find(|page| page.title == "General");
    let browser = general.and_then(|page| {
        let index = page.fields.iter().position(|field| field.path == ["enableAgentBrowserAccess"])?;
        Some(page.fields.remove(index))
    });
    if let Some(mut field) = browser {
        field.label = "Agent browser access".into();
        pages.push(SettingsGroup { title: "Browser".into(), note: None, fields: vec![field] });
    }
    if project.is_none()
        && let Some(general) = pages.iter_mut().find(|page| page.title == "General")
        && let Some(index) = general.fields.iter().position(|field| field.path == ["promptSuggestionsEnabled"])
    {
        let mut field = general.fields.remove(index);
        field.label = "Prompt suggestions".into();
        pages.push(SettingsGroup {
            title: "Sessions".into(),
            note: Some("Claude and Codex can predict your next message after a turn. This can use an extra model request. Restart an open Claude session for the provider to apply a change.".into()),
            fields: vec![field],
        });
    }
    let scripts = Key { path: vec!["defaultProjectScripts".to_string()], default: Value::Array(Vec::new()), choices: Vec::new() };
    if let Some(page) = pages.iter_mut().find(|page| page.title == "Worktree") {
        page.fields.push(field(store, &scripts, &layers));
    }
    let env = Key { path: vec!["env".to_string()], default: serde_json::json!({}), choices: Vec::new() };
    pages.push(group("Environment".to_string(), Some(ENV_NOTE), &[env]));
    // The window reads its appearance from settings.json, so the page shows only at device scope.
    if project.is_none() {
        let path = vec!["appearance".to_string()];
        let appearance = Key { choices: choices(&path, &defaults), path, default: serde_json::json!("system") };
        pages.push(group("Appearance".to_string(), None, &[appearance]));
    }
    let mcp_servers = mcp_servers_of(&layers).iter().map(entry).collect();
    let max_mode = &store.policy.max_mode;
    let diagnostics = Diagnostics {
        version: format!("{} on {} {}", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH),
        policy: if max_mode.is_empty() { "No mode limit".to_string() } else { format!("Sessions run in {max_mode} at most") },
        log: ade_core::log::log_path(&store.root).display().to_string(),
        tail: ade_core::log::tail(&ade_core::log::log_path(&store.root), 40),
    };
    let notice = match project {
        Some(project) => format!("Saved for {} only. These win over settings.json and the repo's agent.json.", name_of(project)),
        None => "Saved in settings.json on this device. A project's own settings win over these.".to_string(),
    };
    let mut project_overrides = Vec::new();
    if project.is_none() {
        let projects = store.projects();
        for row in pages.iter().flat_map(|page| &page.fields) {
            if row.locked || !project_key(&row.path) {
                continue;
            }
            for project in &projects {
                if let Some(value) = row.path.iter().try_fold(&project.settings, |v, key| v.get(key)).filter(|v| !v.is_null()) {
                    // Never expose arbitrary values from another project's environment or launch configuration.
                    let shown = match value {
                        Value::Bool(_) | Value::Number(_) => value.to_string(),
                        Value::String(s) if row.choices.contains(s) => s.clone(),
                        _ => String::new(),
                    };
                    project_overrides.push((project.path.clone(), row.path.clone(), shown));
                }
            }
        }
    }
    SettingsView { pages, project_overrides, mcp_servers, diagnostics, notice }
}

fn project_key(path: &[String]) -> bool {
    !matches!(path.first().map(String::as_str), Some("appearance" | "worktreesDirectory" | "previousWorktreesDirectories" | "enablePreviewTunnel" | "promptSuggestionsEnabled"))
}

pub fn reset_project_overrides(store: State<Mutex<Store>>, path: Vec<String>, projects: Vec<String>) -> Result<(), String> {
    let defaults = serde_json::to_value(Settings::default()).expect("Settings serialize");
    if !project_key(&path) || !(path == ["env"] || path == ["defaultProjectScripts"] || schema(&defaults).iter().any(|(_, keys)| keys.iter().any(|key| key.path == path))) {
        return Err("Choose a setting that projects can override.".into());
    }
    let path: Vec<&str> = path.iter().map(String::as_str).collect();
    store.lock().unwrap().reset_project_overrides(&path, &projects)
}

/// Sets the key at `path` in `project`'s override, or in `settings.json` when None; null goes back to the layers under.
pub fn set_setting(browsers: State<crate::browser::Browsers>, store: State<Mutex<Store>>, project: Option<String>, path: Vec<String>, value: Option<Value>) -> Result<(), String> {
    let mut store = store.lock().unwrap();
    write_value(&mut store, project.as_deref(), &path, value)?;
    stop_unused_forwards(&browsers, &store, &path);
    Ok(())
}

/// Ends the forwards of the preview tunnel once a change to `path` turned it off.
pub(crate) fn stop_unused_forwards(browsers: &crate::browser::Browsers, store: &Store, path: &[String]) {
    if path == ["enablePreviewTunnel"] && !store.settings(None).enable_preview_tunnel {
        browsers.stop_forwards();
    }
}

/// The one way a key is written by its value, from this window or from a linked computer.
pub(crate) fn write_value(store: &mut Store, project: Option<&str>, path: &[String], value: Option<Value>) -> Result<(), String> {
    let path: Vec<&str> = path.iter().map(String::as_str).collect();
    if path == ["defaultProjectScripts"]
        && let Some(entries) = &value
    {
        validate_project_scripts(entries)?;
    }
    if path == ["promptSuggestionsEnabled"] && project.is_some() {
        return Err("Manage prompt suggestions in device settings.".into());
    }
    if path == ["enablePreviewTunnel"] && project.is_some() {
        return Err("Manage preview tunnels in device settings.".into());
    }
    store.set_key(project, &path, value)
}

/// Sets a text field's key from what was typed: a comma list or `KEY=value` pairs when its default is one, else text.
pub fn set_setting_text(store: State<Mutex<Store>>, project: Option<String>, path: Vec<String>, typed: String) -> Result<(), String> {
    write_text(&mut store.lock().unwrap(), project.as_deref(), &path, &typed)
}

pub(crate) fn write_text(store: &mut Store, project: Option<&str>, path: &[String], typed: &str) -> Result<(), String> {
    if path == ["enablePreviewTunnel"] {
        return Err("Use the preview tunnel switch in device settings.".into());
    }
    if path == ["defaultProjectScripts"] {
        let value = if typed.trim().is_empty() {
            None
        } else {
            if typed.contains(SECRET) {
                return Err("Replace any masked values before saving project scripts.".into());
            }
            let entries: Value = serde_json::from_str(typed).map_err(|error| format!("Invalid project scripts: {error}"))?;
            validate_project_scripts(&entries)?;
            Some(entries)
        };
        return store.set_key(project, &["defaultProjectScripts"], value);
    }
    if path == ["env"] {
        let layers = store.layers(project.unwrap_or_default());
        let own = if project.is_some() { layers.project } else { layers.user };
        let value = environment(typed, &own["env"])?;
        return store.set_key(project, &["env"], value);
    }
    let defaults = serde_json::to_value(Settings::default()).expect("Settings serialize");
    let key = schema(&defaults).into_iter().flat_map(|(_, keys)| keys).find(|key| key.path == path).ok_or_else(|| format!("No setting {}", path.join(".")))?;
    let path: Vec<&str> = path.iter().map(String::as_str).collect();
    if typed.contains(SECRET) {
        return Err("Replace the masked value before saving this field, or edit it in settings.json.".into());
    }
    store.set_key(project, &path, parse(typed, &key.default))
}

/// A mask refers only to the same entry in the same scope. A malformed item cannot
/// silently disappear from the list or copy a device secret to another variable.
fn environment(typed: &str, own: &Value) -> Result<Option<Value>, String> {
    if typed.trim().is_empty() {
        return Ok(None);
    }
    let mut result = serde_json::Map::new();
    for (index, item) in typed.split(',').enumerate() {
        let invalid = || format!("Environment entry {} must be a unique KEY=value pair. No settings were changed.", index + 1);
        let (key, value) = item.split_once('=').ok_or_else(invalid)?;
        let (key, value) = (key.trim(), value.trim());
        if key.is_empty() || key.chars().any(|c| c.is_whitespace() || c.is_control()) || value.contains('\0') || result.contains_key(key) {
            return Err(invalid());
        }
        let value = if value == SECRET { own.get(key).and_then(Value::as_str).ok_or_else(invalid)? } else { value };
        result.insert(key.to_string(), Value::String(value.to_string()));
    }
    Ok(Some(Value::Object(result)))
}

/// Adds an MCP server, or replaces the one of the same name: an http server for a URL, else a command line.
pub fn add_mcp_server(store: State<Mutex<Store>>, project: Option<String>, name: String, target: String) -> Result<(), String> {
    add_server(&mut store.lock().unwrap(), project.as_deref(), &name, &target)
}

pub(crate) fn add_server(store: &mut Store, project: Option<&str>, name: &str, target: &str) -> Result<(), String> {
    let server = mcp_server(name.trim(), target.trim())?;
    let defaults = serde_json::to_value(Settings::default()).expect("Settings serialize");
    let mut servers = mcp_servers_of(&layers(store, project, &defaults));
    upsert_server(&mut servers, server)?;
    store.set_key(project, &["mcp_servers"], Some(Value::Array(servers)))
}

fn upsert_server(servers: &mut Vec<Value>, mut server: Value) -> Result<(), String> {
    let Some(known) = servers.iter_mut().find(|known| known["name"] == server["name"]) else {
        servers.push(server);
        return Ok(());
    };
    if ["url", "command", "args"].iter().all(|key| known[key] == server[key]) {
        return Ok(());
    }
    let has_credentials = ["env", "headers"].iter().any(|key| !known[key].is_null() && !known[key].as_array().is_some_and(Vec::is_empty));
    let serialized = known.to_string();
    if has_credentials || redact(&serialized) != serialized {
        return Err("The existing server has private settings. Remove it before adding a different destination so its credentials stay with the original server.".into());
    }
    if let Some(fields) = known.as_object() {
        for (key, value) in fields {
            if !matches!(key.as_str(), "name" | "type" | "url" | "command" | "args" | "env" | "headers") {
                server[key] = value.clone();
            }
        }
    }
    *known = server;
    Ok(())
}

/// Removes the MCP server at `at` in the list the scope sees.
pub fn remove_mcp_server(store: State<Mutex<Store>>, project: Option<String>, at: usize) -> Result<(), String> {
    remove_server(&mut store.lock().unwrap(), project.as_deref(), at)
}

pub(crate) fn remove_server(store: &mut Store, project: Option<&str>, at: usize) -> Result<(), String> {
    let defaults = serde_json::to_value(Settings::default()).expect("Settings serialize");
    let mut servers = mcp_servers_of(&layers(store, project, &defaults));
    if at >= servers.len() {
        return Err("This MCP server is no longer listed. Refresh the settings and try again.".into());
    }
    servers.remove(at);
    store.set_key(project, &["mcp_servers"], if servers.is_empty() && project.is_none() { None } else { Some(Value::Array(servers)) })
}

/// A scratch session on `command`'s agent, in a folder of its own, that the page then asks to read ADE's log.
pub fn start_triage(store: State<Mutex<Store>>, command: Vec<String>) -> Result<Triage, String> {
    let mut store = store.lock().unwrap();
    let id = crate::ipc::new_id();
    let scratch = ade_core::workspace::scratch_root(&store.root);
    let cwd = scratch.join(&id);
    std::fs::create_dir_all(&cwd).map_err(|error| format!("Cannot make {}: {error}", cwd.display()))?;
    let meta = ade_core::store::SessionMeta {
        id: id.clone(),
        cwd: cwd.to_string_lossy().into_owned(),
        project: scratch.to_string_lossy().into_owned(),
        title: "Triage Agent".to_string(),
        command,
        updated: ade_core::store::now_ms(),
        ..ade_core::store::SessionMeta::default()
    };
    store.save_session(meta)?;
    Ok(Triage { prompt: ade_core::log::triage_prompt(&ade_core::log::log_path(&store.root)), id })
}

const ENV_NOTE: &str =
    "Separate KEY=value pairs with commas. Keep [secret] to leave a value unchanged. Agent reads keychain:<service> from the login Keychain and op://vault/item/field from 1Password at startup.";

fn mcp_servers_of(layers: &[Layer]) -> Vec<Value> {
    layers.iter().find_map(|(_, layer)| set(layer, "/mcp_servers")).and_then(Value::as_array).cloned().unwrap_or_default()
}

fn entry(server: &Value) -> McpEntry {
    let target = server["url"].as_str().map(str::to_string).unwrap_or_else(|| {
        let args = server["args"].as_array().into_iter().flatten().map(text);
        std::iter::once(text(&server["command"])).chain(args).collect::<Vec<_>>().join(" ")
    });
    McpEntry { name: redact(&text(&server["name"])), target: redact(&target) }
}

/// The lookup's layers as the page reads them; the first is the scope the page writes to.
fn layers(store: &Store, project: Option<&str>, defaults: &Value) -> Vec<Layer> {
    let Layers { project: own, user, .. } = store.layers(project.unwrap_or_default());
    let mut layers = match project {
        Some(project) => {
            // A broken agent.json shows nothing of its own; the agent reports it when a session starts.
            let mut repo = ade_core::workspace::settings_layer(Path::new(project)).unwrap_or_default();
            // These two defaults come from t3.json in the worktree planner, never from agent.json.
            if let Some(keys) = repo.as_object_mut() {
                keys.remove("defaultThreadEnvMode");
                keys.remove("defaultProjectScripts");
            }
            let t3 = repository_defaults(Path::new(project));
            vec![("this project", own), ("settings.json", user), ("agent.json", repo), ("t3.json", t3)]
        }
        None => vec![("settings.json", user)],
    };
    layers.push(("organization", store.policy.defaults.clone()));
    layers.push(("default", defaults.clone()));
    layers
}

/// Project only the keys read by the planner. Never treat arbitrary repository
/// properties as device preferences or expose an entire configuration file.
fn repository_defaults(project: &Path) -> Value {
    let Some(t3) = ade_core::store::read_json::<Value>(&project.join("t3.json")).ok().flatten() else { return Value::Null };
    let mut defaults = serde_json::json!({});
    if let Some(mode) = t3["defaultThreadEnvMode"].as_str() {
        defaults["defaultThreadEnvMode"] = Value::from(if mode == "worktree" { "worktree" } else { "local" });
    }
    if let Some(mode) = t3["worktreeSubmodules"].as_str() {
        defaults["worktree"]["submodules"] = Value::from(match mode {
            "recursive" => "recursive",
            "top-level" => "init",
            _ => "none",
        });
    }
    if t3["scripts"].is_array() {
        defaults["defaultProjectScripts"] = t3["scripts"].clone();
    }
    defaults
}

fn validate_project_scripts(value: &Value) -> Result<(), String> {
    let entries = value.as_array().ok_or("Project scripts must be a JSON array.")?;
    if entries.len() > 50 {
        return Err("Use at most 50 project scripts.".into());
    }
    let mut ids = std::collections::HashSet::new();
    for entry in entries {
        if ["name", "command"].iter().any(|key| entry[*key].as_str().is_none_or(|s| s.trim().is_empty() || s.contains('\0'))) {
            return Err("Each project script needs a name and a command.".into());
        }
        if let Some(id) = entry.get("id")
            && !id.as_str().is_some_and(|id| !id.is_empty() && id.len() <= 128 && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')) && ids.insert(id))
        {
            return Err("Use a unique script id of up to 128 letters, digits, hyphens or underscores.".into());
        }
        if let Some(icon) = entry.get("icon")
            && !matches!(icon.as_str(), Some("play" | "test" | "lint" | "configure" | "build" | "debug"))
        {
            return Err("Choose a supported script icon.".into());
        }
        if ["async", "stopOnSettle", "runOnSettle", "runOnWorktreeCreate", "autoOpenPreview"].iter().any(|key| entry.get(*key).is_some_and(|v| !v.is_boolean())) {
            return Err("Use true or false for script options.".into());
        }
        if let Some(url) = entry.get("previewUrl")
            && !url
                .as_str()
                .and_then(|url| crate::shell::Url::parse(url).ok())
                .is_some_and(|url| matches!(url.scheme(), "http" | "https") && url.host().is_some() && url.username().is_empty() && url.password().is_none())
        {
            return Err("Choose an HTTP or HTTPS preview URL without credentials.".into());
        }
    }
    Ok(())
}

fn field(store: &Store, key: &Key, layers: &[Layer]) -> SettingField {
    let pointer = key.pointer();
    let sensitive = pointer == "/env";
    let scripts = pointer == "/defaultProjectScripts";
    let display = |value: &Value| match value {
        _ if scripts => Value::String(redact(&value.to_string())),
        Value::Object(map) if sensitive => Value::Object(map.keys().map(|key| (key.clone(), Value::String(SECRET.into()))).collect()),
        Value::String(string) => Value::String(redact(string)),
        _ => value.clone(),
    };
    let value = set(&store.policy.settings, &pointer).or_else(|| layers.iter().find_map(|(_, layer)| set(layer, &pointer))).map(display).unwrap_or_default();
    let own = set(&layers[0].1, &pointer);
    let kind = match &key.default {
        Value::Bool(_) => FieldKind::Switch,
        Value::Number(number) if number.is_u64() => FieldKind::Whole,
        Value::Number(_) => FieldKind::Number,
        Value::String(_) if !key.choices.is_empty() => FieldKind::Choice,
        _ => FieldKind::Text,
    };
    let path: Vec<&str> = key.path.iter().map(String::as_str).collect();
    let locked = store.locked(&path);
    let source = if locked {
        format!("Locked by {}", store.policy.owner())
    } else if sensitive || scripts {
        layers.iter().find(|(_, layer)| set(layer, &pointer).is_some()).map(|(name, _)| format!("From {name}")).unwrap_or_default()
    } else {
        redact(&marker(&pointer, layers))
    };
    SettingField {
        path: key.path.clone(),
        label: ade_core::settings_page::label(key.path.last().expect("a key path")),
        kind,
        choices: key.choices.clone(),
        value,
        // The environment map is already masked, and commas delimit editable entries.
        own: own.map(|value| if sensitive || scripts { text(&display(value)) } else { redact(&text(value)) }).unwrap_or_default(),
        set_here: own.is_some(),
        marker: source,
        locked,
    }
}

/// A project's folder name, its title.
fn name_of(path: &str) -> String {
    path.rsplit(['/', '\\']).find(|part| !part.is_empty()).unwrap_or("/").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_mask_retains_only_the_same_environment_key_in_the_selected_scope() {
        let own = json!({"TOKEN":"isolated-test-value","OTHER":"a,b=c"});
        let edited = environment("TOKEN=[secret], OTHER=[secret], NEW=a=b, EMPTY=", &own).unwrap().unwrap();
        assert!(edited["TOKEN"] == own["TOKEN"] && edited["OTHER"] == own["OTHER"]);
        assert_eq!(edited["NEW"], "a=b");
        assert_eq!(edited["EMPTY"], "");
        assert!(environment("", &own).unwrap().is_none());
        for invalid in ["OTHER=ok, bad", " =value", "X=1, X=2", "NEW=[secret]", "BAD KEY=value", "INVALID=value\0"] {
            assert!(environment(invalid, &own).is_err());
        }
        assert!(environment("TOKEN=[secret]", &Value::Null).is_err());
    }

    #[test]
    fn managed_lock_names_its_owner_in_both_scopes_and_rejects_both_writers() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(dir.path()).unwrap();
        store.policy = ade_core::policy::parse(json!({
            "schemaVersion":1, "organization":"Orchard", "supportUrl":"https://example.org/help",
            "settings":{"keep_awake":{"value":false,"locked":true}}
        }))
        .unwrap();
        let defaults = serde_json::to_value(Settings::default()).unwrap();
        let key = Key { path: vec!["keep_awake".into()], default: json!(false), choices: Vec::new() };
        for scope in [None, dir.path().to_str()] {
            let row = field(&store, &key, &layers(&store, scope, &defaults));
            assert!(row.locked);
            assert_eq!(row.marker, "Locked by Orchard (https://example.org/help)");
            let reason = "Orchard (https://example.org/help) locks keep_awake.";
            assert_eq!(store.set_key(scope, &["keep_awake"], Some(json!(true))).unwrap_err(), reason);
            assert_eq!(store.change_settings(scope, |s| s.keep_awake = true).unwrap_err(), reason);
        }
        assert!(!dir.path().join("settings.json").exists());
    }

    #[test]
    fn environment_values_are_absent_from_the_view_and_its_inheritance_markers() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(dir.path()).unwrap();
        let marker = "isolated-test-value";
        store.set_key(None, &["env"], Some(json!({"TEST_TOKEN":marker,"UNLABELED":marker}))).unwrap();
        let defaults = serde_json::to_value(Settings::default()).unwrap();
        let key = Key { path: vec!["env".into()], default: json!({}), choices: Vec::new() };
        let own = field(&store, &key, &layers(&store, None, &defaults));
        assert!(!serde_json::to_string(&own).unwrap().contains(marker));
        assert_eq!(own.own, "TEST_TOKEN=[secret], UNLABELED=[secret]");
        let project = dir.path().to_str().unwrap();
        let inherited = field(&store, &key, &layers(&store, Some(project), &defaults));
        assert!(inherited.own.is_empty());
        assert!(!serde_json::to_string(&inherited).unwrap().contains(marker));
        assert_eq!(inherited.marker, "From settings.json");
    }

    #[test]
    fn editing_an_mcp_server_preserves_extensions_and_never_redirects_credentials() {
        let original = json!({"type":"http","name":"support","url":"https://example.invalid","headers":[{"name":"Authorization","value":"synthetic"}],"future":{"nested":[1,2]}});
        let mut servers = vec![original.clone()];
        upsert_server(&mut servers, mcp_server("support", "https://example.invalid").unwrap()).unwrap();
        assert_eq!(servers.as_slice(), std::slice::from_ref(&original));
        assert!(upsert_server(&mut servers, mcp_server("support", "https://another.invalid").unwrap()).is_err());
        assert_eq!(servers, [original]);
        servers[0]["headers"] = json!([]);
        upsert_server(&mut servers, mcp_server("support", "npx support-tool").unwrap()).unwrap();
        assert_eq!(servers[0]["future"], json!({"nested":[1,2]}));
        assert!(servers[0].get("url").is_none());
        assert_eq!(entry(&servers[0]).target, "npx support-tool");
        let marker = "isolated-test-value";
        let display = entry(&json!({"name":"test", "command":"run", "args":["--token",marker]}));
        assert!(!display.target.contains(marker));
    }
}
