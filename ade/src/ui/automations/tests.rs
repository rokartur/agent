//! The pages of automations in a window: the task form over a real engine in a folder of its own, and the keys of the
//! Workflows page and of `/workflows` over answers made here.

use std::time::Duration;

use ade_core::policy::Policy;
use ade_host::automations::model::{Definition, ListenerView, Run, RunStatus, Settings, View};
use ade_host::automations::{Automations, automation_task_enable, automations_view};
use ade_host::ipc::SessionReply;
use ade_host::shell::AppHandle;
use gpui_kit::base::Root;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{AnyWindowHandle, App, Entity, TestAppContext, Window, size};
use serde_json::json;

use super::model::tests::{question, run};
use super::parts::KEY;
use super::tasks::ScheduledTasks;
use super::{WorkflowsPage, session_workflows};
use crate::look::page::px;
use crate::look::{self, Choice};
use crate::query;
use crate::ui::kit;
use crate::ui::kit::dialog::any_open;

pub fn open<V: Render>(cx: &mut TestAppContext, ready: impl FnOnce(&AppHandle), view: impl FnOnce(&mut Window, &mut App) -> Entity<V>) -> (AppHandle, AnyWindowHandle, Entity<V>) {
    let app = crate::host::tests::host(cx, ready);
    cx.update(kit::install);
    let mut shown = None;
    let window = cx.open_window(size(px(1100.), px(1400.)), |window, cx| {
        look::install(Choice { reduced_motion: true, ..Choice::default() }, window, cx);
        let view = view(window, cx);
        shown = Some(view.clone());
        Root::new(view, window, cx)
    });
    (app, window.into(), shown.expect("the window drew its view"))
}

/// The host's calls run on threads of their own, which the test's clock does not know.
#[track_caller]
pub fn until(window: AnyWindowHandle, cx: &mut TestAppContext, what: impl Fn(&mut Window, &mut App) -> bool) {
    cx.executor().allow_parking();
    // Long enough for git on a machine that runs every other test at the same time.
    let started = std::time::Instant::now();
    while started.elapsed() < Duration::from_secs(15) {
        // What closes is there until its movement is over.
        cx.executor().advance_clock(Duration::from_millis(16));
        cx.run_until_parked();
        let there = cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            what(window, cx)
        });
        if there.unwrap() {
            return;
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    let seen = cx.update_window(window, |_, window, _| gpui_kit::base::test_support::snapshots(window)).unwrap();
    let said = |found: &gpui_kit::test::ElementSnapshot| {
        format!("{:?} {:?} value {:?}, focused {:?}, selected {:?}, disabled {:?}", found.path().last(), found.label(), found.value(), found.try_focused(), found.selected(), found.disabled())
    };
    panic!("it never came; the window shows\n{}", seen.iter().map(said).collect::<Vec<_>>().join("\n"));
}

