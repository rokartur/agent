//! Explicit, one-shot reads with the selected profile. agy usage ignores GEMINI_HOME.
//! Point its isolated CLI home at the existing ACP directory without copying or reading credentials.
use super::{ENTERPRISE, ID, PERSONAL, antigravity, config, directory, profile};
use crate::providers::{catalog, probe};
use crate::shell::State;
use ade_core::store::Store;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

const FAILED: &str = "Unable to read Antigravity limits. Check this account’s sign-in and retry.";
const SIGN_IN: &str = "Sign in with Google for this profile to check its limits.";
const UPDATE: &str = "Update Antigravity to 1.5.22 or later to check limits.";

fn supports_usage(text: &str) -> bool {
    let v = probe::version_in(text);
    let mut parts = v.split(['-', '+']).next().unwrap_or("").split('.').map(|s| s.parse::<u32>());
    matches!((parts.next(),parts.next(),parts.next()),(Some(Ok(a)),Some(Ok(b)),Some(Ok(c))) if (a,b,c)>=(1,5,22))
}

fn windows(data: &str) -> Result<Value, String> {
    let parsed: Value = serde_json::from_str(data).map_err(|_| FAILED)?;
    if parsed["status"] != "SUCCESS" || parsed["command"]["name"] != "usage" {
        return Err(FAILED.into());
    }
    let mut windows = Vec::new();
    for group in parsed["command"]["data"]["groups"].as_array().ok_or(FAILED)? {
        for bucket in group["buckets"].as_array().into_iter().flatten() {
            let Some(remaining) = bucket["remaining_fraction"].as_f64() else { continue };
            let Some(id) = bucket["id"].as_str() else { continue };
            // Only send known family labels and numeric values to the window.
            let family = if id.starts_with("gemini-") || group["name"] == "Gemini models" {
                "Gemini"
            } else if id.starts_with("3p-") || group["name"] == "Claude and GPT models" {
                "Claude and GPT"
            } else {
                "Antigravity"
            };
            let kind = match bucket["window"].as_str() {
                Some("5h") => "5h",
                Some("weekly") => "weekly",
                _ => "other",
            };
            let reset = bucket["reset_time"]
                .as_str()
                .filter(|s| s.len() <= 40 && s.contains('T') && !s.starts_with("1970-01-01T00:00:00") && s.bytes().all(|c| c.is_ascii_digit() || matches!(c, b'-' | b':' | b'T' | b'Z' | b'.' | b'+')));
            windows.push(json!({"family":family,"kind":kind,"used":((1.0-remaining)*100.0).clamp(0.0,100.0),"reset":reset}));
            if windows.len() > 64 {
                return Err(FAILED.into());
            }
        }
    }
    if windows.is_empty() {
        return Err(FAILED.into());
    }
    Ok(Value::Array(windows))
}

fn prepare(store: &Store, account: &str) -> Result<(PathBuf, PathBuf), String> {
    if config::read(store).disabled.iter().any(|id| id == ID) {
        return Err("Enable Antigravity first.".into());
    }
    let root = directory(store, account)?.join("antigravity-acp");
    if !matches!(profile(store, account)?.method.as_str(), PERSONAL | ENTERPRISE) {
        return Err(SIGN_IN.into());
    }
    let mut command = vec!["agy".into(), "acp".into()];
    antigravity::resolve(store, &mut command);
    let exe = catalog::locate(&command[0]).filter(|path| path.is_absolute()).ok_or(UPDATE)?;
    Ok((exe, root))
}

fn read(exe: &Path, root: &Path) -> Result<Value, String> {
    if !root.symlink_metadata().is_ok_and(|info| info.is_dir()) {
        return Err(SIGN_IN.into());
    }
    let temp = tempfile::Builder::new().prefix("ade-agy-usage-").tempdir().map_err(|_| FAILED)?;
    let home = temp.path();
    let version = probe::profile_output(exe, &["--version"], home, Duration::from_secs(5)).map_err(|_| UPDATE)?;
    if !supports_usage(&version) {
        return Err(UPDATE.into());
    }
    let config = home.join(".gemini");
    std::fs::create_dir(&config).map_err(|_| FAILED)?;
    let alias = config.join("antigravity-cli");
    #[cfg(unix)]
    std::os::unix::fs::symlink(root, &alias).map_err(|_| FAILED)?;
    #[cfg(windows)]
    std::os::windows::fs::symlink_dir(root, &alias).map_err(|_| "Enable Developer Mode to isolate the Antigravity limits check.")?;
    let log = home.join("usage.log");
    let data = probe::profile_output(exe, &["--log-file", log.to_str().ok_or(FAILED)?, "usage", "--json"], home, Duration::from_secs(30)).map_err(|_| FAILED)?;
    windows(&data)
}

pub async fn provider_antigravity_usage(store: State<'_, Mutex<Store>>, account: String, confirmed: bool) -> Result<Value, String> {
    if !confirmed {
        return Err("Request limits for this account first.".into());
    }
    let (exe, root) = prepare(&store.lock().unwrap(), &account)?;
    crate::shell::task::spawn_blocking(move || read(&exe, &root)).await.map_err(|_| FAILED)?
}

/// The limits of the account Antigravity's models run on first; the caller has the user's word to ask for them.
pub async fn default_usage(store: State<'_, Mutex<Store>>) -> Result<Value, String> {
    let account = store.lock().unwrap().settings(None).agents.get(super::NAME).map(|agent| agent.account.clone()).unwrap_or_default();
    provider_antigravity_usage(store, account, true).await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn agy_usage_is_versioned_and_does_not_forward_untrusted_output() {
        assert!(!supports_usage("agy 1.5.21"));
        assert!(!supports_usage("unknown"));
        assert!(supports_usage("agy 1.5.22"));
        assert!(supports_usage("agy 1.6.1"));
        assert!(windows(r#"{"status":"FAILED"}"#).is_err());
        let parsed=windows(r#"{"status":"SUCCESS","command":{"name":"usage","data":{"groups":[{"name":"hidden","buckets":[{"id":"gemini-1","window":"5h","remaining_fraction":0.75,"reset_time":"1970-01-01T00:00:00Z"},{"id":"3p-1","window":"weekly","remaining_fraction":-1,"reset_time":"hidden"},{"id":"bad"}]}]}}}"#).unwrap();
        assert_eq!(parsed, json!([{"family":"Gemini","kind":"5h","used":25.0,"reset":null},{"family":"Claude and GPT","kind":"weekly","used":100.0,"reset":null}]));
    }
}
