//! Local account maintenance only. The session receives an instruction to re-read its own file, never a secret.
use super::{files, plugins, settings_path};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;
#[derive(Serialize, specta::Type)]
pub struct DeviceAccount {
    provider: String,
    name: String,
    pool: bool,
    /// An API key, not a subscription.
    key: bool,
    server: String,
}
#[derive(Serialize, specta::Type)]
pub struct DeviceAccounts {
    pub(super) accounts: Vec<DeviceAccount>,
    methods: Vec<DeviceLogin>,
    /// The providers `DeviceAccountEdit::Key` takes.
    keys: Vec<&'static str>,
}
#[derive(Serialize, specta::Type)]
pub struct DeviceLogin {
    plugin: String,
    name: String,
    url: String,
}
/// One row of `agent --account-usage`.
#[derive(Deserialize, Serialize, specta::Type)]
pub struct AccountUsage {
    provider: String,
    name: String,
    /// The next thread on this provider starts here.
    next: bool,
    windows: Vec<AccountWindow>,
    /// Unix milliseconds of the last answer that carried the windows.
    read_at: Option<u64>,
    /// Why the last read failed.
    error: Option<String>,
    /// Dollars an API key spent on this device in the last 30 days, where the price is known.
    spent: Option<f64>,
}
#[derive(Deserialize, Serialize, specta::Type)]
pub struct AccountWindow {
    /// "5h", "week" or "month".
    window: String,
    /// Percent.
    used: f64,
    /// Unix milliseconds.
    resets_at: Option<u64>,
}
#[derive(Deserialize, specta::Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DeviceAccountEdit {
    Login {
        plugin: String,
        method: String,
        server: String,
        name: String,
        token: String,
        replace: bool,
    },
    Rotate {
        name: String,
        server: String,
        token: String,
    },
    Remove {
        provider: String,
        name: String,
    },
    /// Saves an API key of a provider in `KEYS`.
    Key {
        provider: String,
        name: String,
        key: String,
        replace: bool,
    },
    /// Swaps the account with the one of its kind, subscription or API key, before (`up`) or after it.
    Move {
        provider: String,
        name: String,
        up: bool,
    },
}

/// The providers Agent CLI takes a saved API key for: Anthropic, OpenRouter, OpenAI beside a ChatGPT subscription (the
/// CLI's "OpenAI API key", at `OPENAI_BASE_URL`), and its `PRESETS` that need a key.
const KEYS: [&str; 43] = [
    "anthropic",
    "openrouter",
    "openai-codex",
    "openai",
    "groq",
    "cerebras",
    "mistral",
    "xai",
    "meta",
    "deepseek",
    "together",
    "fireworks",
    "deepinfra",
    "novita",
    "perplexity",
    "huggingface",
    "nvidia",
    "baseten",
    "nebius",
    "scaleway",
    "stackit",
    "chutes",
    "cortecs",
    "fpt",
    "firmware",
    "302ai",
    "conifer",
    "celeris",
    "orcarouter",
    "vercel-ai-gateway",
    "opencode",
    "opencode-go",
    "moonshotai",
    "moonshotai-cn",
    "kimi-coding",
    "zai",
    "zai-coding-cn",
    "minimax",
    "minimax-cn",
    "alibaba-coding-plan",
    "qwen-token-plan",
    "xiaomi",
    "ant-ling",
];

pub(super) const USAGE_FLAG: &str = "--account-usage";

fn public(value: &str) -> bool {
    !value.trim().is_empty() && !value.contains(char::is_control) && ade_core::log::redact(value) == value
}

fn server_url(value: &str) -> Option<&str> {
    let value = value.trim().trim_end_matches('/');
    let url = crate::shell::Url::parse(value).ok()?;
    let scheme = url.scheme() == "https" || url.scheme() == "http" && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    (scheme && url.has_host() && url.username().is_empty() && url.password().is_none() && url.query().is_none() && url.fragment().is_none() && public(value)).then_some(value)
}

