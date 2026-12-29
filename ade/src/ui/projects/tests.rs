//! The windows of the projects over a real store in a folder of its own: Add project, the scripts of a project, and
//! the Projects page.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ade_core::store::Store;
use ade_host::project_sources::GithubStatus;
use ade_host::window::SessionInfo;
use gpui_kit::TestAppContext;
use gpui_kit::prelude::*;
use gpui_kit::test::TestWindowExt as _;
use tempfile::TempDir;

use super::settings::ProjectSettings;
use super::{Intent, ProjectsPage, add, picker};
use crate::query;
use crate::ui::automations::tests::{act, fill, open, until};
use crate::ui::data;
use crate::ui::kit::dialog::any_open;

struct Empty;
impl Render for Empty {
    fn render(&mut self, _: &mut gpui_kit::Window, _: &mut gpui_kit::Context<Empty>) -> impl IntoElement {
        gpui_kit::div()
    }
}

fn folder() -> TempDir {
    tempfile::tempdir().unwrap()
}

/// The folder's real name: macOS keeps its temporary folders behind a link.
fn real(folder: &Path) -> String {
    ade_core::workspace::canonicalize(folder).unwrap().to_string_lossy().into_owned()
}

#[gpui_kit::test]
async fn add_project_walks_folders_with_the_keys_and_adds_the_typed_one(cx: &mut TestAppContext) {
    let (home, code) = (folder(), folder());
    let base = real(code.path());
    for name in ["alpha", "beta", "beta/inner"] {
        std::fs::create_dir_all(code.path().join(name)).unwrap();
    }
    std::fs::write(home.path().join("settings.json"), serde_json::json!({ "addProjectBaseDirectory": base }).to_string()).unwrap();
    let store = Store::open(home.path()).unwrap();
    let mut held = None;
    let (app, window, _) = open(
        cx,
        |app| {
            app.manage(Mutex::new(store));
        },
        |_, cx| {
            // The real answer would ask the `gh` of whoever runs the test.
            let status = GithubStatus { ready: false, hint: Some("Sign in with gh".into()), login: None };
            held = Some(query::query("project-github-status", move |_| std::future::ready(Ok(status.clone())), cx));
            cx.new(|_| Empty)
        },
    );
    act(window, cx, add::open);
    until(window, cx, |window, _| window.try_find(("row", 0_usize)).is_some());
    // The first arrow goes to the first source and Enter opens it.
    act(window, cx, |window, cx| window.press("down", cx));
    act(window, cx, |window, cx| {
        assert_eq!(window.find(("row", 0_usize)).selected(), Some(true));
        window.input("local", cx);
    });
    act(window, cx, |window, cx| window.press("enter", cx));
    // "..", then the folders by name.
    until(window, cx, |window, _| window.try_find(("row", 2_usize)).is_some_and(|row| row.label() == Some("beta")));
    act(window, cx, |window, cx| window.input("be", cx));
    act(window, cx, |window, cx| window.press("tab", cx));
    until(window, cx, |window, _| window.try_find(("row", 1_usize)).is_some_and(|row| row.label() == Some("inner")));
    // A name that no folder has is made and added.
    act(window, cx, |window, cx| window.input("fresh", cx));
    act(window, cx, |window, cx| {
        assert!(window.find("submit").label().is_some_and(|label| label.starts_with("Create & Add")));
        window.press("enter", cx);
    });
    until(window, cx, |window, cx| !any_open(window, cx));
    assert!(code.path().join("beta/fresh").is_dir());
    let store = app.state::<Mutex<Store>>();
    let added: Vec<PathBuf> = store.lock().unwrap().projects().iter().map(|project| PathBuf::from(&project.path)).collect();
    assert_eq!(added, [PathBuf::from(format!("{base}/beta/fresh"))]);
}

#[gpui_kit::test]
async fn an_action_is_written_only_after_its_review(cx: &mut TestAppContext) {
    let (home, code) = (folder(), folder());
    let project = real(code.path());
    let mut store = Store::open(home.path()).unwrap();
    git(code.path(), &["init", "-q", "-b", "main"]);
    ade_core::projects::add(&mut store, &project).unwrap();
    let file = code.path().join("t3.json");
    let (_, window, _) = open(
        cx,
        |app| {
            app.manage(Mutex::new(store));
        },
        |window, cx| cx.new(|cx| ProjectSettings::new(project, None, window, cx)),
    );
    until(window, cx, |window, _| window.try_find("add-action").is_some_and(|button| button.disabled() != Some(true)));
    act(window, cx, |window, cx| window.click("add-action", cx));
    act(window, cx, |window, cx| {
        assert_eq!(window.find("wait").disabled(), Some(true), "nothing to wait for before it runs by itself");
        window.click("form-submit", cx);
    });
    // Without a name there is no review.
    act(window, cx, |window, cx| {
        assert!(window.try_find("confirm").is_none());
        fill("Name", "Test", window, cx);
        fill("Command", "bun test", window, cx);
        window.click("on-create", cx);
    });
    act(window, cx, |window, cx| {
        assert_ne!(window.find("wait").disabled(), Some(true));
        // Leaving a written draft asks first.
        window.click("form-cancel", cx);
    });
    act(window, cx, |window, cx| window.click("keep-draft", cx));
    act(window, cx, |window, cx| window.click("form-submit", cx));
    until(window, cx, |window, _| window.try_find("confirm").is_some());
    assert!(!file.exists());
    act(window, cx, |window, cx| window.click("confirm", cx));
    until(window, cx, |window, _| window.try_find(("edit", 0_usize)).is_some());
    let written = std::fs::read_to_string(&file).unwrap();
    assert!(written.contains("bun test"), "{written}");
    act(window, cx, |window, cx| window.click(("delete", 0_usize), cx));
    until(window, cx, |window, _| window.try_find("confirm").is_some());
    act(window, cx, |window, cx| window.click("confirm", cx));
    until(window, cx, |window, _| window.try_find("add-action").is_some() && window.try_find(("edit", 0_usize)).is_none());
}

