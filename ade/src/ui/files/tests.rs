//! The Files tab in a window over a real folder: what it says of a file, and what a key leaves on the disk.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::Mutex;
use std::time::Duration;

use ade_core::store::{SessionMeta, Store};
use ade_host::files::Watches;
use gpui_kit::base::Root;
use gpui_kit::prelude::*;
use gpui_kit::{Entity, KeyUpEvent, Keystroke, TestAppContext, VisualTestContext};
use serde_json::Value;

use super::Files;
use crate::ui::nav::{self, Go, OpenFile, Shown};
use crate::ui::tabs::{Ask, TabContent as _};
use crate::ui::{data, kit, navigation};
use crate::{look, query};

struct Stage {
    files: Entity<Files>,
    went: Rc<RefCell<Vec<Go>>>,
    folder: tempfile::TempDir,
    _home: tempfile::TempDir,
}

/// The tab of a session in a folder that `fill` prepared.
fn stage(cx: &mut TestAppContext, fill: impl FnOnce(&Path)) -> (Stage, &mut VisualTestContext) {
    // The host answers from threads of its own.
    cx.executor().allow_parking();
    let (home, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    fill(folder.path());
    let cwd = folder.path().to_string_lossy().into_owned();
    crate::host::tests::host(cx, |app| {
        let mut store = Store::open(home.path()).unwrap();
        store.save_session(SessionMeta { id: "one".into(), cwd: cwd.clone(), ..SessionMeta::default() }).unwrap();
        app.manage(Mutex::new(store));
        app.manage(Watches::default());
        app.manage(ade_host::file_preview::Editors::default());
    });
    let went = Rc::<RefCell<Vec<Go>>>::default();
    let shown = cx.new(|_| Shown { session: Some("one".into()), ..Shown::default() });
    cx.update(|cx| {
        kit::install(cx);
        // Held for as long as the app, so nothing asks the store for them.
        std::mem::forget(data::sessions(cx));
        query::set(data::SESSIONS, vec![ade_host::window::SessionInfo { cwd, ..navigation::tests::session("one") }], cx);
    });
    let (goes, mut files) = (went.clone(), None);
    let (_, cx) = cx.add_window_view(|window, cx| {
        look::install(look::Choice::default(), window, cx);
        nav::serve(window, shown, cx, move |to, _, _| goes.borrow_mut().push(to));
        let view = cx.new(|cx| Files::new("one".into(), None, window, cx));
        view.update(cx, |view, cx| view.show(true, window, cx));
        files = Some(view.clone());
        Root::new(view, window, cx)
    });
    cx.simulate_accessibility_activation();
    (Stage { files: files.unwrap(), went, folder, _home: home }, cx)
}

impl Stage {
    fn open(&self, path: &str, line: Option<u32>, cx: &mut VisualTestContext) {
        let file = OpenFile { path: path.into(), line, ..OpenFile::default() };
        cx.update(|window, cx| self.files.update(cx, |view, cx| view.ask(Ask::File(file), window, cx)));
    }

    /// What the watcher would tell a moment later.
    fn changed(&self, cx: &mut VisualTestContext) {
        cx.update(|window, cx| self.files.update(cx, |view, cx| view.refresh(window, cx)));
    }

    fn disk(&self, path: &str) -> String {
        std::fs::read_to_string(self.folder.path().join(path)).unwrap_or_default()
    }

    fn write(&self, path: &str, text: &str) {
        std::fs::write(self.folder.path().join(path), text).unwrap();
    }
}

fn tree(cx: &mut VisualTestContext) -> Value {
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
        serde_json::from_str(&window.debug_a11y_tree_json().expect("no tree")).unwrap()
    })
}

/// Everything a screen reader can read in the window.
fn said(cx: &mut VisualTestContext) -> Vec<String> {
    let tree = tree(cx);
    let nodes = tree["nodes"].as_object().unwrap().values();
    nodes.flat_map(|node| ["label", "value", "description"].map(|what| node["aria"][what].as_str().map(str::to_string))).flatten().collect()
}

fn says(what: &str, cx: &mut VisualTestContext) -> bool {
    said(cx).iter().any(|line| line.contains(what))
}

