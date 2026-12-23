//! The changes the providers page makes, each checked against the catalog, the settings and `policy.json` before it is
//! written, and the terminal commands that sign an account in and out with the agent's own CLI.
//!
//! Accounts stay where ADE keeps them: `agents.<agent>.accounts` in failover order, `agents.<agent>.account` for new
//! sessions, and one config directory each, `~/.agents/app/accounts/<agent>/<account>`, that only its user can open.

use std::ffi::OsStr;
use std::path::Path;

use ade_core::agents;
use ade_core::store::{AgentSettings, Store};
use serde_json::{Value, json};

use super::catalog::{self, Provider};
use super::config::{self, Custom};
use super::{AllLimited, AuthAction, ProviderChange, RunPath, TerminalCommand};

/// Makes `change` in `settings.json`. Returns the provider whose remembered statuses no longer hold.
pub(super) fn apply(store: &mut Store, change: ProviderChange) -> Result<Option<String>, String> {
    if matches!(change, ProviderChange::AddCustom { .. } | ProviderChange::RemoveCustom { .. } | ProviderChange::SetEnv { .. } | ProviderChange::RemoveEnv { .. }) && !store.policy.max_mode.is_empty()
    {
        return Err(format!("{} locks provider launch settings.", store.policy.owner()));
    }
    if matches!(change, ProviderChange::AddCustom { .. }) && !store.policy.allows_driver("acpRegistry") {
        return Err(format!("{} does not allow custom ACP providers.", store.policy.owner()));
    }
    match change {
        ProviderChange::Enable { id, enabled } => {
            let provider = catalog::find(store, &id)?;
            if provider.id == "muse" {
                write(store, &["providers", "museEnabled"], json!(enabled))?;
                return Ok(Some(provider.id));
            }
            let mut disabled = config::read(store).disabled;
            disabled.retain(|id| id != "muse");
            disabled.retain(|listed| *listed != provider.id);
            if !enabled {
                disabled.push(provider.id.clone());
            }
            write(store, &["providers", "disabled"], json!(disabled))?;
            Ok(Some(provider.id))
        }
        ProviderChange::AddAccount { id, name } => {
            let (provider, known) = with_accounts(store, &id)?;
            let name = account_name(&name)?;
            let mut accounts = own(store, known).accounts;
            if accounts.contains(&name) {
                return Err(format!("{} already has an account {name}.", provider.name));
            }
            ensure_dir(&agents::account_dir(&store.accounts(), known, &name))?;
            accounts.push(name);
            write(store, &["agents", known, "accounts"], json!(accounts))?;
            Ok(Some(provider.id))
        }
        // The account's directory and its login stay: adding the account again finds them.
        ProviderChange::RemoveAccount { id, name } => {
            let (provider, known) = with_accounts(store, &id)?;
            let own = own(store, known);
            if !own.accounts.contains(&name) {
                return Err(format!("{} has no account {name}.", provider.name));
            }
            if own.account == name {
                store.set_key(None, &["agents", known, "account"], None)?;
            }
            let accounts: Vec<String> = own.accounts.into_iter().filter(|listed| *listed != name).collect();
            write(store, &["agents", known, "accounts"], json!(accounts))?;
            Ok(Some(provider.id))
        }
        ProviderChange::DefaultAccount { id, name } => {
            let (provider, known) = with_accounts(store, &id)?;
            if !name.is_empty() && !own(store, known).accounts.contains(&name) {
                return Err(format!("{} has no account {name}.", provider.name));
            }
            // Empty is the agent's own config directory: the key goes, so nothing under it shows through.
            store.set_key(None, &["agents", known, "account"], if name.is_empty() { None } else { Some(json!(name)) })?;
            Ok(None)
        }
        ProviderChange::MoveAccount { id, name, to } => {
            let (provider, known) = with_accounts(store, &id)?;
            let mut accounts = own(store, known).accounts;
            let from = accounts.iter().position(|listed| *listed == name).ok_or_else(|| format!("{} has no account {name}.", provider.name))?;
            let to = usize::try_from(to).unwrap_or(usize::MAX);
            if to >= accounts.len() {
                return Err(format!("{} has {} accounts: there is no place {}.", provider.name, accounts.len(), to.saturating_add(1)));
            }
            let moved = accounts.remove(from);
            accounts.insert(to, moved);
            write(store, &["agents", known, "accounts"], json!(accounts))?;
            Ok(None)
        }
        ProviderChange::AddCustom { name, command } => {
            let custom = custom(store, &name, command)?;
            let mut all = config::read(store).custom;
            if all.iter().any(|entry| entry.command == custom.command) {
                return Err("Use distinct arguments for each local ACP instance.".into());
            }
            all.push(custom);
            write(store, &["providers", "custom"], json!(all))?;
            Ok(None)
        }
        ProviderChange::RemoveCustom { name } => {
            let mut all = config::read(store).custom;
            let before = all.len();
            if all.iter().any(|c| c.name == name && c.registry.is_some()) {
                return Err("Use Uninstall in the ACP Registry to remove this provider.".into());
            }
            all.retain(|custom| custom.name != name);
            if all.len() == before {
                return Err(format!("There is no agent {name} to remove."));
            }
            write(store, &["providers", "custom"], json!(all))?;
            Ok(Some(catalog::custom_id(&name)))
        }
        ProviderChange::Failover { policy } => {
            if !policy.fallback.is_empty() {
                let view = catalog::view(store);
                let runs = view.providers.iter().any(|entry| entry.id == policy.fallback && entry.enabled && entry.run != RunPath::Terminal);
                if !runs {
                    return Err("The fallback is a provider of this list that is on and runs as a thread.".into());
                }
            } else if policy.when_all_limited == AllLimited::Fallback {
                return Err("Pick the provider a session falls back to.".into());
            }
            write(store, &["providers", "failover"], json!(policy))?;
            Ok(None)
        }
        ProviderChange::SetEnv { id, name, value } => {
            if id.starts_with("custom:") {
                return custom_variable(store, id, name, Some(value));
            }
            let (provider, known) = with_settings(store, &id)?;
            if !config::valid_name(&name) {
                return Err(format!("{name} is not a variable name: a letter or _, then letters, digits and _."));
            }
            if name == "PATH" || name == provider.home() {
                return Err(format!("The window sets {name} for {}: it is not set here.", provider.name));
            }
            if value.contains(['\0', '\n', '\r']) {
                return Err(format!("The value of {name} cannot hold a line break."));
            }
            if config::sensitive(&name) && config::reference(&value).is_none() {
                return Err(format!("{name} holds a secret: give it as keychain:<service> or op://<vault>/<item>/<field>, so the secret stays in the Keychain or 1Password and out of settings.json."));
            }
            // A key, a token or a URL's password is a secret under any name; the refusal never repeats the value.
            if config::reference(&value).is_none() && ade_core::log::redact(&value) != value {
                return Err(format!("The value of {name} holds a key, a token or a password: keep it in the Keychain or 1Password and give its keychain:<service> or op:// reference."));
            }
            store.set_key(None, &["agents", known, "env", name.as_str()], Some(json!(value)))?;
            Ok(Some(provider.id))
        }
        ProviderChange::RemoveEnv { id, name } => {
            if id.starts_with("custom:") {
                return custom_variable(store, id, name, None);
            }
            let (provider, known) = with_settings(store, &id)?;
            if !own(store, known).env.contains_key(&name) {
                return Err(format!("{} has no variable {name}.", provider.name));
            }
            store.set_key(None, &["agents", known, "env", name.as_str()], None)?;
            Ok(Some(provider.id))
        }
    }
}

