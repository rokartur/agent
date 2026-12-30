use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::base::Root;
use gpui_kit::{KeyUpEvent, Keystroke, TestAppContext, VisualTestContext};
use serde_json::{Value, json};

use super::*;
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
