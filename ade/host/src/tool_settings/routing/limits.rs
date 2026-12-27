//! Device-wide session defaults. The webview gets account names and Headroom variable names, never values.
use super::{EFFORTS, files, visible};
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::Path;

const RETENTION: &[&str] = &["never", "24h", "3d", "7d", "14d", "30d"];
const POLICIES: &[&str] = &["least-used", "block", "other-provider"];
const START_ON: &[&str] = &["order", "soonest-reset", "least-used"];

#[derive(Serialize, specta::Type)]
pub(super) struct CliSessionLimits {
    prune_sessions: String,
    concurrency: String,
    implementation_effort: String,
    model: String,
    max_running: String,
    max_sessions: String,
    start_on: String,
    switch_at_percent: String,
    /// Provider to account name to the percent it is left at instead of `switch_at_percent`.
    switch_at: BTreeMap<String, BTreeMap<String, u8>>,
    when_all_over_limit: String,
    fallback_model: String,
    accounts: BTreeMap<String, Vec<String>>,
    defaults: BTreeMap<String, String>,
    headroom_keys: Vec<String>,
}

fn accounts(home: &Path) -> BTreeMap<String, Vec<String>> {
    let file = files::read(&home.join(".agents/accounts.json")).unwrap_or_default();
    let mut list = BTreeMap::new();
    for (provider, rows) in file.as_object().into_iter().flatten() {
        if !provider.trim().is_empty() && visible(provider) {
            let mut names: Vec<String> = rows.as_array().into_iter().flatten().filter_map(|row| row["name"].as_str()).filter(|v| !v.trim().is_empty() && visible(v)).map(String::from).collect();
            names.sort();
            names.dedup();
            if !names.is_empty() {
                list.insert(provider.clone(), names);
            }
        }
    }
    list
}

fn environment_name(name: &str) -> bool {
    name.starts_with("HEADROOM_")
        && name.len() > 9
        && name.bytes().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_')
        && !matches!(name, "HEADROOM_HOST" | "HEADROOM_PORT")
        && visible(name)
}

pub(super) fn read(home: &Path, settings: &Value) -> CliSessionLimits {
    let agents = &settings["subagents"];
    let policy = &settings["accounts"];
    let percent = |value: &Value| value.as_u64().and_then(|n| u8::try_from(n).ok()).filter(|n| (1..=100).contains(n));
    let limit = |field: &str| agents[field].as_u64().map(|n| n.max(1).to_string()).unwrap_or_else(|| "unlimited".into());
    let text = |field: &Value| field.as_str().filter(|v| visible(v)).unwrap_or_default().to_owned();
    let accounts = accounts(home);
    let switch_at = accounts
        .iter()
        .map(|(provider, names)| {
            let own = &policy["switch_at"][provider];
            (provider.clone(), names.iter().filter_map(|name| Some((name.clone(), percent(&own[name])?))).collect::<BTreeMap<_, _>>())
        })
        .filter(|(_, own)| !own.is_empty())
        .collect();
    let defaults = accounts
        .iter()
        .filter_map(|(provider, names)| {
            let name = policy["default"][provider].as_str()?;
            names.iter().any(|v| v == name).then(|| (provider.clone(), name.into()))
        })
        .collect();
    CliSessionLimits {
        prune_sessions: settings["prune_sessions"].as_str().filter(|v| RETENTION.contains(v)).unwrap_or("never").to_owned(),
        concurrency: agents["concurrency"].as_u64().unwrap_or(4).max(1).to_string(),
        implementation_effort: agents["implementation_effort"].as_str().filter(|v| EFFORTS.contains(v)).unwrap_or("medium").to_owned(),
        model: text(&agents["model"]),
        max_running: limit("max_running"),
        max_sessions: limit("max_sessions"),
        start_on: policy["start_on"].as_str().filter(|v| START_ON.contains(v)).unwrap_or("order").to_owned(),
        switch_at,
        switch_at_percent: policy["switch_at_percent"].as_u64().unwrap_or(90).min(100).to_string(),
        when_all_over_limit: policy["when_all_over_limit"].as_str().filter(|v| POLICIES.contains(v)).unwrap_or("least-used").to_owned(),
        fallback_model: text(&policy["fallback_model"]),
        defaults,
        accounts,
        headroom_keys: settings["headroom_env"].as_object().into_iter().flatten().filter(|(k, v)| environment_name(k) && v.is_string()).map(|(k, _)| k.clone()).collect(),
    }
}