/// Waits for an answer of the host, which the test's clock does not know.
fn until(what: &str, cx: &mut VisualTestContext, is: impl Fn(&mut VisualTestContext) -> bool) {
    for _ in 0..1000 {
        cx.run_until_parked();
        if is(cx) {
            return;
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    panic!("{what} never came: {:?}", said(cx));
}

fn wait_for(what: &str, cx: &mut VisualTestContext) {
    until(what, cx, |cx| says(what, cx));
}

/// Goes to the control `name` with Tab and presses it.
fn press(name: &str, cx: &mut VisualTestContext) {
    let mut passed = Vec::new();
    for _ in 0..40 {
        let tree = tree(cx);
        let focused = tree["gpui_focus"].as_str().and_then(|key| tree["nodes"][key]["aria"]["label"].as_str());
        if focused == Some(name) {
            // A button is pressed when the key goes up.
            cx.simulate_keystrokes("enter");
            return cx.simulate_event(KeyUpEvent { keystroke: Keystroke::parse("enter").unwrap() });
        }
        passed.push(format!("{focused:?}"));
        cx.update(|window, cx| window.focus_next(cx));
    }
    panic!("no control {name:?} among {}", passed.join(", "));
}

fn second(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(Duration::from_millis(1000));
}

#[gpui_kit::test]
fn a_text_saves_itself_a_second_after_the_last_key(cx: &mut TestAppContext) {
    let (stage, cx) = stage(cx, |folder| std::fs::write(folder.join("a.rs"), "one\r\ntwo\r\n").unwrap());
    wait_for("a.rs", cx);
    stage.open("a.rs", Some(1), cx);
    wait_for("Saved", cx);
    assert!(matches!(&stage.went.borrow()[..], [Go::FileShown { file: Some(file), .. }] if file.path == "a.rs"));
    cx.simulate_input("x");
    wait_for("Unsaved", cx);
    assert_eq!(stage.disk("a.rs"), "one\r\ntwo\r\n");
    second(cx);
    until("the save", cx, |_| stage.disk("a.rs") == "xone\r\ntwo\r\n");
    wait_for("Saved", cx);
    // A comment is one step, off again with one undo; the key is the editor's, not the window's.
    cx.simulate_keystrokes("secondary-/");
    cx.simulate_keystrokes("secondary-s");
    until("the comment", cx, |_| stage.disk("a.rs") == "// xone\r\ntwo\r\n");
    cx.simulate_keystrokes("alt-down secondary-s");
    until("the moved line", cx, |_| stage.disk("a.rs") == "two\r\n// xone\r\n");
    cx.simulate_keystrokes("secondary-z secondary-z secondary-s");
    until("the undo", cx, |_| stage.disk("a.rs") == "xone\r\ntwo\r\n");
}

#[gpui_kit::test]
fn a_late_autosave_leaves_the_formatters_message(cx: &mut TestAppContext) {
    let (stage, cx) = stage(cx, |folder| {
        std::fs::write(folder.join("a.txt"), "one").unwrap();
        std::fs::write(folder.join("agent.json"), r#"{"format":"false"}"#).unwrap();
    });
    stage.open("a.txt", Some(1), cx);
    wait_for("Saved", cx);
    cx.simulate_input("x");
    cx.simulate_keystrokes("secondary-s");
    wait_for("approve", cx);
    assert_eq!(stage.disk("a.txt"), "xone");
    // The autosave of the key comes now and has nothing left to write.
    second(cx);
    cx.run_until_parked();
    assert!(says("approve", cx));
}

#[gpui_kit::test]
fn a_file_that_was_only_opened_takes_no_key_as_text(cx: &mut TestAppContext) {
    let (stage, cx) = stage(cx, |folder| std::fs::write(folder.join("a.txt"), "one").unwrap());
    wait_for("a.txt", cx);
    cx.update(|window, cx| gpui_kit::Focusable::focus_handle(stage.files.read(cx), cx).focus(window, cx));
    stage.open("a.txt", None, cx);
    wait_for("Saved", cx);
    cx.simulate_input("x");
    second(cx);
    cx.run_until_parked();
    assert!(!says("Unsaved", cx));
    assert_eq!(stage.disk("a.txt"), "one");
}

#[gpui_kit::test]
fn two_versions_wait_until_one_is_picked(cx: &mut TestAppContext) {
    let (stage, cx) = stage(cx, |folder| std::fs::write(folder.join("a.txt"), "one").unwrap());
    let conflict = "The file changed on disk while it had unsaved edits.";
    stage.open("a.txt", Some(1), cx);
    wait_for("Saved", cx);
    cx.simulate_input("x");
    stage.write("a.txt", "theirs");
    stage.changed(cx);
    wait_for(conflict, cx);
    second(cx);
    cx.run_until_parked();
    assert_eq!(stage.disk("a.txt"), "theirs");
    press("Keep mine", cx);
    until("my version", cx, |_| stage.disk("a.txt") == "xone");
    until("the end of the conflict", cx, |cx| !says(conflict, cx));

    stage.open("a.txt", Some(1), cx);
    cx.simulate_input("y");
    stage.write("a.txt", "theirs again");
    stage.changed(cx);
    wait_for(conflict, cx);
    press("Use the disk's version", cx);
    until("the end of the conflict", cx, |cx| !says(conflict, cx) && says("Saved", cx));
    second(cx);
    cx.run_until_parked();
    assert_eq!(stage.disk("a.txt"), "theirs again");
    // Nothing of its own is unsaved, so the next version of the disk simply shows.
    stage.write("a.txt", "last");
    stage.changed(cx);
    let text = |cx: &mut VisualTestContext| cx.update(|_, cx| stage.files.read(cx).text(cx));
    until("the new text", cx, |cx| text(cx) == "last");
}

#[gpui_kit::test]
fn an_edit_that_was_never_saved_is_there_again(cx: &mut TestAppContext) {
    let (stage, cx) = stage(cx, |folder| std::fs::write(folder.join("a.txt"), "one").unwrap());
    let app = cx.update(|_, cx| crate::host::app(cx));
    let kept = ade_host::files::save_editor_draft(app.state(), "one".into(), "a.txt".into(), None, Some("one and more".into()));
    ade_host::shell::task::block_on(kept).unwrap();
    stage.open("a.txt", None, cx);
    wait_for("Recovered an unsaved edit. Choose which version to keep.", cx);
    assert_eq!(stage.disk("a.txt"), "one");
    press("Keep mine", cx);
    until("the recovered edit", cx, |_| stage.disk("a.txt") == "one and more");
}

#[gpui_kit::test]
fn a_preview_says_when_its_file_is_gone_and_comes_back_with_it(cx: &mut TestAppContext) {
    let (stage, cx) = stage(cx, |folder| std::fs::write(folder.join("a.csv"), "name,amount\npear,3\n").unwrap());
    stage.open("a.csv", None, cx);
    wait_for("pear", cx);
    std::fs::remove_file(stage.folder.path().join("a.csv")).unwrap();
    stage.changed(cx);
    wait_for("does not exist", cx);
    assert!(!says("pear", cx));
    stage.write("a.csv", "name,amount\nplum,3\n");
    stage.changed(cx);
    wait_for("plum", cx);
    assert!(!says("does not exist", cx));
    press("Show source", cx);
    wait_for("Saved", cx);
    press("Back to the files", cx);
    until("the tree", cx, |cx| !says("Breadcrumbs", cx) && says("a.csv", cx));
}

#[gpui_kit::test]
fn every_kind_opens_in_its_view(cx: &mut TestAppContext) {
    let notebook = r#"{"nbformat":4,"nbformat_minor":5,"metadata":{},"cells":[{"cell_type":"code","source":["1 + 1"],"metadata":{},"execution_count":7,"outputs":[]}]}"#;
    let (stage, cx) = stage(cx, |folder| {
        let write = |name: &str, bytes: &[u8]| std::fs::write(folder.join(name), bytes).unwrap();
        write("shop.db", &super::database::tests::made(super::database::tests::SHOP));
        write("a.zip", &super::zip::tests::stored(&[("inside/note.txt", b"hello")]));
        write("a.ipynb", notebook.as_bytes());
        write("a.md", b"# A heading\n\nText.");
        write("a.bin", b"\0\x01\x02words");
        write("a.csv", b"name\npear\n");
    });
    for (file, sign) in [("shop.db", "Example 1"), ("a.zip", "Open inside"), ("a.ipynb", "1 + 1"), ("a.bin", "words"), ("a.csv", "pear")] {
        stage.open(file, None, cx);
        wait_for(sign, cx);
    }
    // Markdown opens as text at first; the reader's choice then holds for the next one.
    stage.open("a.md", None, cx);
    wait_for("Saved", cx);
    press("Show rendered Markdown", cx);
    until("the rendered page", cx, |cx| said(cx).iter().any(|line| line == "A heading"));
}