fn methods(home: &Path) -> Result<Vec<DeviceLogin>, String> {
    let disabled = files::strings(&files::read(&settings_path(home))?["disabled_plugins"]);
    let mut list = Vec::new();
    let dir = home.join(".agents/plugins");
    if !dir.is_dir() {
        return Ok(list);
    }
    for entry in std::fs::read_dir(dir).map_err(|_| "Cannot read the installed plugins.")?.flatten() {
        let plugin = entry.file_name().to_string_lossy().into_owned();
        if plugins::check_name(&plugin).is_err() || disabled.contains(&plugin) {
            continue;
        }
        let Ok(value) = files::read(&entry.path().join("plugin.json")) else { continue };
        if !value["command"].as_array().is_some_and(|args| args.iter().any(Value::is_string)) {
            continue;
        }
        let Some(providers) = value["providers"].as_array() else { continue };
        if providers.iter().any(|entry| entry["type"] != "usagefleet" || !entry["name"].is_string()) {
            continue;
        }
        for source in providers {
            let Some(name) = source["name"].as_str().filter(|name| public(name)) else { continue };
            let url = source["url"].as_str().and_then(server_url).unwrap_or_default();
            list.push(DeviceLogin { plugin: plugin.clone(), name: name.into(), url: url.into() });
        }
    }
    list.sort_by(|a, b| (&a.plugin, &a.name).cmp(&(&b.plugin, &b.name)));
    Ok(list)
}

fn token_value(token: &str) -> Result<&str, String> {
    let value = token.trim();
    if value.is_empty() || value.contains(char::is_whitespace) || value.contains(char::is_control) {
        return Err("Enter a device token without spaces.".into());
    }
    Ok(value)
}

pub(super) fn usage(report: Result<String, String>) -> Result<Vec<AccountUsage>, String> {
    let old = "The installed Agent CLI does not report account limits yet. Update it.";
    let report = report.map_err(|error| if error.starts_with("Unknown option") { old.to_owned() } else { ade_core::log::redact(&error) })?;
    let mut rows: Vec<AccountUsage> = serde_json::from_str(&report).map_err(|_| old)?;
    for error in rows.iter_mut().filter_map(|row| row.error.as_mut()) {
        *error = ade_core::log::redact(error);
    }
    Ok(rows)
}