/// The terminal command that signs `account` of provider `id` in or out with the agent's own CLI, in the account's
/// config directory. It holds the CLI, its arguments and that directory: never a secret.
pub(super) fn auth_command(store: &Store, id: &str, account: &str, action: AuthAction, method: Option<&str>) -> Result<TerminalCommand, String> {
    let provider = catalog::find(store, id)?;
    if id == "codex" && super::chatgpt::active(store, account) {
        return super::chatgpt::terminal(store, account, action);
    }
    if id == "cursor" {
        return super::grok::auth(store, account, action);
    }
    if id == "antigravity" {
        return super::antigravity_auth::sign_in(store, account, action);
    }
    let (mut args, doing) = match action {
        AuthAction::Login => (provider.login.clone(), "Sign in to"),
        AuthAction::Logout => (provider.logout.clone(), "Sign out of"),
    };
    if args.is_empty() {
        return Err(match action {
            AuthAction::Login => format!("{} has no sign-in command: it asks to sign in in a session.", provider.name),
            AuthAction::Logout => format!("{} has no sign-out command: sign out in the agent itself.", provider.name),
        });
    }
    if let Some(method) = method.filter(|method| !method.is_empty()) {
        let found = provider.methods.iter().find(|(name, _)| *name == method).filter(|_| action == AuthAction::Login);
        let (_, extra) = found.ok_or_else(|| format!("{} has no sign-in method {method}.", provider.name))?;
        args.extend(extra.iter().map(|arg| arg.to_string()));
    }
    // The program the agent's settings point at, when the CLI is that program, as at another path.
    let (mut run, _) = agents::launch(&store.settings(None), &provider.command, Some(account), &store.accounts());
    let mut profile_env = Vec::new();
    if let Some(known) = provider.known {
        super::profile::apply(store, known.name, account, &mut run, &mut profile_env);
    }
    let program = catalog::program_of(&run);
    if matches!(id, "codex" | "kiro" | "pi" | "fx" | "muse") || Path::new(program).file_name() == Some(OsStr::new(&args[0])) {
        args[0] = program.to_string();
    }
    let mut env = login_environment(store, &provider, account, profile_env)?;
    if id == "muse" {
        if config::read(store).disabled.contains(&provider.id) {
            return Err("Enable Muse Code before signing in.".into());
        }
        // Interactive login must not inherit credentials intended for a different client.
        env.push(("META_API_KEY".into(), String::new()));
    }
    let login = if account.is_empty() { "its own login".to_string() } else { account.to_string() };
    Ok(TerminalCommand { command: with_env(&env, args), title: format!("{doing} {} · {login}", provider.name), hint: provider.hint.to_string() })
}

