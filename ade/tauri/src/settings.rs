//! The settings page's commands (#511): the keys generated from `Settings` with their values across the layers, and a
//! write to this device's `settings.json` or a project's override. Both files keep the gpui ADE's format.

use std::path::Path;
use std::sync::Mutex;

use ade_core::settings_page::{Key, Layer, choices, marker, mcp_server, parse, schema, set, text};
use ade_core::store::{Layers, Settings, Store};
use serde::Serialize;
use serde_json::Value;
use tauri::State;

#[derive(Debug, Serialize, specta::Type)]
pub struct SettingsView {
    /// The generated pages, then Environment, and Appearance at device scope.
    pub pages: Vec<SettingsGroup>,
    /// The MCP servers every session gets, as the scope sees them.
    pub mcp_servers: Vec<McpEntry>,
    pub diagnostics: Diagnostics,
    /// Where a change goes, in words.
    pub notice: String,
}

#[derive(Debug, Serialize, specta::Type)]
pub struct SettingsGroup {
    pub title: String,
    pub note: Option<String>,
    pub fields: Vec<SettingField>,
}

#[derive(Debug, Serialize, specta::Type)]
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

#[derive(Debug, Serialize, specta::Type)]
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

#[derive(Debug, Serialize, specta::Type)]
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

/// The generated pages for `project`'s override, or for `settings.json` when None.
#[tauri::command]
pub fn settings_view(store: State<Mutex<Store>>, project: Option<String>) -> SettingsView {
    let store = store.lock().unwrap();
    let defaults = serde_json::to_value(Settings::default()).expect("Settings serialize");
    let layers = layers(&store, project.as_deref(), &defaults);
    let group = |title: String, note: Option<&str>, keys: &[Key]| SettingsGroup { title, note: note.map(str::to_string), fields: keys.iter().map(|key| field(&store, key, &layers)).collect() };
    let mut pages: Vec<SettingsGroup> = schema(&defaults).into_iter().map(|(title, keys)| group(title, None, &keys)).collect();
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
    let notice = match project.as_deref() {
        Some(project) => format!("Saved for {} only. These win over settings.json and the repo's agent.json.", name_of(project)),
        None => "Saved in settings.json on this device. A project's own settings win over these.".to_string(),
    };
    SettingsView { pages, mcp_servers, diagnostics, notice }
}

/// Sets the key at `path` in `project`'s override, or in `settings.json` when None; null goes back to the layers under.
#[tauri::command]
pub fn set_setting(store: State<Mutex<Store>>, project: Option<String>, path: Vec<String>, value: Option<Value>) -> Result<(), String> {
    let path: Vec<&str> = path.iter().map(String::as_str).collect();
    store.lock().unwrap().set_key(project.as_deref(), &path, value)
}

/// Sets a text field's key from what was typed: a comma list or `KEY=value` pairs when its default is one, else text.
#[tauri::command]
pub fn set_setting_text(store: State<Mutex<Store>>, project: Option<String>, path: Vec<String>, typed: String) -> Result<(), String> {
    let defaults = serde_json::to_value(Settings::default()).expect("Settings serialize");
    let key = schema(&defaults).into_iter().flat_map(|(_, keys)| keys).find(|key| key.path == path).ok_or_else(|| format!("No setting {}", path.join(".")))?;
    let path: Vec<&str> = path.iter().map(String::as_str).collect();
    store.lock().unwrap().set_key(project.as_deref(), &path, parse(&typed, &key.default))
}

/// Adds an MCP server, or replaces the one of the same name: an http server for a URL, else a command line.
#[tauri::command]
pub fn add_mcp_server(store: State<Mutex<Store>>, project: Option<String>, name: String, target: String) -> Result<(), String> {
    let server = mcp_server(name.trim(), target.trim())?;
    let mut store = store.lock().unwrap();
    let defaults = serde_json::to_value(Settings::default()).expect("Settings serialize");
    let mut servers = mcp_servers_of(&layers(&store, project.as_deref(), &defaults));
    servers.retain(|known| known["name"] != server["name"]);
    servers.push(server);
    store.set_key(project.as_deref(), &["mcp_servers"], Some(Value::Array(servers)))
}

/// Removes the MCP server at `at` in the list the scope sees.
#[tauri::command]
pub fn remove_mcp_server(store: State<Mutex<Store>>, project: Option<String>, at: usize) -> Result<(), String> {
    let mut store = store.lock().unwrap();
    let defaults = serde_json::to_value(Settings::default()).expect("Settings serialize");
    let mut servers = mcp_servers_of(&layers(&store, project.as_deref(), &defaults));
    if at < servers.len() {
        servers.remove(at);
    }
    store.set_key(project.as_deref(), &["mcp_servers"], if servers.is_empty() { None } else { Some(Value::Array(servers)) })
}

/// A scratch session on `command`'s agent, in a folder of its own, that the page then asks to read ADE's log.
#[tauri::command]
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
        title: "Triage ADE".to_string(),
        command,
        updated: ade_core::store::now_ms(),
        ..ade_core::store::SessionMeta::default()
    };
    store.save_session(meta)?;
    Ok(Triage { prompt: ade_core::log::triage_prompt(&ade_core::log::log_path(&store.root)), id })
}

const ENV_NOTE: &str = "KEY=value pairs, comma separated. A value keychain:<service> is read from the login Keychain and op://vault/item/field from 1Password when the agent starts; neither is written to the session log.";

fn mcp_servers_of(layers: &[Layer]) -> Vec<Value> {
    layers.iter().find_map(|(_, layer)| set(layer, "/mcp_servers")).and_then(Value::as_array).cloned().unwrap_or_default()
}

fn entry(server: &Value) -> McpEntry {
    let target = server["url"].as_str().map(str::to_string).unwrap_or_else(|| {
        let args = server["args"].as_array().into_iter().flatten().map(text);
        std::iter::once(text(&server["command"])).chain(args).collect::<Vec<_>>().join(" ")
    });
    McpEntry { name: text(&server["name"]), target }
}

/// The lookup's layers as the gpui ADE's page reads them; the first is the scope the page writes to.
fn layers(store: &Store, project: Option<&str>, defaults: &Value) -> Vec<Layer> {
    let Layers { project: own, user, .. } = store.layers(project.unwrap_or_default());
    let mut layers = match project {
        Some(project) => {
            // A broken agent.json shows nothing of its own; the agent reports it when a session starts.
            let repo = ade_core::workspace::settings_layer(Path::new(project)).unwrap_or_default();
            vec![("this project", own), ("settings.json", user), ("agent.json", repo)]
        }
        None => vec![("settings.json", user)],
    };
    layers.push(("default", defaults.clone()));
    layers
}

fn field(store: &Store, key: &Key, layers: &[Layer]) -> SettingField {
    let pointer = key.pointer();
    let value = layers.iter().find_map(|(_, layer)| set(layer, &pointer)).cloned().unwrap_or_default();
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
    SettingField {
        path: key.path.clone(),
        label: ade_core::settings_page::label(key.path.last().expect("a key path")),
        kind,
        choices: key.choices.clone(),
        value,
        own: own.map(text).unwrap_or_default(),
        set_here: own.is_some(),
        marker: if locked { format!("Locked by {}", ade_core::policy::PATH) } else { marker(&pointer, layers) },
        locked,
    }
}

/// A project's folder name, as the gpui ADE titles it.
fn name_of(path: &str) -> String {
    path.rsplit(['/', '\\']).find(|part| !part.is_empty()).unwrap_or("/").to_string()
}
