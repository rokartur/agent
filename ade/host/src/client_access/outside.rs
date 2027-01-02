//! What an outside app, and this computer's own command line, may ask of the app beyond what a paired device may
//! (`api::OUTSIDE`): the projects themselves, their worktrees, Agent's defaults, forks. Each method ends in the command
//! the app's own window calls for the same thing. `api::call` has checked the client's scope, its level and the
//! session it names before one gets here.

use ade_core::store::Store;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::external_mcp::mcp_servers;

use super::backend::{AGENT_LIMIT, App, Failure, LIMIT, Reply, is_private, private_ids, read, shared_projects, wait};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AddProject {
    path: String,
    #[serde(default)]
    create: bool,
    title: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateProject {
    title: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetProject {
    path: String,
    title: Option<String>,
    pinned: Option<bool>,
    hidden: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RemoveProject {
    path: String,
    #[serde(default)]
    force: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CloneProject {
    remote_url: String,
    destination: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OfProject {
    project: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Preferences {
    default_thread_env_mode: Option<String>,
    new_worktrees_start_from_origin: Option<bool>,
    background_activity: Option<String>,
    writing_style: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fork {
    id: String,
    turns: Option<u32>,
    title: Option<String>,
    /// The level of the app that asked: the fork gets it as a limit, as a session it starts does.
    #[serde(default)]
    max_mode: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Grouped {
    id: String,
    /// None takes the thread out of its group.
    group: Option<crate::sidebar::groups::Pick>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OfSession {
    id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ForceStop {
    id: String,
    /// The turn to stop. Without it the answer only names the one that runs.
    turn: Option<String>,
}

const TITLE_MAX: usize = 200;

/// The folder name a title gives, as the window's own palette makes one: lower-case letters and digits in words
/// joined by single hyphens.
fn slug(title: &str) -> String {
    let words: Vec<String> = title.split(|c: char| !c.is_ascii_alphanumeric()).filter(|word| !word.is_empty()).map(str::to_ascii_lowercase).collect();
    let mut name = words.join("-");
    name.truncate(80);
    let name = name.trim_end_matches('-');
    if name.is_empty() { "project".into() } else { name.into() }
}

/// The sessions of project `path` a client may see.
fn threads_of(store: &Store, path: &str) -> usize {
    store.sessions().iter().filter(|meta| meta.project() == path && !is_private(store, &meta.id)).count()
}

/// Checks that `path` is a project a client may name and change.
fn known(store: &Store, path: &str) -> Result<(), Failure> {
    if shared_projects(store).iter().any(|(_, shared)| shared == path) {
        return Ok(());
    }
    Err(Failure::Missing("That project is not in Agent's list on this computer. Nothing was changed.".into()))
}

/// Whether a project may be taken off the list as asked.
fn removable(store: &Store, asked: &RemoveProject) -> Result<(), Failure> {
    known(store, &asked.path)?;
    match threads_of(store, &asked.path) {
        threads if threads > 0 && !asked.force => {
            Err(Failure::Refused(format!("The project is not empty: it has {threads} thread(s). Say force to remove it from the list; its folder and its threads stay.")))
        }
        _ => Ok(()),
    }
}

fn preferences(app: &crate::shell::AppHandle) -> Result<Value, String> {
    let writing = crate::forge::forge_settings(app.state())?.writing_style;
    let layers = app.state::<std::sync::Mutex<Store>>().lock().unwrap().layers("");
    let key = |key: &str| [&layers.policy, &layers.user, &layers.defaults].into_iter().find_map(|layer| layer.get(key).filter(|value| !value.is_null()).cloned());
    Ok(json!({
        "default_thread_env_mode": key("defaultThreadEnvMode").unwrap_or_else(|| json!("local")),
        "new_worktrees_start_from_origin": key("newWorktreesStartFromOrigin").unwrap_or(json!(true)),
        "background_activity": key("background_activity").map_or_else(|| json!("balanced"), |value| value["profile"].clone()),
        "writing_style": writing,
    }))
}

/// The value a preference takes, or which ones it would.
fn one_of<'a>(value: &'a str, name: &str, known: &[&str]) -> Result<&'a str, Failure> {
    if known.contains(&value) { Ok(value) } else { Err(Failure::Params(format!("{name} is one of: {}.", known.join(", ")))) }
}

fn set_preferences(app: &crate::shell::AppHandle, asked: Preferences) -> Result<(), Failure> {
    let store = app.state::<std::sync::Mutex<Store>>();
    // Every value is read before the first is written.
    let mode = asked.default_thread_env_mode.as_deref().map(|mode| one_of(mode, "default_thread_env_mode", &["local", "worktree"])).transpose()?;
    let profile = asked.background_activity.as_deref().map(|name| one_of(name, "background_activity", &["balanced", "performance", "battery-saver"])).transpose()?;
    let style = asked.writing_style.as_deref().map(|name| one_of(name, "writing_style", &["repo_conventions", "conventional_commits"])).transpose()?;
    let save = |key: &str, value: Value| store.lock().unwrap().set_key(None, &[key], Some(value)).map_err(Failure::Refused);
    if let Some(mode) = mode {
        save("defaultThreadEnvMode", json!(mode))?;
    }
    if let Some(on) = asked.new_worktrees_start_from_origin {
        save("newWorktreesStartFromOrigin", json!(on))?;
    }
    if let Some(profile) = profile {
        let profile = serde_json::from_value(json!(profile)).map_err(|error| Failure::Params(error.to_string()))?;
        crate::background::background_set_profile(app.clone(), profile).map_err(Failure::Refused)?;
    }
    if let Some(style) = style {
        let mut settings = crate::forge::forge_settings(app.state()).map_err(Failure::Refused)?;
        settings.writing_style = serde_json::from_value(json!(style)).map_err(|error| Failure::Params(error.to_string()))?;
        crate::forge::forge_settings_save(app.state(), settings).map_err(Failure::Refused)?;
    }
    Ok(())
}

impl App {
    pub(super) fn outside(&self, method: &str, params: Value) -> Result<Reply, Failure> {
        let answered = self.outside_call(method, params);
        if answered.is_ok() && matches!(method, "add_project" | "create_project" | "set_project" | "remove_project" | "project_clone_start") {
            // The app's window did not ask for this one, so nothing else tells it to look again.
            let _ = self.app.emit(super::PROJECTS_CHANGED, ());
        }
        answered
    }

    fn outside_call(&self, method: &str, params: Value) -> Result<Reply, Failure> {
        let app = self.app.clone();
        let store = self.app.state::<std::sync::Mutex<Store>>();
        let answered = |value: Value| Ok(Reply::Json(value));
        match method {
            "add_project" => {
                let AddProject { path, create, title } = read(params)?;
                let added = wait(LIMIT, async move { crate::project_sources::project_add_folder(app, path, None, create).await }).map_err(Failure::Refused)?;
                if added.existed {
                    return Err(Failure::Refused(format!("{} is already a project.", added.path)));
                }
                if let Some(title) = title {
                    ade_core::projects::save(&mut store.lock().unwrap(), &added.path, None, &super::model::plain(&title, TITLE_MAX)).map_err(Failure::Refused)?;
                }
                answered(json!({"path": added.path, "created": added.created}))
            }
            "create_project" => {
                let CreateProject { title } = read(params)?;
                let title = super::model::plain(&title, TITLE_MAX);
                let folder = slug(&title);
                let made = wait(LIMIT, async move { crate::project_sources::project_create_new(app, title, folder, None).await }).map_err(Failure::Refused)?;
                answered(json!({"path": made.path, "commit_error": made.commit_error}))
            }
            "set_project" => {
                let SetProject { path, title, pinned, hidden } = read(params)?;
                known(&store.lock().unwrap(), &path)?;
                if let Some(title) = title {
                    ade_core::projects::save(&mut store.lock().unwrap(), &path, None, &super::model::plain(&title, TITLE_MAX)).map_err(Failure::Refused)?;
                }
                if pinned.is_some() || hidden.is_some() {
                    wait(LIMIT, async move { crate::sidebar::set_project(app.state(), path, hidden, pinned).await }).map_err(Failure::Refused)?;
                }
                answered(Value::Null)
            }
            "remove_project" => {
                let asked: RemoveProject = read(params)?;
                let mut store = store.lock().unwrap();
                removable(&store, &asked)?;
                ade_core::projects::set_archived(&mut store, &asked.path, true).map_err(Failure::Refused)?;
                answered(Value::Null)
            }
            "project_clone_start" => {
                let CloneProject { remote_url, destination } = read(params)?;
                let started = wait(LIMIT, async move { crate::project_sources::project_clone_start(app, remote_url, destination, None, None).await }).map_err(Failure::Refused)?;
                answered(json!(started))
            }
            "project_clones" => {
                let clones = wait(LIMIT, crate::project_sources::project_clones(app)).map_err(Failure::Refused)?;
                answered(json!(clones))
            }
            "worktrees" => {
                let OfProject { project } = read(params)?;
                known(&store.lock().unwrap(), &project)?;
                let options = wait(LIMIT, crate::worktrees::worktree_options(app, project)).map_err(Failure::Refused)?;
                answered(
                    json!({"repository": options.repo, "unavailable": options.blocked, "start_from": options.start_from, "default_mode": options.default_mode, "refs": options.refs, "worktrees": options.existing}),
                )
            }
            "preferences_read" => answered(preferences(&self.app).map_err(Failure::Refused)?),
            "preferences_set" => {
                set_preferences(&self.app, read(params)?)?;
                answered(preferences(&self.app).map_err(Failure::Refused)?)
            }
            "fork_session" => {
                let Fork { id, turns, title, max_mode } = read(params)?;
                let request = crate::branches::ForkArguments { source: id, id: crate::ipc::new_id(), turns: turns.unwrap_or(u32::MAX), expected: None, summary: false, quote: None, consent: None };
                let fork = wait(AGENT_LIMIT, crate::branches::branch_fork(app, request)).map_err(Failure::Refused)?;
                let mut store = store.lock().unwrap();
                let title = title.map(|title| super::model::plain(&title, TITLE_MAX)).filter(|title| !title.is_empty());
                if let Some(mut meta) = store.session(&fork.id).filter(|_| title.is_some() || !max_mode.is_empty()) {
                    meta.max_mode = ade_core::policy::tighter(&meta.max_mode, &max_mode);
                    if let Some(title) = &title {
                        meta.title.clone_from(title);
                    }
                    store.save_session(meta).map_err(Failure::Refused)?;
                }
                answered(json!({"id": fork.id, "title": title.unwrap_or(fork.title), "worktree": fork.worktree, "turns": fork.turns, "note": fork.note}))
            }
            "thread_groups" => {
                let store = store.lock().unwrap();
                let hidden = private_ids(&store);
                answered(crate::sidebar::groups::listed(&store, |id| !hidden.contains(id)))
            }
            "group_session" => {
                let Grouped { id, group } = read(params)?;
                let group = crate::sidebar::groups::assign(&mut store.lock().unwrap(), &id, group).map_err(Failure::Refused)?;
                crate::sidebar::listed(&app);
                answered(json!({"group": group}))
            }
            "tasks" => answered(self.tasks(read(params)?)?),
            "task_save" => answered(self.save_task(read(params)?)?),
            "task_delete" => answered(self.delete_task(&read(params)?)?),
            "task_run" => answered(self.run_task(&read(params)?)?),
            "mcp_servers_read" => {
                let asked: mcp_servers::Read = read(params)?;
                asked.project_id.as_deref().map_or(Ok(()), |path| known(&store.lock().unwrap(), path))?;
                answered(mcp_servers::read(&asked).map_err(Failure::Refused)?)
            }
            "mcp_server_update" => {
                let asked: mcp_servers::Update = read(params)?;
                asked.project_id.as_deref().map_or(Ok(()), |path| known(&store.lock().unwrap(), path))?;
                answered(mcp_servers::update(&app, asked).map_err(Failure::Refused)?)
            }
            "session_relations" => {
                let OfSession { id } = read(params)?;
                let mut relations = crate::branches::branch_relations(app.state(), app.state(), id).map_err(Failure::Refused)?;
                let hidden = private_ids(&store.lock().unwrap());
                relations.context = relations.context.filter(|from| !hidden.contains(&from.id));
                let mut value = json!(relations);
                super::backend::scrub(&mut value, &hidden);
                answered(value)
            }
            "force_stop" => {
                let ForceStop { id, turn } = read(params)?;
                answered(json!({"turn": crate::ipc::force_stop_turn(app.clone(), app.state(), id, turn).map_err(Failure::Refused)?}))
            }
            _ => Err(Failure::Refused(format!("{method} is not a method of this computer."))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ade_core::store::SessionMeta;

    #[test]
    fn a_project_with_threads_is_removed_only_when_said_so_and_one_nobody_may_see_is_not_there() {
        let root = tempfile::tempdir().unwrap();
        let folder = |name: &str| {
            let path = root.path().join(name);
            std::fs::create_dir_all(&path).unwrap();
            path.to_string_lossy().into_owned()
        };
        let (used, empty, private) = (folder("used"), folder("empty"), folder("private"));
        let mut store = Store::open(&root.path().join("store")).unwrap();
        for path in [&used, &empty] {
            ade_core::projects::add(&mut store, path).unwrap();
        }
        store.save_session(SessionMeta { id: "s1".into(), cwd: used.clone(), ..SessionMeta::default() }).unwrap();
        store.save_session(SessionMeta { id: "s2".into(), cwd: private.clone(), private: true, ..SessionMeta::default() }).unwrap();
        let ask = |store: &Store, path: &str, force: bool| removable(store, &RemoveProject { path: path.into(), force });
        assert!(ask(&store, &empty, false).is_ok());
        assert!(matches!(ask(&store, &used, false), Err(Failure::Refused(said)) if said.contains("1 thread") && said.contains("force")));
        assert!(ask(&store, &used, true).is_ok());
        for missing in [private.as_str(), "/", ""] {
            assert!(matches!(ask(&store, missing, true), Err(Failure::Missing(_))), "{missing}");
        }
        // Once removed it is no longer a project a new session may start in, and its session is still there.
        ade_core::projects::set_archived(&mut store, &used, true).unwrap();
        assert!(super::super::backend::known_folder(&store, &used).is_err());
        assert!(store.session("s1").is_some() && std::path::Path::new(&used).is_dir());
    }
}
