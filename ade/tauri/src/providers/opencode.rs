//! OpenCode's server transport is explicit and device scoped. No project settings
//! choose an endpoint or a credential. Existing ACP sessions keep their CLI.
use super::{Probes, TerminalCommand, accounts, catalog, config, grok};
use ade_core::{agents::Launch, store::Store};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Mutex;
use tauri::State;

#[derive(Default, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Transport {
    #[default]
    Acp,
    Managed,
    External,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
struct Settings {
    transport: Transport,
    url: String,
    password: String,
    background: Option<bool>,
}
const INVALID: &str = "Use an HTTPS Server URL or a loopback HTTP address, without credentials, query or fragment.";
const NODE: &str = "Install Node.js 22 or later to use the OpenCode server transport.";
fn validate(mut mode: Settings) -> Result<Settings, String> {
    if mode.transport != Transport::External {
        mode.url.clear();
    } else {
        let url = tauri::Url::parse(mode.url.trim()).map_err(|_| INVALID)?;
        if url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || !(url.scheme() == "https" || url.scheme() == "http" && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")))
        {
            return Err(INVALID.into());
        }
        mode.url = url.as_str().trim_end_matches('/').into();
    }
    if mode.transport == Transport::Acp {
        mode.password.clear();
    }
    if !mode.password.is_empty() && (config::reference(&mode.password).is_none() || mode.password.len() > 512 || mode.password.chars().any(char::is_control)) {
        return Err("Use a Keychain or 1Password reference for the server password.".into());
    }
    Ok(mode)
}
fn settings(store: &Store) -> Result<Settings, String> {
    if !store.policy.allows_driver("opencode") {
        return Err(format!("{} turned OpenCode off.", store.policy.owner()));
    }
    let user = if store.locked(&["providers"]) { store.policy.settings["providers"].clone() } else { store.layers("").user["providers"].clone() };
    let value = &user["openCodeServer"];
    if value.is_null() {
        return Ok(Settings::default());
    }
    let saved = validate(serde_json::from_value(value.clone()).map_err(|_| "Check OpenCode server settings.")?)?;
    if saved.transport == Transport::External && !store.policy.max_mode.is_empty() {
        return Ok(Settings::default());
    }
    Ok(saved)
}
pub(crate) fn external(store: &Store) -> bool {
    settings(store).is_ok_and(|s| s.transport == Transport::External)
}
fn script(store: &Store, settings: &Settings, action: &str) -> Result<Vec<String>, String> {
    let node = catalog::locate("node").filter(|p| p.is_absolute()).ok_or(NODE)?;
    let root = store.root.join("opencode-server");
    grok::ensure(&root)?;
    grok::put(&root, "ade-opencode.mjs", include_str!("ade-opencode.mjs"))?;
    let cli = if settings.transport == Transport::External && action != "update" {
        String::new()
    } else {
        catalog::locate("opencode").filter(|p| p.is_absolute()).ok_or("Install the OpenCode CLI before starting the local server.")?.to_string_lossy().to_string()
    };
    Ok(vec![
        node.to_string_lossy().into(),
        root.join("ade-opencode.mjs").to_string_lossy().into(),
        action.into(),
        settings.url.clone(),
        cli,
        match settings.background {
            Some(true) => "on",
            Some(false) => "off",
            None => "default",
        }
        .into(),
    ])
}
fn environment(launch: &mut Launch, settings: &Settings) {
    launch.env.retain(|(name, _)| {
        let name = name.to_ascii_uppercase();
        !name.starts_with("NODE_") && name != "ADE_OPENCODE_PASSWORD" && (settings.transport != Transport::External || !matches!(name.as_str(), "OPENCODE_PASSWORD" | "OPENCODE_SERVER_PASSWORD"))
    });
    if !settings.password.is_empty() {
        launch.env.push(("ADE_OPENCODE_PASSWORD".into(), settings.password.clone()));
    }
}
pub(crate) fn launch(store: &Store, meta: &ade_core::store::SessionMeta, launch: &mut Launch) -> Result<Option<Vec<String>>, String> {
    let settings = settings(store)?;
    if !meta.agent_session.is_empty() && !meta.agent_session.starts_with("ade-oc:") {
        return Ok(None);
    }
    if settings.transport == Transport::Acp {
        if !meta.agent_session.is_empty() {
            return Err("Re-enable the previous OpenCode server or restart the agent session for a portable handoff.".into());
        }
        return Ok(None);
    }
    environment(launch, &settings);
    script(store, &settings, "acp").map(Some)
}
#[tauri::command]
pub fn provider_opencode(store: State<Mutex<Store>>, sessions: State<crate::ipc::Sessions>, probes: State<Probes>, value: Option<Value>) -> Result<Value, String> {
    let mut store = store.lock().unwrap();
    let mut saved = settings(&store)?;
    if let Some(value) = value {
        if !store.policy.max_mode.is_empty() || store.locked(&["providers"]) || store.locked(&["agents"]) || config::read(&store).disabled.iter().any(|id| id == "opencode") {
            return Err("OpenCode is disabled or managed.".into());
        }
        let mut next = validate(serde_json::from_value(value.clone()).map_err(|_| "Check OpenCode server settings.")?)?;
        if next.transport == saved.transport && next.url == saved.url && value.get("password").is_none() {
            next.password = saved.password;
        }
        let affected: Vec<_> = store.sessions().iter().filter(|s| s.command == ["opencode", "acp"]).map(|s| s.id.clone()).collect();
        if affected.iter().any(|id| store.running().contains(id)) {
            return Err("Finish running OpenCode turns before changing the connection.".into());
        }
        store.set_key(None, &["providers", "openCodeServer"], Some(json!(next)))?;
        for id in affected {
            sessions.forget(&id);
        }
        saved = next;
        probes.statuses.lock().unwrap().remove(&("opencode".into(), String::new()));
    }
    Ok(json!({"transport":saved.transport,"url":saved.url,"configured":!saved.password.is_empty(),"background":saved.background}))
}
#[tauri::command]
pub fn provider_opencode_update(store: State<Mutex<Store>>, sessions: State<crate::ipc::Sessions>, confirmed: bool) -> Result<TerminalCommand, String> {
    let store = store.lock().unwrap();
    if !confirmed || store.locked(&["providers"]) || store.locked(&["agents"]) || config::read(&store).disabled.iter().any(|id| id == "opencode") {
        return Err("Confirm the update of an enabled, unmanaged OpenCode installation.".into());
    }
    let saved = settings(&store)?;
    if saved.transport == Transport::Acp {
        return Err("Select the managed server or a registered local service first.".into());
    }
    if store.sessions().iter().any(|s| s.command == ["opencode", "acp"] && store.running().contains(&s.id)) {
        return Err("Finish running OpenCode turns before updating.".into());
    }
    let command = script(&store, &saved, "update")?;
    // Idle bridges must reconnect after their server or installation is replaced.
    // Never close conventional ACP or other providers' sessions here.
    for session in store.sessions().iter().filter(|s| s.command == ["opencode", "acp"] && s.agent_session.starts_with("ade-oc:")) {
        sessions.forget(&session.id);
    }
    let clear = ["NODE_OPTIONS", "NODE_PATH", "OPENCODE_PASSWORD", "OPENCODE_SERVER_PASSWORD", "ADE_OPENCODE_PASSWORD"].map(|v| (v.to_string(), String::new()));
    Ok(TerminalCommand {
        command: accounts::with_env(&clear, command),
        title: "Update OpenCode".into(),
        hint: "Updates the installed npm major version. A matching local service is restarted. Other external servers must be updated by their operator.".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opencode_external_requires_a_safe_url_and_ignores_local_credentials() {
        for url in ["http://example.test", "https://user:pass@example.test", "https://test.invalid?key=x", "file:///tmp/test"] {
            assert!(validate(Settings { transport: Transport::External, url: url.into(), ..Default::default() }).is_err());
        }
        let mut launch = Launch {
            env: vec![("OPENCODE_PASSWORD".into(), "local".into()), ("OPENCODE_SERVER_PASSWORD".into(), "ambient".into()), ("ADE_OPENCODE_PASSWORD".into(), "unexpected".into())],
            ..Default::default()
        };
        let mut settings = validate(Settings { transport: Transport::External, url: "http://[::1]:4000/".into(), ..Default::default() }).unwrap();
        environment(&mut launch, &settings);
        assert!(launch.env.is_empty());
        settings.password = "keychain:test".into();
        environment(&mut launch, &settings);
        assert_eq!(launch.var("ADE_OPENCODE_PASSWORD"), Some("keychain:test"));
    }
}
