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
    /// This account's API key as a `keychain:` or `op://` reference; empty takes the one under Environment.
    key: String,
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
            VERTEX if pair && !self.key.is_empty() => return Err("Vertex AI takes either a project and location or an API key. Clear one of them.".into()),
            ENTERPRISE | VERTEX if pair => return Ok(None),
            GEMINI if no_pair => "GEMINI_API_KEY",
            VERTEX if no_pair => "GOOGLE_API_KEY",
            _ => return Err("Choose a supported sign-in method. Supply both the GCP project and location for Enterprise or Vertex ADC.".into()),
        };
        let settings = store.settings(None);
        let shared = settings.agents.get(NAME).and_then(|own| own.env.get(key));
        let value = Some(&self.key).filter(|value| !value.is_empty()).or(shared).filter(|value| config::reference(value).is_some());
        let value = value.ok_or_else(|| format!("Give this account's key as keychain:<service> or op://<vault>/<item>/<field>, or set {key} that way under Environment."))?;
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

/// In a profile while no session has answered since its last sign-in on the welcome page; it holds when that was.
const UNVERIFIED: &str = "ade-unverified";

/// Marks `account`'s new sign-in as unproven until `verified`: Google can accept an account Antigravity refuses.
pub(crate) fn unverified(store: &Store, account: &str) -> Result<(), String> {
    std::fs::write(directory(store, account)?.join(UNVERIFIED), ade_core::store::now_ms().to_string()).map_err(|e| format!("Cannot write the Antigravity profile: {e}"))
}

/// The sign-in of `account` that no session has answered yet, None when there is none.
pub(super) fn unproven(store: &Store, account: &str) -> Option<String> {
    let method = profile(store, account).ok()?.method;
    std::fs::read_to_string(directory(store, account).ok()?.join(UNVERIFIED)).ok().filter(|_| signs_in(&method))
}

/// A session answered that started while `sign_in` was the unproven one: a later sign-in stays unproven.
pub(super) fn verified(store: &Store, account: &str, sign_in: Option<&str>) {
    if sign_in.is_some()
        && unproven(store, account).as_deref() == sign_in
        && let Ok(root) = directory(store, account)
    {
        let _ = std::fs::remove_file(root.join(UNVERIFIED));
    }
}

fn signs_in(method: &str) -> bool {
    matches!(method, PERSONAL | ENTERPRISE)
}

/// Whether the profile at `root` holds a sign-in of `method` that no session has answered yet.
pub(super) fn refused(root: &std::path::Path, method: &str) -> bool {
    signs_in(method) && root.join(UNVERIFIED).exists()
}

/// Whether agy keeps a Google sign-in in the profile at `root`, the token files its versions write there, and no
/// session refused it.
pub(super) fn signed_in(root: &std::path::Path) -> bool {
    if root.join(UNVERIFIED).exists() {
        return false;
    }
    ["antigravity-oauth-token", "antigravity-oauth-token-unified", "acp_token.json"].iter().any(|name| root.join("antigravity-acp").join(name).is_file())
}

/// Whether an account of `method` signs in with a personal Google account, whose state only its profile tells.
pub(super) fn personal(method: &str) -> bool {
    method == PERSONAL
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

/// Tells Agent CLI, which runs Antigravity's models in Agent's threads, about these accounts: `~/.agents/antigravity.json`
/// lists the profiles in failover order, the default first and agy's own sign-in last. It names where a key is, never a
/// key. Without a profile the file goes, and the CLI uses agy's own sign-in.
pub(crate) fn sync(store: &Store) {
    // Only next to the store of a real home: a test's store has no `~/.agents` above it.
    let Some(agents_dir) = store.root.parent().filter(|dir| dir.ends_with(".agents")) else { return };
    let path = agents_dir.join("antigravity.json");
    let enabled = !config::read(store).disabled.iter().any(|id| id == ID);
    let accounts = shared(store);
    let written = if enabled && accounts.is_empty() {
        match std::fs::remove_file(&path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.to_string()),
            _ => Ok(()),
        }
    } else {
        let text = format!("{:#}\n", json!({"enabled": enabled, "accounts": accounts}));
        if std::fs::read_to_string(&path).is_ok_and(|now| now == text) { Ok(()) } else { write_private(&path, &text) }
    };
    if let Err(error) = written {
        eprintln!("Cannot update {}: {error}", path.display());
    }
}

fn write_private(path: &std::path::Path, text: &str) -> Result<(), String> {
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().ok_or("No folder.")?).map_err(|e| e.to_string())?;
    temp.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    temp.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}

/// The entries of `sync`'s file; none when no account was added and the default profile was never set up.
fn shared(store: &Store) -> Vec<Value> {
    let own = store.settings(None).agents.get(NAME).cloned().unwrap_or_default();
    let mut names: Vec<&str> = own.accounts.iter().map(String::as_str).chain([""]).collect();
    names.sort_by_key(|name| *name != own.account);
    let mut entries: Vec<Value> = Vec::new();
    let label = |wanted: &str| {
        let mut label = wanted.to_string();
        while own.accounts.contains(&label) {
            label.push_str(" (built in)");
        }
        label
    };
    for name in names {
        let Ok(root) = directory(store, name) else { continue };
        if name.is_empty() && !root.join("antigravity-acp/settings.json").is_file() {
            continue;
        }
        let Ok(selected) = profile(store, name) else { continue };
        // Neither a sign-in Antigravity refused nor one the user left halfway may take the place of agy's own.
        if refused(&root, &selected.method) || personal(&selected.method) && !signed_in(&root) {
            continue;
        }
        // A key account without its key cannot answer.
        let Ok(key) = selected.key(store) else { continue };
        let mut entry = json!({"name": if name.is_empty() { label("Default") } else { name.to_string() }, "home": root});
        if selected.method == PERSONAL {
            entry["personal"] = json!(true);
        }
        if let Some((variable, reference)) = key {
            entry["vertex"] = json!(variable == "GOOGLE_API_KEY");
            entry["key"] = json!(reference);
        }
        entries.push(entry);
    }
    if !entries.is_empty() {
        entries.push(json!({"name": label("agy")}));
    }
    entries
}

