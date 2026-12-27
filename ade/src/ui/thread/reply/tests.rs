use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::base::Root;
use gpui_kit::{KeyUpEvent, Keystroke, TestAppContext, VisualTestContext};
use serde_json::{Value, json};

use super::*;
use crate::ui::desktop::stage::says;
use crate::ui::kit;

struct Stage;

impl Render for Stage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Stage>) -> impl IntoElement {
        div()
    }
}

type Ran = Rc<RefCell<Vec<String>>>;

/// A window with the replies of session "s", and what they ran; closing them reads "closed".
fn stage(cx: &mut TestAppContext) -> (Entity<Replies>, Ran, &mut VisualTestContext) {
    crate::host::tests::host(cx, |_| {});
    cx.update(kit::install);
    let ran = Ran::default();
    let (run, close) = (ran.clone(), ran.clone());
    let made: Rc<RefCell<Option<Entity<Replies>>>> = Rc::default();
    let given = made.clone();
    let (_, cx) = cx.add_window_view(move |window, cx| {
        crate::look::install(crate::look::Choice::default(), window, cx);
        let run: Run = Rc::new(move |command, _: &mut Window, _: &mut App| run.borrow_mut().push(command));
        let close: Close = Rc::new(move |_: &mut Window, _: &mut App| close.borrow_mut().push("closed".into()));
        let replies = cx.new(|cx| Replies::new("s", run, close, cx));
        *given.borrow_mut() = Some(replies);
        let view = cx.new(|_| Stage);
        Root::new(view, window, cx)
    });
    cx.simulate_accessibility_activation();
    let replies = made.borrow().clone().unwrap();
    (replies, ran, cx)
}

fn show(replies: &Entity<Replies>, command: &str, reply: Value, cx: &mut VisualTestContext) {
    let panel = Panel::new(command, Rc::new(serde_json::from_value(reply).unwrap()));
    cx.update(|window, cx| replies.update(cx, |replies, cx| replies.show(Some(panel), window, cx)));
    cx.run_until_parked();
}

/// Each key goes down and up: a button is pressed once Enter is let go.
fn press(keys: &'static str, cx: &mut VisualTestContext) {
    for key in keys.split(' ') {
        cx.simulate_keystrokes(key);
        cx.simulate_event(KeyUpEvent { keystroke: Keystroke::parse(key).unwrap() });
    }
    cx.run_until_parked();
}

fn choices(rows: &[(&str, &str)]) -> Value {
    json!({"text": "", "choices": rows.iter().map(|(label, command)| json!({"label": label, "command": command})).collect::<Vec<_>>()})
}

