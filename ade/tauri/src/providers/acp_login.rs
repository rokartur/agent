//! ACP auth discovery runs only on demand. The renderer gets browser origins,
//! not callback URLs, and secret references are resolved only for the child.
use super::{
    Probes, RunPath, accounts, catalog,
    config::{self, Custom},
    probe, registry,
};
use ade_core::{
    agents::{
        Launch, acp,
        rpc::{self, Rpc},
    },
    store::Store,
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex},
    time::Duration,
};
use tauri::{Emitter, Manager, Webview};

const BAD: &str = "Choose an enabled local ACP provider.";
const FAILED: &str = "The ACP agent could not complete sign-in. Check its login and try again.";
fn safe_name(name: &str) -> bool {
    let key = name.to_ascii_uppercase();
    config::valid_name(name) && name.len() <= 128 && config::sensitive(name) && !key.starts_with("DYLD_") && !key.starts_with("LD_") && !key.starts_with("NODE_")
}
pub(crate) fn custom(store: &Store, command: &[String]) -> bool {
    config::read(store).custom.iter().any(|c| c.command == command && catalog::run_path(command) == RunPath::Acp)
}
pub(crate) fn configure(store: &Store, command: &[String], launch: &mut Launch) -> Result<(), String> {
    let config = config::read(store);
    let custom = config.custom.iter().find(|c| c.command == command).ok_or(BAD)?;
    if config.custom.iter().filter(|entry| entry.command == command).count() != 1 {
        return Err("Choose a unique command for each ACP instance.".into());
    }
    for (name, value) in &custom.instance.env {
        config::validate_variable(name, value)?;
        launch.env.retain(|(n, _)| n != name);
        launch.env.push((name.clone(), value.clone()));
    }
    launch.negotiate_v2 = true;
    for (key, value) in &custom.credentials {
        if !safe_name(key) || config::reference(value).is_none() {
            return Err("Use a secret reference for this ACP credential.".into());
        }
        launch.env.retain(|(n, _)| n != key);
        launch.env.push((key.clone(), value.clone()));
    }
    Ok(())
}

