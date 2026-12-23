//! Issue links for a trusted local ACP session. Keep the title and repository
//! observed at link time so listing links needs no network and survives a rename.
use ade_core::store::{SessionMeta, Store};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager};

use super::{Blocked, ForgeKind, ForgeScope, Provider, Reach, place};

const KEY: &str = "agent_issue_links";

pub(super) fn saved(meta: &SessionMeta, n: u64) -> Option<&Value> {
    meta.extra.get(KEY)?.get(n.to_string())
}

pub(super) fn matches_remote(entry: &Value, repo: &str) -> bool {
    repo.split_once('/').is_some_and(|(host, scope)| entry["host"] == host && entry["scope"] == scope)
}

/// Where the issues of a folder's repository are, as the agent's tools name them.
pub(super) struct Tracker {
    provider: Provider,
    host: String,
    /// The repository, or the project whose work items its folder shows.
    scope: String,
    /// An issue's page without its number.
    pub prefix: String,
}

impl Tracker {
    pub(super) fn of(reach: &Reach) -> Result<Tracker, String> {
        let (host, scope) = reach.repo.split_once('/').ok_or("This project has no remote.")?;
        let prefix = match reach.provider {
            Provider::Github | Provider::Forgejo => format!("https://{}/issues/", reach.repo),
            Provider::Gitlab => format!("https://{}/-/issues/", reach.repo),
            Provider::AzureDevops => super::azure::Site::of(&reach.repo)?.work_items(),
            provider => return Err(format!("Agent cannot reach issues on {} yet.", provider.label())),
        };
        Ok(Tracker { provider: reach.provider, host: host.into(), scope: scope.into(), prefix })
    }

    pub(super) fn identity(&self, meta: &SessionMeta, n: u64) -> Value {
        json!({"projectId":meta.project(),"host":self.host,"scope":self.scope,"tracker":self.provider.id(),"key":n.to_string(),"url":format!("{}{n}", self.prefix)})
    }
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Target {
    pub thread_id: Option<String>,
    pub project_id: Option<String>,
    pub key: Option<String>,
    pub url: Option<String>,
}

impl Target {
    /// Refuses another thread or project: these tools work on their own.
    pub(super) fn own(&self, meta: &SessionMeta) -> Result<(), String> {
        let other = |given: &Option<String>, own: &str| given.as_deref().is_some_and(|id| id != own);
        if other(&self.thread_id, &meta.id) || other(&self.project_id, meta.project()) { Err("Use this thread and its own project.".into()) } else { Ok(()) }
    }
}

pub(super) fn forget(meta: &mut SessionMeta, number: u64) {
    if let Some(map) = meta.extra.get_mut(KEY).and_then(Value::as_object_mut) {
        // Store::save_session restores absent extension keys. An empty map
        // explicitly forgets the last agent link, including its cached title.
        map.remove(&number.to_string());
    }
}

/// The issue `target` names in the tracker whose pages start with `prefix`.
pub(super) fn number(target: &Target, prefix: &str) -> Result<u64, String> {
    let parse = |s: &str| s.bytes().all(|c| c.is_ascii_digit()).then(|| s.parse::<u64>().ok()).flatten().filter(|n| *n > 0).ok_or("Use a positive issue number.");
    let key = target.key.as_deref().map(|k| parse(k.trim())).transpose()?;
    if let Some(url) = &target.url {
        let lower = url.trim().trim_end_matches('/').to_ascii_lowercase();
        let n = parse(lower.strip_prefix(&prefix.to_ascii_lowercase()).ok_or("Use an issue from this session's repository.")?)?;
        if key.is_some_and(|k| k != n) {
            return Err("The URL and issue key disagree.".into());
        }
        return Ok(n);
    }
    key.ok_or_else(|| "Use an issue URL or key.".into())
}

pub(crate) fn call(app: &AppHandle, meta: &SessionMeta, input: Value, linking: Option<bool>) -> Result<Value, String> {
    let target: Target = serde_json::from_value(input).map_err(|_| "Invalid issue target.")?;
    target.own(meta)?;
    let store = app.state::<Mutex<Store>>();
    let location = place(&store, &ForgeScope::Session(meta.id.clone()))?;
    if location.dir != std::path::Path::new(&meta.cwd) {
        return Err("The session moved to a different folder.".into());
    }
    let reach = location.reach().map_err(Blocked::message)?;
    let tracker = Tracker::of(&reach)?;
    let prefix = &tracker.prefix;
    let identity = |n: u64| tracker.identity(meta, n);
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
    let n = number(&target, prefix)?;
    let key = ("issue".to_owned(), n);
    let mut result = identity(n);
    let title = if linking && !meta.links.contains(&key) {
        let item = reach.one(&location.dir, ForgeKind::Issues, n)?;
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
