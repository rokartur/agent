//! The project settings editor against real folders, a real store and real Git repositories in temporary directories.
//! Nothing here touches a user's repository or `~/.agents`.

use std::path::{Path, PathBuf};

use ade_core::store::{Layers, SessionMeta, Store};

use super::edit::{self, Context, Planned};
use super::model::*;
use super::service;
use super::write::{self, WriteError};

fn tmp(name: &str) -> tempfile::TempDir {
    tempfile::Builder::new().prefix(&format!("ade-t3-6517-ps-{name}-")).tempdir().unwrap()
}

fn put(dir: &Path, file: &str, text: &str) {
    std::fs::write(dir.join(file), text).unwrap();
}

fn read(dir: &Path, file: &str) -> String {
    std::fs::read_to_string(dir.join(file)).unwrap()
}

fn input(name: &str, command: &str) -> ScriptInput {
    ScriptInput {
        name: name.into(),
        command: command.into(),
        icon: "play".into(),
        run_on_worktree_create: false,
        wait_for_setup: false,
        run_on_settle: false,
        stop_on_settle: false,
        preview_url: None,
        auto_open_preview: false,
    }
}

fn add(script: ScriptInput) -> Change {
    Change::Add { script }
}

fn update(id: &str, script: ScriptInput) -> Change {
    Change::Update { id: id.into(), script }
}

fn delete(id: &str) -> Change {
    Change::Delete { id: id.into() }
}

fn git(dir: &Path, args: &[&str]) {
    let status = std::process::Command::new("git").args(args).current_dir(dir).env("GIT_CONFIG_GLOBAL", "/dev/null").output().unwrap();
    assert!(status.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&status.stderr));
}

fn repo(name: &str) -> tempfile::TempDir {
    let dir = tmp(name);
    git(dir.path(), &["init", "-q", "-b", "main"]);
    git(dir.path(), &["config", "user.email", "t@example.com"]);
    git(dir.path(), &["config", "user.name", "t"]);
    put(dir.path(), "README.md", "hi\n");
    git(dir.path(), &["add", "."]);
    git(dir.path(), &["commit", "-q", "-m", "first"]);
    dir
}

#[cfg(unix)]
fn plan_in(dir: &Path, change: &Change) -> Result<Planned, String> {
    let root = tmp("root");
    plan_with(dir, root.path(), change)
}

fn plan_with(dir: &Path, root: &Path, change: &Change) -> Result<Planned, String> {
    let loaded = edit::load(dir);
    let layers = Layers::default();
    edit::plan(&loaded, change, &Context { root, repo: dir, layers: &layers })
}

fn has(planned: &Planned, level: Level, text: &str) -> bool {
    planned.effects.iter().any(|effect| effect.level == level && effect.text.contains(text))
}

const T3: &str = "{\n  \"scripts\": [\n    {\n      \"name\": \"Test\",\n      \"command\": \"bun test\"\n    }\n  ]\n}\n";

// ---- reading the files -------------------------------------------------------------------------------------------

#[cfg(unix)]
#[test]
fn a_link_or_a_folder_in_place_of_the_file_is_never_written_through() {
    let dir = tmp("link");
    let outside = tmp("outside");
    put(outside.path(), "real.json", "{\"scripts\": []}\n");
    std::os::unix::fs::symlink(outside.path().join("real.json"), dir.path().join("t3.json")).unwrap();
    let loaded = edit::load(dir.path());
    assert_eq!(loaded.t3.state, SourceState::Unsafe);
    assert!(plan_in(dir.path(), &add(input("Test", "bun test"))).unwrap_err().contains("link"));
    assert_eq!(read(outside.path(), "real.json"), "{\"scripts\": []}\n");
    let folder = tmp("folder");
    std::fs::create_dir(folder.path().join("t3.json")).unwrap();
    assert_eq!(edit::load(folder.path()).t3.state, SourceState::Unsafe);
}

// ---- update -------------------------------------------------------------------------------------------------------