#[test]
fn an_answer_is_shown_by_what_it_offers() {
    let of = |command: &str, reply: Value| kind(command, &serde_json::from_value(reply).unwrap());
    assert_eq!(of("/help", json!({"text": "help"})), Kind::Choices);
    assert_eq!(of("/account", choices(&[("✓ openai · work", r#"/account ["openai","work"]"#)])), Kind::Accounts);
    assert_eq!(of("/account", choices(&[("Add", "/account add")])), Kind::Choices);
    assert_eq!(of("/git", json!({"text": "", "git": {"checkouts": []}})), Kind::Git);
    assert_eq!(of("/git diff", json!({"text": "", "git": {"checkouts": []}})), Kind::Choices);
    assert_eq!(of("/workflows", json!({"text": "", "workflows": []})), Kind::Workflows);
    let pages = [("Status", "/settings --info status"), ("Usage", "/settings --info day"), ("Stats", "/settings --info overview 0"), ("Profiles", "/settings --profiles")];
    assert_eq!(of("/settings", choices(&pages)), Kind::Settings);
    assert_eq!(of("/plugins edit [\"a\",\"b\"]", json!({"text": "", "draft": "/plugins set [\"a\",\"b\",\"1\"]"})), Kind::Plugin);
}

#[gpui_kit::test]
fn the_arrows_walk_the_changes_and_come_back_to_the_file(cx: &mut TestAppContext) {
    let (replies, ran, cx) = stage(cx);
    let files = choices(&[("a.rs", "/changes a.rs"), ("b.rs", "/changes b.rs"), ("c.rs", "/changes c.rs")]);
    show(&replies, "/changes", files.clone(), cx);
    press("down enter", cx);
    assert_eq!(ran.take(), ["/changes b.rs"]);
    show(&replies, "/changes b.rs", json!({"text": "-a\n+b", "choices": [{"label": "Back", "command": "/changes"}]}), cx);
    press("right", cx);
    press("left", cx);
    press("x", cx);
    assert_eq!(ran.take(), ["/changes c.rs", "/changes a.rs"]);
    // Escape goes back to the list, and only from there out.
    press("escape", cx);
    assert_eq!(ran.take(), ["/changes"]);
    show(&replies, "/changes", files, cx);
    press("enter", cx);
    assert_eq!(ran.take(), ["/changes b.rs"]);
    press("escape", cx);
    assert_eq!(ran.take(), ["closed"]);
}

#[gpui_kit::test]
fn enter_opens_the_file_the_arrows_stand_on(cx: &mut TestAppContext) {
    let (replies, _, cx) = stage(cx);
    let git = json!({"text": "", "git": {"checkouts": [
        {"path": "/a", "repo": "a", "branch": "main", "linked": false, "files": [{"path": "one", "status": " M", "added": 1, "removed": 2, "command": "/git diff [\"/a\",\"one\"]"}]}
    ]}});
    show(&replies, "/git", git, cx);
    press("home down", cx);
    assert!(says("Select a changed file to see its diff.", cx));
    press("enter", cx);
    assert!(says("Diff for one", cx));
}

#[gpui_kit::test]
fn a_worktree_is_removed_only_after_its_question(cx: &mut TestAppContext) {
    let (replies, ran, cx) = stage(cx);
    let list = json!({"text": "", "choices": [
        {"label": "main", "command": "/worktree select 1 0"},
        {"label": "✓ mine", "command": "/worktree select 1 1"},
        {"label": "other", "command": "/worktree select 1 2", "remove": "/worktree remove 1 2"}
    ]});
    show(&replies, "/worktree", list, cx);
    // The first cannot be removed.
    press("d", cx);
    assert!(ran.borrow().is_empty());
    // Enter where the session already is goes nowhere.
    press("down enter", cx);
    assert_eq!(ran.take(), ["closed"]);
    press("down d", cx);
    assert_eq!(ran.take(), ["/worktree remove 1 2"]);
    show(&replies, "/worktree remove 1 2", choices(&[("Remove other", "/worktree confirm 2"), ("Keep", "/worktree")]), cx);
    press("d", cx);
    assert_eq!(ran.take(), ["/worktree confirm 2"]);
}

#[gpui_kit::test]
fn nothing_runs_while_an_answer_is_waited_for(cx: &mut TestAppContext) {
    let (replies, ran, cx) = stage(cx);
    show(&replies, "/todos", choices(&[("[ ] one", "/todos cycle 1"), ("Delete", "/todos delete 1"), ("[ ] two", "/todos cycle 2"), ("Delete", "/todos delete 2")]), cx);
    cx.update(|_, cx| replies.update(cx, |replies, cx| replies.wait(true, "", cx)));
    press("space enter d", cx);
    assert!(ran.borrow().is_empty());
    cx.update(|_, cx| replies.update(cx, |replies, cx| replies.wait(false, "", cx)));
    cx.run_until_parked();
    // The arrows pass over what deletes; the letters act on the task of the row.
    press("down d", cx);
    press("space", cx);
    assert_eq!(ran.take(), ["/todos delete 2", "/todos cycle 2"]);
}

#[gpui_kit::test]
fn effort_is_staged_and_run_at_once(cx: &mut TestAppContext) {
    let (replies, ran, cx) = stage(cx);
    let mut levels = choices(&[("low", "/effort low"), ("✓ high", "/effort high"), ("max", "/effort max")]);
    levels["text"] = json!("Effort · Ultracode: off");
    show(&replies, "/effort", levels, cx);
    press("left tab enter", cx);
    press("3 enter", cx);
    assert_eq!(ran.take(), ["/effort low save on", "/effort max session on"]);
}

#[gpui_kit::test]
fn the_message_field_closes_the_dialog_without_being_told_so(cx: &mut TestAppContext) {
    let (replies, ran, cx) = stage(cx);
    show(&replies, "/help", json!({"text": "help"}), cx);
    assert!(cx.update(|_, cx| replies.read(cx).open.is_some()));
    cx.update(|window, cx| replies.update(cx, |replies, cx| replies.show(None, window, cx)));
    cx.run_until_parked();
    assert!(ran.borrow().is_empty() && !cx.update(|_, cx| replies.read(cx).open.is_some()));
}

#[gpui_kit::test]
fn the_output_of_a_terminal_has_the_keys_once_it_shows(cx: &mut TestAppContext) {
    let (replies, ran, cx) = stage(cx);
    let tasks = json!({
        "text": "",
        "tasks": [{"id": "bt-1", "kind": "shell", "status": "running", "summary": "Report"}],
        "choices": [{"label": "View", "command": "/tasks show shell bt-1"}, {"label": "Stop", "command": "/tasks stop shell bt-1"}],
    });
    show(&replies, "/tasks", tasks, cx);
    press("enter", cx);
    assert_eq!(ran.take(), ["/tasks show shell bt-1"]);
    let waits = |waits, cx: &mut VisualTestContext| {
        cx.update(|_, cx| replies.update(cx, |replies, cx| replies.wait(waits, "", cx)));
        cx.run_until_parked();
    };
    waits(true, cx);
    // The answer comes before its command has ended.
    let panel = Panel::new("/tasks show shell bt-1", Rc::new(serde_json::from_value(json!({"text": "one", "choices": [{"label": "Back", "command": "/tasks"}]})).unwrap()));
    cx.update(|window, cx| replies.update(cx, |replies, cx| replies.show(Some(panel), window, cx)));
    waits(false, cx);
    press("x", cx);
    assert_eq!(ran.take(), ["/tasks stop shell bt-1"]);
}
