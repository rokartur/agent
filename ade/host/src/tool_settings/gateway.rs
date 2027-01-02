//! A local tools gateway. The adapter receives only a CLI path and name.
//! Agent checks trust, the current server grant and the device login separately.
use super::{files, mcp};
use ade_core::{agents::Launch, store::Store};
use serde_json::{Value, json};
use std::sync::Mutex;
const ENABLED: &str = "mcpGatewayEnabled";
const GRANTS: &str = "mcpGatewayServers";
fn locked(store: &Store) -> bool {
    denied(store) || [ENABLED, GRANTS, "mcp_servers"].iter().any(|key| store.locked(&[key]))
}
/// The policy's `mcpGateway: false` beats a switch the user turned on before it was installed.
pub(super) fn denied(store: &Store) -> bool {
    store.policy.mcp_gateway == Some(false)
}
fn eligible(name: &str, row: &Value) -> bool {
    if name.is_empty()
        || name.len() > 128
        || !name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        || mcp::check_name(name).is_err()
        || row["enabled"] == false
        || !row["command"].is_null()
        || row.get("headers").is_some_and(|h| !h.as_object().is_some_and(|h| h.is_empty()))
    {
        return false;
    }
    let Some(url) = row["url"].as_str() else {
        return false;
    };
    !url.contains(['@', '?', '#', '$', '\\'])
        && !url.chars().any(char::is_whitespace)
        && crate::shell::Url::parse(url).is_ok_and(|parsed| parsed.scheme() == "https" || (parsed.scheme() == "http" && url.starts_with("http://127.0.0.1:") && parsed.port().is_some()))
}
fn servers(store: &Store, home: &std::path::Path) -> Result<Vec<Value>, String> {
    let config = files::read(&home.join(".agents/mcp.json"))?;
    let logins = mcp::auth_store(home)?;
    let disabled = files::strings(&files::read(&super::settings_path(home))?["disabled_mcp"]);
    let layers = store.layers("");
    let removed = files::strings(&layers.user["disabledAgentMcpServers"]);
    let mut out = Vec::new();
    for (name, row) in config["mcpServers"].as_object().into_iter().flatten() {
        if eligible(name, row)
            && !disabled.contains(name)
            && !removed.contains(name)
            && let Some(url) = row["url"].as_str()
            && mcp::logged_in(&logins, url, ade_core::store::now_ms())
        {
            out.push(json!({"name":name,"url":url,"shared":layers.user[GRANTS][name]==url}));
        }
    }
    Ok(out)
}

#[tauri::command]
pub fn mcp_gateway(store: crate::shell::State<'_, Mutex<Store>>, change: Option<Value>) -> Result<Value, String> {
    let mut store = store.lock().unwrap();
    let home = super::home()?;
    let locked = locked(&store);
    if let Some(change) = change {
        if locked {
            return Err(store.policy.manages("MCP sharing"));
        }
        let enabled = change["enabled"].as_bool().ok_or("Choose an MCP gateway setting.")?;
        if let Some(name) = change["name"].as_str() {
            let grant = if enabled {
                if store.layers("").user[ENABLED] != true || !servers(&store, &home)?.iter().any(|server| server["name"] == name && server["url"] == change["url"]) {
                    return Err("Sign in and confirm the current server URL first.".into());
                }
                Some(change["url"].clone())
            } else {
                None
            };
            store.set_key(None, &[GRANTS, name], grant)?;
        } else {
            store.set_key(None, &[ENABLED], Some(json!(enabled)))?;
        }
    }
    let enabled = !locked && store.layers("").user[ENABLED] == true;
    let rows = if enabled { servers(&store, &home)? } else { vec![] };
    Ok(json!({"enabled":enabled,"locked":locked,"servers":rows}))
}
pub(crate) fn apply(store: &Store, project: &str, launch: &mut Launch, codex: bool) {
    if locked(store) || store.layers("").user[ENABLED] != true {
        return;
    }
    let Ok(home) = super::home() else { return };
    if !super::trusted(&home, std::path::Path::new(project)) {
        return;
    }
    let (Some(binary), Ok(rows)) = (crate::providers::gateway_cli(), servers(store, &home)) else { return };
    for row in rows {
        let Some(name) = row["name"].as_str() else { continue };
        if row["shared"] != true || launch.disabled_agent_mcp.iter().any(|v| v == name) || launch.mcp_templates.iter().chain(&launch.mcp_servers).any(|s| s["name"] == name) {
            continue;
        }
        launch.public_mcp_clients.retain(|v| v["name"] != name);
        let gateway = json!({"name":name,"command":binary,"args":["--mcp-gateway-stdio",name],"env":[]});
        if codex {
            launch.codex_mcp_gateways.push(gateway);
        } else {
            launch.mcp_servers.push(gateway);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_policy_locks_a_gateway_the_user_turned_on() {
        let home = tempfile::tempdir().unwrap();
        let mut store = Store::open(home.path()).unwrap();
        store.set_key(None, &[ENABLED], Some(json!(true))).unwrap();
        assert!(!locked(&store));

        store.policy = ade_core::policy::parse(json!({"schemaVersion": 1, "organization": "Org", "limits": {"mcpGateway": false}})).unwrap();
        assert!(locked(&store) && denied(&store));
        assert!(store.policy.manages("MCP sharing").starts_with("Org"));
        assert_eq!(store.layers("").user[ENABLED], true);
    }
}
