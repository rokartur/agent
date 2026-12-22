//! A single device-local sign-in. Agent owns the browser callback, state, PKCE and token store.
//! The private pipe takes a server selection, then (optionally) the exact redirect. Never log either.
use super::files::{self, Kind};
use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Child, Stdio},
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::Manager;

struct Pending {
    id: String,
    child: Child,
}
impl Drop for Pending {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
static PENDING: Mutex<Option<Pending>> = Mutex::new(None);
const STOPPED: &str = "The sign-in ended. Start again.";
const CHANGED: &str = "The MCP server changed. Reload Settings and try again.";
const DISMISSED: &str = "dismissedMcpSignIns";
const FAILED: &str = "Sign-in failed. Check the Agent CLI version, OAuth client and redirect, then try again.";

fn login(name: &str, url: &str, id: &str) -> Result<Value, String> {
    let input = serde_json::to_string(&(name, url)).map_err(|_| CHANGED)?;
    if id.len() < 16 || id.len() > 100 || input.len() > 4094 {
        return Err(CHANGED.into());
    }
    {
        let mut pending = PENDING.lock().unwrap();
        if pending.is_some() {
            return Err("Another MCP sign-in is in progress.".into());
        }
        let child = ade_core::agents::attach::isolated("agent")
            .arg("--mcp-oauth-stdio")
            .current_dir(super::home()?)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "Install the Agent CLI to sign in.")?;
        let mut job = Pending { id: id.into(), child };
        writeln!(job.child.stdin.as_mut().ok_or(FAILED)?, "{input}").map_err(|_| FAILED)?;
        *pending = Some(job);
    }
    let deadline = Instant::now() + Duration::from_secs(360);
    loop {
        std::thread::sleep(Duration::from_millis(150));
        let mut pending = PENDING.lock().unwrap();
        let job = pending.as_mut().filter(|job| job.id == id).ok_or(STOPPED)?;
        match job.child.try_wait() {
            Ok(None) if Instant::now() < deadline => continue,
            Ok(Some(status)) if status.success() => {
                pending.take();
                return Ok(Value::Null);
            }
            _ => {
                pending.take();
                return Err(FAILED.into());
            }
        }
    }
}

fn respond(id: &str, url: Option<&str>) -> Result<Value, String> {
    let mut pending = PENDING.lock().unwrap();
    let job = pending.as_mut().filter(|job| job.id == id).ok_or(STOPPED)?;
    if let Some(line) = url {
        if !line.starts_with("http://127.0.0.1:") || line.len() > 8191 || line.chars().any(char::is_control) {
            return Err("Paste the full loopback redirect URL.".into());
        }
        writeln!(job.child.stdin.take().ok_or(STOPPED)?, "{line}").map_err(|_| STOPPED)?;
    } else {
        pending.take();
    }
    Ok(Value::Null)
}

