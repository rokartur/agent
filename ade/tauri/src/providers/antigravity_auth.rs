//! Device-selected Antigravity authentication. Never accept a raw API key
//! or put a resolved key on a command line, in a settings file or an IPC reply.
use super::{AuthAction, Probes, TerminalCommand, accounts, antigravity, config};
use ade_core::{agents, store::Store};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::State;

pub(crate) mod context;
pub(crate) mod usage;

const NAME: &str = "Antigravity";
const ID: &str = "antigravity";
const PERSONAL: &str = "oauth-personal";
const ENTERPRISE: &str = "oauth-business";
const GEMINI: &str = "gemini-api-key";
const VERTEX: &str = "agent-platform";

#[derive(Deserialize, Serialize, Default)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
struct Profile {
    method: String,
    project: String,
    location: String,
    global_mcp: bool,
}

fn directory(store: &Store, account: &str) -> Result<PathBuf, String> {
    if !account.is_empty() && (accounts::account_name(account)? != account || !store.settings(None).agents.get(NAME).is_some_and(|own| own.accounts.iter().any(|a| a == account))) {
        return Err("Choose an existing Antigravity account.".into());
    }
    let path = agents::account_dir(&store.accounts(), NAME, if account.is_empty() { ".default" } else { account });
    for p in [store.accounts(), store.accounts().join(NAME), path.clone(), path.join("antigravity-acp")] {
        if p.symlink_metadata().is_ok_and(|m| !m.is_dir()) {
            return Err("Use a private Antigravity profile directory without links.".into());
        }
    }
    Ok(path)
}

fn profile(store: &Store, account: &str) -> Result<Profile, String> {
    let layer = if store.locked(&["providers"]) { store.policy.settings["providers"].clone() } else { store.layers("").user["providers"].clone() };
    let raw = &layer["antigravity"][format!("account:{account}")];
    if raw.is_null() {
        return Ok(Profile { method: PERSONAL.into(), ..Profile::default() });
    }
    serde_json::from_value(raw.clone()).map_err(|_| "Invalid Antigravity profile.".into())
}

