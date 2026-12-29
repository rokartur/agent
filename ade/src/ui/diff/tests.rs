//! What the Diff tab does with a real repository: it stages, finds, comments, opens an edit of the conversation and
//! commits.

use std::path::Path;
use std::process::Command;
use std::sync::Mutex;
use std::time::Duration;

use ade_core::review::git::{DiffScope, ReviewMode};
use ade_core::review::hunks::HunkAction;
use ade_core::store::{SessionMeta, Store};
use ade_host::ipc::Sessions;
use gpui_kit::base::Root;
use gpui_kit::prelude::*;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AnyWindowHandle, Entity, TestAppContext, px, size};

use super::Diff;
use super::files::Doubt;
use super::model::scope_key;
use crate::look::{self, Choice};
use crate::ui::files::comments;
use crate::ui::nav::DiffRequest;
use crate::ui::tabs::{Ask, TabContent as _};

const BASE: &str = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12\n13\n14\n15\n16\n17\n18\n19\n20\n";

fn git(at: &Path, args: &[&str]) -> String {
    let mut command = Command::new("git");
    command.current_dir(at).args(["-c", "user.name=Test", "-c", "user.email=test@example.invalid"]).args(args);
    let out = command.env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_SYSTEM", "/dev/null").output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

struct Open {
    window: AnyWindowHandle,
    diff: Entity<Diff>,
    repo: tempfile::TempDir,
    _home: tempfile::TempDir,
}

impl Open {
    fn update<R>(&self, cx: &mut TestAppContext, act: impl FnOnce(&mut Diff, &mut gpui_kit::Window, &mut gpui_kit::Context<Diff>) -> R) -> R {
        let out = cx.update_window(self.window, |_, window, cx| self.diff.update(cx, |diff, cx| act(diff, window, cx))).unwrap();
        self.draw(cx);
        out
    }

    fn draw(&self, cx: &mut TestAppContext) {
        for _ in 0..3 {
            cx.run_until_parked();
            cx.update_window(self.window, |_, window, cx| window.render_frame(cx)).unwrap();
        }
    }

    /// Draws until `ready`: Git answers on threads of the host's own.
    fn until(&self, cx: &mut TestAppContext, ready: impl Fn(&Diff, &gpui_kit::App) -> bool) {
        for _ in 0..500 {
            self.draw(cx);
            if self.update(cx, |diff, _, cx| ready(diff, cx)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let problem = self.update(cx, |diff, _, cx| (diff.problem.clone(), diff.snapshot.error(cx).cloned()));
        panic!("it never came: {problem:?}");
    }

    fn git(&self, args: &[&str]) -> String {
        git(self.repo.path(), args)
    }

    fn paths(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.update(cx, |diff, _, cx| diff.review.read(cx).files().iter().map(|file| file.path.to_string()).collect())
    }
}

/// A repository with `one.txt` changed at both ends, a new `notes.md` and a test, in a window with its Diff tab.
fn open(cx: &mut TestAppContext) -> Open {
    // Git and the host's calls run on threads the test's clock does not know.
    cx.executor().allow_parking();
    let (repo, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let at = repo.path();
    git(at, &["init", "-q", "-b", "main"]);
    git(at, &["config", "user.name", "Test"]);
    git(at, &["config", "user.email", "test@example.invalid"]);
    // Git for Windows would write CRLF where it restores a file.
    git(at, &["config", "core.autocrlf", "false"]);
    std::fs::write(at.join("one.txt"), BASE).unwrap();
    git(at, &["add", "."]);
    git(at, &["commit", "-qm", "base"]);
    git(at, &["switch", "-qc", "feature"]);
    std::fs::write(at.join("one.txt"), BASE.replace("2\n3\n", "two\n3\n").replace("19\n", "nineteen\n")).unwrap();
    std::fs::write(at.join("notes.md"), "a note\n").unwrap();
    std::fs::create_dir(at.join("tests")).unwrap();
    std::fs::write(at.join("tests/one.rs"), "// a test\n").unwrap();
    let mut store = Store::open(home.path()).unwrap();
    let cwd = at.to_string_lossy().into_owned();
    store.save_session(SessionMeta { id: "s1".into(), title: "One".into(), cwd: cwd.clone(), project: cwd, command: vec!["agent".into(), "acp".into()], ..SessionMeta::default() }).unwrap();
    crate::host::tests::host(cx, |app| {
        app.manage(Mutex::new(store));
        app.manage(Sessions::default());
    });
    cx.update(crate::live::install);
    let mut made = None;
    let window = cx.open_window(size(px(1100.), px(700.)), |window, cx| {
        look::install(Choice { reduced_motion: true, ..Choice::default() }, window, cx);
        crate::ui::kit::install(cx);
        let diff = cx.new(|cx| Diff::new("s1".into(), false, window, cx));
        made = Some(diff.clone());
        Root::new(diff, window, cx)
    });
    let open = Open { window: window.into(), diff: made.unwrap(), repo, _home: home };
    open.until(cx, |diff, cx| diff.shown(cx).is_some() && diff.info(cx).is_some());
    open
}

#[gpui_kit::test]
fn files_and_single_changes_are_staged_and_discarded(cx: &mut TestAppContext) {
    let open = open(cx);
    assert_eq!(open.paths(cx), ["one.txt", "notes.md", "tests/one.rs"]);
    open.update(cx, |diff, _, cx| diff.stage("notes.md".into(), true, cx));
    open.until(cx, |diff, cx| diff.busy.is_none() && diff.shown(cx).is_some_and(|shown| shown.files.iter().any(|file| file.path == "notes.md" && file.staged)));
    assert_eq!(open.git(&["diff", "--cached", "--name-only"]), "notes.md\n");

    open.update(cx, |diff, _, cx| diff.choose(ReviewMode::Git, DiffScope::Unstaged, None, cx));
    open.until(cx, |diff, _| diff.changes.get("one.txt").is_some_and(|of| of.changes.len() == 2));
    open.update(cx, |diff, _, cx| diff.apply("one.txt", 1, HunkAction::Stage, cx));
    open.until(cx, |diff, _| diff.busy.is_none() && diff.changes.get("one.txt").is_some_and(|of| of.changes.len() == 1));
    assert_eq!(open.git(&["show", ":one.txt"]), BASE.replace("19\n", "nineteen\n"));

    open.update(cx, |diff, _, cx| {
        diff.doubt = Some(Doubt::File("one.txt".into()));
        diff.discard("one.txt".into(), false, cx);
    });
    open.until(cx, |diff, _| diff.busy.is_none() && !diff.changes.contains_key("one.txt"));
    assert_eq!(std::fs::read_to_string(open.repo.path().join("one.txt")).unwrap(), BASE.replace("19\n", "nineteen\n"));
    assert!(open.update(cx, |diff, _, _| diff.doubt.is_none()));
}

#[gpui_kit::test]
fn finding_steps_round_and_tests_can_be_hidden(cx: &mut TestAppContext) {
    let open = open(cx);
    open.update(cx, |diff, window, cx| {
        diff.find(true, window, cx);
        diff.query.update(cx, |query, cx| query.set_value("NOTE", window, cx));
        diff.look_for(cx);
    });
    assert_eq!(open.update(cx, |diff, _, _| diff.matches.iter().map(|found| (found.file.to_string(), found.line)).collect::<Vec<_>>()), [("notes.md".to_string(), Some(1))]);
    open.update(cx, |diff, window, cx| {
        diff.query.update(cx, |query, cx| query.set_value("1", window, cx));
        diff.look_for(cx);
        diff.step(false, cx);
    });
    let (at, count) = open.update(cx, |diff, _, _| (diff.match_at, diff.matches.len()));
    assert_eq!((at + 1, count > 2), (count, true));
    open.update(cx, |diff, _, cx| diff.step(true, cx));
    assert_eq!(open.update(cx, |diff, _, _| diff.match_at), 0);
    cx.update_window(open.window, |_, window, cx| window.press("escape", cx)).unwrap();
    open.draw(cx);
    assert!(open.update(cx, |diff, window, _| !diff.finding && diff.matches.is_empty() && diff.find_button.is_focused(window)));

    open.update(cx, |diff, _, cx| diff.hide_tests(cx));
    assert_eq!((open.paths(cx), open.update(cx, |diff, _, _| diff.hidden)), (vec!["one.txt".to_string(), "notes.md".into()], 1));
}

#[gpui_kit::test]
fn comments_belong_to_their_scope_and_follow_their_line(cx: &mut TestAppContext) {
    let open = open(cx);
    let key = ("s1".to_string(), scope_key(&DiffScope::Uncommitted, ReviewMode::Git, None));
    assert_eq!(key.1, comments::SCOPE);
    let at = comments::Anchor { path: "one.txt".into(), start: 2, end: 2, excerpt: "two".into() };
    cx.update(|cx| comments::add(key.clone(), at, false, "Why a word?", cx));
    open.draw(cx);
    assert!(cx.update_window(open.window, |_, window, _| window.try_find("send-comments").is_some()).unwrap());
    let changed = std::fs::read_to_string(open.repo.path().join("one.txt")).unwrap();
    std::fs::write(open.repo.path().join("one.txt"), format!("zero\n{changed}")).unwrap();
    open.update(cx, |diff, _, cx| diff.refresh_all(cx));
    open.until(cx, |diff, cx| diff.shown(cx).is_some_and(|shown| shown.patch.contains("+zero")));
    open.update(cx, |diff, _, cx| diff.choose(ReviewMode::Git, DiffScope::Staged, None, cx));
    open.until(cx, |diff, cx| diff.shown(cx).is_some());
    assert!(cx.update_window(open.window, |_, window, _| window.try_find("send-comments").is_none()).unwrap());
    assert_eq!(cx.update(|cx| comments::read(&key, cx).len()), 1);
}

#[gpui_kit::test]
fn a_recorded_edit_shows_until_it_is_left(cx: &mut TestAppContext) {
    let open = open(cx);
    let request = |owner: &str| Ask::Diff(DiffRequest { owner: owner.into(), path: "gone.txt".into(), old: Some("a\nb".into()), new: Some("a\nc".into()) });
    assert!(!open.update(cx, |diff, window, cx| diff.ask(request("other"), window, cx)));
    assert!(open.update(cx, |diff, window, cx| diff.ask(request("s1"), window, cx)));
    open.until(cx, |diff, cx| diff.shown(cx).is_some());
    assert!(open.update(cx, |diff, _, _| diff.mode == ReviewMode::Changes && diff.scope == DiffScope::Session && diff.opening.is_some()));
    open.update(cx, |diff, _, cx| diff.switch(ReviewMode::Git, cx));
    assert!(open.update(cx, |diff, _, _| diff.scope == DiffScope::Uncommitted && diff.opening.is_none()));
}

#[gpui_kit::test]
fn a_base_that_is_gone_can_be_left(cx: &mut TestAppContext) {
    let open = open(cx);
    open.update(cx, |diff, _, cx| diff.choose(ReviewMode::Git, DiffScope::Branch { against: Some("no-such-branch".into()) }, None, cx));
    open.until(cx, |diff, cx| diff.snapshot.error(cx).is_some());
    open.update(cx, |diff, _, cx| diff.choose(ReviewMode::Git, DiffScope::Branch { against: None }, None, cx));
    open.until(cx, |diff, cx| diff.shown(cx).is_some() && diff.snapshot.error(cx).is_none());
}