pub(super) fn edit(home: &Path, settings: &mut Map<String, Value>, key: String, field: String, value: Option<String>) -> Result<(), String> {
    let raw = value.as_deref().unwrap_or_default();
    if key == "prune_sessions" && field.is_empty() && RETENTION.contains(&raw) {
        settings.insert(key, json!(raw));
        return Ok(());
    }
    let valid = match (key.as_str(), field.as_str()) {
        ("headroom_env", name) if environment_name(name) && !raw.contains(char::is_control) => value.map(Value::String),
        ("subagents", "implementation_effort") if EFFORTS.contains(&raw) => Some(json!(raw)),
        ("subagents", "max_running" | "max_sessions") if raw == "unlimited" => Some(json!(raw)),
        ("subagents", "concurrency" | "max_running" | "max_sessions") => Some(json!(raw.parse::<usize>().ok().filter(|n| *n > 0).ok_or("Enter a positive whole number.")?)),
        ("accounts", "switch_at_percent") => Some(json!(raw.parse::<u8>().ok().filter(|n| *n <= 100).ok_or("Enter a percentage from 0 to 100.")?)),
        ("accounts", "start_on") if START_ON.contains(&raw) => Some(json!(raw)),
        ("accounts", name) if name.starts_with("switch_at:") => {
            let (provider, account) = name["switch_at:".len()..].split_once('/').ok_or("Select an available account.")?;
            if !accounts(home).get(provider).is_some_and(|names| names.iter().any(|name| name == account)) {
                return Err("Select an available account.".into());
            }
            let percent = value.map(|raw| raw.parse::<u8>().ok().filter(|n| (1..=100).contains(n)).ok_or("Enter a percentage from 1 to 100.")).transpose()?;
            percent.map(|n| json!(n))
        }
        ("accounts", "when_all_over_limit") if POLICIES.contains(&raw) => Some(json!(raw)),
        ("subagents", "model") | ("accounts", "fallback_model") if value.is_some() && visible(raw) => Some(json!(raw.trim())),
        ("accounts", name) if name.starts_with("default:") => {
            let provider = &name["default:".len()..];
            let names = accounts(home);
            if !names.get(provider).is_some_and(|options| value.as_ref().is_none_or(|v| options.contains(v))) {
                return Err("Select an available account.".into());
            }
            value.map(Value::String)
        }
        _ => return Err("Unknown CLI setting or invalid value.".into()),
    };
    let mut group = settings.entry(key).or_insert_with(|| json!({})).as_object_mut().ok_or("This CLI setting must be an object.")?;
    let field = if let Some(provider) = field.strip_prefix("default:") {
        group = group.entry("default").or_insert_with(|| json!({})).as_object_mut().ok_or("Account defaults must be an object.")?;
        provider
    } else if let Some((provider, account)) = field.strip_prefix("switch_at:").and_then(|key| key.split_once('/')) {
        group = group.entry("switch_at").or_insert_with(|| json!({})).as_object_mut().ok_or("Account percentages must be an object.")?;
        group = group.entry(provider).or_insert_with(|| json!({})).as_object_mut().ok_or("Account percentages must be an object.")?;
        account
    } else {
        &field
    };
    if let Some(item) = valid {
        group.insert(field.to_owned(), item);
    } else {
        group.remove(field);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cli_limits_validate_nested_edits_and_never_serialize_private_values() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        std::fs::create_dir_all(home.join(".agents")).unwrap();
        std::fs::write(home.join(".agents/accounts.json"), r#"{"fixture":[{"name":"one","key":"account-private"}]}"#).unwrap();
        let mut settings = json!({"accounts":{"extra":1},"headroom_env":{"HEADROOM_TOOL_SEARCH":"service-private"}});
        let first = read(home, &settings);
        assert_eq!(
            (&*first.max_running, &*first.max_sessions, &*first.concurrency, &*first.implementation_effort, &*first.prune_sessions, &*first.switch_at_percent),
            ("unlimited", "unlimited", "4", "medium", "never", "90")
        );
        assert!(!serde_json::to_string(&first).unwrap().contains("private"));
        let mut set = |key: &str, field: &str, value: &str| edit(home, settings.as_object_mut().unwrap(), key.into(), field.into(), Some(value.into()));
        for (k, f, v) in [
            ("accounts", "default:fixture", "missing"),
            ("accounts", "switch_at_percent", "101"),
            ("accounts", "start_on", "random"),
            ("accounts", "switch_at:fixture/one", "0"),
            ("accounts", "switch_at:fixture/missing", "60"),
            ("accounts", "switch_at:fixture", "60"),
            ("subagents", "concurrency", "0"),
            ("subagents", "unknown", "2"),
            ("headroom_env", "HEADROOM_HOST", "x"),
            ("headroom_env", "PATH", "x"),
            ("prune_sessions", "", "1m"),
        ] {
            assert!(set(k, f, v).is_err());
        }
        set("accounts", "default:fixture", "one").unwrap();
        set("accounts", "switch_at_percent", "0").unwrap();
        set("accounts", "start_on", "soonest-reset").unwrap();
        set("accounts", "switch_at:fixture/one", "60").unwrap();
        set("subagents", "max_sessions", "unlimited").unwrap();
        set("subagents", "max_running", "5").unwrap();
        assert_eq!(settings["accounts"], json!({"extra":1,"default":{"fixture":"one"},"switch_at_percent":0,"start_on":"soonest-reset","switch_at":{"fixture":{"one":60}}}));
        let view = read(home, &settings);
        assert_eq!((&*view.start_on, view.switch_at["fixture"]["one"]), ("soonest-reset", 60));
        edit(home, settings.as_object_mut().unwrap(), "accounts".into(), "switch_at:fixture/one".into(), None).unwrap();
        assert!(read(home, &settings).switch_at.is_empty());
        assert_eq!(settings["subagents"], json!({"max_sessions":"unlimited","max_running":5}));
        edit(home, settings.as_object_mut().unwrap(), "headroom_env".into(), "HEADROOM_TOOL_SEARCH".into(), None).unwrap();
        assert_eq!(settings["headroom_env"], json!({}));
    }
}