impl Profile {
    fn key(&self, store: &Store) -> Result<Option<(String, String)>, String> {
        let token = |value: &str| !value.is_empty() && value.len() <= 128 && value.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'));
        let pair = token(&self.project) && token(&self.location);
        let no_pair = self.project.is_empty() && self.location.is_empty();
        let key = match self.method.as_str() {
            PERSONAL if no_pair => return Ok(None),
            ENTERPRISE | VERTEX if pair => return Ok(None),
            GEMINI if no_pair => "GEMINI_API_KEY",
            VERTEX if no_pair => "GOOGLE_API_KEY",
            _ => return Err("Choose a supported sign-in method. Supply both the GCP project and location for Enterprise or Vertex ADC.".into()),
        };
        let settings = store.settings(None);
        let value = settings
            .agents
            .get(NAME)
            .and_then(|own| own.env.get(key))
            .filter(|value| config::reference(value).is_some())
            .ok_or_else(|| format!("Set {key} as a Keychain or 1Password reference under Environment first."))?;
        Ok(Some((key.into(), value.clone())))
    }
    fn write_settings(&self, root: &std::path::Path) -> Result<(), String> {
        let dir = root.join("antigravity-acp");
        accounts::ensure_dir(root)?;
        accounts::ensure_dir(&dir)?;
        let path = dir.join("settings.json");
        let mut data = match path.symlink_metadata() {
            Ok(meta) if meta.is_file() && meta.len() <= 1024 * 1024 => {
                serde_json::from_slice::<Value>(&std::fs::read(&path).map_err(|e| e.to_string())?).map_err(|_| "Cannot read Antigravity settings.")?
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => json!({}),
            _ => return Err("Cannot safely update Antigravity settings.".into()),
        };
        let obj = data.as_object_mut().ok_or("Expected an Antigravity settings object.")?;
        obj.insert("auth".into(), json!({"type":self.method}));
        if self.project.is_empty() {
            obj.remove("gcp");
        } else {
            obj.insert("gcp".into(), json!({"project":self.project,"location":self.location}));
        }
        let mut temp = tempfile::NamedTempFile::new_in(&dir).map_err(|e| e.to_string())?;
        temp.write_all(&serde_json::to_vec_pretty(&data).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        temp.persist(&path).map_err(|e| e.to_string())?;
        Ok(())
    }
}

fn prepare(store: &Store, account: &str, command: &mut Vec<String>, launch: &mut agents::Launch) -> Result<String, String> {
    let root = directory(store, account)?;
    let selected = profile(store, account)?;
    let key = selected.key(store)?;
    if command.len() != 2 || command[1] != "acp" {
        return Err("Use the standard agy acp command for managed Antigravity sign-in.".into());
    }
    command.extend(["--gemini-dir".into(), root.to_string_lossy().into_owned(), "--app-data-dir".into(), "antigravity-acp".into()]);
    launch.env.retain(|(name, _)| !agents::ANTIGRAVITY_ENV.iter().any(|reserved| name.eq_ignore_ascii_case(reserved)));
    launch.env.extend([("GEMINI_HOME".into(), root.to_string_lossy().into_owned()), ("AGY_ACP_FORCE_FILE_STORAGE".into(), "1".into()), ("AGY_CLI_DISABLE_AUTO_UPDATE".into(), "true".into())]);
    if selected.method == PERSONAL {
        // Older agy versions use their remote storage path only when this hint
        // is present. Never forward a host address through the terminal command.
        launch.env.retain(|(name, _)| !name.eq_ignore_ascii_case("SSH_CONNECTION"));
        launch.env.push(("SSH_CONNECTION".into(), "127.0.0.1 0 127.0.0.1 0".into()));
        launch.env.push(("AGY_CLI_FORCE_FILE_TOKEN_STORAGE".into(), "1".into()))
    }
    launch.env.extend(key);
    Ok(selected.method)
}
pub(crate) fn apply(store: &Store, account: &str, command: &mut Vec<String>, launch: &mut agents::Launch) {
    launch.antigravity_auth = Some(prepare(store, account, command, launch));
}

pub(super) fn sign_in(store: &Store, account: &str, action: AuthAction) -> Result<TerminalCommand, String> {
    if config::read(store).disabled.iter().any(|s| s == ID) {
        return Err("Enable Antigravity first.".into());
    }
    let selected = profile(store, account)?;
    if !matches!(selected.method.as_str(), PERSONAL | ENTERPRISE) {
        return Err("This method uses the configured key or application default credentials at session start.".into());
    }
    let (mut cmd, mut launch) = agents::launch(&store.settings(None), &["agy".into(), "acp".into()], Some(account), &store.accounts());
    antigravity::resolve(store, &mut cmd);
    prepare(store, account, &mut cmd, &mut launch)?;
    let root = directory(store, account)?;
    selected.write_settings(&root)?;
    let mut env: Vec<(String, String)> = agents::ANTIGRAVITY_ENV.iter().map(|name| (name.to_string(), String::new())).collect();
    for (name, value) in launch.env {
        if agents::ANTIGRAVITY_ENV.contains(&name.as_str()) && name.starts_with("AGY_") || name == "GEMINI_HOME" || (name == "SSH_CONNECTION" && selected.method == PERSONAL) {
            env.retain(|(key, _)| key != &name);
            env.push((name, value));
        }
    }
    let (title, hint) = match action {
        AuthAction::Login => {
            cmd.push("--login".into());
            ("Sign in to Antigravity", "Follow the Google link. Enter the returned code only at the CLI prompt. Close this panel after sign-in.")
        }
        AuthAction::Logout => {
            cmd.truncate(1);
            cmd.push("logout".into());
            ("Sign out of Antigravity", "Complete sign-out for the selected Antigravity profile.")
        }
    };
    Ok(TerminalCommand { command: accounts::with_env(&env, cmd), title: title.into(), hint: hint.into() })
}

#[tauri::command]
pub fn provider_antigravity_auth(store: State<Mutex<Store>>, sessions: State<crate::ipc::Sessions>, probes: State<Probes>, account: String, value: Option<Value>) -> Result<Value, String> {
    let mut store = store.lock().unwrap();
    let dir = directory(&store, &account)?;
    if let Some(raw) = value {
        if store.locked(&["providers"]) || store.locked(&["agents"]) || config::read(&store).disabled.iter().any(|s| s == ID) {
            return Err("This provider is managed or disabled.".into());
        }
        if store.sessions().iter().any(|s| s.command == ["agy", "acp"] && s.account == account && (store.running().contains(&s.id) || sessions.has_live_agent(&s.id))) {
            return Err("Close active Antigravity sessions for this account before changing its connection.".into());
        }
        let selected: Profile = serde_json::from_value(raw).map_err(|_| "Invalid Antigravity profile.")?;
        selected.key(&store)?;
        selected.write_settings(&dir)?;
        store.set_key(None, &["providers", ID, &format!("account:{account}")], Some(json!(selected)))?;
        probes.statuses.lock().unwrap().remove(&(ID.into(), account.clone()));
    }
    Ok(json!(profile(&store, &account)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn auth_requires_the_selected_reference_and_never_uses_ambient_values() {
        let tmp = tempfile::tempdir().unwrap();
        let mut store = Store::open(tmp.path()).unwrap();
        let mut method = Profile { method: GEMINI.into(), ..Profile::default() };
        assert!(method.key(&store).is_err());
        store.set_key(None, &["agents", NAME, "env", "GEMINI_API_KEY"], Some(json!("keychain:ade-test-invalid"))).unwrap();
        assert_eq!(method.key(&store).unwrap().unwrap().0, "GEMINI_API_KEY");
        method.method = VERTEX.into();
        assert!(method.key(&store).is_err());
        store.set_key(None, &["agents", NAME, "env", "GOOGLE_API_KEY"], Some(json!("op://test/invalid/key"))).unwrap();
        assert_eq!(method.key(&store).unwrap().unwrap().0, "GOOGLE_API_KEY");
        method.project = "demo".into();
        method.location = "global".into();
        assert!(method.key(&store).unwrap().is_none());
        method.method = ENTERPRISE.into();
        assert!(method.key(&store).unwrap().is_none());
        method.location.clear();
        assert!(method.key(&store).is_err());
        let mut launch = agents::Launch::default();
        launch.env.push(("gemini_api_key".into(), "ignored fixture".into()));
        let mut cmd = vec!["agy".into(), "acp".into()];
        assert_eq!(prepare(&store, "", &mut cmd, &mut launch).unwrap(), PERSONAL);
        assert!(!launch.env.iter().any(|(name, _)| name.eq_ignore_ascii_case("GEMINI_API_KEY")));
        assert!(!cmd.join(" ").contains("keychain:"));
    }
    #[test]
    fn google_profiles_have_distinct_settings_and_remote_login_stays_local() {
        let tmp = tempfile::tempdir().unwrap();
        let mut store = Store::open(tmp.path()).unwrap();
        store.set_key(None, &["agents", NAME, "accounts"], Some(json!(["red", "blue"]))).unwrap();
        let red = directory(&store, "red").unwrap();
        let blue = directory(&store, "blue").unwrap();
        assert_ne!(red, blue);
        assert!(directory(&store, "../blue").is_err());
        let command = sign_in(&store, "red", AuthAction::Login).unwrap().command.join(" ");
        assert!(command.contains("--login") && command.contains("red") && !command.contains("blue"));
        assert!(red.join("antigravity-acp/settings.json").is_file());
        assert!(!blue.join("antigravity-acp/settings.json").exists());
        let selected = Profile { method: ENTERPRISE.into(), project: "example".into(), location: "us-central1".into(), ..Profile::default() };
        selected.write_settings(&blue).unwrap();
        let settings: Value = serde_json::from_slice(&std::fs::read(blue.join("antigravity-acp/settings.json")).unwrap()).unwrap();
        assert_eq!(settings, json!({"auth":{"type":ENTERPRISE},"gcp":{"project":"example","location":"us-central1"}}));
    }
}
