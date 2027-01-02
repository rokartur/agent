//! Moving a thread to another project: its id, title and history stay, its next turn runs in the new folder. Files do
//! not move. What an agent keeps per folder is left behind and the thread's own history is handed to it instead.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ade_core::agents::{self, Agent};
use ade_core::store::{SessionMeta, Store};
use ade_core::workspace;
use serde_json::{Value, json};

use super::{Sessions, transfer};
use crate::shell::AppHandle;

const ELSEWHERE: &str = "This thread is open elsewhere, such as in a terminal. Close it there, then move the thread.";

/// Moves the idle thread `id` to the folder `project`, or to none when it is empty.
pub fn run(app: &AppHandle, id: &str, project: &str) -> Result<(), String> {
    let (store, sessions) = (app.state::<Mutex<Store>>(), app.state::<Sessions>());
    let Some(planned) = moved(&store.lock().unwrap(), id, project)? else { return Ok(()) };
    // It can wait 3 s, which the store must not. A prompt may have started a turn meanwhile, so the rules are read again.
    sessions.leave_server(&planned)?;
    let mut store = store.lock().unwrap();
    let Some(moved) = moved(&store, id, project)? else { return Ok(()) };
    sessions.forget(id);
    if !moved.project.is_empty() {
        std::fs::create_dir_all(&moved.cwd).map_err(|error| format!("Cannot create {}: {error}", moved.cwd))?;
    }
    store.save_session(moved)
}