pub(super) fn login_environment(store: &Store, provider: &Provider, account: &str, profile_env: Vec<(String, String)>) -> Result<Vec<(String, String)>, String> {
    let id = &provider.id;
    let mut env = Vec::new();
    if !account.is_empty() {
        let (_, known) = with_accounts(store, id)?;
        if !own(store, known).accounts.iter().any(|listed| listed == account) {
            return Err(format!("{} has no account {account}.", provider.name));
        }
        let dir = agents::account_dir(&store.accounts(), known, account);
        ensure_dir(&dir)?;
        env.push((provider.home().to_string(), dir.to_string_lossy().into_owned()));
    }
    for (key, value) in profile_env {
        if key == provider.home() || key == "CODEX_SQLITE_HOME" {
            env.retain(|(name, _)| name != &key);
            env.push((key, value));
        }
    }
    Ok(env)
}

/// An account's name, which names its config directory: one path component, without a dot first, at most 64
/// characters, and none of the characters a file name on Windows cannot have.
pub(super) fn account_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    let bad = |char: char| char.is_control() || matches!(char, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|');
    if name.is_empty() || name.chars().count() > 64 || name.starts_with('.') || name.chars().any(bad) {
        return Err("Name the account in at most 64 characters, without a dot first or any of / \\ : * ? \" < > |.".into());
    }
    Ok(name.to_string())
}

/// Makes `dir`, an account's config directory, open to its user only.
pub(super) fn ensure_dir(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|error| format!("Cannot make {}: {error}", dir.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).map_err(|error| format!("Cannot keep {} to you alone: {error}", dir.display()))?;
    }
    Ok(())
}

