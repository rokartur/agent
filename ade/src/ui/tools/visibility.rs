//! Which skills the composer suggests (`skill-visibility.ts`). Display preferences only: the CLI's `disabled_skills`
//! decides what the agent can load. A folder of another computer is an opaque string, never a path of this one.

use ade_host::window::SessionInfo;
use gpui_kit::App;
use serde_json::{Value, json};

use crate::storage;

/// Where the hidden names of a host and of a folder on it are kept.
#[derive(Clone, Debug, PartialEq)]
pub struct Keys {
    pub environment: String,
    pub project: Option<String>,
}

pub const PREFIX: &str = "agent.skills.hidden.v1:";

pub fn keys(scope: Option<&SessionInfo>) -> Keys {
    let host = scope.and_then(|scope| scope.remote_host.as_deref()).filter(|host| !host.is_empty());
    let folder = scope.and_then(|scope| if host.is_some() { scope.remote_cwd.as_deref() } else { Some(scope.project.as_str()) }).filter(|folder| !folder.is_empty());
    let key = |folder: Option<&str>| format!("{PREFIX}{}", json!([host, folder]));
    Keys { environment: key(None), project: folder.map(|folder| key(Some(folder))) }
}

/// The names in what is kept; anything damaged hides nothing.
fn names(text: &str) -> Vec<String> {
    let kept = serde_json::from_str::<Vec<Value>>(text).unwrap_or_default();
    kept.into_iter().filter_map(|name| name.as_str().filter(|name| !name.is_empty()).map(str::to_string)).collect()
}

/// The names hidden under one of [`keys`].
pub fn hidden(key: &str, cx: &App) -> Vec<String> {
    storage::get(key, cx).map(|text| names(&text)).unwrap_or_default()
}

pub fn set_hidden(key: &str, name: &str, hide: bool, cx: &mut App) {
    let mut names = hidden(key, cx);
    names.retain(|known| known != name);
    if hide {
        names.push(name.into());
    }
    if names.is_empty() { storage::remove(key, cx) } else { storage::save(key, &names, cx) }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    fn session(id: &str, host: Option<&str>, folder: Option<&str>) -> SessionInfo {
        SessionInfo {
            id: id.into(),
            title: String::new(),
            project: "/a\"b".into(),
            cwd: String::new(),
            remote_cwd: folder.map(Into::into),
            remote_host: host.map(Into::into),
            transfer: None,
            side_parent: None,
            private: None,
            folder: String::new(),
            branch: None,
            pull_requests: None,
            pristine: false,
            command: Vec::new(),
        }
    }

    #[test]
    fn two_hosts_with_the_same_path_share_no_scope_while_local_threads_share_the_project() {
        let local = session("one", None, None);
        assert_eq!(keys(Some(&local)), keys(Some(&session("two", None, None))));
        let folder = Some("/a\"b");
        let all: HashSet<String> = [local.clone(), session("one", Some("studio"), folder), session("one", Some("laptop"), folder)]
            .iter()
            .flat_map(|scope| {
                let keys = keys(Some(scope));
                [keys.environment, keys.project.unwrap()]
            })
            .collect();
        assert_eq!(all.len(), 6);
        let (here, next) = (keys(Some(&session("one", Some("studio"), folder))), keys(Some(&session("one", Some("studio"), Some("/other")))));
        assert_eq!(here.environment, next.environment);
        assert_ne!(here.project, next.project);
        assert_eq!(keys(Some(&session("one", Some("studio"), None))).project, None);
        assert_eq!(keys(None).environment, keys(Some(&local)).environment);
        assert_eq!(keys(Some(&local)).project.unwrap(), r#"agent.skills.hidden.v1:[null,"/a\"b"]"#);
    }

    #[test]
    fn a_damaged_preference_hides_no_other_suggestion() {
        assert!(names("not json").is_empty() && names("{}").is_empty());
        assert_eq!(names(r#"[false, "orchard", "", 4, null]"#), ["orchard"]);
    }
}