fn configure(row: &mut Value, id: &str, key: &str) -> Result<(), String> {
    if id.is_empty() && key.is_empty() {
        row.as_object_mut().ok_or(CHANGED)?.remove("oauth");
        return Ok(());
    }
    if id.trim().is_empty() || id.len() > 512 || id.chars().any(char::is_control) {
        return Err("Enter the OAuth client ID.".into());
    }
    let mut oauth = json!({"clientId":id.trim()});
    if !key.is_empty() {
        if !key.starts_with("MCP_") || key.len() > 128 || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err("Enter an environment variable beginning with MCP_.".into());
        }
        oauth["clientSecret"] = format!("${{{key}}}").into();
    }
    row["oauth"] = oauth;
    Ok(())
}
#[tauri::command]
pub async fn mcp_oauth(app: tauri::AppHandle, input: Value) -> Result<Value, String> {
    super::blocking("MCP sign-in", move || {
        let field = |key: &str| input[key].as_str().unwrap_or_default();
        let action = field("action");
        let id = field("id");
        if action=="requests"{return requests(&app,id);}
        if action == "cancel" {
            return respond(id, None);
        }
        if action == "finish" {
            return respond(id, Some(field("redirect")));
        }
        let name = field("name");
        let url = field("url");
        let home = super::home()?;
        let path = home.join(".agents/mcp.json");
        let config = files::read(&path)?;
        let row = &config["mcpServers"][name];
        if name.is_empty() || url.is_empty() || row["url"] != url || !row["command"].is_null() {
            return Err(CHANGED.into());
        }
        let key = json!([name, url]).to_string();
        {
            let state = app.state::<Mutex<ade_core::store::Store>>();
            let mut store = state.lock().unwrap();
            let dismissed = store.layers("").user[DISMISSED][&key] == true;
            let public=public_client(name,row);
            let native=store.layers("").user[NATIVE][name].clone();
            let shareable=public.is_some() && !store.locked(&[NATIVE]) && !store.locked(&["mcp_servers"]);
            if action == "read" {
                return Ok(json!({"shared":shareable&&public.as_ref()==Some(&native),"shareable":shareable,"dismissed":dismissed,"clientId":row["oauth"]["clientId"].as_str(),"hasSecret":row["oauth"]["clientSecret"].is_string()}));
            }
            if action == "dismiss" {
                store.set_key(None, &[DISMISSED, &key], (input["dismissed"] == true).then_some(json!(true)))?;
                return Ok(Value::Null);
            }
            if action=="share"{
               if !shareable || row["oauth"]["clientId"]!=input["clientId"]{return Err(CHANGED.into());}
               store.set_key(None,&[NATIVE,name],if input["enabled"]==true{public}else{None})?;
               return Ok(Value::Null)
            }
            if store.locked(&["mcp_servers"]) {
                return Err("MCP settings are managed by policy.".into());
            }
        }
        match action {
            "configure" => {
                files::update(&path, Kind::Private, |config| {
                    let current = config.get_mut("mcpServers").and_then(|v| v.get_mut(name)).ok_or(CHANGED)?;
                    if current != row {
                        return Err(CHANGED.into());
                    }
                    configure(current, field("clientId"), field("variable"))
                })?;
                Ok(Value::Null)
            }
            "start" => {
                if row["enabled"] == false || files::strings(&files::read(&super::settings_path(&home))?["disabled_mcp"]).iter().any(|entry| entry == name) {
                    return Err("Enable the MCP server first.".into());
                }
                login(name, url, id)
            }
            _ => Err("Unknown MCP login action.".into()),
        }
    })
    .await
}
#[test]
fn mcp_client_edits_store_only_a_reference() {
    let mut row = json!({"url":"https://example.invalid/"});
    assert!(configure(&mut row, "id", "inline").is_err());
    configure(&mut row, "id", "MCP_DEMO").unwrap();
    assert_eq!(row["oauth"], json!({"clientId":"id","clientSecret":"${MCP_DEMO}"}));
    configure(&mut row, "", "").unwrap();
    assert!(row.get("oauth").is_none());
}

const NATIVE: &str = "nativeMcpPublicClients";

fn public_client(name: &str, row: &Value) -> Option<Value> {
    let url = row["url"].as_str()?;
    let client = row["oauth"]["clientId"].as_str()?.trim();
    // Restrict sharing to public clients. The native adapters can persist their session flags.
    if name.is_empty()
        || name.len() > 128
        || !name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        || ade_core::agents::mcp::check_reserved(name).is_err()
        || row["enabled"] == false
        || row.get("command").is_some()
        || row.get("headers").is_some_and(|v| !v.as_object().is_some_and(|h| h.is_empty()))
        || !row["oauth"]["clientSecret"].is_null()
        || client.is_empty()
        || client.len() > 512
        || client.chars().any(char::is_control)
        || !url.starts_with("https://")
        || url.contains(['@', '#', '?', '$', '\\'])
        || tauri::Url::parse(url).is_err()
    {
        return None;
    }
    Some(json!({"url":url,"clientId":client}))
}

