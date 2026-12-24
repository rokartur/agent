//! A local tools gateway. The adapter receives only a CLI path and name.
//! Agent checks trust, the current server grant and the device login separately.
use super::{files, mcp};
use ade_core::agents::Launch;
use ade_core::store::{SessionMeta, Store};
use ade_core::workspace::pull_request;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Mutex;
const ENABLED: &str = "mcpGatewayEnabled";
const GRANTS: &str = "mcpGatewayServers";
fn locked(store: &Store) -> bool {
    [ENABLED, GRANTS, "mcp_servers"].iter().any(|key| store.locked(&[key]))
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
        && tauri::Url::parse(url).is_ok_and(|parsed| parsed.scheme() == "https" || (parsed.scheme() == "http" && url.starts_with("http://127.0.0.1:") && parsed.port().is_some()))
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
pub fn mcp_gateway(store: tauri::State<'_, Mutex<Store>>, change: Option<Value>) -> Result<Value, String> {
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
/// A session has the shared servers when the user trusts its project, but not in a pull request's worktree.
fn offered(home: &Path, meta: &SessionMeta) -> bool {
    super::trusted(home, Path::new(meta.project())) && pull_request::of(Path::new(&meta.cwd)).is_none()
}

pub(crate) fn apply(store: &Store, meta: &SessionMeta, launch: &mut Launch, codex: bool) {
    if locked(store) || store.layers("").user[ENABLED] != true {
        return;
    }
    let Ok(home) = super::home() else { return };
    if !offered(&home, meta) {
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
#[test]
fn shared_servers_follow_the_projects_trust_but_not_into_a_pull_request() {
    let home = tempfile::tempdir().unwrap();
    let pull = ade_core::workspace::test_support::HostilePull::new("pr-gateway");
    // A session in several repositories works in a folder that is no checkout itself.
    let layout = home.path().join("worktrees/app/session");
    std::fs::create_dir_all(&layout).unwrap();
    let offers = |cwd: &Path| offered(home.path(), &SessionMeta { cwd: cwd.to_string_lossy().into(), project: pull.repo.to_string_lossy().into(), ..SessionMeta::default() });
    assert!(!offers(&layout));
    super::set_trust(home.path(), &pull.repo, true).unwrap();
    assert_eq!([&layout, &pull.open.path, &pull.worktree.path].map(|cwd| offers(cwd)), [true, true, false]);
}
#[test]
fn gateway_limits_the_servers_that_can_be_shared() {
    assert!(eligible("docs", &json!({"url":"https://docs.invalid/mcp"})));
    assert!(!eligible("docs", &json!({"url":"https://docs.invalid/mcp?token=hidden"})));
    assert!(!eligible("docs", &json!({"url":"https://docs.invalid/mcp","headers":{"Authorization":"private"}})));
    assert!(!eligible("docs", &json!({"url":"http://service.invalid/"})));
    assert!(!eligible("t3-code", &json!({"url":"https://docs.invalid/"})));
}