pub fn act(window: AnyWindowHandle, cx: &mut TestAppContext, act: impl FnOnce(&mut Window, &mut App)) {
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        act(window, cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
}

/// Clicks into the field of that name and types.
pub fn fill(name: &str, text: &str, window: &mut Window, cx: &mut App) {
    let at = window.find_by_label(name).bounds().center();
    window.drag(at, at, cx);
    window.input(text, cx);
}

#[gpui_kit::test]
async fn a_task_is_written_in_its_form_and_paused_in_its_row(cx: &mut TestAppContext) {
    let home = tempfile::tempdir().unwrap();
    let site = home.path().to_str().unwrap().to_string();
    let automations = Automations::open(home.path(), &Policy::default());
    let (app, window, _) = open(
        cx,
        |app| {
            app.manage(automations);
        },
        |_, cx| cx.new(|cx| ScheduledTasks::new(Some(site.clone()), Vec::new(), None, cx)),
    );
    until(window, cx, |window, _| window.try_find("new-task").is_some_and(|button| button.disabled() != Some(true)));
    act(window, cx, |window, cx| window.click("new-task", cx));
    // Without a name nothing is saved, and the field says why.
    act(window, cx, |window, cx| window.click("save", cx));
    act(window, cx, |window, cx| {
        assert!(any_open(window, cx));
        fill("Name", "Morning check", window, cx);
        fill("Prompt", "Check CI", window, cx);
        window.click(("day", 1_usize), cx);
    });
    // What was typed reaches the form once the window is done with the keys.
    act(window, cx, |window, cx| window.click("save", cx));
    until(window, cx, |window, cx| !any_open(window, cx) && window.try_find(("enabled", 0_usize)).is_some());
    // The form that leaves still lies over the list.
    until(window, cx, |window, _| window.try_find("save").is_none());
    let read = |app: &AppHandle| ade_host::shell::task::block_on(automations_view(app.clone())).unwrap().tasks;
    let tasks = read(&app);
    assert_eq!((tasks.len(), tasks[0].task.title.as_str(), tasks[0].task.prompt.as_str(), tasks[0].task.project.as_str()), (1, "Morning check", "Check CI", &*site));
    assert!(tasks[0].task.enabled);
    act(window, cx, |window, cx| window.click(("enabled", 0_usize), cx));
    until(window, cx, |_, _| !read(&app)[0].task.enabled);
    // A change made elsewhere shows by itself.
    ade_host::shell::task::block_on(automation_task_enable(app.clone(), tasks[0].task.id.clone(), true)).unwrap();
    until(window, cx, |window, _| window.find(("enabled", 0_usize)).checked() == Some(true));
    // The list of what starts a task opens over the form with a prompt being written.
    act(window, cx, |window, cx| window.click("new-task", cx));
    act(window, cx, |window, cx| fill("Prompt", "Look at {{body.ref}}", window, cx));
    act(window, cx, |window, cx| window.click("kind", cx));
    until(window, cx, |window, _| window.try_find(("option", 4_usize)).is_some());
    act(window, cx, |window, cx| window.click(("option", 4_usize), cx));
    until(window, cx, |window, _| window.find("kind").value() == Some("Webhook"));
}

/// Answers for the Workflows page, which it then finds under their keys.
fn answers(runs: Vec<Run>, cx: &mut App) -> impl Sized + use<> {
    let view = View {
        tasks: Vec::new(),
        settings: Settings { workflows: true, ..Settings::default() },
        listener: ListenerView { running: false, origin: None, error: None },
        webhook_denial: None,
        utc_offset_minutes: 0,
        revision: 1,
    };
    (
        query::query(format!("{KEY}/view"), move |_| std::future::ready(Ok(view.clone())), cx),
        query::query(format!("{KEY}/definitions"), |_| std::future::ready(Ok(Vec::<Definition>::new())), cx),
        query::query(format!("{KEY}/runs/workflows"), move |_| std::future::ready(Ok(runs.clone())), cx),
    )
}

#[gpui_kit::test]
async fn the_keys_of_the_workflows_page_move_pick_and_answer(cx: &mut TestAppContext) {
    let asked = |id: &str| Run { question: Some(question()), ..run(id, RunStatus::Waiting) };
    let runs = vec![asked("one"), asked("two"), run("done", RunStatus::Succeeded)];
    let mut held = None;
    let (_, window, page) = open(
        cx,
        |_| {},
        |window, cx| {
            held = Some(answers(runs, cx));
            cx.new(|cx| WorkflowsPage::new(None, window, cx))
        },
    );
    // It opens on the two that wait.
    until(window, cx, |window, _| window.try_find(("workflow-run", 1_usize)).is_some());
    act(window, cx, |window, cx| {
        assert!(window.try_find(("workflow-run", 2_usize)).is_none());
        gpui_kit::Focusable::focus_handle(page.read(cx), cx).focus(window, cx);
        window.press("j", cx);
        window.render_frame(cx);
        assert_eq!(window.find(("workflow-run", 1_usize)).selected(), Some(true));
        assert_eq!(window.find("send").disabled(), Some(true));
        // "Hold" needs a reason, "Ship" does not.
        window.press("2", cx);
        window.render_frame(cx);
        assert_eq!(window.find("send").disabled(), Some(true));
        window.press("1", cx);
        window.render_frame(cx);
        assert_ne!(window.find("send").disabled(), Some(true));
        window.press("k", cx);
        window.render_frame(cx);
        assert_eq!(window.find("send").disabled(), Some(true), "a pick is for the run it was made on");
        window.click(("workflow-tab", 1_usize), cx);
        window.render_frame(cx);
        assert!(window.try_find(("workflow-run", 2_usize)).is_some());
        window.click(("workflow-tab", 2_usize), cx);
        window.render_frame(cx);
        assert!(window.try_find("new-workflow").is_some());
    });
}

#[gpui_kit::test]
async fn escape_and_the_arrows_walk_the_runs_of_a_session(cx: &mut TestAppContext) {
    struct Empty;
    impl Render for Empty {
        fn render(&mut self, _: &mut Window, _: &mut gpui_kit::Context<Empty>) -> impl IntoElement {
            gpui_kit::div()
        }
    }
    let reply: SessionReply = serde_json::from_value(json!({
        "text": "1 workflow", "choices": [{ "label": "", "command": "/workflows save wf-1" }, { "label": "", "command": "/workflows personal wf-1" }],
        "started": false, "reloading": false,
        "workflows": [{ "id": "wf-1", "name": "audit", "summary": "", "status": "done", "description": "", "logs": [],
            "phases": [{ "title": "Read", "summary": "", "steps": [{ "label": "one", "summary": "", "status": "done", "agent": "a1" }] }] }],
    }))
    .unwrap();
    let (_, window, _) = open(cx, |_| {}, |_, cx| cx.new(|_| Empty));
    act(window, cx, |window, cx| drop(session_workflows::open("s1".into(), std::rc::Rc::new(reply), None, |_, _| {}, window, cx)));
    let focused = |window: &Window| {
        let is = |id: (&'static str, usize)| window.try_find(id).and_then(|found| found.focused()) == Some(true);
        // A place has the focus with everything in it, so the innermost one counts.
        [("run", 0), ("phase", 0), ("step", 0)].into_iter().rposition(is)
    };
    act(window, cx, |window, cx| {
        assert_eq!(focused(window), Some(0));
        for (key, at) in [("right", 1), ("enter", 2), ("down", 2), ("escape", 1), ("left", 0), ("right", 1)] {
            window.press(key, cx);
            window.render_frame(cx);
            assert_eq!(focused(window), Some(at), "after {key}");
        }
        // S asks where to save, Tab goes between the two answers, and Escape only leaves the question.
        window.press("s", cx);
        window.render_frame(cx);
        assert_eq!(window.find("project").focused(), Some(true));
        window.press("tab", cx);
        window.render_frame(cx);
        assert_eq!(window.find("personal").focused(), Some(true));
        window.press("tab", cx);
        window.render_frame(cx);
        assert_eq!(window.find("project").focused(), Some(true));
        window.press("escape", cx);
        window.render_frame(cx);
        assert!(window.try_find("project").is_none());
        assert_eq!(focused(window), Some(0));
        window.press("escape", cx);
    });
    act(window, cx, |window, cx| assert!(!any_open(window, cx)));
}
