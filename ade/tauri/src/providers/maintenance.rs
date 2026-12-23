//! Update only global npm packages that own an enabled provider's active executable.
//! A project cannot opt into automatic updates or supply package names, programs or flags.
use super::{Probes, catalog, probe};
use ade_core::{
    sidebar::Status,
    store::{Store, now_ms},
};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};
use tauri::{AppHandle, Manager};

const PACKAGES: &[(&str, &str, &str)] = &[
    ("codex", "codex", "@openai/codex"),
    ("claudeAgent", "claude-agent-acp", "@agentclientprotocol/claude-agent-acp"),
    ("claude-terminal", "claude", "@anthropic-ai/claude-code"),
    ("gemini", "gemini", "@google/gemini-cli"),
    ("copilot", "copilot", "@github/copilot"),
    ("qwen", "qwen", "@qwen-code/qwen-code"),
    ("auggie", "auggie", "@augmentcode/auggie"),
    ("cline", "cline", "cline"),
];
static JOB: Mutex<()> = Mutex::new(());
const DAY: u64 = 86_400_000;
const BUSY: &str = "A provider update check is already running.";
const OFF: &str = "Provider updates are turned off.";
const UNSUPPORTED: &str = "Only existing global npm installations can be updated here.";

fn locked(store: &Store) -> bool {
    store.locked(&["providers"]) || store.locked(&["agents"]) || store.locked(&["providerMaintenance"])
}
fn values(store: &Store) -> Value {
    let user = store.layers("").user;
    let layer = store.policy.settings.get("providerMaintenance").filter(|p| !p.is_null()).unwrap_or(&user["providerMaintenance"]);
    let checks = layer["checks"] != false;
    json!({"checks":checks,"automatic":checks && !locked(store) && layer["automatic"]==true,"seconds":layer["seconds"].as_u64().unwrap_or(0),"locked":locked(store)})
}
pub(super) fn checks(store: &Store) -> bool {
    values(store)["checks"] == true
}

fn save(store: &mut Store, request: &Value) -> Result<Value, String> {
    if locked(store) {
        return Err(store.policy.manages("provider updates"));
    }
    let enabled = request["checks"].as_bool().ok_or("Choose whether to check for updates.")?;
    let automatic = enabled && request["automatic"] == true;
    if automatic && values(store)["automatic"] != true && request["confirmed"] != true {
        return Err("Confirm automatic global npm updates.".into());
    }
    let seconds = request["seconds"].as_u64().filter(|v| matches!(v, 0 | 60 | 300 | 900 | 3600)).ok_or("Choose a supported interval.")?;
    store.set_key(None, &["providerMaintenance"], Some(json!({"checks":enabled,"automatic":automatic,"seconds":seconds})))?;
    Ok(values(store))
}
fn version(text: &str) -> Option<[u32; 3]> {
    let mut parts = text.split('.');
    let mut out = [0; 3];
    for part in &mut out {
        let n = parts.next()?;
        if !n.bytes().all(|b| b.is_ascii_digit()) || (n.len() > 1 && n.starts_with('0')) {
            return None;
        }
        *part = n.parse().ok()?;
    }
    parts.next().is_none().then_some(out)
}

fn due(now: u64, released: Option<u64>, previous: &Value, latest: &str) -> bool {
    released.is_some_and(|at| now.saturating_sub(at) >= DAY)
        && (previous["version"] != latest || (previous["attempts"] == 1 && previous["at"].as_u64().is_some_and(|at| now.saturating_sub(at) >= DAY)))
}

fn owned(root: &Path, package: &str, cli: &Path) -> Option<String> {
    let dir = root.join(package);
    if ade_core::workspace::canonicalize(&dir).ok()? != dir || !ade_core::workspace::canonicalize(cli).ok()?.starts_with(&dir) {
        return None;
    }
    let manifest: Value = serde_json::from_slice(&std::fs::read(dir.join("package.json")).ok()?).ok()?;
    if manifest["name"] != package {
        return None;
    }
    let v = manifest["version"].as_str()?;
    version(v).map(|_| v.to_owned())
}