#[gpui_kit::test]
async fn a_project_is_added_and_archived_on_its_page(cx: &mut TestAppContext) {
    let (home, code) = (folder(), folder());
    let project = real(code.path());
    let store = Store::open(home.path()).unwrap();
    let (app, window, _) = open(
        cx,
        |app| {
            app.manage(Mutex::new(store));
        },
        |window, cx| cx.new(|cx| ProjectsPage::new(window, cx)),
    );
    act(window, cx, |window, cx| {
        assert_eq!(window.find("add-project").disabled(), Some(true));
        window.click("input-state", cx);
        window.input(&project, cx);
    });
    act(window, cx, |window, cx| window.click("add-project", cx));
    until(window, cx, |window, _| window.try_find(("project", 0_usize)).is_some_and(|row| row.checked() == Some(true)) && window.try_find("archive").is_some());
    act(window, cx, |window, cx| window.click("archive", cx));
    until(window, cx, |window, _| window.try_find(("archived", 0_usize)).is_some());
    let store = app.state::<Mutex<Store>>();
    let archived = ade_host::projects::projects(store, Some(true));
    assert_eq!(archived.iter().map(|project| project.path.as_str()).collect::<Vec<_>>(), [project.as_str()]);
}

fn git(dir: &Path, args: &[&str]) {
    let done = std::process::Command::new("git").args(args).current_dir(dir).env("GIT_CONFIG_GLOBAL", "/dev/null").output().unwrap();
    assert!(done.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&done.stderr));
}

#[gpui_kit::test]
async fn the_workspace_picker_plans_a_worktree_before_it_makes_one(cx: &mut TestAppContext) {
    let (home, code) = (folder(), folder());
    let project = real(code.path());
    git(code.path(), &["init", "-q", "-b", "main"]);
    for (key, value) in [("user.email", "t@example.com"), ("user.name", "t")] {
        git(code.path(), &["config", key, value]);
    }
    git(code.path(), &["commit", "-q", "--allow-empty", "-m", "first"]);
    git(code.path(), &["branch", "older"]);
    let beside = folder();
    let other = format!("{}/other", real(beside.path()));
    git(code.path(), &["worktree", "add", "-q", "-b", "other", &other]);
    let store = Store::open(home.path()).unwrap();
    let session = SessionInfo {
        id: "s1".into(),
        title: "One".into(),
        project: project.clone(),
        cwd: project,
        remote_cwd: None,
        remote_host: None,
        transfer: None,
        side_parent: None,
        private: None,
        folder: String::new(),
        branch: Some("main".into()),
        pull_requests: None,
        pristine: false,
        command: Vec::new(),
    };
    let mut held = None;
    let (_, window, _) = open(
        cx,
        |app| {
            app.manage(Mutex::new(store));
        },
        |_, cx| {
            held = Some(query::query(data::SESSIONS, move |_| std::future::ready(Ok(vec![session.clone()])), cx));
            cx.new(|_| Empty)
        },
    );
    cx.run_until_parked();
    act(window, cx, |window, cx| picker::open("s1".into(), Intent::Choose, window, cx));
    until(window, cx, |window, _| window.try_find(("mode", 2_usize)).is_some());
    let chosen = |window: &gpui_kit::Window| (0..3_usize).position(|at| window.find(("mode", at)).checked() == Some(true));
    // The new worktree is planned first, and only a plan without problems can be made.
    act(window, cx, |window, cx| window.click(("mode", 1_usize), cx));
    until(window, cx, |window, _| chosen(window) == Some(1) && window.find("create").disabled() != Some(true));
    // Another base is found by its name and taken with Enter.
    act(window, cx, |window, cx| window.click("base-branch", cx));
    until(window, cx, |window, _| window.try_find(("ref", 1_usize)).is_some());
    act(window, cx, |window, cx| window.input("old", cx));
    act(window, cx, |window, cx| window.press("enter", cx));
    until(window, cx, |window, _| window.find("base-branch").label() == Some("Base branch: older"));
    // An existing worktree has to be picked first.
    act(window, cx, |window, cx| window.click(("mode", 2_usize), cx));
    until(window, cx, |window, _| chosen(window) == Some(2) && window.find("create").disabled() == Some(true));
    act(window, cx, |window, cx| window.click(("worktree", 0_usize), cx));
    until(window, cx, |window, _| window.find(("worktree", 0_usize)).selected() == Some(true) && window.find("create").disabled() != Some(true));
    act(window, cx, |window, cx| window.click("cancel", cx));
    assert_eq!(std::fs::read_dir(code.path().join(".git/worktrees")).unwrap().count(), 1, "looking makes nothing");
    // The shortcut for the base opens the list at once, and a click in it chooses.
    until(window, cx, |window, cx| !any_open(window, cx));
    act(window, cx, |window, cx| picker::open("s1".into(), Intent::Base, window, cx));
    until(window, cx, |window, _| window.try_find(("ref", 1_usize)).is_some_and(|row| row.label() == Some("older")));
    act(window, cx, |window, cx| window.click(("ref", 1_usize), cx));
    until(window, cx, |window, _| window.find("base-branch").label() == Some("Base branch: older"));
}
