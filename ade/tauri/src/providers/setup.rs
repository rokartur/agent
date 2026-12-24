//! Only a user-initiated installation may open npm. A Codex API key goes
//! from the agent's existing secret reference directly to its CLI's stdin.
use super::{Probes, TerminalCommand, accounts, catalog, config, profile};
use ade_core::{agents, store::Store};
use std::io::Write;
use std::process::Stdio;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::State;

fn install(store: &Store, id: &str) -> Result<TerminalCommand, String> {
    if store.locked(&["providers"]) || store.locked(&["agents"]) {
        return Err(store.policy.manages("provider settings"));
    }
    if config::read(store).disabled.iter().any(|entry| entry == id) {
        return Err("Turn this provider on to install it.".into());
    }
    if id == "cursor" {
        return super::grok::install(store);
    }
    let packages: &[&str] = match id {
        "codex" => &["@openai/codex"],
        "claudeAgent" => &["@agentclientprotocol/claude-agent-acp", "@anthropic-ai/claude-code"],
        _ => return Err("Use this provider's installation instructions.".into()),
    };
    let provider = catalog::find(store, id)?;
    let command = ["npm", "install", "-g"].iter().chain(packages).map(|arg| arg.to_string()).collect();
    Ok(TerminalCommand { command, title: format!("Install {}", provider.name), hint: "npm installs the listed packages globally. Choose Done to check the installation and sign in.".into() })
}

#[tauri::command]
pub fn provider_install_command(store: State<Mutex<Store>>, id: String) -> Result<TerminalCommand, String> {
    install(&store.lock().unwrap(), &id)
}

struct KeyLogin {
    reference: String,
    env: Vec<(String, String)>,
}

fn prepare(store: &Store, account: &str) -> Result<KeyLogin, String> {
    if super::chatgpt::active(store, account) {
        return Err("Choose Use existing CLI before signing in with an API key.".into());
    }
    if config::read(store).disabled.iter().any(|id| id == "codex") {
        return Err("Enable Codex to sign in.".into());
    }
    let settings = store.settings(None);
    let reference = settings
        .agents
        .get("Codex")
        .and_then(|own| own.env.get("OPENAI_API_KEY"))
        .filter(|value| config::reference(value).is_some())
        .ok_or("Set OPENAI_API_KEY to a Keychain or 1Password reference under Variables first.")?
        .clone();
    let provider = catalog::find(store, "codex")?;
    let (mut command, _) = agents::launch(&settings, &provider.command, Some(account), &store.accounts());
    let mut profile_env = Vec::new();
    profile::apply(store, "Codex", account, &mut command, &mut profile_env);
    if catalog::program_of(&command) != "codex" {
        return Err("Use the standard Codex CLI on PATH for API key sign-in.".into());
    }
    Ok(KeyLogin { reference, env: accounts::login_environment(store, &provider, account, profile_env)? })
}

fn login(request: KeyLogin) -> Result<(), String> {
    let program = catalog::locate("codex").ok_or("Install Codex to sign in.")?;
    let secret = agents::secrets(&[("OPENAI_API_KEY".into(), request.reference)]).map_err(|_| "Could not read OPENAI_API_KEY. Check the secret reference and try again.")?;
    let key = &secret[0].1;
    if key.is_empty() || key.len() > 1024 || key.chars().any(char::is_control) {
        return Err("Check the value of OPENAI_API_KEY and try again.".into());
    }
    let mut child = agents::command(&program.to_string_lossy())
        .args(["login", "--with-api-key"])
        .envs(request.env)
        .env_remove("OPENAI_API_KEY")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Could not start Codex. Check its installation.")?;
    let sent = child.stdin.take().is_some_and(|mut pipe| pipe.write_all(key.as_bytes()).is_ok());
    let start = Instant::now();
    while sent && start.elapsed() < Duration::from_secs(30) {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(_)) => return Err("Codex could not sign in. Check your API key and try again.".into()),
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    Err("Codex did not complete sign-in. Try again.".into())
}

#[tauri::command]
pub async fn provider_codex_key_login(store: State<'_, Mutex<Store>>, probes: State<'_, Probes>, account: String) -> Result<(), String> {
    let request = prepare(&store.lock().unwrap(), &account)?;
    let result = tauri::async_runtime::spawn_blocking(move || login(request)).await.map_err(|_| "Could not start sign-in.")?;
    probes.statuses.lock().unwrap().remove(&("codex".into(), account));
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn install_only_offers_fixed_packages_and_api_login_requires_a_reference() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(dir.path()).unwrap();
        assert_eq!(install(&store, "codex").unwrap().command, ["npm", "install", "-g", "@openai/codex"]);
        assert_eq!(install(&store, "claudeAgent").unwrap().command, ["npm", "install", "-g", "@agentclientprotocol/claude-agent-acp", "@anthropic-ai/claude-code"]);
        assert!(install(&store, "custom").is_err());
        assert!(prepare(&store, "").is_err());
        store.set_key(None, &["agents", "Codex", "env", "OPENAI_API_KEY"], Some(serde_json::json!("not-a-reference"))).unwrap();
        assert!(prepare(&store, "").is_err());
        store.set_key(None, &["agents", "Codex", "env", "OPENAI_API_KEY"], Some(serde_json::json!("op://fixture/test/password"))).unwrap();
        assert!(prepare(&store, "").is_ok());
        assert!(prepare(&store, "missing").is_err());
        store.set_key(None, &["providers", "disabled"], Some(serde_json::json!(["codex"]))).unwrap();
        assert!(prepare(&store, "").is_err());
        assert!(install(&store, "codex").is_err());
    }
}
