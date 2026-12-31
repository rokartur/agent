//! What any agent process last learned of each account: a subscription's windows, and what an API key spent here.
//! In `~/.agents/cache/account-usage.json`, so a new session knows them before it picks its account and ADE can show them.

use serde_json::{Value, json};
use std::path::{Path, PathBuf};

use super::accounts::{self, Account, Secret, Usage};

const DAY_MS: u64 = 24 * 60 * 60 * 1000;
/// How long the spending of an API key is kept.
const SPENT_DAYS: u64 = 30;

fn path(home: &Path) -> PathBuf {
    home.join(".agents/cache/account-usage.json")
}

pub fn read(home: &Path) -> Value {
    std::fs::read_to_string(path(home)).ok().and_then(|text| serde_json::from_str(&text).ok()).filter(Value::is_object).unwrap_or_default()
}

/// Whose windows an entry holds: another login saved under the same name does not inherit them.
fn login(account: &Account) -> Option<&str> {
    match &account.secret {
        Secret::Pool { url, .. } => Some(url),
        _ => account.account_id(),
    }
}

/// What `file` holds of the account, null when nothing: `{"login", "asked", "at", "usage", "error", "spent"}`. `asked` is
/// when an agent last asked for the windows, `at` when it last got them.
pub fn entry<'a>(file: &'a Value, account: &Account) -> &'a Value {
    let entry = &file[super::key(account)];
    if entry.is_object() && entry["login"].as_str() == login(account) { entry } else { &Value::Null }
}

fn update(home: &Path, account: &Account, change: impl FnOnce(&mut Value)) {
    // A session works without this file, so one that cannot be written does not fail the request.
    let _ = accounts::locked(&path(home), || {
        let mut file = read(home);
        let mut entry = entry(&file, account).clone();
        entry["login"] = json!(login(account));
        change(&mut entry);
        file[super::key(account)] = entry;
        accounts::write_private(&path(home), &format!("{file}\n"))
    });
}

pub fn keep_usage(home: &Path, account: &Account, usage: &Usage, now_ms: u64) {
    update(home, account, |entry| {
        (entry["asked"], entry["at"], entry["usage"]) = (json!(now_ms), json!(now_ms), usage.to_json());
        entry["error"] = Value::Null;
    });
}

pub fn keep_error(home: &Path, account: &Account, error: &str, now_ms: u64) {
    update(home, account, |entry| (entry["asked"], entry["error"]) = (json!(now_ms), json!(error)));
}

pub fn keep_spent(home: &Path, account: &Account, dollars: f64, now_ms: u64) {
    let today = now_ms / DAY_MS;
    update(home, account, |entry| {
        let day = today.to_string();
        entry["spent"][&day] = json!(entry["spent"][&day].as_f64().unwrap_or(0.0) + dollars);
        entry["spent"].as_object_mut().expect("a day was just added").retain(|day, _| is_kept(day, today));
    });
}

fn is_kept(day: &str, today: u64) -> bool {
    day.parse::<u64>().is_ok_and(|day| day + SPENT_DAYS > today)
}

/// Dollars of the last `SPENT_DAYS` days, None when no request with a known price was made.
pub fn spent(entry: &Value, now_ms: u64) -> Option<f64> {
    let days = entry["spent"].as_object()?.iter().filter(|(day, _)| is_kept(day, now_ms / DAY_MS));
    let dollars: Vec<f64> = days.filter_map(|(_, dollars)| dollars.as_f64()).collect();
    (!dollars.is_empty()).then(|| dollars.iter().sum())
}

#[cfg(test)]
mod tests {
    use super::super::oauth::Tokens;
    use super::*;

    fn account(name: &str, id: &str) -> Account {
        let tokens = Tokens { access: "secret-access".into(), refresh: "secret-refresh".into(), expires: 1, account_id: Some(id.into()), enterprise: None };
        Account { provider: "anthropic".into(), name: name.into(), secret: Secret::OAuth(tokens) }
    }

    #[test]
    fn windows_outlive_a_failed_fetch_and_never_move_to_another_login() {
        let home = std::env::temp_dir().join(format!("agent-account-usage-{}", std::process::id()));
        let work = account("work", "one");
        let usage = Usage { five_hour: None, seven_day: 41.0, resets_at: Some(9), windows: Vec::new(), accounts: 2 };
        keep_usage(&home, &work, &usage, 5);
        keep_error(&home, &work, "Usage request failed (429).", 7);
        let file = read(&home);
        let text = std::fs::read_to_string(path(&home)).unwrap();
        std::fs::remove_dir_all(&home).ok();

        let known = entry(&file, &work);
        assert_eq!((&known["at"], &known["asked"], &known["error"]), (&json!(5), &json!(7), &json!("Usage request failed (429).")));
        assert_eq!(Usage::from_json(&known["usage"]), Some(usage));
        assert!(entry(&file, &account("work", "two")).is_null());
        assert!(!text.contains("secret"), "{text}");
    }

    #[test]
    fn a_keys_spending_adds_up_by_day_and_expires() {
        let home = std::env::temp_dir().join(format!("agent-account-spent-{}", std::process::id()));
        let key = Account { provider: "openai".into(), name: "key".into(), secret: Secret::ApiKey("sk".into()) };
        assert_eq!(spent(entry(&read(&home), &key), 0), None);
        for (dollars, day) in [(1.0, 100), (0.25, 120), (0.5, 120)] {
            keep_spent(&home, &key, dollars, day * DAY_MS);
        }
        let of = |day: u64| spent(entry(&read(&home), &key), day * DAY_MS);
        assert_eq!((of(120), of(130), of(150)), (Some(1.75), Some(0.75), None));
        keep_spent(&home, &key, 2.0, 150 * DAY_MS);
        let days = entry(&read(&home), &key)["spent"].as_object().unwrap().len();
        std::fs::remove_dir_all(&home).ok();
        assert_eq!(days, 1);
    }
}
