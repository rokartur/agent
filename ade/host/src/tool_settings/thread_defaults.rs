//! What a project's new Agent threads start with in place of this device's default: the model, its thinking and the
//! permission mode. Kept only in the project's own record in ADE's store, never read from the repository's agent.json:
//! a cloned repository must not be able to loosen permissions.
use super::{home, managed, routing};
use ade_core::event::mode_within;
use ade_core::store::{SessionMeta, Store};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Mutex;

const KEY: &str = "newThreads";

/// The values one project sets; an empty one inherits this device's.
#[derive(Debug, PartialEq, Serialize, specta::Type)]
pub struct ProjectThreadDefaults {
    project: String,
    model: String,
    thinking: String,
    permission_mode: String,
    /// The thinking levels of the project's model; empty when it sets none.
    efforts: Vec<String>,
}

#[derive(Deserialize, specta::Type)]
pub struct ProjectThreadDefault {
    project: String,
    /// `model`, `thinking` or `permission_mode`.
    key: String,
    /// None goes back to this device's default.
    value: Option<String>,
}

fn text(settings: &Value, key: &str) -> String {
    settings[KEY][key].as_str().filter(|value| valid(key, value)).unwrap_or_default().to_owned()
}

fn valid(key: &str, value: &str) -> bool {
    match key {
        // It becomes an argument of `agent serve`, which reads `--` as an option.
        "model" => !value.is_empty() && !value.starts_with('-') && value.trim() == value && routing::visible(value),
        "thinking" => routing::EFFORTS.contains(&value),
        "permission_mode" => routing::MODES.contains(&value),
        _ => false,
    }
}

fn save(store: &mut Store, change: &ProjectThreadDefault) -> Result<(), String> {
    if !matches!(change.key.as_str(), "model" | "thinking" | "permission_mode") || change.value.as_deref().is_some_and(|value| !valid(&change.key, value)) {
        return Err("This default is unavailable. Reopen settings.".into());
    }
    if managed(store) {
        return Err(store.policy.manages("provider settings"));
    }
    if !ade_core::projects::named(store).iter().any(|(_, path)| *path == change.project) {
        return Err("Project no longer exists.".into());
    }
    store.set_key(Some(&change.project), &[KEY, &change.key], change.value.clone().map(Value::String))
}

fn own(store: &Store) -> Vec<ProjectThreadDefaults> {
    let read = |project: ade_core::store::Project| ProjectThreadDefaults {
        model: text(&project.settings, "model"),
        thinking: text(&project.settings, "thinking"),
        permission_mode: text(&project.settings, "permission_mode"),
        efforts: Vec::new(),
        project: project.path,
    };
    store.projects().into_iter().map(read).filter(|own| ![&own.model, &own.thinking, &own.permission_mode].iter().all(|value| value.is_empty())).collect()
}

/// The projects that set a default of their own, after `change`.
#[tauri::command]
pub async fn project_thread_defaults(store: crate::shell::State<'_, Mutex<Store>>, change: Option<ProjectThreadDefault>) -> Result<Vec<ProjectThreadDefaults>, String> {
    let mut list = {
        let mut store = store.lock().unwrap();
        if let Some(change) = change {
            save(&mut store, &change)?;
        }
        own(&store)
    };
    super::blocking("Project defaults", move || {
        let home = home()?;
        for own in list.iter_mut().filter(|own| !own.model.is_empty()) {
            own.efforts = routing::efforts(&home, &own.model);
        }
        Ok(list)
    })
    .await
}

/// The options of `agent serve` for a new thread of the user's own in a project with defaults. A mode over the
/// session's or the policy's limit is left out, so the thread starts in this device's mode as any other.
pub(crate) fn serve_options(store: &Store, meta: &SessionMeta) -> Vec<String> {
    if !meta.agent_session.is_empty() || !meta.parent.is_empty() || meta.remote_host().is_some() || managed(store) {
        return Vec::new();
    }
    let settings = store.layers(meta.project()).project;
    let mut options = Vec::new();
    for (key, flag) in [("model", "--model"), ("thinking", "--thinking")] {
        let value = text(&settings, key);
        if !value.is_empty() {
            options.extend([flag.to_owned(), value]);
        }
    }
    let limit = ade_core::policy::tighter(&meta.max_mode, &store.policy.max_mode);
    let mode = text(&settings, "permission_mode").replace(' ', "-");
    if !mode.is_empty() && (limit.is_empty() || mode_within(&mode, &limit)) {
        options.push(format!("--{mode}"));
    }
    options
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_new_thread_starts_with_its_projects_defaults_and_never_with_the_repositorys() {
        let dir = tempfile::tempdir().unwrap();
        let repository = dir.path().join("repository");
        std::fs::create_dir(&repository).unwrap();
        std::fs::write(repository.join("agent.json"), json!({KEY: {"permission_mode": "full access"}}).to_string()).unwrap();
        let project = repository.to_string_lossy().into_owned();
        let mut store = Store::open(&dir.path().join("store")).unwrap();
        ade_core::projects::add(&mut store, &project).unwrap();
        let fresh = SessionMeta { id: "a".into(), cwd: project.clone(), command: vec!["agent".into(), "serve".into()], ..SessionMeta::default() };
        assert_eq!(serve_options(&store, &fresh), Vec::<String>::new());

        let mut set = |key: &str, value: Option<&str>| save(&mut store, &ProjectThreadDefault { project: project.clone(), key: key.into(), value: value.map(str::to_owned) });
        set("model", Some("gpt-6-luna")).unwrap();
        set("thinking", Some("low")).unwrap();
        set("permission_mode", Some("full access")).unwrap();
        assert!(set("model", Some("--full-access")).is_err());
        assert!(set("permission_mode", Some("anything")).is_err());
        assert_eq!(serve_options(&store, &fresh), ["--model", "gpt-6-luna", "--thinking", "low", "--full-access"]);

        let limited = SessionMeta { max_mode: "ask".into(), ..fresh.clone() };
        assert_eq!(serve_options(&store, &limited), ["--model", "gpt-6-luna", "--thinking", "low"]);
        let resumed = SessionMeta { agent_session: "s".into(), ..fresh };
        assert_eq!(serve_options(&store, &resumed), Vec::<String>::new());

        for key in ["model", "thinking", "permission_mode"] {
            save(&mut store, &ProjectThreadDefault { project: project.clone(), key: key.into(), value: None }).unwrap();
        }
        assert_eq!(own(&store), []);
    }
}
