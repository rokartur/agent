//! Manual configuration belongs to this device. A checked-out project cannot supply the profile.
use super::{Probes, catalog, config};
use ade_core::{agents, store::Store};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::State;

#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
struct Profile {
    binary_path: String,
    custom_models: Vec<String>,
    home_path: String,
    shadow_home_path: String,
    launch_args: Vec<String>,
    preset: String,
    auto_compact_window: Option<u32>,
    idle_compaction: String,
    detect_chrome: bool,
}

fn id_for(name: &str) -> Option<&'static str> {
    match name {
        "Muse Code" => Some("muse"),
        "fx" => Some("fx"),
        "Kiro" => Some("kiro"),
        "Pi" => Some("pi"),
        "Codex" => Some("codex"),
        "Claude Code" => Some("claudeAgent"),
        _ => None,
    }
}

pub(super) fn identify(store: &Store, id: &str, account: &str) -> Result<&'static str, String> {
    if !store.policy.allows_driver(id) {
        return Err(format!("{} turned this provider off.", store.policy.owner()));
    }
    let name = catalog::agent_name(id).filter(|name| id_for(name) == Some(id)).ok_or("Choose Codex, Claude Code, Muse Code, fx, Kiro or Pi.")?;
    if !account.is_empty() && !store.settings(None).agents.get(name).is_some_and(|own| own.accounts.iter().any(|a| a == account)) {
        return Err("Choose an existing account.".into());
    }
    Ok(name)
}
fn key(account: &str) -> String {
    format!("account:{account}")
}

fn get(store: &Store, id: &str, account: &str) -> Result<Profile, String> {
    let layer = if store.locked(&["providers"]) { store.policy.settings["providers"].clone() } else { store.layers("").user["providers"].clone() };
    let raw = &layer["profiles"][id][key(account)];
    if raw.is_null() {
        return Ok(Profile::default());
    }
    let profile: Profile = serde_json::from_value(raw.clone()).map_err(|_| "Invalid provider profile in device settings.")?;
    validate(&profile, id)?;
    Ok(profile)
}
const BACKGROUND: &str = "backgroundCompactionEnabled";
fn background(store: &Store) -> bool {
    if store.locked(&[BACKGROUND]) { store.policy.settings[BACKGROUND] == true } else { store.layers("").user[BACKGROUND] == true }
}
pub(crate) fn precompute(store: &Store, account: &str) -> bool {
    background(store) && get(store, "claudeAgent", account).is_ok_and(|profile| profile.idle_compaction != "off")
}
#[tauri::command]
pub fn provider_background_compaction(store: State<Mutex<Store>>, enabled: Option<bool>) -> Result<Value, String> {
    let mut store = store.lock().unwrap();
    let locked = store.locked(&[BACKGROUND]) || store.locked(&["providers"]) || store.locked(&["agents"]);
    if let Some(enabled) = enabled {
        if locked {
            return Err(store.policy.manages("background compaction"));
        }
        store.set_key(None, &[BACKGROUND], Some(json!(enabled)))?;
    }
    Ok(json!({"enabled":background(&store),"locked":locked}))
}

pub(crate) fn compact_before_expiry(store: &Store, account: &str) -> bool {
    get(store, "claudeAgent", account).is_ok_and(|profile| profile.idle_compaction == "beforeCacheExpires")
}

pub(crate) fn chrome(store: &Store, account: &str) -> (Option<bool>, bool) {
    let Ok(profile) = get(store, "claudeAgent", account) else { return (Some(false), false) };
    let flag = profile.launch_args.iter().rev().find_map(|s| match s.as_str() {
        "--chrome" => Some(true),
        "--no-chrome" => Some(false),
        _ => None,
    });
    (flag, profile.detect_chrome && profile.preset.is_empty())
}

