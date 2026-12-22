//! Disable agent-owned servers for new local sessions without rewriting the agent's files.
use ade_core::{agents::Launch, store::Store};
use serde_json::{Value, json};
use std::collections::BTreeSet;

const KEY: &str = "disabledAgentMcpServers";

fn names(store: &Store) -> Result<BTreeSet<String>, String> {
    let layers = store.layers("");
    let settings = if store.locked(&[KEY]) { &layers.policy } else { &layers.user };
    settings.get(KEY).cloned().map(serde_json::from_value).transpose().map(Option::unwrap_or_default).map_err(|_| "Check disabledAgentMcpServers in device settings.".into())
}
#[tauri::command]
pub fn provider_mcp_switches(store: tauri::State<'_, std::sync::Mutex<Store>>, name: Option<String>, disabled: Option<bool>) -> Result<Value, String> {
    let mut store = store.lock().unwrap();
    let mut off = names(&store)?;
    let locked = store.locked(&[KEY]);
    match (name, disabled) {
        (None, None) => {}
        (Some(name), Some(disabled)) => {
            if locked {
                return Err("Device policy locks MCP server visibility.".into());
            }
            if name.trim().is_empty() || name.len() > 256 || name.chars().any(char::is_control) {
                return Err("Use an exact MCP server name.".into());
            }
            if disabled {
                ade_core::agents::mcp::check_reserved(&name)?;
                off.insert(name);
            } else {
                off.remove(&name);
            }
            store.set_key(None, &[KEY], Some(json!(off)))?;
        }
        _ => return Err("Choose a server and whether to disable it.".into()),
    }
    Ok(json!({"disabled":off,"locked":locked}))
}

pub(crate) fn apply(store: &Store, launch: &mut Launch, codex: bool) -> Result<(), String> {
    let mut off = names(store)?;
    if off.is_empty() {
        return Ok(());
    }
    if codex {
        // A partial override for an unknown server breaks Codex initialization.
        let dir = launch
            .env
            .iter()
            .rev()
            .find(|(k, _)| k == "CODEX_HOME")
            .map(|(_, value)| std::path::PathBuf::from(value))
            .or_else(|| std::env::var_os("CODEX_HOME").map(Into::into))
            .filter(|dir| dir.is_absolute())
            .unwrap_or(super::home()?.join(".codex"));
        let text = match std::fs::read_to_string(dir.join("config.toml")) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(_) => return Err("Cannot check disabled MCP servers in Codex config.toml.".into()),
        };
        let known = super::found::codex_names(&text)?;
        off.retain(|name| known.contains(name));
    }
    launch.disabled_agent_mcp = off.into_iter().collect();
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn codex_uses_only_the_selected_accounts_defined_servers() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(dir.path()).unwrap();
        let mut launch = Launch { env: vec![("CODEX_HOME".into(), dir.path().to_string_lossy().into_owned())], ..Default::default() };
        store.set_key(None, &[KEY], Some(json!(["docs", "other", "docs"]))).unwrap();
        let file = dir.path().join("config.toml");
        let text = "[mcp_servers.docs]\ncommand = \"example\"\n";
        std::fs::write(&file, text).unwrap();
        apply(&store, &mut launch, true).unwrap();
        assert_eq!(launch.disabled_agent_mcp, ["docs"]);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
        store.policy.settings = json!({"disabledAgentMcpServers":["policy"]});
        apply(&store, &mut launch, false).unwrap();
        assert_eq!(launch.disabled_agent_mcp, ["policy"]);
    }
}