#[test]
fn a_new_command_of_an_approved_script_does_not_inherit_the_approval() {
    let dir = repo("update-approval");
    let root = tmp("update-root");
    put(dir.path(), "t3.json", r#"{"scripts": [{"name": "Clean", "command": "rm -rf dist", "runOnSettle": true}]}"#);
    ade_core::workspace::approve(root.path(), dir.path(), "rm -rf dist").unwrap();
    let mut script = input("Clean", "rm -rf dist build");
    script.run_on_settle = true;
    let planned = plan_with(dir.path(), root.path(), &update("clean", script)).unwrap();
    assert!(has(&planned, Level::Info, "does not carry over"), "{:?}", planned.effects);
    assert!(!ade_core::workspace::approved(root.path(), dir.path(), "rm -rf dist build").unwrap());
}

// ---- writing ------------------------------------------------------------------------------------------------------

#[test]
fn a_file_that_moved_since_the_review_is_never_overwritten() {
    let dir = tmp("write-stale");
    let path = dir.path().join("t3.json");
    std::fs::write(&path, "{\"mine\": 1}\n").unwrap();
    let seen = write::hash(Some(b"{\"mine\": 1}\n"));
    std::fs::write(&path, "{\"theirs\": 2}\n").unwrap();
    assert!(matches!(write::write(&path, &seen, b"{}\n"), Err(WriteError::Stale(_))));
    assert_eq!(read(dir.path(), "t3.json"), "{\"theirs\": 2}\n");
    std::fs::remove_file(&path).unwrap();
    assert!(matches!(write::write(&path, &seen, b"{}\n"), Err(WriteError::Stale(_))), "a file that was there and is gone is not created from a stale review");
    std::fs::write(&path, "{\"appeared\": 3}\n").unwrap();
    assert!(matches!(write::write(&path, &write::hash(None), b"{}\n"), Err(WriteError::Stale(_))), "a file that appeared since is not replaced");
    assert_eq!(read(dir.path(), "t3.json"), "{\"appeared\": 3}\n");
}

#[cfg(unix)]
#[test]
fn a_write_refuses_a_link_that_appeared_after_the_review() {
    let dir = tmp("write-link");
    let outside = tmp("write-outside");
    put(outside.path(), "real.json", "{}\n");
    let path = dir.path().join("t3.json");
    std::os::unix::fs::symlink(outside.path().join("real.json"), &path).unwrap();
    let result = write::write(&path, &write::hash(Some(b"{}\n")), b"{\"a\": 1}\n");
    assert!(result.is_err(), "{result:?}");
    assert_eq!(read(outside.path(), "real.json"), "{}\n");
}

#[test]
fn of_several_writers_that_reviewed_the_same_file_exactly_one_wins() {
    let dir = tmp("write-race");
    let path = dir.path().join("t3.json");
    std::fs::write(&path, "{}\n").unwrap();
    let seen = write::hash(Some(b"{}\n"));
    let results: Vec<Result<(), WriteError>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..12)
            .map(|n| {
                let (path, seen) = (&path, &seen);
                scope.spawn(move || write::write(path, seen, format!("{{\"writer\": {n}}}\n").as_bytes()))
            })
            .collect();
        handles.into_iter().map(|handle| handle.join().unwrap()).collect()
    });
    assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
    assert_eq!(results.iter().filter(|result| matches!(result, Err(WriteError::Stale(_)))).count(), 11);
    assert!(read(dir.path(), "t3.json").starts_with("{\"writer\": "));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1, "no temporary file is left");
}

// ---- the commands -------------------------------------------------------------------------------------------------

/// The commands as the window calls them: resolve under the store's lock, work without it.
mod svc {
    use super::{Change, Preview, Snapshot, Store, Target, service};

    pub fn snapshot(store: &Store, target: &Target) -> Result<Snapshot, String> {
        service::snapshot(&service::resolve(store, target)?)
    }

    pub fn preview(store: &Store, target: &Target, revision: &str, change: &Change) -> Result<Preview, String> {
        service::preview(&service::resolve(store, target)?, revision, change)
    }