impl Sessions {
    /// Ends the CLI server that still runs `meta`'s session in the old folder: attached to again, it would take the
    /// thread back there.
    fn leave_server(&self, meta: &SessionMeta) -> Result<(), String> {
        if !agents::attaches(&meta.command) || !agents::attach::serving(&meta.command, &meta.agent_session) {
            return Ok(());
        }
        let agent = self.live.lock().unwrap().get(&meta.id).and_then(|live| live.agent.lock().unwrap().clone());
        let Some(Agent::Attach(attach)) = agent.as_deref() else { return Err("Open the thread, then move it.".into()) };
        attach.stop_if_alone(&meta.agent_session).map_err(|_| ELSEWHERE)?;
        let asked = std::time::Instant::now();
        while agents::attach::serving(&meta.command, &meta.agent_session) {
            if asked.elapsed() > std::time::Duration::from_secs(3) {
                return Err("The thread's session server did not end. Try again in a moment.".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        Ok(())
    }
}

/// The record of thread `id` in `project`; None when it is there already.
fn moved(store: &Store, id: &str, project: &str) -> Result<Option<SessionMeta>, String> {
    let mut meta = store.session(id).filter(|meta| !meta.archived).ok_or("Thread is unavailable.")?;
    if meta.side {
        return Err("Side chats cannot change projects.".into());
    }
    if store.is_busy(id) {
        return Err("Finish or stop the thread's current work before moving it.".into());
    }
    if meta.remote_host().is_some() || transfer::stored(&meta).is_some() {
        return Err("This thread runs on another machine. Continue it there instead.".into());
    }
    if meta.extra.get("setup_status").and_then(Value::as_str) == Some("preparing") {
        return Err("Wait for worktree setup to finish.".into());
    }
    // Nothing of a private thread is saved that another agent process could go on from.
    if meta.private && !meta.agent_session.is_empty() {
        return Err("This thread cannot change workspace.".into());
    }
    let scratch = workspace::scratch_root(&store.root);
    if project.trim().is_empty() {
        if Path::new(&meta.project) == scratch {
            return Ok(None);
        }
        workspace::check_scratch(&store.root)?;
        meta.cwd = scratch.join(id).to_string_lossy().into_owned();
        meta.project = scratch.to_string_lossy().into_owned();
    } else {
        let folder = target(store, project)?;
        if workspace::canonicalize(&meta.cwd).is_ok_and(|cwd| workspace::canonicalize(&folder).is_ok_and(|folder| folder == cwd)) {
            return Ok(None);
        }
        meta.cwd = folder;
        meta.project.clear();
    }
    // The CLI, Codex and Copilot resume a session in any folder; the others look for it under the one it was started in.
    if !agents::attaches(&meta.command) && !agents::speaks_codex(&meta.command) && !agents::copilot::speaks(&meta.command) {
        meta.handoff |= !meta.agent_session.is_empty();
        meta.agent_session.clear();
    }
    meta.worktree_setup.clear();
    let wanted_worktree = meta.extra.get("worktree_on_prompt") == Some(&json!(true));
    // An omitted key would keep its saved value.
    for key in ["setup_status", "setup_layout", "worktree_on_prompt"] {
        if let Some(value) = meta.extra.get_mut(key) {
            *value = Value::Null;
        }
    }
    if wanted_worktree && meta.project.is_empty() && workspace::plan::default_mode(Path::new(&meta.cwd), &store.layers(&meta.cwd)) == workspace::plan::Mode::New {
        meta.extra.insert("worktree_on_prompt".into(), json!(true));
    }
    Ok(Some(meta))
}

/// `project` as the sidebar writes it: the path of the saved project that is the same folder, however `project` names
/// it, through a link, with other slashes, or in another case on a disk that ignores it.
fn target(store: &Store, project: &str) -> Result<String, String> {
    let folder: PathBuf = Path::new(project.trim()).components().collect();
    let real = workspace::canonicalize(&folder).ok().filter(|real| folder.is_absolute() && real.is_dir());
    let Some(real) = real else { return Err(format!("{} is not a folder's full path", folder.display())) };
    if !workspace::checkout_available(&folder) {
        return Err(format!("{} is being removed.", folder.display()));
    }
    let projects = store.projects();
    let saved = projects.iter().find(|saved| Path::new(&saved.path) == folder).or_else(|| projects.iter().find(|saved| workspace::canonicalize(&saved.path).is_ok_and(|path| path == real)));
    Ok(saved.map_or_else(|| folder.to_string_lossy().into_owned(), |saved| saved.path.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ade_core::event::{Event, Record};
    use ade_core::store::Project;

    struct Home {
        dir: tempfile::TempDir,
        store: Store,
    }

    impl Home {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            for name in ["old", "new", "tree"] {
                std::fs::create_dir(dir.path().join(name)).unwrap();
            }
            let mut store = Store::open(&dir.path().join("data")).unwrap();
            for name in ["old", "new"] {
                store.save_project(Project { path: dir.path().join(name).to_string_lossy().into_owned(), ..Project::default() }).unwrap();
            }
            Self { dir, store }
        }

        fn path(&self, name: &str) -> String {
            self.dir.path().join(name).to_string_lossy().into_owned()
        }

        fn thread(&mut self, change: impl FnOnce(&mut SessionMeta)) {
            let mut meta =
                SessionMeta { id: "s1".into(), title: "Fix it".into(), cwd: self.path("old"), agent_session: "a1".into(), command: vec!["claude-acp".into()], updated: 1, ..SessionMeta::default() };
            change(&mut meta);
            self.store.save_session(meta).unwrap();
        }

        fn to(&self, project: &str) -> Result<Option<SessionMeta>, String> {
            moved(&self.store, "s1", project)
        }
    }

    #[test]
    fn a_moved_thread_keeps_its_id_title_and_history_and_lands_under_the_project() {
        let mut home = Home::new();
        home.thread(|_| {});
        let said = Record { seq: 1, at: 5, event: Event::User { text: "fix the parser".into(), attachments: Vec::new() } };
        home.store.open_session("s1").unwrap().0.append(std::slice::from_ref(&said)).unwrap();
        let meta = home.to(&home.path("new")).unwrap().unwrap();
        assert_eq!((meta.id.as_str(), meta.title.as_str(), meta.project()), ("s1", "Fix it", home.path("new").as_str()));
        // Its agent finds no session under the new folder: the next prompt hands it the history.
        assert!(meta.handoff && meta.agent_session.is_empty());
        home.store.save_session(meta).unwrap();
        assert_eq!(home.store.open_session("s1").unwrap().1, [said]);
    }

    #[test]
    fn a_moved_thread_leaves_the_setup_of_its_old_folder_behind() {
        let mut home = Home::new();
        home.thread(|meta| {
            for (key, value) in [("setup_status", json!("missing")), ("setup_layout", json!("command")), ("worktree_on_prompt", json!(true))] {
                meta.extra.insert(key.into(), value);
            }
        });
        let meta = home.to(&home.path("new")).unwrap().unwrap();
        home.store.save_session(meta).unwrap();
        let saved = home.store.session("s1").unwrap();
        for key in ["setup_status", "setup_layout", "worktree_on_prompt"] {
            assert!(saved.extra.get(key).is_none_or(Value::is_null), "{key}");
        }
    }

    #[test]
    fn an_agent_that_resumes_in_any_folder_keeps_its_session() {
        let mut home = Home::new();
        for command in [["codex", "app-server"], ["agent", "serve"]] {
            home.thread(|meta| meta.command = command.map(String::from).to_vec());
            let meta = home.to(&home.path("new")).unwrap().unwrap();
            assert_eq!((meta.agent_session.as_str(), meta.handoff), ("a1", false), "{command:?}");
        }
    }

    #[test]
    fn the_project_it_is_in_is_no_move_however_its_path_is_written() {
        let mut home = Home::new();
        home.thread(|_| {});
        assert_eq!(home.to(&format!("{}/", home.path("old"))), Ok(None));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(home.path("old"), home.path("link")).unwrap();
            std::os::unix::fs::symlink(home.path("new"), home.path("other")).unwrap();
            assert_eq!(home.to(&home.path("link")), Ok(None));
            // A link to a saved project files the thread under that project, not beside it.
            assert_eq!(home.to(&home.path("other")).unwrap().unwrap().cwd, home.path("new"));
        }
        #[cfg(windows)]
        assert_eq!(home.to(&home.path("old").replace('\\', "/").to_uppercase()), Ok(None));
    }

    #[test]
    fn a_thread_leaves_its_worktree_for_any_project_and_for_none() {
        let mut home = Home::new();
        let (old, tree) = (home.path("old"), home.path("tree"));
        home.thread(|meta| (meta.project, meta.cwd) = (old.clone(), tree));
        let back = home.to(&old).unwrap().unwrap();
        assert_eq!((back.cwd.as_str(), back.project.as_str()), (old.as_str(), ""));
        assert_eq!(home.to(&home.path("new")).unwrap().unwrap().cwd, home.path("new"));
        let none = home.to("").unwrap().unwrap();
        let scratch = workspace::scratch_root(&home.store.root);
        assert_eq!((Path::new(&none.project), Path::new(&none.cwd)), (scratch.as_path(), scratch.join("s1").as_path()));
        home.store.save_session(none).unwrap();
        assert_eq!(home.to(""), Ok(None));
    }

    #[test]
    fn a_thread_that_cannot_move_stays_and_says_why() {
        let mut home = Home::new();
        let new = home.path("new");
        home.thread(|_| {});
        assert!(home.to("relative").unwrap_err().contains("full path"));
        assert!(home.to(&home.path("missing")).unwrap_err().contains("full path"));
        home.store.set_running("s1", true);
        assert!(home.to(&new).unwrap_err().contains("current work"));
        home.store.set_running("s1", false);
        home.store.set_awaiting(["s1".to_owned()].into());
        assert!(home.to(&new).unwrap_err().contains("current work"), "its agent waits on a build");
        home.store.set_awaiting(Default::default());
        for (change, reason) in [
            ((|meta| meta.archived = true) as fn(&mut SessionMeta), "unavailable"),
            (|meta| meta.side = true, "Side chats"),
            (|meta| meta.command = ["agent", "serve", "--on", "studio"].map(String::from).to_vec(), "another machine"),
            (|meta| _ = meta.extra.insert("setup_status".into(), json!("preparing")), "worktree setup"),
        ] {
            home.thread(change);
            assert!(home.to(&new).unwrap_err().contains(reason), "{reason}");
        }
        assert!(moved(&home.store, "gone", &new).is_err());
    }
}
