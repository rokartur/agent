//! GitHub Copilot's login on the providers page. Its CLI keeps the login, and signs in and out on its own server.

use std::sync::Mutex;

use ade_core::agents::{self, Launch, copilot::account};
use ade_core::store::Store;

use super::{Probes, catalog, config, probe};
use crate::shell::State;

const ID: &str = "copilot";
const OWN_TOKEN: &str = "This provider signs in with the GitHub token in its environment variables. Remove the variable to sign in here.";

/// Copilot's server as a thread runs it, without the secret references: a login needs none of them.
pub(crate) fn server(store: &Store) -> Result<(Vec<String>, Launch), String> {
    let provider = catalog::find(store, ID)?;
    if config::read(store).disabled.contains(&provider.id) {
        return Err(format!("{} is disabled. Enable it in Settings → Providers.", provider.name));
    }
    let (mut command, mut launch) = agents::launch(&store.settings(None), &provider.command, Some(""), &store.accounts());
    super::profile::apply(store, &provider.name, "", &mut command, &mut launch.env);
    if !agents::copilot::speaks(&command) {
        return Err("This provider runs a program of your own. Sign in with that program.".into());
    }
    if launch.env.iter().any(|(name, value)| account::is_token(name) && !value.trim().is_empty()) {
        return Err(OWN_TOKEN.into());
    }
    launch.env.retain(|(_, value)| config::reference(value).is_none());
    Ok((command, Launch { env: launch.env, ..Launch::default() }))
}

#[tauri::command]
pub async fn provider_copilot_sign_out(store: State<'_, Mutex<Store>>, probes: State<'_, Probes>) -> Result<(), String> {
    let (command, launch) = server(&store.lock().unwrap())?;
    let dir = probe::scratch()?;
    let result = account::sign_out(&command, &launch, &dir.path().to_string_lossy()).await;
    probes.statuses.lock().unwrap().remove(&(ID.into(), String::new()));
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_login_runs_on_copilots_own_server_and_not_over_a_token_the_user_set() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("app")).unwrap();
        let mut set = |own: serde_json::Value| {
            store.set_key(None, &["agents", "GitHub Copilot"], Some(own)).unwrap();
            server(&store)
        };
        let (command, launch) = set(json!({"command": ["/opt/copilot"], "env": {"COPILOT_HOME": "/c", "PROXY_KEY": "keychain:proxy"}})).unwrap();
        assert_eq!(command, ["/opt/copilot", "--headless", "--no-auto-update", "--stdio"]);
        assert_eq!(launch.env, [("COPILOT_HOME".to_string(), "/c".to_string())]);
        assert_eq!(set(json!({"env": {"GH_TOKEN": "keychain:work"}})).unwrap_err(), OWN_TOKEN);
        assert!(set(json!({"command": ["my-bridge"]})).is_err());
    }
}