pub(crate) fn apply_native(store: &ade_core::store::Store, project: &str, launch: &mut ade_core::agents::Launch) {
    let layers = store.layers("");
    let Some(allowed) = layers.user[NATIVE].as_object().filter(|v| !v.is_empty()) else {
        return;
    };
    if store.locked(&[NATIVE]) || store.locked(&["mcp_servers"]) || !std::path::Path::new(project).is_absolute() {
        return;
    }
    let Ok(home) = super::home() else { return };
    if !super::trusted(&home, std::path::Path::new(project)) {
        return;
    }
    let Ok(config) = files::read(&home.join(".agents/mcp.json")) else {
        return;
    };
    let Ok(settings) = files::read(&super::settings_path(&home)) else {
        return;
    };
    let disabled = files::strings(&settings["disabled_mcp"]);
    for (name, expected) in allowed {
        if disabled.contains(name) || launch.disabled_agent_mcp.contains(name) || launch.mcp_templates.iter().chain(&launch.mcp_servers).any(|s| s["name"] == name.as_str()) {
            continue;
        }
        if public_client(name, &config["mcpServers"][name]).as_ref() == Some(expected) {
            launch.public_mcp_clients.push(json!({"name":name,"type":"http","url":expected["url"],"headers":[],"oauth":{"clientId":expected["clientId"]}}));
        }
    }
}

#[test]
fn native_oauth_never_shares_a_secret_or_auth_headers() {
    let mut entry = json!({"url":"https://example.invalid/mcp","oauth":{"clientId":"demo"}});
    assert!(public_client("maps", &entry).is_some());
    assert!(public_client("t3-code", &entry).is_none());
    assert!(public_client("maps.other", &entry).is_none());
    entry["oauth"]["clientSecret"] = json!("${MCP_DEMO}");
    assert!(public_client("maps", &entry).is_none());
    entry["oauth"] = json!({"clientId":"demo"});
    entry["headers"] = json!({"Authorization":"not-a-real-header"});
    assert!(public_client("maps", &entry).is_none());
}

// Cards only come from the user's configured global servers. Never infer a
// login URL from model output, repository files, or a remote host.
fn requests(app: &tauri::AppHandle, id: &str) -> Result<Value, String> {
    let home = super::home()?;
    let (cwd, settings, agent) = {
        let state = app.state::<Mutex<ade_core::store::Store>>();
        let store = state.lock().unwrap();
        let Some(meta) = store.session(id) else {
            return Ok(json!([]));
        };
        if meta.remote_host().is_some() || meta.private || meta.archived || meta.side || meta.coordinator || !meta.parent.is_empty() || store.locked(&["mcp_servers"]) {
            return Ok(json!([]));
        }
        let Some(known) = ade_core::agents::known(&crate::ipc::command_of(&meta)) else {
            return Ok(json!([]));
        };
        (std::path::PathBuf::from(&meta.cwd), store.layers("").user, matches!(known.name, "agent" | "agent serve"))
    };
    if !cwd.is_absolute() || !super::trusted(&home, &cwd) {
        return Ok(json!([]));
    }
    let (servers, errors) = super::mcp::load(&home, (cwd != home).then_some(cwd.as_path()));
    if !errors.is_empty() {
        return Ok(json!([]));
    }
    let logins = super::mcp::auth_store(&home)?;
    let disabled = files::strings(&files::read(&super::settings_path(&home))?["disabled_mcp"]);
    let mut requests = Vec::new();
    for server in servers {
        if server.definer != super::mcp::McpScope::Global || server.origins.len() != 1 || server.enabled != Ok(true) || server.approval.is_some() || disabled.contains(&server.name) {
            continue;
        }
        let Some(url) = server.entry.get("url").and_then(Value::as_str) else { continue };
        let gateway = settings["mcpGatewayEnabled"] == true && settings["mcpGatewayServers"][&server.name] == url;
        if !(agent || gateway)
            || (!logins.contains_key(url) && !server.entry.get("oauth").is_some_and(Value::is_object))
            || settings[DISMISSED][json!([server.name, url]).to_string()] == true
            || super::mcp::logged_in(&logins, url, ade_core::store::now_ms())
            || super::mcp::masked_url(url).1
            || url.contains(['@', '?', '#', '$', '\\'])
            || !(url.starts_with("https://") || url.starts_with("http://127.0.0.1:"))
        {
            continue;
        }
        requests.push(json!({"name":server.name,"url":url}));
    }
    Ok(Value::Array(requests))
}