/// `args` run with `env` set: `env` in front on Unix, PowerShell on Windows, since the terminal takes no variables.
pub(super) fn with_env(env: &[(String, String)], args: Vec<String>) -> Vec<String> {
    if env.is_empty() {
        return args;
    }
    if cfg!(windows) {
        let quoted = |text: &str| format!("'{}'", text.replace('\'', "''"));
        let set: Vec<String> = env.iter().map(|(name, value)| format!("$env:{name} = {}", quoted(value))).collect();
        let run = args.iter().map(|arg| quoted(arg)).collect::<Vec<_>>().join(" ");
        return vec!["powershell.exe".into(), "-NoProfile".into(), "-Command".into(), format!("{}; & {run}", set.join("; "))];
    }
    let mut command = vec!["/usr/bin/env".to_string()];
    command.extend(env.iter().map(|(name, value)| format!("{name}={value}")));
    command.extend(args);
    command
}

fn custom_variable(store: &mut Store, id: String, name: String, value: Option<String>) -> Result<Option<String>, String> {
    if store.locked(&["agents"]) || store.locked(&["providers"]) {
        return Err(store.policy.manages("provider settings"));
    }
    let mut items = config::read(store).custom;
    let entry = items.iter_mut().find(|c| catalog::custom_id(&c.name) == id && c.registry.is_none() && catalog::run_path(&c.command) == RunPath::Acp).ok_or("Choose a local ACP command.")?;
    if let Some(value) = value {
        config::validate_variable(&name, &value)?;
        if entry.credentials.contains_key(&name) {
            return Err("Change this credential in ACP sign-in.".into());
        }
        entry.instance.env.insert(name, value);
    } else if entry.instance.env.remove(&name).is_none() {
        return Err("This variable no longer exists.".into());
    }
    write(store, &["providers", "custom"], json!(items))?;
    Ok(Some(id))
}

/// A local ACP command for `providers.custom`: a name no provider has, a program and its literal arguments.
fn custom(store: &Store, name: &str, mut command: Vec<String>) -> Result<Custom, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 64 || name.chars().any(char::is_control) {
        return Err("Name the agent in at most 64 characters, on one line.".into());
    }
    let taken = catalog::all(&config::read(store).custom).iter().any(|provider| provider.name.eq_ignore_ascii_case(name) || provider.id == catalog::custom_id(name));
    if taken {
        return Err(format!("There is already a provider named {name}."));
    }
    let program = command.first().map(|program| program.trim().to_string()).unwrap_or_default();
    if program.is_empty() {
        return Err("Give the program that starts the agent.".into());
    }
    if command.iter().any(|arg| arg.contains(['\0', '\n', '\r'])) {
        return Err("Give one argument a line: an argument cannot hold a line break.".into());
    }
    command[0] = program;
    if command[0] == "terminal" && command.len() < 2 {
        return Err("Give the program to run after terminal.".into());
    }
    if agents::known(&command).is_some() {
        return Err("This is the command line of an agent the list already has.".into());
    }
    Ok(Custom { instance: Default::default(), credentials: Default::default(), registry: None, name: name.to_string(), command })
}

/// Provider `id` with its agent's name in `KNOWN`, when the agent keeps a login per config directory.
fn with_accounts(store: &Store, id: &str) -> Result<(Provider, &'static str), String> {
    let provider = catalog::find(store, id)?;
    match provider.known.filter(|known| !known.home.is_empty()) {
        Some(known) => Ok((provider, known.name)),
        None => Err(format!("{} keeps one login of its own, so it has no accounts here.", provider.name)),
    }
}

/// Provider `id` with its agent's name in `KNOWN`, whose settings take variables.
fn with_settings(store: &Store, id: &str) -> Result<(Provider, &'static str), String> {
    let provider = catalog::find(store, id)?;
    match provider.known {
        Some(known) => Ok((provider, known.name)),
        None => Err(format!("{} takes no variables here: give them in its command or its own settings.", provider.name)),
    }
}

fn own(store: &Store, known: &str) -> AgentSettings {
    store.settings(None).agents.remove(known).unwrap_or_default()
}

fn write(store: &mut Store, path: &[&str], value: Value) -> Result<(), String> {
    store.set_key(None, path, Some(value))
}

