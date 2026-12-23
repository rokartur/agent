//! An app-owned Codex profile for ChatGPT device authorization. Only Codex interacts with the
//! credentials. ADE activates this profile after an account/read response confirms the sign-in.
use super::{AuthAction, Probes, TerminalCommand, accounts, config, profile};
use ade_core::{
    agents::{Launch, codex},
    store::{SessionMeta, Store},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};
use tauri::{AppHandle, Manager};

const SETTING: &str = "codexChatGptConnections";
const PATH_ERROR: &str = "Cannot open the private Codex home.";
fn check(store: &Store, account: &str) -> Result<(), String> {
    if !store.policy.max_mode.is_empty() || store.locked(&[SETTING]) {
        return Err(store.policy.manages("Codex accounts"));
    }
    config::changeable(store, "codex", "Codex")?;
    profile::identify(store, "codex", account).map(drop)
}
fn key(account: &str) -> String {
    format!("account:{account}")
}
pub(crate) fn active(store: &Store, account: &str) -> bool {
    check(store, account).is_ok() && store.layers("").user[SETTING][key(account)] == true
}
/// Whether the next start of `meta`'s agent is Codex on its account's ChatGPT connection.
pub(crate) fn runs(store: &Store, meta: &SessionMeta) -> bool {
    codex_here(meta) && active(store, &meta.account)
}
pub(super) fn codex_here(meta: &SessionMeta) -> bool {
    meta.remote_host().is_none() && ade_core::agents::known(&crate::ipc::command_of(meta)).is_some_and(|known| known.name == "Codex")
}
/// Whether the conversation of the Codex session `meta` is in its account's ChatGPT home.
pub(super) fn holds(store: &Store, meta: &SessionMeta) -> bool {
    fn named(dir: &Path, thread: &str) -> bool {
        std::fs::read_dir(dir).into_iter().flatten().flatten().any(|entry| match entry.file_type() {
            Ok(kind) if kind.is_dir() => named(&entry.path(), thread),
            kind => kind.is_ok() && entry.file_name().to_string_lossy().contains(thread),
        })
    }
    let home = home(store, &meta.account);
    !meta.agent_session.is_empty() && ["sessions", "archived_sessions"].iter().any(|dir| named(&home.join(dir), &meta.agent_session))
}
/// Every account of Codex on its ChatGPT connection; the default login is the empty name.
pub(crate) fn connected(store: &Store) -> BTreeSet<String> {
    let listed = store.settings(None).agents.get("Codex").map(|own| own.accounts.clone()).unwrap_or_default();
    listed.into_iter().chain([String::new()]).filter(|account| active(store, account)).collect()
}
fn home(store: &Store, account: &str) -> PathBuf {
    let hash = ring::digest::digest(&ring::digest::SHA256, account.as_bytes());
    let name = hash.as_ref().iter().map(|b| format!("{b:02x}")).collect::<String>();
    store.root.join(format!("codex-chatgpt-{name}"))
}
pub(super) fn directory(store: &Store, account: &str) -> Result<PathBuf, String> {
    let path = home(store, account);
    if path.symlink_metadata().is_ok_and(|m| !m.is_dir()) {
        return Err(PATH_ERROR.into());
    }
    accounts::ensure_dir(&path)?;
    if ade_core::workspace::canonicalize(&path).map_err(|_| PATH_ERROR)?.parent() != Some(ade_core::workspace::canonicalize(&store.root).map_err(|_| PATH_ERROR)?.as_path()) {
        return Err(PATH_ERROR.into());
    }
    Ok(path)
}
fn environment(store: &Store, account: &str) -> Result<Vec<(String, String)>, String> {
    let path = directory(store, account)?.to_string_lossy().into_owned();
    Ok(vec![("CODEX_HOME".into(), path.clone()), ("CODEX_SQLITE_HOME".into(), path), ("OPENAI_API_KEY".into(), String::new()), ("CODEX_API_KEY".into(), String::new())])
}
pub(super) fn configure(store: &Store, account: &str, command: &mut Vec<String>, env: &mut Vec<(String, String)>) {
    *command = vec!["codex".into(), "app-server".into()];
    match environment(store, account) {
        Ok(vars) => *env = vars,
        Err(_) => *command = vec![String::new()],
    }
}
pub(super) fn terminal(store: &Store, account: &str, action: AuthAction) -> Result<TerminalCommand, String> {
    check(store, account)?;
    let mut args = vec!["codex".into()];
    match action {
        AuthAction::Login => args.extend(["login".into(), "--device-auth".into()]),
        AuthAction::Logout => args.push("logout".into()),
    }
    let login = action == AuthAction::Login;
    Ok(TerminalCommand {
        command: accounts::with_env(&environment(store, account)?, args),
        title: if login { "Connect ChatGPT".into() } else { "Sign out of ChatGPT".into() },
        hint: if login { "Complete device authorization with Codex, then choose Done to verify the ChatGPT account.".into() } else { "This signs out the separate ChatGPT profile only.".into() },
    })
}
#[tauri::command]
pub async fn provider_chatgpt(app: AppHandle, account: String, action: String) -> Result<Value, String> {
    if action == "usage" {
        crate::onboarding::open_url("https://chatgpt.com/#settings/Usage").map_err(|_| "Could not open ChatGPT usage.")?;
        return Ok(Value::Null);
    }
    let state = app.state::<Mutex<Store>>();
    let keep = action == "activate";
    let profile = {
        let store = state.lock().unwrap();
        if action == "read" {
            return Ok(json!({"active":active(&store,&account),"locked":check(&store,&account).is_err()}));
        }
        check(&store, &account)?;
        match action.as_str() {
            "connect" => return serde_json::to_value(terminal(&store, &account, AuthAction::Login)?).map_err(|error| error.to_string()),
            "activate" => Some(Launch { env: environment(&store, &account)?, codex_chatgpt: true, ..Default::default() }),
            "existing" => None,
            _ => return Err("Unknown ChatGPT connection action.".into()),
        }
    };
    if let Some(launch) = profile {
        let dir = tempfile::tempdir().map_err(|_| PATH_ERROR)?;
        let probe = codex::probe_catalog(&["codex".into(), "app-server".into()], &launch, &dir.path().to_string_lossy(), Duration::from_secs(12), false).await?;
        if probe.account != "chatgpt" {
            return Err("Codex did not confirm a ChatGPT sign-in. Finish authorization and try again.".into());
        }
    }
    let mut store = state.lock().unwrap();
    check(&store, &account)?;
    if store.sessions().iter().any(|m| m.account == account && ade_core::agents::speaks_codex(&m.command) && store.running().contains(&m.id)) {
        return Err("Wait for active Codex turns to finish.".into());
    }
    store.set_key(None, &[SETTING, &key(&account)], keep.then_some(json!(true)))?;
    app.state::<Probes>().statuses.lock().unwrap().remove(&("codex".to_owned(), account.clone()));
    app.state::<Probes>().limits.lock().unwrap().remove(&("Codex".to_owned(), account));
    Ok(json!({"active":keep,"locked":false}))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn connecting_does_not_change_the_active_cli_or_share_a_home() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(dir.path()).unwrap();
        let command = terminal(&store, "", AuthAction::Login).unwrap();
        assert!(command.command.join(" ").contains("--device-auth"));
        assert_ne!(directory(&store, "").unwrap(), directory(&store, "red").unwrap());
        assert!(!active(&store, ""));
        assert!(terminal(&store, "unknown", AuthAction::Login).is_err());
        store.policy.organization = "Orchard".into();
        store.policy.max_mode = "ask".into();
        assert!(terminal(&store, "", AuthAction::Login).is_err_and(|error| error == "Orchard manages Codex accounts."));
        store.policy.max_mode.clear();
        store.policy.settings = json!({"providers":{"disabled":["codex"]}});
        assert!(terminal(&store, "", AuthAction::Login).is_err_and(|error| error == "Orchard manages Codex."));
    }
}
