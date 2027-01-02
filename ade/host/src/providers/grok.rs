//! Grok Build is the local Cursor SDK, not a cursor-agent subprocess. No SDK code
//! is distributed with the app. A user-initiated npm ci verifies the pinned lock.
use super::{AuthAction, Probes, TerminalCommand, accounts, catalog, config};
use crate::shell::State;
use ade_core::{agents::Launch, store::Store};
use serde_json::json;
use std::io::Write;
use std::path::Path;
use std::sync::Mutex;

pub(crate) const COMMAND: [&str; 2] = ["ade-grok", "acp"];
const NAME: &str = "Grok Build";
const ID: &str = "cursor";
const DIR: &str = "grok-build-sdk/1.5.5";
const BRIDGE: &str = "ade-grok.mjs";
const NEED_NODE: &str = "Install Node.js 22.13 or later for Grok Build.";
const NEED_SDK: &str = "Install the Grok Build SDK under Settings → Providers.";
const INVALID: &str = "Check the Grok Build profile directory. Linked directories are not supported.";

pub(super) fn ensure(path: &Path) -> Result<(), String> {
    if path.symlink_metadata().is_ok_and(|m| !m.is_dir()) {
        return Err(INVALID.into());
    }
    accounts::ensure_dir(path)
}

pub(super) fn put(root: &Path, name: &str, data: &str) -> Result<(), String> {
    let path = root.join(name);
    if let Ok(meta) = path.symlink_metadata() {
        if !meta.is_file() {
            return Err(INVALID.into());
        }
        if meta.len() == data.len() as u64 && std::fs::read_to_string(&path).is_ok_and(|old| old == data) {
            return Ok(());
        }
    }
    let mut file = tempfile::NamedTempFile::new_in(root).map_err(|_| INVALID)?;
    file.write_all(data.as_bytes()).map_err(|_| INVALID)?;
    file.persist(path).map_err(|_| INVALID)?;
    Ok(())
}

pub(super) fn install(store: &Store) -> Result<TerminalCommand, String> {
    catalog::locate("node").ok_or(NEED_NODE)?;
    let root = store.root.join(DIR);
    ensure(root.parent().ok_or(INVALID)?)?;
    ensure(&root)?;
    put(&root, "package.json", include_str!("grok/package.json"))?;
    put(&root, "package-lock.json", include_str!("grok/package-lock.json"))?;
    let command = vec!["npm".into(), "--prefix".into(), root.to_string_lossy().to_string(), "ci".into(), "--ignore-scripts".into(), "--no-audit".into(), "--no-fund".into()];
    Ok(TerminalCommand {
        command,
        title: "Install Grok Build".into(),
        hint: "Installs @cursor/sdk 1.5.5 in Agent’s private directory. Node.js 22.13 or later is required. Choose Done after npm finishes.".into(),
    })
}

pub(super) fn version() -> &'static str {
    DIR.rsplit('/').next().unwrap_or_default()
}

pub(crate) fn installed(store: &Store) -> bool {
    let path = store.root.join(DIR).join("node_modules/@cursor/sdk/package.json");
    std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok()).is_some_and(|v| v["name"] == "@cursor/sdk" && v["version"] == "1.5.5")
}

pub(super) fn supported(version: &str) -> bool {
    let mut v = version.split('.').map(|s| s.parse::<u32>());
    matches!((v.next(),v.next()),(Some(Ok(major)),Some(Ok(minor))) if (major,minor)>=(22,13))
}

fn check(store: &Store, account: &str) -> Result<(), String> {
    if config::read(store).disabled.iter().any(|id| id == ID) {
        return Err("Enable Grok Build first.".into());
    }
    if !account.is_empty() && (accounts::account_name(account)? != account || !store.settings(None).agents.get(NAME).is_some_and(|own| own.accounts.iter().any(|entry| entry == account))) {
        return Err("Select an existing Grok Build account.".into());
    }
    Ok(())
}

fn reference(store: &Store, account: &str) -> Result<Option<String>, String> {
    let user = if store.locked(&["providers"]) { store.policy.settings["providers"].clone() } else { store.layers("").user["providers"].clone() };
    let key = user[ID][format!("account:{account}")]["apiKey"]
        .as_str()
        .map(String::from)
        .or_else(|| if account.is_empty() { store.settings(None).agents.get(NAME)?.env.get("CURSOR_API_KEY").cloned() } else { None });
    if key.as_deref().is_some_and(|s| config::reference(s).is_none()) {
        return Err("Use a Keychain or 1Password reference for CURSOR_API_KEY.".into());
    }
    Ok(key)
}

fn command(store: &Store, account: &str, action: &str) -> Result<Vec<String>, String> {
    check(store, account)?;
    let node = catalog::locate("node").filter(|p| p.is_absolute()).ok_or(NEED_NODE)?;
    if !installed(store) {
        return Err(NEED_SDK.into());
    }
    let sdk = store.root.join(DIR);
    let dir = store.accounts().join(NAME).join(if account.is_empty() { ".default" } else { account });
    for root in [sdk.parent().ok_or(INVALID)?, &sdk, &store.accounts(), dir.parent().ok_or(INVALID)?, &dir] {
        ensure(root)?;
    }
    put(&sdk, BRIDGE, include_str!("grok/ade-grok.mjs"))?;
    Ok(vec![node.to_string_lossy().to_string(), sdk.join(BRIDGE).to_string_lossy().to_string(), action.into(), dir.to_string_lossy().to_string()])
}