fn free(app: &AppHandle, store: &Store) -> bool {
    store.running().is_empty() && !app.state::<crate::ipc::Sessions>().statuses(store.running()).values().any(|status| matches!(status, Status::Working | Status::Starting | Status::NeedsYou))
}
fn allowed(store: &Store, automatic: bool) -> Result<(), String> {
    let prefs = values(store);
    if locked(store) {
        return Err(store.policy.manages("provider updates"));
    }
    if prefs["checks"] != true || (automatic && prefs["automatic"] != true) {
        return Err(OFF.into());
    }
    Ok(())
}
fn execute(app: &AppHandle, request: &Value) -> Result<Value, String> {
    let _job = JOB.try_lock().map_err(|_| BUSY)?;
    let automatic = request["action"] == "auto";
    let manual = request["action"] == "update";
    if manual && request["confirmed"] != true {
        return Err("Confirm the listed global npm updates.".into());
    }
    let state = app.state::<Mutex<Store>>();
    let (cwd, providers) = {
        let store = state.lock().unwrap();
        allowed(&store, automatic)?;
        if automatic && !free(app, &store) {
            return Ok(json!([]));
        }
        (store.root.clone(), catalog::view(&store).providers)
    };
    let Some(npm) = catalog::locate("npm") else {
        return Ok(json!([]));
    };
    let read = |args: &[&str]| probe::npm_output(&npm, args, &cwd, Duration::from_secs(20));
    let mut root: Option<PathBuf> = None;
    let mut rows = Vec::new();
    for &(id, binary, package) in PACKAGES {
        if manual && request["versions"][id].as_str().is_none() {
            continue;
        }
        let Some(cli) = providers.iter().find(|p| p.id == id && p.enabled && p.program == binary).and_then(|_| catalog::locate(binary)) else {
            continue;
        };
        if root.is_none() {
            let directory = PathBuf::from(read(&["root", "--global"])?.trim());
            if !directory.is_absolute() {
                return Err(UNSUPPORTED.into());
            }
            root = Some(ade_core::workspace::canonicalize(&directory).map_err(|_| UNSUPPORTED)?);
        }
        let root = root.as_deref().ok_or(UNSUPPORTED)?;
        let Some(current) = owned(root, package, &cli) else {
            continue;
        };
        let metadata = read(&["view", package, "version", "time", "--json", "--registry=https://registry.npmjs.org/"])
            .and_then(|s| serde_json::from_str::<Value>(&s).map_err(|_| "Invalid npm release metadata.".into()));
        let Ok(release) = metadata else {
            rows.push(json!({"id":id,"package":package,"current":current,"error":"Could not read the npm release."}));
            continue;
        };
        let latest = release["version"].as_str().ok_or("npm did not report a release.")?;
        let Some(next) = version(latest) else {
            continue;
        };
        if Some(next) <= version(&current) {
            continue;
        }
        let released = release["time"][latest].as_str().and_then(crate::usage::rfc3339_ms);
        let mut row = json!({"id":id,"package":package,"current":current,"latest":latest,"published":released});
        if manual || automatic {
            let at = now_ms();
            {
                let mut store = state.lock().unwrap();
                allowed(&store, automatic)?;
                if !free(app, &store) {
                    return Err("Finish running turns and pending approvals before updating.".into());
                }
                if !catalog::view(&store).providers.iter().any(|p| p.id == id && p.enabled && p.program == binary && catalog::locate(binary).as_ref() == Some(&cli))
                    || owned(root, package, &cli).as_deref() != Some(&current)
                {
                    return Err(UNSUPPORTED.into());
                }
                if automatic {
                    let previous = store.layers("").user["providerUpdateAttempts"][id].clone();
                    if !due(at, released, &previous, latest) {
                        continue;
                    }
                    let attempts = if previous["version"] == latest { 2 } else { 1 };
                    store.set_key(None, &["providerUpdateAttempts", id], Some(json!({"attempts":attempts,"at":at,"version":latest})))?;
                } else if request["versions"][id] != latest {
                    return Err("The release changed. Check again before installing.".into());
                }
            }
            let target = format!("{package}@{latest}");
            let result = probe::npm_output(&npm, &["install", "--global", &target, "--no-audit", "--no-fund", "--registry=https://registry.npmjs.org/"], &cwd, Duration::from_secs(240));
            if result.is_ok() && owned(root, package, &cli).as_deref() == Some(latest) {
                row["updated"] = json!(true);
                app.state::<Probes>().statuses.lock().unwrap().retain(|(key, _), _| key != id);
            } else {
                row["error"] = json!("The update could not be verified. Check npm and permissions.");
            }
        }
        rows.push(row);
    }
    if manual && rows.is_empty() {
        return Err("No selected update remains available. Check again.".into());
    }
    Ok(Value::Array(rows))
}

#[tauri::command]
pub async fn provider_maintenance(app: AppHandle, request: Value) -> Result<Value, String> {
    match request["action"].as_str() {
        Some("read") => Ok(values(&app.state::<Mutex<Store>>().lock().unwrap())),
        Some("save") => {
            let saved = save(&mut app.state::<Mutex<Store>>().lock().unwrap(), &request)?;
            app.state::<Probes>().statuses.lock().unwrap().clear();
            Ok(saved)
        }
        Some("check" | "auto" | "update") => tauri::async_runtime::spawn_blocking(move || execute(&app, &request)).await.map_err(|e| e.to_string())?,
        _ => Err("Unknown provider maintenance action.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn maintenance_respects_confirmation_and_schedule() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(dir.path()).unwrap();
        assert_eq!(values(&store)["automatic"], false);
        let mut edit = json!({"checks":true,"automatic":true,"seconds":300});
        assert!(save(&mut store, &edit).is_err());
        edit["confirmed"] = json!(true);
        assert_eq!(save(&mut store, &edit).unwrap()["automatic"], true);
        edit["checks"] = json!(false);
        assert_eq!(save(&mut store, &edit).unwrap()["automatic"], false);
        assert!(!checks(&store));
        assert!(!due(DAY, None, &Value::Null, "2"));
        assert!(!due(DAY, Some(1), &Value::Null, "2"));
        assert!(due(DAY + 1, Some(1), &Value::Null, "2"));
        let previous = json!({"version":"2","attempts":1,"at":DAY+1});
        assert!(!due(2 * DAY, Some(1), &previous, "2"));
        assert!(due(2 * DAY + 1, Some(1), &previous, "2"));
        assert!(!due(4 * DAY, Some(1), &json!({"version":"2","attempts":2,"at":DAY+1}), "2"));
        for invalid in ["", "1.2", "3.4.5-rc.2", "1.02.3", "1.4.5 --force"] {
            assert!(version(invalid).is_none());
        }
    }
}