pub(super) fn edit(home: &Path, change: Option<DeviceAccountEdit>) -> Result<DeviceAccounts, String> {
    let path = home.join(".agents/accounts.json");
    let methods = methods(home)?;
    if let Some(change) = change {
        files::update(&path, files::Kind::Private, |accounts| {
            match change {
                DeviceAccountEdit::Login { plugin, method, server, name, token, replace } => {
                    if !methods.iter().any(|entry| entry.plugin == plugin && entry.name == method) {
                        return Err("This plugin no longer offers the selected login.".into());
                    }
                    let name = name.trim();
                    if !public(name) {
                        return Err("Enter an account name.".into());
                    }
                    let server = server_url(&server).ok_or("Use an HTTPS address or a local test server without credentials, query or fragment.")?;
                    let token = token_value(&token)?;
                    let pools = accounts.entry("usagefleet").or_insert_with(|| json!([])).as_array_mut().ok_or("The account list is invalid.")?;
                    let new = json!({"name":name,"type":"usagefleet","url":server,"token":token});
                    if let Some(old) = pools.iter_mut().find(|row| row["name"] == name) {
                        if !replace || old["type"] != "usagefleet" {
                            return Err("This account exists. Confirm replacement before saving.".into());
                        }
                        *old = new;
                    } else {
                        pools.push(new);
                    }
                }
                DeviceAccountEdit::Rotate { name, server, token } => {
                    let old = accounts
                        .get_mut("usagefleet")
                        .and_then(Value::as_array_mut)
                        .and_then(|list| list.iter_mut().find(|row| row["name"] == name && row["type"] == "usagefleet"))
                        .ok_or("Choose a saved UsageFleet account.")?;
                    if old["url"].as_str().and_then(server_url) != Some(server.as_str()) {
                        return Err("The account address changed. Reopen the account.".into());
                    }
                    old["token"] = json!(token_value(&token)?);
                }
                DeviceAccountEdit::Key { provider, name, key, replace } => {
                    if !KEYS.contains(&provider.as_str()) {
                        return Err("Choose a provider that takes an API key.".into());
                    }
                    let name = name.trim();
                    if !public(name) {
                        return Err("Enter an account name.".into());
                    }
                    let key = token_value(&key).map_err(|_| "Enter an API key without spaces.")?;
                    let list = accounts.entry(provider).or_insert_with(|| json!([])).as_array_mut().ok_or("The account list is invalid.")?;
                    let new = json!({"name":name,"type":"api_key","key":key});
                    match list.iter_mut().find(|row| row["name"] == name) {
                        // Never write a key over a subscription, which only a new sign-in brings back.
                        Some(old) if old["type"] != "api_key" => return Err(format!("{name} is a subscription of this provider. Name the key differently.")),
                        Some(_) if !replace => return Err("This account exists. Confirm replacement before saving.".into()),
                        Some(old) => *old = new,
                        None => list.push(new),
                    }
                }
                DeviceAccountEdit::Move { provider, name, up } => {
                    let list = accounts.get_mut(&provider).and_then(Value::as_array_mut).ok_or("Unknown provider.")?;
                    let at = list.iter().position(|row| row["name"] == name).ok_or("The account no longer exists.")?;
                    let same_kind = |to: &usize| (list[*to]["type"] == "api_key") == (list[at]["type"] == "api_key");
                    let to = if up { (0..at).rev().find(same_kind) } else { (at + 1..list.len()).find(same_kind) };
                    if let Some(to) = to {
                        list.swap(at, to);
                    }
                }
                DeviceAccountEdit::Remove { provider, name } => {
                    let list = accounts.get_mut(&provider).and_then(Value::as_array_mut).ok_or("Unknown provider.")?;
                    let index = list.iter().position(|row| row["name"] == name).ok_or("The account no longer exists.")?;
                    list.remove(index);
                    if list.is_empty() {
                        accounts.remove(&provider);
                    }
                }
            }
            Ok(())
        })?;
    }
    let file = files::read(&path).map_err(|_| "Cannot read the saved accounts.")?;
    let mut accounts = Vec::new();
    for (provider, rows) in file.as_object().into_iter().flatten() {
        if !public(provider) {
            continue;
        }
        for item in rows.as_array().into_iter().flatten() {
            if let Some(name) = item["name"].as_str().filter(|name| public(name)) {
                let pool = provider == "usagefleet" && item["type"] == "usagefleet";
                let server = if pool { item["url"].as_str().and_then(server_url).unwrap_or_default() } else { "" };
                accounts.push(DeviceAccount { provider: provider.clone(), name: name.into(), pool, key: item["type"] == "api_key", server: server.into() });
            }
        }
    }
    Ok(DeviceAccounts { accounts, methods, keys: KEYS.to_vec() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_keys_save_several_to_a_provider_move_and_never_return() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join(".agents/accounts.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, r#"{"anthropic":[{"name":"claude","type":"oauth","access":"a","refresh":"r","expires":1}]}"#).unwrap();
        let save = |provider: &str, name: &str, key: &str, replace| edit(home.path(), Some(DeviceAccountEdit::Key { provider: provider.into(), name: name.into(), key: key.into(), replace }));
        save("openai", "home", "private-one", false).unwrap();
        save("openai", " work ", "private-two\n", false).unwrap();
        assert!(save("openai", "work", "private-three", false).is_err());
        save("openai", "work", "private-three", true).unwrap();
        for (provider, name, key) in [("codex", "x", "k"), ("openai", "", "k"), ("openai", "x", " "), ("openai", "x", "a b"), ("anthropic", "claude", "k")] {
            assert!(save(provider, name, key, true).is_err(), "{provider} {name}");
        }
        let shift = |name: &str, up| edit(home.path(), Some(DeviceAccountEdit::Move { provider: "openai".into(), name: name.into(), up })).unwrap();
        shift("home", true);
        let view = shift("work", true);
        let rows: Vec<_> = view.accounts.iter().map(|a| (a.provider.as_str(), a.name.as_str(), a.key)).collect();
        assert_eq!(rows, [("anthropic", "claude", false), ("openai", "work", true), ("openai", "home", true)]);
        assert!(!serde_json::to_string(&view).unwrap().contains("private-"));
        assert_eq!(files::read(&path).unwrap()["openai"][0], json!({"name":"work","type":"api_key","key":"private-three"}));
        assert_eq!(files::read(&path).unwrap()["anthropic"][0]["refresh"], "r");
    }

    #[test]
    fn an_account_moves_past_the_other_kind_to_the_next_of_its_own() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join(".agents/accounts.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, r#"{"anthropic":[{"name":"max","type":"oauth"},{"name":"key","type":"api_key"},{"name":"team","type":"oauth"}]}"#).unwrap();
        let shift = |name: &str, up| {
            let view = edit(home.path(), Some(DeviceAccountEdit::Move { provider: "anthropic".into(), name: name.into(), up })).unwrap();
            view.accounts.into_iter().map(|account| account.name).collect::<Vec<_>>()
        };
        assert_eq!(shift("key", true), ["max", "key", "team"]);
        assert_eq!(shift("team", true), ["team", "key", "max"]);
        assert_eq!(shift("max", false), ["team", "key", "max"]);
    }

    #[test]
    fn the_usage_report_reads_back_redacted_and_an_older_cli_says_to_update() {
        let row = r#"[{"provider":"anthropic","name":"max","next":true,"windows":[{"window":"week","used":41.0,"resets_at":9}],"read_at":5,"error":"401 sk-ant-api03-ABCDEFGHIJKLMNOPQRSTUVWXYZabcdef0123456789","spent":null}]"#;
        let rows = usage(Ok(row.into())).unwrap();
        assert!(rows[0].next && rows[0].windows[0].used == 41.0 && rows[0].read_at == Some(5));
        assert!(!rows[0].error.as_ref().unwrap().contains("ABCDEFGHIJ"));
        for old in [Ok("agent 0.1.160".into()), Err("Unknown option --account-usage.".into())] {
            assert!(usage(old).err().unwrap().contains("Update it"));
        }
        assert_eq!(usage(Err("Cannot read accounts.json.".into())).err().unwrap(), "Cannot read accounts.json.");
    }

    #[test]
    fn keys_are_the_providers_the_cli_takes_a_key_for() {
        let models = concat!(env!("CARGO_MANIFEST_DIR"), "/../../cli/src/api/models.rs");
        let source = std::fs::read_to_string(models).unwrap();
        let presets: Vec<&str> =
            source.lines().filter_map(|line| line.trim().strip_prefix("Preset { name: \"")).filter(|line| !line.contains("api_key_env: \"\"")).map(|line| line.split('"').next().unwrap()).collect();
        assert_eq!(KEYS[3..], presets);
    }
    #[test]
    fn pool_credentials_never_return_with_the_account_list() {
        let home = tempfile::tempdir().unwrap();
        let method = home.path().join(".agents/plugins/sample/plugin.json");
        std::fs::create_dir_all(method.parent().unwrap()).unwrap();
        let accounts = home.path().join(".agents/accounts.json");
        let save = |replace| DeviceAccountEdit::Login {
            plugin: "sample".into(),
            method: "Example".into(),
            server: "https://example.test/".into(),
            name: "Sample account".into(),
            token: "private-test-value".into(),
            replace,
        };
        std::fs::write(&method, r#"{"command":["unused"],"providers":[{"name":"Example","type":"unknown"}]}"#).unwrap();
        assert!(edit(home.path(), Some(save(false))).is_err());
        assert!(!accounts.exists());
        std::fs::write(&method, r#"{"command":["unused"],"providers":[{"name":"Example","type":"usagefleet","url":"https://example.test"}]}"#).unwrap();
        let view = edit(home.path(), Some(save(false))).unwrap();
        assert_eq!(view.methods[0].url, "https://example.test");
        assert_eq!(view.accounts[0].server, "https://example.test");
        assert!(!serde_json::to_string(&view).unwrap().contains("private-test-value"));
        assert!(edit(home.path(), Some(save(false))).is_err());
        std::fs::remove_file(method).unwrap();
        assert!(edit(home.path(), Some(save(true))).is_err());
        let rotate = |server: &str| DeviceAccountEdit::Rotate { name: "Sample account".into(), server: server.into(), token: "new-test-value".into() };
        assert!(edit(home.path(), Some(rotate("https://other.invalid"))).is_err());
        assert!(edit(home.path(), Some(rotate("https://example.test"))).is_ok());
        assert!(files::read(&accounts).unwrap()["usagefleet"][0]["token"] == "new-test-value");
        let view = edit(home.path(), Some(DeviceAccountEdit::Remove { provider: "usagefleet".into(), name: "Sample account".into() })).unwrap();
        assert!(view.accounts.is_empty());
    }
}