    pub fn apply(store: &Store, target: &Target, token: &str, acknowledged: bool) -> Result<Snapshot, String> {
        service::apply(&service::resolve(store, target)?, token, acknowledged)
    }
}

struct World {
    _root: tempfile::TempDir,
    store: Store,
}

fn world() -> World {
    let root = tmp("store");
    let store = Store::open(root.path()).unwrap();
    World { _root: root, store }
}

fn session(world: &mut World, id: &str, cwd: &Path, project: &str, command: &[&str]) {
    let meta =
        SessionMeta { id: id.into(), cwd: cwd.to_string_lossy().into_owned(), project: project.into(), command: command.iter().map(|part| part.to_string()).collect(), ..SessionMeta::default() };
    world.store.save_session(meta).unwrap();
}

fn scratch_session(world: &mut World, id: &str) -> PathBuf {
    let scratch = ade_core::workspace::scratch_root(&world.store.root);
    let cwd = scratch.join(id);
    std::fs::create_dir_all(&cwd).unwrap();
    session(world, id, &cwd, &scratch.to_string_lossy(), &["agent", "acp"]);
    cwd
}

fn review(world: &World, target: &Target, change: &Change) -> Result<Preview, String> {
    let snapshot = svc::snapshot(&world.store, target)?;
    svc::preview(&world.store, target, &snapshot.revision, change)
}

#[test]
fn a_session_without_a_project_edits_its_own_scratch_folder_and_nothing_else() {
    let mut world = world();
    let cwd = scratch_session(&mut world, "sc1");
    let other = scratch_session(&mut world, "sc2");
    let target = Target::Session("sc1".into());
    let snapshot = svc::snapshot(&world.store, &target).unwrap();
    assert_eq!((snapshot.kind, snapshot.folder.as_str()), (FolderKind::Scratch, cwd.to_string_lossy().as_ref()));
    let preview = review(&world, &target, &add(input("Test", "bun test"))).unwrap();
    svc::apply(&world.store, &target, &preview.token, false).unwrap();
    assert_eq!(read(&cwd, "t3.json"), T3);
    assert!(!other.join("t3.json").exists());
}

#[test]
fn a_target_the_store_does_not_vouch_for_is_refused() {
    let repo = repo("svc-refuse");
    let mut world = world();
    let outside = tmp("svc-outside");
    let scratch = ade_core::workspace::scratch_root(&world.store.root);
    std::fs::create_dir_all(&scratch).unwrap();
    // A scratch session whose folder is somewhere else: not an isolated folder.
    session(&mut world, "bad", outside.path(), &scratch.to_string_lossy(), &["agent", "acp"]);
    session(&mut world, "far", repo.path(), &repo.path().to_string_lossy(), &["agent", "serve", "--on", "box"]);
    session(&mut world, "gone", &repo.path().join("missing"), &repo.path().join("missing").to_string_lossy(), &["agent", "acp"]);
    let refuses = |target: Target, needle: &str| {
        let error = svc::snapshot(&world.store, &target).unwrap_err();
        assert!(error.to_lowercase().contains(needle), "{needle}: {error}");
    };
    refuses(Target::Session("bad".into()), "isolated");
    refuses(Target::Session("far".into()), "another host");
    refuses(Target::Session("gone".into()), "folder");
    refuses(Target::Session("../etc".into()), "session");
    refuses(Target::Session("unknown".into()), "session");
    refuses(Target::Project(repo.path().to_string_lossy().into_owned()), "project");
    refuses(Target::Project("relative/dir".into()), "project");
    refuses(Target::Project("/".into()), "project");
    assert!(!outside.path().join("t3.json").exists());
}