#[cfg(test)]
mod tests {
    use super::super::{FailoverMode, FailoverPolicy};
    use super::*;

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        (dir, store)
    }

    fn change(store: &mut Store, change: ProviderChange) -> Result<Option<String>, String> {
        apply(store, change)
    }

    fn add(id: &str, name: &str) -> ProviderChange {
        ProviderChange::AddAccount { id: id.into(), name: name.into() }
    }

    #[test]
    fn an_account_name_is_one_directory_the_window_can_make() {
        assert_eq!(account_name("  work ").unwrap(), "work");
        assert_eq!(account_name("dev@example.test").unwrap(), "dev@example.test");
        for bad in ["", " ", ".hidden", "..", "a/b", "a\\b", "C:", "a\nb", "a\u{7}", &"x".repeat(65)] {
            assert!(account_name(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn accounts_are_added_ordered_made_default_and_removed_in_the_settings() {
        let (dir, mut store) = store();
        assert_eq!(change(&mut store, add("codex", "work")).unwrap(), Some("codex".into()));
        change(&mut store, add("codex", "home")).unwrap();
        let made = dir.path().join("accounts/Codex/work");
        assert!(made.is_dir());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(made.metadata().unwrap().permissions().mode() & 0o777, 0o700);
        }
        assert!(change(&mut store, add("codex", "work")).unwrap_err().contains("already"));
        assert!(change(&mut store, add("gemini", "work")).unwrap_err().contains("one login"));
        change(&mut store, ProviderChange::MoveAccount { id: "codex".into(), name: "home".into(), to: 0 }).unwrap();
        assert!(change(&mut store, ProviderChange::MoveAccount { id: "codex".into(), name: "home".into(), to: 2 }).is_err());
        change(&mut store, ProviderChange::DefaultAccount { id: "codex".into(), name: "work".into() }).unwrap();
        assert!(change(&mut store, ProviderChange::DefaultAccount { id: "codex".into(), name: "other".into() }).is_err());
        let codex = own(&store, "Codex");
        assert_eq!((codex.accounts, codex.account), (vec!["home".to_string(), "work".to_string()], "work".to_string()));
        change(&mut store, ProviderChange::RemoveAccount { id: "codex".into(), name: "work".into() }).unwrap();
        let codex = own(&store, "Codex");
        assert_eq!((codex.accounts, codex.account), (vec!["home".to_string()], String::new()));
        assert!(made.is_dir(), "the login stays on disk");
        // The terminal variant keeps accounts of its own, as the session's agent name picks them.
        change(&mut store, add("codex-terminal", "work")).unwrap();
        assert_eq!(own(&store, "Codex in a terminal").accounts, ["work"]);
    }

    #[test]
    fn managed_drivers_constrain_catalog_commands_and_launch_edits() {
        let (_dir, mut store) = store();
        let other = catalog::find(&store, "claudeAgent").unwrap().command;
        let codex = catalog::find(&store, "codex").unwrap().command;
        store.policy = ade_core::policy::parse(json!({"schemaVersion":1,"organization":"Orchard","limits":{
            "maxRuntimeMode":"approval-required","providers":{"allowedDrivers":["codex"]},"browserCookieImport":false
        }}))
        .unwrap();
        assert_eq!(store.policy.browser_cookie_import, Some(false));
        assert_eq!(catalog::view(&store).providers.len(), 1);
        assert!(catalog::find(&store, "claudeAgent").is_err());
        let enabled = super::super::require_enabled;
        assert!(enabled(&store, &codex, "").is_ok());
        assert!(enabled(&store, &other, "").is_err());
        assert!(enabled(&store, &["unknown".into()], "").is_err());
        assert!(change(&mut store, ProviderChange::SetEnv { id: "codex".into(), name: "TEST".into(), value: "value".into() }).is_err());
        assert!(change(&mut store, ProviderChange::AddCustom { name: "Test".into(), command: vec!["test".into()] }).is_err());
        for id in ["opencode", "fx"] {
            assert_eq!(config::changeable(&store, id, id).unwrap_err(), format!("Orchard manages {id}."));
        }
        assert!(config::changeable(&store, "codex", "Codex").is_ok());
        store.policy.allowed_drivers = Some(vec![]);
        assert!(enabled(&store, &codex, "").is_err());
        assert!(catalog::view(&store).providers.is_empty());
    }

    #[test]
    fn providers_turn_off_and_on_and_custom_agents_are_checked() {
        let (_dir, mut store) = store();
        change(&mut store, ProviderChange::Enable { id: "gemini".into(), enabled: false }).unwrap();
        change(&mut store, ProviderChange::Enable { id: "kiro".into(), enabled: false }).unwrap();
        change(&mut store, ProviderChange::Enable { id: "gemini".into(), enabled: true }).unwrap();
        assert_eq!(config::read(&store).disabled, ["kiro", "muse"]);
        change(&mut store, ProviderChange::Enable { id: "muse".into(), enabled: true }).unwrap();
        assert_eq!(config::read(&store).disabled, ["kiro"]);
        assert!(change(&mut store, ProviderChange::Enable { id: "nope".into(), enabled: false }).is_err());
        let custom = |name: &str, command: &[&str]| ProviderChange::AddCustom { name: name.into(), command: command.iter().map(|arg| arg.to_string()).collect() };
        change(&mut store, custom(" Devin ", &[" dsh ", "--profile", "work acct", "acp"])).unwrap();
        assert_eq!(
            config::read(&store).custom,
            [Custom {
                instance: Default::default(),
                credentials: Default::default(),
                registry: None,
                name: "Devin".into(),
                command: vec!["dsh".into(), "--profile".into(), "work acct".into(), "acp".into()]
            }]
        );
        let refused: [(&str, &[&str]); 6] = [("Devin", &["x"]), ("Codex", &["x"]), ("Empty", &[" "]), ("Lines", &["x", "a\nb"]), ("Bare", &["terminal"]), ("Again", &["gemini", "--experimental-acp"])];
        for (name, command) in refused {
            assert!(change(&mut store, custom(name, command)).is_err(), "{name}");
        }
        assert_eq!(change(&mut store, ProviderChange::RemoveCustom { name: "Devin".into() }).unwrap(), Some("custom:Devin".into()));
        assert!(change(&mut store, ProviderChange::RemoveCustom { name: "Devin".into() }).is_err());
    }

    #[test]
    fn instance_environment_is_scoped_and_never_lists_stored_values() {
        let (_dir, mut store) = store();
        let name = String::from("Demo");
        let command = vec![String::from("my-app"), String::from("acp")];
        let id = catalog::custom_id(&name);
        change(&mut store, ProviderChange::AddCustom { name, command: command.clone() }).unwrap();
        let set = |k: &str, v: &str| ProviderChange::SetEnv { id: id.clone(), name: k.into(), value: v.into() };
        assert!(change(&mut store, set("PATH", "ignored")).is_err());
        assert!(change(&mut store, set("DEMO_API_KEY", "plain")).is_err());
        change(&mut store, set("DEMO_PROFILE", "night")).unwrap();
        change(&mut store, set("DEMO_API_KEY", "keychain:demo")).unwrap();
        let mut launch = agents::Launch::default();
        super::super::acp_login::configure(&store, &command, &mut launch).unwrap();
        assert!(launch.env.contains(&("DEMO_PROFILE".into(), "night".into())));
        let listed = serde_json::to_string(&catalog::view(&store)).unwrap();
        assert!(listed.contains("DEMO_API_KEY") && !listed.contains("keychain:demo"));
        change(&mut store, ProviderChange::RemoveEnv { id, name: "DEMO_PROFILE".into() }).unwrap();
        assert!(!serde_json::to_string(&catalog::view(&store)).unwrap().contains("DEMO_PROFILE"));
    }

    #[test]
    fn a_secret_variable_takes_only_a_reference_and_the_failover_a_listed_fallback() {
        let (_dir, mut store) = store();
        let set = |name: &str, value: &str| ProviderChange::SetEnv { id: "claudeAgent".into(), name: name.into(), value: value.into() };
        assert!(change(&mut store, set("ANTHROPIC_API_KEY", "sk-ant-api03-plain")).unwrap_err().contains("keychain:"));
        change(&mut store, set("ANTHROPIC_API_KEY", "keychain:anthropic")).unwrap();
        change(&mut store, set("HTTP_PROXY", "http://proxy:3128")).unwrap();
        for value in ["http://user:fake-pass@proxy:3128", "sk-ant-api03-FAKEfakeFAKEfakeFAKEfake"] {
            let refused = change(&mut store, set("EXTRA", value)).unwrap_err();
            assert!(refused.contains("keychain:") && !refused.contains("fake"), "{refused}");
        }
        for (name, value) in [("CLAUDE_CONFIG_DIR", "/tmp/x"), ("PATH", "/bin"), ("1X", "x"), ("X", "a\nb")] {
            assert!(change(&mut store, set(name, value)).is_err(), "{name}");
        }
        assert_eq!(own(&store, "Claude Code").env.get("ANTHROPIC_API_KEY").map(String::as_str), Some("keychain:anthropic"));
        change(&mut store, ProviderChange::RemoveEnv { id: "claudeAgent".into(), name: "HTTP_PROXY".into() }).unwrap();
        assert!(!own(&store, "Claude Code").env.contains_key("HTTP_PROXY"));
        assert!(change(&mut store, ProviderChange::SetEnv { id: "missing".into(), name: "A".into(), value: "b".into() }).is_err());
        assert!(change(&mut store, ProviderChange::SetEnv { id: "kiro".into(), name: "KIRO_API_KEY".into(), value: "plain".into() }).is_err());
        change(&mut store, ProviderChange::SetEnv { id: "kiro".into(), name: "KIRO_API_KEY".into(), value: "keychain:kiro".into() }).unwrap();
        assert_eq!(own(&store, "Kiro").env.get("KIRO_API_KEY").map(String::as_str), Some("keychain:kiro"));
        let policy = |fallback: &str, when: AllLimited| FailoverPolicy { mode: FailoverMode::Auto, when_all_limited: when, resume: true, fallback: fallback.into() };
        assert!(change(&mut store, ProviderChange::Failover { policy: policy("", AllLimited::Fallback) }).is_err());
        assert!(change(&mut store, ProviderChange::Failover { policy: policy("muse", AllLimited::Fallback) }).is_err(), "a disabled agent is no fallback");
        change(&mut store, ProviderChange::Failover { policy: policy("codex", AllLimited::Fallback) }).unwrap();
        assert_eq!(config::read(&store).failover, policy("codex", AllLimited::Fallback));
    }

    #[test]
    fn signing_in_runs_the_agents_own_cli_in_the_accounts_directory() {
        let (dir, mut store) = store();
        change(&mut store, add("codex", "work")).unwrap();
        let home = dir.path().join("accounts/Codex/work").to_string_lossy().into_owned();
        let login = auth_command(&store, "codex", "work", AuthAction::Login, None).unwrap();
        let device = auth_command(&store, "codex", "work", AuthAction::Login, Some("device")).unwrap();
        let own = auth_command(&store, "codex", "", AuthAction::Logout, None).unwrap();
        if cfg!(windows) {
            assert_eq!(login.command[..3], ["powershell.exe", "-NoProfile", "-Command"]);
            assert!(login.command[3].ends_with("& 'codex' 'login'"), "{:?}", login.command);
        } else {
            assert_eq!(login.command, ["/usr/bin/env".to_string(), format!("CODEX_HOME={home}"), "codex".into(), "login".into()]);
            assert_eq!(device.command.last().map(String::as_str), Some("--device-auth"));
        }
        assert_eq!(own.command, ["codex", "logout"]);
        assert_eq!(login.title, "Sign in to Codex · work");
        let claude = auth_command(&store, "claudeAgent", "", AuthAction::Login, Some("console")).unwrap();
        assert_eq!(claude.command, ["claude", "auth", "login", "--console"]);
        assert!(auth_command(&store, "codex", "other", AuthAction::Login, None).is_err());
        assert!(auth_command(&store, "codex", "", AuthAction::Logout, Some("device")).is_err());
        assert!(auth_command(&store, "gemini", "work", AuthAction::Login, None).is_err());
        assert!(auth_command(&store, "gemini", "", AuthAction::Logout, None).unwrap_err().contains("no sign-out"));
        assert_eq!(with_env(&[], vec!["pi".into()]), ["pi"]);
    }
}