pub(super) fn sign_in(store: &Store, account: &str, action: AuthAction) -> Result<TerminalCommand, String> {
    if config::read(store).disabled.iter().any(|s| s == ID) {
        return Err("Enable Antigravity first.".into());
    }
    let selected = profile(store, account)?;
    if !signs_in(&selected.method) {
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
        if store.locked(&["providers"]) || store.locked(&["agents"]) {
            return Err(store.policy.manages("this provider"));
        }
        if config::read(&store).disabled.iter().any(|s| s == ID) {
            return Err("Turn this provider on to change its connection.".into());
        }
        if store.sessions().iter().any(|s| s.command == ["agy", "acp"] && s.account == account && (store.running().contains(&s.id) || sessions.has_live_agent(&s.id))) {
            return Err("Close active Antigravity sessions for this account before changing its connection.".into());
        }
        let selected: Profile = serde_json::from_value(raw).map_err(|_| "Invalid Antigravity profile.")?;
        selected.key(&store)?;
        selected.write_settings(&dir)?;
        store.set_key(None, &["providers", ID, &format!("account:{account}")], Some(json!(selected)))?;
        probes.statuses.lock().unwrap().remove(&(ID.into(), account.clone()));
        sync(&store);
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
        method.key = "keychain:one-too-many".into();
        assert!(method.key(&store).unwrap_err().contains("either"));
        method.key.clear();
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
    fn agent_cli_gets_the_accounts_the_default_first_and_never_a_key() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join(".agents/app");
        std::fs::create_dir_all(&root).unwrap();
        let mut store = Store::open(&root).unwrap();
        let path = home.path().join(".agents/antigravity.json");
        let names = |file: &Value| file["accounts"].as_array().unwrap().iter().map(|a| a["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        let read = || serde_json::from_slice::<Value>(&std::fs::read(&path).unwrap()).unwrap();
        sync(&store);
        assert!(!path.exists(), "agy's own sign-in needs no file");
        store.set_key(None, &["agents", NAME, "accounts"], Some(json!(["home", "work", "key", "bare"]))).unwrap();
        store.set_key(None, &["agents", NAME, "account"], Some(json!("work"))).unwrap();
        store.set_key(None, &["providers", ID, "account:key"], Some(json!({"method": GEMINI, "key": "keychain:gemini-two"}))).unwrap();
        store.set_key(None, &["providers", ID, "account:bare"], Some(json!({"method": GEMINI}))).unwrap();
        sync(&store);
        assert_eq!(names(&read()), ["key", "agy"], "an account nobody signed in to cannot answer");
        for name in ["home", "work"] {
            let root = directory(&store, name).unwrap();
            profile(&store, name).unwrap().write_settings(&root).unwrap();
            std::fs::write(root.join("antigravity-acp/antigravity-oauth-token"), "fixture").unwrap();
        }
        sync(&store);
        let file = read();
        assert_eq!(names(&file), ["work", "home", "key", "agy"]);
        assert_eq!((&file["accounts"][0]["personal"], &file["accounts"][2]["key"]), (&json!(true), &json!("keychain:gemini-two")));
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&path.metadata().unwrap().permissions()) & 0o777, 0o600);
        // The default profile joins once something was signed in there.
        let default = directory(&store, "").unwrap();
        profile(&store, "").unwrap().write_settings(&default).unwrap();
        sync(&store);
        assert_eq!(names(&read()), ["work", "home", "key", "agy"], "a sign-in left halfway does not count");
        std::fs::write(default.join("antigravity-acp/antigravity-oauth-token"), "fixture").unwrap();
        unverified(&store, "").unwrap();
        sync(&store);
        assert_eq!(names(&read()), ["work", "home", "key", "agy"], "nor does one no session answered");
        let first = unproven(&store, "");
        std::fs::write(default.join(UNVERIFIED), "a later sign-in").unwrap();
        verified(&store, "", first.as_deref());
        verified(&store, "", None);
        assert!(unproven(&store, "").is_some(), "an answer to an earlier sign-in proves nothing about this one");
        verified(&store, "", Some("a later sign-in"));
        assert!(unproven(&store, "").is_none());
        // Nor does a named account whose sign-in was refused.
        unverified(&store, "work").unwrap();
        sync(&store);
        assert_eq!(names(&read()), ["home", "key", "Default", "agy"]);
        verified(&store, "work", unproven(&store, "work").as_deref());
        store.set_key(None, &["providers", "disabled"], Some(json!([ID]))).unwrap();
        sync(&store);
        assert_eq!((names(&read()), read()["enabled"] == false), (["work", "home", "key", "bare", "Default", "agy"].iter().filter(|n| **n != "bare").map(|n| n.to_string()).collect(), true));
        store.set_key(None, &["agents", NAME, "accounts"], Some(json!(["work", "agy", "agy (built in)"]))).unwrap();
        sync(&store);
        assert_eq!(names(&read()).last().unwrap(), "agy (built in) (built in)", "agy's own sign-in keeps a name of its own");
        store.set_key(None, &["agents", NAME], None).unwrap();
        store.set_key(None, &["providers"], None).unwrap();
        std::fs::remove_dir_all(directory(&store, "").unwrap()).unwrap();
        sync(&store);
        assert!(!path.exists());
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
