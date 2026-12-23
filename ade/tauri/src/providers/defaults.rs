//! Device-only overrides shared by all accounts of a known agent.
use super::{Probes, catalog, config};
use ade_core::{
    event,
    store::{AgentSettings, Store},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Mutex;
use tauri::State;

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Defaults {
    command: Vec<String>,
    args: Vec<String>,
    mode: String,
    accent: String,
}

fn allowed_arg(arg: &str) -> bool {
    !arg.trim().is_empty() && !arg.chars().any(char::is_control) && ade_core::log::redact(arg) == arg && !(arg.starts_with('-') && config::sensitive(arg))
}

pub(crate) fn valid_accent(value: &str) -> bool {
    value.len() == 7 && value.starts_with('#') && value.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
}

/// The modes a session may start in. Full access is confirmed in the session.
pub(crate) const MODES: [&str; 7] = ["ask", "default", "plan", "code", "acceptEdits", "accept-edits", "auto"];

/// Whether an agent's sessions may start in `mode`; empty leaves it to the agent.
fn validate_mode(mode: &str, limit: &str) -> Result<(), String> {
    if mode.is_empty() {
        return Ok(());
    }
    if !MODES.contains(&mode) {
        return Err("Choose an available starting mode. Full access requires confirmation in the session.".into());
    }
    if !limit.is_empty() && !event::mode_within(mode, limit) {
        return Err(format!("This device limits permission modes to {limit}."));
    }
    Ok(())
}

/// Saves the starting mode of the agent `name` alone, as a linked computer changes it.
pub(crate) fn save_mode(store: &mut Store, name: &str, mode: Option<Value>) -> Result<(), String> {
    if store.locked(&["agents"]) || store.locked(&["providers"]) {
        return Err(store.policy.manages("provider settings"));
    }
    if let Some(mode) = &mode {
        validate_mode(mode.as_str().ok_or("Choose an available starting mode.")?, &store.policy.max_mode)?;
    }
    store.set_key(None, &["agents", name, "mode"], mode)
}

fn validate(defaults: &Defaults, limit: &str) -> Result<(), String> {
    if !defaults.command.iter().chain(&defaults.args).all(|arg| allowed_arg(arg)) {
        return Err("Supply literal program arguments without credentials or control characters.".into());
    }
    if !defaults.accent.is_empty() && !valid_accent(&defaults.accent) {
        return Err("Use a six-digit color such as #9463bd.".into());
    }
    validate_mode(&defaults.mode, limit)
}

fn read(store: &Store, name: &str) -> Result<Value, String> {
    let AgentSettings { command, args, mode, accent, .. } = store.settings(None).agents.remove(name).unwrap_or_default();
    if !command.iter().chain(&args).all(|arg| allowed_arg(arg)) {
        return Err("Review the existing arguments in settings.json. Keep credentials in the agent's environment.".into());
    }
    Ok(json!(Defaults { command, args, mode, accent }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LocalEdit {
    label: String,
    accent: String,
    args: Vec<String>,
    project: Option<String>,
    enabled: Option<bool>,
}
fn instance(store: &Store, id: &str) -> Value {
    let cfg = config::read(store);
    let Some(c) = cfg.custom.iter().find(|c| catalog::custom_id(&c.name) == id && c.registry.is_none() && catalog::run_path(&c.command) == super::RunPath::Acp) else { return Value::Null };
    let i = &c.instance;
    json!({"local":true,"label":i.label,"accent":i.accent,"args":i.args,"projects":i.projects})
}
fn save_instance(store: &mut Store, id: &str, value: Value) -> Result<Value, String> {
    let request: LocalEdit = serde_json::from_value(value).map_err(|_| "Check the local agent details.")?;
    let label = request.label.trim();
    if label.chars().count() > 64 || label.chars().any(char::is_control) || ade_core::log::redact(label) != label {
        return Err("Use a single-line name of at most 64 characters.".into());
    }
    if request.args.len() > 128 || request.args.iter().any(|arg| arg.len() > 4096 || !allowed_arg(arg)) {
        return Err("Use one literal argument per line without credentials.".into());
    }
    if !request.accent.is_empty() && !valid_accent(&request.accent) {
        return Err("Use a six-digit color such as #9463bd.".into());
    }
    let mut items = config::read(store).custom;
    if !label.is_empty() && catalog::all(&items).iter().any(|p| p.id != id && p.name.eq_ignore_ascii_case(label)) {
        return Err("That provider name is already in use.".into());
    }
    let entry = items.iter_mut().find(|c| catalog::custom_id(&c.name) == id && c.registry.is_none() && catalog::run_path(&c.command) == super::RunPath::Acp).ok_or("Choose a local ACP command.")?;
    entry.instance.label = label.into();
    entry.instance.accent = request.accent;
    entry.instance.args = request.args;
    if let Some(project) = request.project {
        if !ade_core::projects::named(store).iter().any(|(_, p)| p == &project) {
            return Err("Choose a known project.".into());
        }
        if let Some(enabled) = request.enabled {
            entry.instance.projects.insert(project, enabled);
        } else {
            entry.instance.projects.remove(&project);
        }
    }
    store.set_key(None, &["providers", "custom"], Some(json!(items)))?;
    Ok(instance(store, id))
}

#[tauri::command]
pub fn provider_agent_defaults(store: State<Mutex<Store>>, id: String, models: Option<bool>) -> Result<Value, String> {
    if models.unwrap_or(false) {
        let store = store.lock().unwrap();
        catalog::find(&store, &id)?;
        return Ok(json!(super::models::load(&store, &id)));
    }
    let Some(name) = catalog::agent_name(&id) else {
        return Ok(instance(&store.lock().unwrap(), &id));
    };
    read(&store.lock().unwrap(), name)
}

#[tauri::command]
pub fn provider_save_agent_defaults(store: State<Mutex<Store>>, probes: State<Probes>, id: String, value: Value) -> Result<Value, String> {
    let mut store = store.lock().unwrap();

    if store.locked(&["agents"]) || store.locked(&["providers"]) {
        return Err(store.policy.manages("provider settings"));
    }
    if let Some(models) = value.get("models") {
        let prefs = serde_json::from_value(models.clone()).map_err(|_| "Check the model preferences.")?;
        return Ok(json!(super::models::save(&mut store, &id, prefs)?));
    }
    let Some(name) = catalog::agent_name(&id) else {
        let result = save_instance(&mut store, &id, value)?;
        probes.statuses.lock().unwrap().retain(|(key, _), _| key != &id);
        return Ok(result);
    };
    let defaults: Defaults = serde_json::from_value(value).map_err(|_| "Check the program, arguments, starting mode and color.")?;
    validate(&defaults, &store.policy.max_mode)?;
    let mut own = store.layers("").user["agents"][name].clone();
    if own.is_null() {
        own = json!({});
    }
    let entry = own.as_object_mut().ok_or("Check the agent's settings.json entry.")?;
    for (key, value) in [("command", json!(defaults.command)), ("args", json!(defaults.args)), ("mode", json!(defaults.mode)), ("accent", json!(defaults.accent))] {
        if value == "" || value.as_array().is_some_and(Vec::is_empty) {
            entry.remove(key);
        } else {
            entry.insert(key.into(), value);
        }
    }
    store.set_key(None, &["agents", name], Some(own))?;
    probes.statuses.lock().unwrap().retain(|(provider, _), _| provider != &id);
    read(&store, name)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_reject_bad_colors_mode_escalation_and_sensitive_argument_names() {
        assert!(valid_accent("#abcDEF"));
        for value in ["abc", "#000", "#00112233", "#99112z"] {
            assert!(!valid_accent(value));
        }
        let mut input = Defaults { mode: "auto".into(), ..Defaults::default() };
        assert!(validate(&input, "ask").is_err());
        input.mode = "full-access".into();
        assert!(validate(&input, "").is_err());
        input.mode = "plan".into();
        assert!(validate(&input, "ask").is_ok());
        input.args = vec!["--api-key".into()];
        assert!(validate(&input, "").is_err());
    }
}