fn expanded(value: &str) -> PathBuf {
    if let Some(rest) = value.strip_prefix("~/")
        && let Some(home) = std::env::home_dir()
    {
        return home.join(rest);
    }
    PathBuf::from(value)
}
fn validate(profile: &Profile, id: &str) -> Result<(), String> {
    for path in [&profile.binary_path, &profile.home_path, &profile.shadow_home_path] {
        if !path.is_empty() && (!expanded(path).is_absolute() || path.chars().any(char::is_control)) {
            return Err("Choose an absolute path or a path beginning with ~/.".into());
        }
    }
    for arg in &profile.launch_args {
        if arg.is_empty()
            || arg.chars().any(char::is_control)
            || ade_core::log::redact(arg) != *arg
            || arg.starts_with('-') && config::sensitive(arg)
            || matches!(arg.as_str(), "app-server" | "serve" | "--on")
        {
            return Err("Supply literal arguments without credentials or transport commands. Configure secrets in the provider instead.".into());
        }
    }
    if !profile.custom_models.is_empty()
        && (id != "muse"
            || profile.custom_models.len() > 128
            || profile.custom_models.iter().any(|id| id.is_empty() || id.len() > 160 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-/:".contains(&b))))
    {
        return Err("Enter up to 128 Muse model IDs, one per line.".into());
    }
    if matches!(id, "kiro" | "fx" | "muse") {
        if profile.detect_chrome
            || !profile.home_path.is_empty()
            || !profile.launch_args.is_empty()
            || !profile.shadow_home_path.is_empty()
            || !profile.preset.is_empty()
            || profile.auto_compact_window.is_some()
            || !profile.idle_compaction.is_empty()
        {
            return Err("This agent accepts only a binary path in this profile.".into());
        }
        return Ok(());
    }
    if id == "pi" {
        if profile.detect_chrome || !profile.shadow_home_path.is_empty() || !profile.preset.is_empty() || profile.auto_compact_window.is_some() || !profile.idle_compaction.is_empty() {
            return Err("Choose only the executable, agent directory and launch arguments for Pi.".into());
        }
        return super::pi::validate(&profile.launch_args);
    }
    if id == "codex" {
        if !profile.shadow_home_path.is_empty() && profile.home_path.is_empty() {
            return Err("Choose a shared CODEX_HOME before setting a shadow home.".into());
        }
        if profile.detect_chrome || !profile.preset.is_empty() || profile.auto_compact_window.is_some() || !profile.idle_compaction.is_empty() {
            return Err("Claude options cannot apply to Codex.".into());
        }
    } else {
        if !profile.shadow_home_path.is_empty()
            || !matches!(profile.preset.as_str(), "" | "openrouter" | "local")
            || !matches!(profile.idle_compaction.as_str(), "" | "off" | "onReturn" | "beforeCacheExpires")
        {
            return Err("Choose supported Claude settings.".into());
        }
        if !profile.preset.is_empty() && profile.home_path.is_empty() {
            return Err("Choose a separate CLAUDE_CONFIG_DIR for this router.".into());
        }
        if profile.auto_compact_window.is_some_and(|n| !(100_000..=1_000_000).contains(&n)) {
            return Err("Auto-compact after 100,000 to 1,000,000 tokens.".into());
        }
    }
    Ok(())
}

fn ensure_home(path: &Path) -> Result<PathBuf, String> {
    if !path.exists() {
        super::accounts::ensure_dir(path)?;
    }
    if !path.is_dir() {
        return Err("The provider home must be a directory.".into());
    }
    ade_core::workspace::canonicalize(path).map_err(|e| e.to_string())
}

/// Share only conversation data and its locks. Never merge existing files or replace a target.
fn shadow(shared: &Path, private: &Path) -> Result<(), String> {
    let shared = ensure_home(shared)?;
    let private = ensure_home(private)?;
    if private.starts_with(&shared) || shared.starts_with(&private) {
        return Err("Choose separate shared and shadow directories.".into());
    }
    let mut missing = Vec::new();
    for name in ["sessions", "archived_sessions", "thread-writer-locks"] {
        let source = shared.join(name);
        let link = private.join(name);
        if source.is_symlink() {
            return Err(format!("The shared {name} folder is already a link. Choose its original home."));
        }
        ensure_home(&source)?;
        if let Ok(metadata) = link.symlink_metadata() {
            if !metadata.file_type().is_symlink() || ade_core::workspace::canonicalize(&link).ok().as_ref() != Some(&source) {
                return Err(format!("The shadow home already contains a different {name} folder. Nothing was replaced."));
            }
        } else {
            missing.push((source, link));
        }
    }
    for (source, link) in missing {
        #[cfg(unix)]
        std::os::unix::fs::symlink(source, link).map_err(|e| e.to_string())?;
        #[cfg(windows)]
        std::os::windows::fs::symlink_dir(source, link).map_err(|e| format!("Cannot link the conversation folder. Enable Developer Mode or choose a direct home. {e}"))?;
    }
    Ok(())
}

fn directory(store: &Store, name: &str, account: &str, profile: &Profile) -> Option<PathBuf> {
    if !profile.home_path.is_empty() {
        return Some(expanded(&profile.home_path));
    }
    if !account.is_empty() {
        return Some(agents::account_dir(&store.accounts(), name, account));
    }
    None
}

pub(super) fn same_history(store: &Store, name: &str, from: &str, to: &str) -> Result<bool, String> {
    let Some(id) = id_for(name) else {
        return Ok(false);
    };
    let home = |account: &str| -> Result<Option<PathBuf>, String> {
        let path = directory(store, name, account, &get(store, id, account)?);
        Ok(path.map(|p| ade_core::workspace::canonicalize(&p).unwrap_or(p)))
    };
    Ok(home(from)? == home(to)?)
}

pub(super) fn muse_models(store: &Store) -> Result<Vec<String>, String> {
    let profile = get(store, "muse", "")?;
    validate(&profile, "muse")?;
    Ok(profile.custom_models)
}
/// Applies the same literal program, arguments and home for the probe, session and account picker.
pub(crate) fn apply(store: &Store, name: &str, account: &str, command: &mut Vec<String>, env: &mut Vec<(String, String)>) {
    let Some(id) = id_for(name) else {
        return;
    };
    if id == "codex" && super::chatgpt::active(store, account) {
        super::chatgpt::configure(store, account, command, env);
        return;
    }
    let Ok(profile) = get(store, id, account) else {
        *command = vec![String::new()];
        return;
    };
    if !profile.binary_path.is_empty() && !command.is_empty() {
        command[0] = expanded(&profile.binary_path).to_string_lossy().into_owned();
    }
    command.extend(profile.launch_args.into_iter().filter(|arg| id != "claudeAgent" || !matches!(arg.as_str(), "--chrome" | "--no-chrome")));
    let mut put = |key: &str, value: String| {
        env.retain(|(n, _)| n != key);
        env.push((key.into(), value));
    };
    if !profile.home_path.is_empty() {
        let path = expanded(&profile.home_path).to_string_lossy().into_owned();
        if id == "pi" {
            put("PI_CODING_AGENT_DIR", path);
        } else if id == "codex" {
            if profile.shadow_home_path.is_empty() {
                put("CODEX_HOME", path);
            } else {
                put("CODEX_SQLITE_HOME", path);
                put("CODEX_HOME", expanded(&profile.shadow_home_path).to_string_lossy().into_owned());
            }
        } else {
            put("CLAUDE_CONFIG_DIR", path);
        }
    }
    if let Some(tokens) = profile.auto_compact_window {
        put("CLAUDE_CODE_AUTO_COMPACT_WINDOW", tokens.to_string());
    }
    if !profile.preset.is_empty() {
        put("ANTHROPIC_BASE_URL", if profile.preset == "openrouter" { "https://openrouter.ai/api" } else { "http://127.0.0.1:3456" }.into());
        // Router profiles use their own configuration. Do not forward inherited provider credentials.
        for key in ["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "CLAUDE_CODE_OAUTH_TOKEN"] {
            put(key, String::new());
        }
    }
}

fn describe(profile: Profile) -> Value {
    let problem = (!profile.binary_path.is_empty() && catalog::locate(&expanded(&profile.binary_path).to_string_lossy()).is_none())
        .then_some("The configured binary is missing or not executable. Choose another binary.");
    json!({"profile":profile,"problem":problem})
}

#[tauri::command]
pub fn provider_profile(store: State<Mutex<Store>>, id: String, account: String) -> Result<Value, String> {
    let store = store.lock().unwrap();
    identify(&store, &id, &account)?;
    get(&store, &id, &account).map(describe)
}

fn check_launch_policy(policy: &ade_core::policy::Policy, current: &Profile, next: &Profile) -> Result<(), String> {
    if !policy.max_mode.is_empty()
        && (current.binary_path != next.binary_path
            || current.launch_args != next.launch_args
            || current.home_path != next.home_path
            || current.shadow_home_path != next.shadow_home_path
            || current.preset != next.preset
            || current.detect_chrome != next.detect_chrome)
    {
        return Err(format!("{} limits the permission mode, which locks the program and launch arguments.", policy.owner()));
    }
    Ok(())
}

#[tauri::command]
pub fn provider_save_profile(store: State<Mutex<Store>>, probes: State<Probes>, id: String, account: String, value: Value) -> Result<Value, String> {
    let mut store = store.lock().unwrap();
    let name = identify(&store, &id, &account)?;
    if store.locked(&["providers"]) || store.locked(&["agents"]) {
        return Err(store.policy.manages("provider settings"));
    }
    let profile: Profile = serde_json::from_value(value).map_err(|_| "Check the program, paths, arguments and token count.")?;
    validate(&profile, &id)?;
    check_launch_policy(&store.policy, &get(&store, &id, &account)?, &profile)?;
    if id == "claudeAgent"
        && directory(&store, name, &account, &profile) != directory(&store, name, &account, &get(&store, &id, &account)?)
        && store.sessions().iter().any(|s| s.account == account && !s.agent_session.is_empty() && agents::known(&s.command).is_some_and(|k| k.name == name))
    {
        return Err("This Claude account has saved sessions. Create another account for a different CLAUDE_CONFIG_DIR.".into());
    }
    if !profile.shadow_home_path.is_empty() {
        shadow(&expanded(&profile.home_path), &expanded(&profile.shadow_home_path))?;
    } else if !profile.home_path.is_empty() {
        ensure_home(&expanded(&profile.home_path))?;
    }
    store.set_key(None, &["providers", "profiles", &id, &key(&account)], Some(json!(profile)))?;
    probes.statuses.lock().unwrap().remove(&(id, account));
    Ok(describe(profile))
}

#[cfg(test)]
mod tests {
    #[test]
    fn permission_limit_locks_launch_settings_but_allows_model_changes() {
        let original = Profile::default();
        let limit = |mode: &str| ade_core::policy::Policy { organization: "Orchard".into(), max_mode: mode.into(), ..Default::default() };
        let mut next = Profile { custom_models: vec!["orchard".into()], ..Default::default() };
        assert!(check_launch_policy(&limit("ask"), &original, &next).is_ok());
        next.binary_path = "/bin/program".into();
        assert!(check_launch_policy(&limit("ask"), &original, &next).unwrap_err().starts_with("Orchard limits"));
        next.binary_path.clear();
        next.launch_args.push("--auto".into());
        assert!(check_launch_policy(&limit("ask"), &original, &next).is_err());
        assert!(check_launch_policy(&limit(""), &original, &next).is_ok());
        next.launch_args.clear();
        next.home_path = "/elsewhere".into();
        assert!(check_launch_policy(&limit("ask"), &original, &next).is_err());
        assert!(check_launch_policy(&limit(""), &original, &next).is_ok());
    }
    use super::*;

    #[test]
    fn validates_literal_arguments_absolute_paths_and_limits() {
        let mut profile = Profile { binary_path: "some/program".into(), ..Profile::default() };
        assert!(validate(&profile, "codex").is_err());
        profile.binary_path = "~/tools/codex".into();
        profile.launch_args = vec!["--profile".into(), "Orchard one".into()];
        assert!(validate(&profile, "codex").is_ok());
        for arg in ["app-server", "--on", "bad\nline", "--api-key"] {
            profile.launch_args = vec![arg.into()];
            assert!(validate(&profile, "codex").is_err(), "{arg}");
        }
        profile = Profile { shadow_home_path: "~/private".into(), ..Profile::default() };
        assert!(validate(&profile, "codex").is_err());
        assert!(validate(&profile, "claudeAgent").is_err());
        for tokens in [99_999, 100_000, 1_000_000, 1_000_001] {
            let p = Profile { auto_compact_window: Some(tokens), ..Profile::default() };
            assert_eq!(validate(&p, "claudeAgent").is_ok(), (100_000..=1_000_000).contains(&tokens));
            assert!(validate(&p, "codex").is_err());
        }
    }

    #[test]
    fn shadow_refuses_overlaps_and_preserves_existing_directories() {
        let root = tempfile::tempdir().unwrap();
        let shared = root.path().join("shared");
        let private = root.path().join("private");
        assert!(shadow(&shared, &shared).is_err());
        assert!(shadow(&shared, &shared.join("nested")).is_err());
        let existing = private.join("archived_sessions");
        std::fs::create_dir_all(&existing).unwrap();
        std::fs::write(existing.join("saved"), "keep").unwrap();
        assert!(shadow(&shared, &private).is_err());
        assert!(!private.join("sessions").exists());
        assert_eq!(std::fs::read_to_string(existing.join("saved")).unwrap(), "keep");
    }

    #[cfg(unix)]
    #[test]
    fn two_shadows_share_only_history_and_locks() {
        let root = tempfile::tempdir().unwrap();
        let shared = root.path().join("shared");
        let red = root.path().join("red");
        let green = root.path().join("green");
        for home in [&red, &green, &red] {
            shadow(&shared, home).unwrap();
            for dir in ["sessions", "archived_sessions", "thread-writer-locks"] {
                assert_eq!(ade_core::workspace::canonicalize(home.join(dir)).unwrap(), ade_core::workspace::canonicalize(shared.join(dir)).unwrap());
            }
        }
        std::fs::write(red.join("private"), "red").unwrap();
        assert!(!green.join("private").exists());
        assert!(!shared.join("private").exists());
        assert!(shadow(&root.path().join("other"), &red).is_err());
        assert_eq!(ade_core::workspace::canonicalize(red.join("sessions")).unwrap(), ade_core::workspace::canonicalize(shared.join("sessions")).unwrap());
    }
}
