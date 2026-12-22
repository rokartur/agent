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
    server: String,
}
#[derive(Serialize, specta::Type)]
pub struct DeviceAccounts {
    accounts: Vec<DeviceAccount>,
    methods: Vec<DeviceLogin>,
}
#[derive(Serialize, specta::Type)]
pub struct DeviceLogin {
    plugin: String,
    name: String,
    url: String,
}
#[derive(Deserialize, specta::Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DeviceAccountEdit {
    Login { plugin: String, method: String, server: String, name: String, token: String, replace: bool },
    Rotate { name: String, server: String, token: String },
    Remove { provider: String, name: String },
}

fn public(value: &str) -> bool {
    !value.trim().is_empty() && !value.contains(char::is_control) && ade_core::log::redact(value) == value
}

fn server_url(value: &str) -> Option<&str> {
    let value = value.trim().trim_end_matches('/');
    let url = tauri::Url::parse(value).ok()?;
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
                accounts.push(DeviceAccount { provider: provider.clone(), name: name.into(), pool, server: server.into() });
            }
        }
    }
    Ok(DeviceAccounts { accounts, methods })
}

#[cfg(test)]
mod tests {
    use super::*;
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