pub(crate) fn launch(store: &Store, account: &str, launch: &mut Launch) -> Result<Vec<String>, String> {
    let command = command(store, account, "acp")?;
    launch.env.retain(|(name, _)| !name.to_ascii_uppercase().starts_with("CURSOR_") && !name.to_ascii_uppercase().starts_with("NODE_") && !name.eq_ignore_ascii_case("ADE_GROK_HOME"));
    if let Some(key) = reference(store, account)? {
        launch.env.push(("CURSOR_API_KEY".into(), key));
    }
    Ok(command)
}

pub(super) fn auth(store: &Store, account: &str, action: AuthAction) -> Result<TerminalCommand, String> {
    if reference(store, account)?.is_some() {
        return Err("Remove this account’s CURSOR_API_KEY reference before using browser sign-in or signing out.".into());
    }
    let (action, title) = match action {
        AuthAction::Login => ("login", "Sign in to Grok Build"),
        AuthAction::Logout => ("logout", "Sign out of Grok Build"),
    };
    let command = command(store, account, action)?;
    let clear = ["NODE_OPTIONS", "CURSOR_API_KEY", "CURSOR_BACKEND_URL", "CURSOR_WEBSITE_URL"].map(|name| (name.to_string(), String::new()));
    Ok(TerminalCommand {
        command: accounts::with_env(&clear, command),
        title: title.into(),
        hint: "Follow the browser sign-in if prompted. Close this panel after the SDK confirms completion.".into(),
    })
}

#[tauri::command]
pub fn provider_grok_key(store: State<Mutex<Store>>, sessions: State<crate::ipc::Sessions>, probes: State<Probes>, account: String, value: Option<String>) -> Result<bool, String> {
    let mut store = store.lock().unwrap();
    check(&store, &account)?;
    if let Some(text) = value {
        if store.locked(&["providers"]) || store.locked(&["agents"]) {
            return Err(store.policy.manages("this provider"));
        }
        if !text.is_empty() && (config::reference(&text).is_none() || text.chars().any(char::is_control) || text.len() > 512) {
            return Err("Use a Keychain or 1Password reference. Do not paste the key.".into());
        }
        sessions.stop_grok(&store, &account)?;
        store.set_key(None, &["providers", ID, &format!("account:{account}"), "apiKey"], (!text.is_empty()).then(|| json!(text)))?;
        probes.statuses.lock().unwrap().remove(&(ID.into(), account.clone()));
    }
    Ok(reference(&store, &account)?.is_some())
}

pub(super) fn check_switch(store: &Store, meta: &ade_core::store::SessionMeta, expected: &str, account: &str) -> Result<(), String> {
    if meta.command != COMMAND || meta.account != expected || account == expected || meta.private || meta.archived || meta.remote_host().is_some() {
        return Err("Select the active local Grok Build session and a different account.".into());
    }
    check(store, account)
}

/// The explicit stop-and-switch button belongs to the desktop only. Failover and remote
/// callers retain their normal idle-only semantics. Validate the destination before stopping.
#[tauri::command]
pub async fn provider_grok_switch(app: crate::shell::AppHandle, id: String, expected: String, account: String) -> Result<(), String> {
    crate::shell::task::spawn_blocking(move || {
        let state = app.state::<Mutex<Store>>();
        {
            let store = state.lock().unwrap();
            let meta = store.session(&id).ok_or("Session unavailable.")?;
            check_switch(&store, &meta, &expected, &account)?;
            app.state::<crate::ipc::Sessions>().stop_grok_scope(&store, &expected, Some(&id))?;
        }
        // Wait for the recorder to commit TurnEnd. A late new turn is rejected under
        // the store lock by switch_checked and is never stopped by this request.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while state.lock().unwrap().running().contains(&id) {
            if std::time::Instant::now() >= deadline {
                return Err("Grok Build is still stopping. The account has not changed.".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        super::failover::switch_checked(&app, &id, &account, Some(&expected))
    })
    .await
    .map_err(|_| "Could not switch this Grok Build session.")?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grok_profile_never_inherits_a_key_from_another_account() {
        assert!(!supported("22.12.8"));
        assert!(supported("22.13.0"));
        assert!(supported("23.0.0"));
        let temp = tempfile::tempdir().unwrap();
        let mut store = Store::open(temp.path()).unwrap();
        store.set_key(None, &["agents", NAME, "accounts"], Some(json!(["red", "blue"]))).unwrap();
        store.set_key(None, &["agents", NAME, "env", "CURSOR_API_KEY"], Some(json!("keychain:ade-fixture-default"))).unwrap();
        store.set_key(None, &["providers", ID, "account:red", "apiKey"], Some(json!("op://fixture/entry/key"))).unwrap();
        assert_eq!(reference(&store, "red").unwrap().as_deref(), Some("op://fixture/entry/key"));
        assert!(reference(&store, "blue").unwrap().is_none());
        assert!(reference(&store, "").unwrap().is_some());
        assert!(check(&store, "../red").is_err());
        assert!(auth(&store, "red", AuthAction::Login).is_err());
        assert!(!installed(&store));
    }
}
