//! Issue links for a trusted local ACP session. Keep the title and repository
//! observed at link time so listing links needs no network and survives a rename.
use ade_core::store::{SessionMeta, Store};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager};

use super::{Blocked, ForgeKind, ForgeScope, Provider, forgejo, place, pr};

const KEY: &str = "agent_issue_links";

pub(super) fn saved(meta: &SessionMeta, n: u64) -> Option<&Value> {
    meta.extra.get(KEY)?.get(n.to_string())
}

pub(super) fn matches_remote(entry: &Value, repo: &str) -> bool {
    repo.split_once('/').is_some_and(|(host, scope)| entry["host"] == host && entry["scope"] == scope)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Target {
    thread_id: Option<String>,
    project_id: Option<String>,
    key: Option<String>,
    url: Option<String>,
}

pub(super) fn forget(meta: &mut SessionMeta, number: u64) {
    if let Some(map) = meta.extra.get_mut(KEY).and_then(Value::as_object_mut) {
        // Store::save_session restores absent extension keys. An empty map
        // explicitly forgets the last agent link, including its cached title.
        map.remove(&number.to_string());
    }
}

fn number(target: &Target, prefix: &str) -> Result<u64, String> {
    let parse = |s: &str| s.bytes().all(|c| c.is_ascii_digit()).then(|| s.parse::<u64>().ok()).flatten().filter(|n| *n > 0).ok_or("Use a positive issue number.");
    let key = target.key.as_deref().map(|k| parse(k.trim())).transpose()?;
    if let Some(url) = &target.url {
        let lower = url.trim().trim_end_matches('/').to_ascii_lowercase();
        let n = parse(lower.strip_prefix(prefix).ok_or("Use an issue from this session's repository.")?)?;
        if key.is_some_and(|k| k != n) {
            return Err("The URL and issue key disagree.".into());
        }
        return Ok(n);
    }
    key.ok_or_else(|| "Use an issue URL or key.".into())
}

pub(crate) fn call(app: &AppHandle, meta: &SessionMeta, input: Value, linking: Option<bool>) -> Result<Value, String> {
    let target: Target = serde_json::from_value(input).map_err(|_| "Invalid issue target.")?;
    if target.thread_id.as_deref().is_some_and(|id| id != meta.id) || target.project_id.as_deref().is_some_and(|id| id != meta.project()) {
        return Err("Use this thread and its own project.".into());
    }
    let store = app.state::<Mutex<Store>>();
    let location = place(&store, &ForgeScope::Session(meta.id.clone()))?;
    if location.dir != std::path::Path::new(&meta.cwd) {
        return Err("The session moved to a different folder.".into());
    }
    let reach = location.reach().map_err(Blocked::message)?;
    let (host, scope) = reach.repo.split_once('/').ok_or("This project has no remote.")?;
    let route = match reach.provider {
        Provider::Github | Provider::Forgejo => "issues",
        Provider::Gitlab => "-/issues",
        _ => return Err("This tracker does not support issue links.".into()),
    };
    let prefix = format!("https://{}/{route}/", reach.repo);
    let identity = |n: u64| json!({"projectId":meta.project(),"host":host,"scope":scope,"tracker":reach.provider.id(),"key":n.to_string(),"url":format!("{prefix}{n}")});
    let Some(linking) = linking else {
        if target.key.is_some() || target.url.is_some() || target.project_id.is_some() {
            return Err("Only threadId is accepted.".into());
        }
        let issues: Vec<_> = meta
            .links
            .iter()
            .filter(|(kind, _)| kind == "issue")
            .map(|(_, n)| {
                saved(meta, *n).cloned().unwrap_or_else(|| {
                    let mut row = identity(*n);
                    row["source"] = json!("manual");
                    row["displayKey"] = json!(format!("#{n}"));
                    row["title"] = json!("");
                    row
                })
            })
            .collect();
        return Ok(json!({"issues":issues}));
    };
    let n = number(&target, &prefix)?;
    let key = ("issue".to_owned(), n);
    let mut result = identity(n);
    let title = if linking && !meta.links.contains(&key) {
        let item = if reach.provider == Provider::Forgejo {
            forgejo::item(&reach, &location.dir, ForgeKind::Issues, n)?
        } else {
            pr::list_one(&reach.cli, &location.dir, reach.provider, ForgeKind::Issues, n)?
        };
        if item["number"] != n || !item["url"].as_str().is_some_and(|url| url.trim_end_matches('/').eq_ignore_ascii_case(&format!("{prefix}{n}"))) {
            return Err("The tracker did not return the requested issue.".into());
        }
        Some(item["title"].as_str().unwrap_or_default().to_owned())
    } else {
        None
    };
    let mut store = store.lock().unwrap();
    let mut current = store.session(&meta.id).ok_or("The session closed.")?;
    if current.cwd != meta.cwd || current.project() != meta.project() || !crate::ipc::pull_requests::eligible(&current) {
        return Err("This session can no longer change issue links.".into());
    }
    let was = current.links.contains(&key);
    if let Some(saved) = saved(&current, n)
        && saved["url"] != result["url"]
    {
        return Err("This issue link belongs to a different remote.".into());
    }
    if linking && !was {
        let mut row = result.clone();
        row["title"] = json!(title.ok_or("Issue links changed. Try again.")?);
        row["displayKey"] = json!(format!("#{n}"));
        row["source"] = json!("agent");
        current.extra.entry(KEY).or_insert_with(|| json!({})).as_object_mut().ok_or("Unknown link format.")?.insert(n.to_string(), row);
        current.links.push(key);
        store.save_session(current)?;
    } else if !linking && was {
        current.links.retain(|entry| entry != &key);
        forget(&mut current, n);
        store.save_session(current)?;
    }
    drop(store);
    if linking != was {
        let _ = app.emit("forge-links-changed", &meta.id);
    }
    result[if linking { "alreadyLinked" } else { "wasLinked" }] = json!(was);
    Ok(result)
}
