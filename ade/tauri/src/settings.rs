//! The settings page's commands (#511): the keys generated from `Settings` with their values across the layers, and a
//! write to this device's `settings.json` or a project's override. Both files keep the gpui ADE's format.

use std::path::Path;
use std::sync::Mutex;

use ade_core::settings_page::{Key, Layer, marker, parse, schema, set, text};
use ade_core::store::{Layers, Settings, Store};
use serde::Serialize;
use serde_json::Value;
use tauri::State;

#[derive(Debug, Serialize, specta::Type)]
pub struct SettingsView {
    pub pages: Vec<SettingsGroup>,
    /// Where a change goes, in words.
    pub notice: String,
}

#[derive(Debug, Serialize, specta::Type)]
pub struct SettingsGroup {
    pub title: String,
    pub fields: Vec<SettingField>,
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
    let pages = schema(&defaults).into_iter().map(|(title, keys)| SettingsGroup { title, fields: keys.iter().map(|key| field(&store, key, &layers)).collect() }).collect();
    let notice = match project.as_deref() {
        Some(project) => format!("Saved for {} only. These win over settings.json and the repo's agent.json.", name_of(project)),
        None => "Saved in settings.json on this device. A project's own settings win over these.".to_string(),
    };
    SettingsView { pages, notice }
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