struct Host(Arc<Rpc>);
impl Drop for Host {
    fn drop(&mut self) {
        let _reaper = self.0.kill();
    }
}
struct Consent {
    window: String,
    decision: std::sync::mpsc::Sender<bool>,
}
static CONSENTS: LazyLock<Mutex<HashMap<String, Consent>>> = LazyLock::new(Default::default);
fn browser(webview: &Webview, provider: &str, request: &Value) -> bool {
    if request["mode"] != "url" {
        return false;
    }
    let Some(url) = request["url"].as_str().filter(|v| v.len() <= 8192).and_then(|v| tauri::Url::parse(v).ok()) else { return false };
    if url.scheme() != "https" || url.domain().is_none() || !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    let token = crate::ipc::new_id();
    let (tx, rx) = std::sync::mpsc::channel();
    CONSENTS.lock().unwrap().insert(token.clone(), Consent { window: webview.label().to_string(), decision: tx });
    let sent = webview.emit("acp-login-consent", json!({"origin":url.origin().ascii_serialization(),"provider":provider,"token":token})).is_ok();
    let accepted = sent && rx.recv_timeout(Duration::from_secs(60)).unwrap_or(false);
    CONSENTS.lock().unwrap().remove(&token);
    accepted && open::that_detached(url.as_str()).is_ok()
}
fn target(store: &Store, id: &str) -> Result<(Custom, Vec<String>, Launch), String> {
    let cfg = config::read(store);
    if cfg.disabled.iter().any(|key| key == id) {
        return Err(BAD.into());
    }
    let selected = cfg.custom.into_iter().find(|c| catalog::custom_id(&c.name) == id && catalog::run_path(&c.command) == RunPath::Acp).ok_or(BAD)?;
    let mut launch = Launch::default();
    configure(store, &selected.command, &mut launch)?;
    let cmd = registry::resolve(store, &selected.command)?;
    Ok((selected, cmd, launch))
}
fn vars(method: &Value) -> Vec<&str> {
    method["vars"].as_array().into_iter().flatten().filter_map(|v| v["name"].as_str().filter(|n| safe_name(n))).take(16).collect()
}
fn kind(method: &Value) -> &str {
    method["type"].as_str().unwrap_or("agent")
}
fn advertised(info: &Value) -> impl Iterator<Item = &Value> {
    info["authMethods"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["id"].as_str().is_some_and(|id| !id.is_empty() && id.len() <= 128 && !id.chars().any(char::is_control)) && matches!(kind(m), "agent" | "terminal" | "env_var"))
        .take(32)
}
fn save_keys(store: &mut Store, selected: &Custom, method: &Value, request: &Value) -> Result<(), String> {
    if store.locked(&["providers"]) || store.locked(&["agents"]) {
        return Err("The provider credentials are managed by policy.".into());
    }
    let mut all = config::read(store).custom;
    let entry = all.iter_mut().find(|c| &**c == selected).ok_or(BAD)?;
    let keys = vars(method);
    if keys.is_empty() {
        return Err("Configure the agent in its own application.".into());
    }
    for key in keys {
        let value = request["credentials"][key].as_str().unwrap_or("").trim();
        if value.is_empty() {
            entry.credentials.remove(key);
        } else if value.len() <= 2048 && !value.chars().any(char::is_control) && config::reference(value).is_some() {
            entry.credentials.insert(key.into(), value.into());
        } else {
            return Err("Use keychain:<service> or op://<vault>/<item>/<field>.".into());
        }
    }
    store.set_key(None, &["providers", "custom"], Some(json!(all)))
}
fn terminal(mut command: Vec<String>, method: &Value) -> Result<Value, String> {
    let mut env = Vec::new();
    if let Some(vars) = method["env"].as_object() {
        for (k, v) in vars {
            let value = v.as_str().ok_or(FAILED)?;
            if !config::valid_name(k) || config::sensitive(k) || value.chars().any(char::is_control) || ade_core::log::redact(value) != value {
                return Err("Run this terminal login in the provider's own application.".into());
            }
            env.push((k.clone(), value.to_string()));
        }
    }
    if let Some(args) = method["args"].as_array() {
        for arg in args {
            let value = arg.as_str().ok_or(FAILED)?;
            if value.len() > 2048 || value.chars().any(char::is_control) || ade_core::log::redact(value) != value {
                return Err("This terminal login cannot be displayed safely.".into());
            }
            command.push(value.to_string())
        }
    }
    Ok(json!({"command":accounts::with_env(&env,command),"title":"ACP sign-in","hint":"Complete sign-in in this terminal, then choose Done."}))
}
async fn run(webview: Webview, id: String, request: Value) -> Result<Value, String> {
    let state = webview.state::<Mutex<Store>>();
    let (selected, command, launch) = target(&state.lock().unwrap(), &id)?;
    let action = request["action"].as_str().ok_or(BAD)?;
    let folder = tempfile::tempdir().map_err(|e| e.to_string())?;
    let (rpc, stdout) = Rpc::spawn(&command, &folder.path().to_string_lossy(), &launch.env).map_err(|_| FAILED)?;
    let host = Host(Arc::new(rpc));
    let reader = host.0.clone();
    let ui = webview.clone();
    let provider = id.clone();
    let consent = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let allow = consent.clone();
    std::thread::spawn(move || {
        let (events, _) = async_channel::bounded(1);
        rpc::read(&reader, stdout, &events, |m| {
            if let Some(rid) = m.get("id") {
                if m["method"] == "elicitation/create" {
                    let accepted = allow.load(std::sync::atomic::Ordering::Acquire) && browser(&ui, &provider, &m["params"]);
                    let _ = reader.respond(rid, Ok(json!({"action":if accepted{"accept"}else{"decline"}})));
                } else {
                    let _ = reader.respond(rid, Err((-32601, "Unsupported during sign-in".into())));
                }
            }
            None
        });
    });
    let info = acp::initialize(&host.0, json!({"auth":{"terminal":true},"elicitation":{"url":{}}}), true).await.map_err(|_| FAILED)?;
    if action == "discover" {
        let rows=advertised(&info).map(|method|json!({"id":method["id"],"name":method["name"].as_str().map(ade_core::log::redact),"kind":kind(method),"vars":vars(method),"configured":vars(method).into_iter().filter(|name|selected.credentials.contains_key(*name)).collect::<Vec<_>>()})).collect::<Vec<_>>();
        return Ok(json!(rows));
    }
    let method = advertised(&info).find(|m| m["id"] == request["method"] && request["kind"] == kind(m)).ok_or("The ACP sign-in method changed. Refresh sign-in methods.")?;
    if action != "start" || request["confirmed"] != true {
        return Err("Confirm the login change.".into());
    }
    let is_terminal = kind(method) == "terminal";
    let prepared = if is_terminal { Some(terminal(command.clone(), method)?) } else { None };
    {
        let mut store = state.lock().unwrap();
        let (now, args, _) = target(&store, &id)?;
        if now != selected || args != command {
            return Err("The ACP command changed. Retry sign-in.".into());
        }
        if kind(method) == "env_var" {
            save_keys(&mut store, &selected, method, &request)?;
        }
        webview.state::<crate::ipc::Sessions>().stop_local_acp(&store, &selected.command)?;
    }
    webview.state::<Probes>().statuses.lock().unwrap().retain(|(key, _), _| key != &id);
    if let Some(command) = prepared {
        return Ok(command);
    }
    if kind(method) == "agent" {
        consent.store(true, std::sync::atomic::Ordering::Release);
        rpc::result(host.0.request("authenticate", json!({"methodId":method["id"]}))).await.map_err(|_| FAILED)?;
    }
    Ok(Value::Null)
}
#[tauri::command]
pub async fn provider_acp_login(webview: Webview, id: String, request: Value) -> Result<Value, String> {
    let window = crate::local_page::own_window(&webview)?;
    if request["action"] == "answer" {
        let mut pending = CONSENTS.lock().unwrap();
        let token = request["token"].as_str().ok_or(BAD)?;
        let answer = pending.get(token).filter(|v| v.window == window).ok_or("The request expired.")?;
        answer.decision.send(request["accept"] == true).map_err(|_| FAILED)?;
        pending.remove(token);
        return Ok(Value::Null);
    }
    let delay = if request["action"] == "discover" { 20 } else { 180 };
    probe::within(Duration::from_secs(delay), "ACP sign-in timed out.".into(), run(webview, id, request)).await
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn auth_discovery_does_not_return_keys_or_unsafe_names() {
        let method = json!({"id":"key","type":"env_var","vars":[{"name":"MODEL_API_KEY"},{"name":"PATH"},{"name":"LD_API_KEY"}]});
        assert_eq!(vars(&method), ["MODEL_API_KEY"]);
        let bad = json!({"args":["login\nexit"]});
        assert!(terminal(vec!["agent".into()], &bad).is_err());
        let command = terminal(vec!["example".into(), "acp".into()], &json!({"args":["login","two words","$noExpansion"]})).unwrap();
        assert_eq!(command["command"], json!(["example", "acp", "login", "two words", "$noExpansion"]));
    }
    #[test]
    fn local_credential_references_are_per_command_and_not_in_the_provider_list() {
        let home = tempfile::tempdir().unwrap();
        let mut store = Store::open(home.path()).unwrap();
        let custom = Custom { name: "Example".to_string(), command: vec!["sample".into()], ..Default::default() };
        store.set_key(None, &["providers", "custom"], Some(json!([custom]))).unwrap();
        let method = json!({"vars":[{"name":"MODEL_API_KEY"}]});
        assert!(save_keys(&mut store, &custom, &method, &json!({"credentials":{"MODEL_API_KEY":"plain"}})).is_err());
        save_keys(&mut store, &custom, &method, &json!({"credentials":{"MODEL_API_KEY":"keychain:mock"}})).unwrap();
        let (_, _, launch) = target(&store, "custom:Example").unwrap();
        assert!(launch.negotiate_v2);
        assert_eq!(launch.var("MODEL_API_KEY"), Some("keychain:mock"));
        assert!(!json!(catalog::view(&store)).to_string().contains("keychain:mock"));
    }
}