#[test]
fn a_review_can_be_applied_once_and_only_as_reviewed() {
    let repo = repo("svc-token");
    let mut world = world();
    ade_core::projects::add(&mut world.store, &repo.path().to_string_lossy()).unwrap();
    let target = Target::Project(repo.path().to_string_lossy().into_owned());
    let seen = svc::snapshot(&world.store, &target).unwrap().revision;
    let preview = review(&world, &target, &add(input("Test", "bun test"))).unwrap();
    assert!(preview.expires_in_ms > 0 && !preview.token.is_empty());
    let after = svc::apply(&world.store, &target, &preview.token, false).unwrap();
    assert_ne!(after.revision, seen, "the snapshot after the write names the new content");
    assert_eq!(after.revision, svc::snapshot(&world.store, &target).unwrap().revision);
    let again = svc::apply(&world.store, &target, &preview.token, false).unwrap_err();
    assert!(again.contains("already") || again.contains("expired"), "{again}");
    assert_eq!(read(repo.path(), "t3.json"), T3, "the second apply wrote nothing");
    assert!(svc::apply(&world.store, &target, "0".repeat(32).as_str(), false).is_err());
}

#[test]
fn a_change_that_removes_something_is_not_written_without_the_acknowledgement() {
    let repo = repo("svc-ack");
    let mut world = world();
    put(repo.path(), "t3.json", T3);
    ade_core::projects::add(&mut world.store, &repo.path().to_string_lossy()).unwrap();
    let target = Target::Project(repo.path().to_string_lossy().into_owned());
    let preview = review(&world, &target, &delete("test")).unwrap();
    assert!(preview.needs_acknowledgement);
    let refused = svc::apply(&world.store, &target, &preview.token, false).unwrap_err();
    assert!(refused.contains("confirm") && refused.contains("Nothing was changed"), "{refused}");
    assert_eq!(read(repo.path(), "t3.json"), T3);
    svc::apply(&world.store, &target, &preview.token, true).unwrap();
    assert!(!read(repo.path(), "t3.json").contains("bun test"));
}

#[test]
fn saving_never_runs_the_script_and_never_approves_it() {
    let repo = repo("svc-never-runs");
    let mut world = world();
    ade_core::projects::add(&mut world.store, &repo.path().to_string_lossy()).unwrap();
    let target = Target::Project(repo.path().to_string_lossy().into_owned());
    let mut create = input("Install", &format!("touch {}/ran-create", repo.path().display()));
    create.run_on_worktree_create = true;
    let mut settle = input("Clean", &format!("touch {}/ran-settle", repo.path().display()));
    settle.run_on_settle = true;
    let approvals = world.store.root.join("script-approvals.json");
    for script in [create.clone(), settle.clone()] {
        let preview = review(&world, &target, &add(script)).unwrap();
        svc::apply(&world.store, &target, &preview.token, false).unwrap();
    }
    assert!(!repo.path().join("ran-create").exists() && !repo.path().join("ran-settle").exists());
    assert!(!approvals.exists(), "no approval was recorded");
    let snapshot = svc::snapshot(&world.store, &target).unwrap();
    assert!(snapshot.scripts.iter().all(|script| script.approval.as_ref().is_some_and(|approval| !approval.approved)), "{:?}", snapshot.scripts);
    assert_eq!(snapshot.setup.as_ref().map(|setup| (setup.file.as_str(), setup.approved)), Some(("t3.json", false)));
    // The user approves the text they saw; an edit afterwards makes it unapproved again.
    // Use Git's spelling of the repository path. Windows canonicalization adds a verbatim prefix.
    let real = ade_core::workspace::repo_of(repo.path()).unwrap();
    ade_core::workspace::approve(&world.store.root, &real, &settle.command).unwrap();
    let snapshot = svc::snapshot(&world.store, &target).unwrap();
    assert_eq!(snapshot.scripts.iter().find(|script| script.id == "clean").unwrap().approval.as_ref().map(|approval| approval.approved), Some(true));
    settle.command.push_str(" x");
    let preview = review(&world, &target, &update("clean", settle)).unwrap();
    let snapshot = svc::apply(&world.store, &target, &preview.token, false).unwrap();
    assert_eq!(snapshot.scripts.iter().find(|script| script.id == "clean").unwrap().approval.as_ref().map(|approval| approval.approved), Some(false));
}
