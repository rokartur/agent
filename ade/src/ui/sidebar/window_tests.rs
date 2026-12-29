//! What the sidebar does in a window over a real store: clicks, keys, drags, and what the index keeps of them.

use std::cell::RefCell;
use std::sync::Mutex;

use ade_core::store::{Section, SessionMeta, Store};
use ade_host::shell::AppHandle;
use gpui_kit::base::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{KeyUpEvent, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, TestAppContext, VisualTestContext, point, px, size};
use serde_json::json;

use super::*;
use crate::look::{self, Choice};
use crate::ui::kit;
use crate::ui::nav::Go;

struct Bar {
    _home: tempfile::TempDir,
    app: AppHandle,
    sidebar: Entity<Sidebar>,
    shown: Entity<Shown>,
    went: Rc<RefCell<Vec<Go>>>,
}

fn meta(id: &str, updated: u64) -> SessionMeta {
    SessionMeta { id: id.into(), title: id.to_uppercase(), cwd: "/work/app".into(), project: "/work/app".into(), updated, ..SessionMeta::default() }
}

/// Three idle threads in one folder, `a` the newest and open, listed by attention.
fn three(cx: &mut TestAppContext) -> (Bar, &mut VisualTestContext) {
    open([meta("a", 3), meta("b", 2), meta("c", 1)], Value::Null, cx)
}

fn open(sessions: impl IntoIterator<Item = SessionMeta>, prefs: Value, cx: &mut TestAppContext) -> (Bar, &mut VisualTestContext) {
    let home = tempfile::tempdir().unwrap();
    // Each test has a process of its own under nextest, and the host reads some files below the home.
    unsafe { std::env::set_var("HOME", home.path()) };
    let root = home.path().join(".agents/app");
    std::fs::create_dir_all(&root).unwrap();
    let mut store = Store::open(&root).unwrap();
    for session in sessions {
        store.save_session(session).unwrap();
    }
    if let Value::Object(prefs) = prefs {
        for (name, value) in prefs {
            store.set_key(None, &["sidebar", &name], Some(value)).unwrap();
        }
    }
    let app = crate::host::tests::host(cx, |app| {
        app.manage(ade_host::sidebar::Missing(Default::default()));
        app.manage(ade_host::linked_hosts::LinkedHosts::open(&root, &store.policy));
        app.manage(Mutex::new(store));
        app.manage(ade_host::updates::init(app, &root, false));
        app.manage(ade_host::providers::Probes::default());
        app.manage(ade_host::ipc::Sessions::default());
        app.manage(bots::Bots::open(&root));
        app.manage(ade_host::background::Background::default());
        app.manage(ade_host::environments::Environments::default());
        app.manage(ade_host::worktrees::Worktrees::default());
        app.manage(ade_host::term::Terminals::default());
    });
    cx.executor().allow_parking();
    cx.update(kit::install);
    let went = Rc::<RefCell<Vec<Go>>>::default();
    let heard = went.clone();
    let mut made = None;
    let window = cx.open_window(size(px(257.), px(700.)), |window, cx| {
        look::install(Choice { reduced_motion: true, ..Choice::default() }, window, cx);
        let shown = cx.new(|_| Shown { session: Some("a".into()), sidebar: true, ..Shown::default() });
        let follows = shown.clone();
        nav::serve(window, shown.clone(), cx, move |go, _, cx| {
            if let Go::Session(id) = &go {
                follows.update(cx, |shown, cx| {
                    shown.session = Some(id.clone());
                    cx.notify();
                });
            }
            heard.borrow_mut().push(go);
        });
        let sidebar = cx.new(|cx| Sidebar::new(window, cx));
        made = Some((sidebar.clone(), shown));
        Root::new(sidebar, window, cx)
    });
    let (sidebar, shown) = made.unwrap();
    let cx = Box::leak(Box::new(VisualTestContext::from_window(window.into(), cx)));
    let bar = Bar { _home: home, app, sidebar, shown, went };
    bar.sidebar.update_in(cx, |sidebar, window, cx| sidebar.show(|view| view.by_project = false, window, cx));
    (bar, cx)
}

impl Bar {
    /// The host's calls run on threads of their own, which the test's clock does not know.
    fn until(&self, cx: &mut VisualTestContext, says: &str, what: impl Fn(&Bar, &mut VisualTestContext) -> bool) {
        for _ in 0..1000 {
            cx.run_until_parked();
            if what(self, cx) {
                return;
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        panic!("it never came: {says}; the list is {:?}", self.keys(cx));
    }

    fn keys(&self, cx: &mut VisualTestContext) -> Vec<String> {
        self.sidebar.read_with(cx, |sidebar, _| sidebar.facts.keys.clone())
    }

    /// The threads the list shows, top to bottom.
    fn rows(&self, cx: &mut VisualTestContext) -> Vec<String> {
        self.keys(cx).iter().filter_map(|key| key.strip_prefix("row:")).map(str::to_string).collect()
    }

    fn lists(&self, rows: &[&str], cx: &mut VisualTestContext) {
        self.until(cx, &format!("{rows:?}"), |bar, cx| bar.rows(cx) == rows);
        self.draw(cx);
    }

    fn draw(&self, cx: &mut VisualTestContext) {
        cx.update(|window, cx| window.render_frame(cx));
        cx.run_until_parked();
    }

    fn center(&self, key: &str, cx: &mut VisualTestContext) -> Point<Pixels> {
        self.sidebar.read_with(cx, |sidebar, _| sidebar.list.bounds(key)).center()
    }

    fn click(&self, key: &str, modifiers: Modifiers, cx: &mut VisualTestContext) {
        let at = self.center(key, cx);
        cx.simulate_mouse_move(at, None, modifiers);
        cx.simulate_click(at, modifiers);
    }

    /// Clicks a button by its id; one of a row must be under the pointer or have the keyboard first.
    fn press(&self, id: &'static str, cx: &mut VisualTestContext) {
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.click(id, cx);
        });
        cx.run_until_parked();
    }

    fn point(&self, key: &str, cx: &mut VisualTestContext) {
        let at = self.center(key, cx);
        cx.simulate_mouse_move(at, None, Modifiers::none());
        self.draw(cx);
    }

    /// Enter on what has the keyboard, which is a click once the key is let go.
    fn enter(&self, cx: &mut VisualTestContext) {
        cx.simulate_keystrokes("enter");
        cx.simulate_event(KeyUpEvent { keystroke: Keystroke::parse("enter").unwrap() });
    }

    /// Drags over the lines with these keys and lets go on the last.
    fn drag(&self, from: Point<Pixels>, over: &[&str], cx: &mut VisualTestContext) {
        cx.simulate_event(MouseDownEvent { position: from, button: MouseButton::Left, modifiers: Modifiers::none(), click_count: 1, first_mouse: false });
        for key in over {
            // The drag starts with the first move and the list draws its boundaries, which moves the lines; the next aims.
            for step in [point(px(1.), px(0.)), point(px(0.), px(0.))] {
                let position = self.center(key, cx) + step;
                cx.simulate_event(MouseMoveEvent { position, pressed_button: Some(MouseButton::Left), modifiers: Modifiers::none() });
                self.draw(cx);
            }
        }
        let position = self.center(over.last().unwrap(), cx);
        cx.simulate_event(MouseUpEvent { position, button: MouseButton::Left, modifiers: Modifiers::none(), click_count: 1 });
    }

    fn kept(&self, id: &str) -> SessionMeta {
        self.app.state::<Mutex<Store>>().lock().unwrap().session(id).unwrap_or_default()
    }

    fn group_of(&self, id: &str) -> Value {
        let views = ade_host::sidebar::views::sidebar_views_state(self.app.state());
        views.sessions.iter().find(|view| view.id == id).map(|view| view.sidebar["group"].clone()).unwrap_or_default()
    }

    fn settled(&self, id: &str) -> bool {
        self.kept(id).section == Section::Settled
    }
}

#[gpui_kit::test]
fn a_click_opens_a_thread_and_the_arrows_walk_the_rows(cx: &mut TestAppContext) {
    let (bar, cx) = three(cx);
    bar.lists(&["a", "b", "c"], cx);
    bar.click("row:b", Modifiers::none(), cx);
    bar.until(cx, "b opens", |bar, cx| bar.shown.read_with(cx, |shown, _| shown.session.as_deref() == Some("b")));
    cx.simulate_keystrokes("down up");
    bar.enter(cx);
    bar.until(cx, "b opens again", |bar, _| bar.went.borrow().iter().filter(|go| matches!(go, Go::Session(id) if id == "b")).count() == 2);
    // The Settled shelf is the line under the last thread.
    cx.simulate_keystrokes("down down up");
    bar.enter(cx);
    bar.until(cx, "c opens", |bar, cx| bar.shown.read_with(cx, |shown, _| shown.session.as_deref() == Some("c")));
}

#[gpui_kit::test]
fn settle_files_a_thread_under_its_shelf_and_undo_brings_it_back(cx: &mut TestAppContext) {
    let (bar, cx) = three(cx);
    bar.lists(&["a", "b", "c"], cx);
    bar.point("row:b", cx);
    bar.press("settle", cx);
    bar.until(cx, "b settled", |bar, _| bar.settled("b"));
    bar.lists(&["a", "c"], cx);
    bar.until(cx, "the undo", |bar, cx| bar.sidebar.read_with(cx, |sidebar, _| sidebar.undo.is_some()));
    bar.sidebar.update_in(cx, |sidebar, window, cx| sidebar.run(&"ade::UndoThreadChange".into(), window, cx));
    bar.until(cx, "b back", |bar, _| !bar.settled("b"));
    bar.lists(&["a", "b", "c"], cx);
}

#[gpui_kit::test]
fn f2_renames_the_focused_thread_and_escape_keeps_its_title(cx: &mut TestAppContext) {
    let (bar, cx) = three(cx);
    bar.lists(&["a", "b", "c"], cx);
    bar.click("row:b", Modifiers::none(), cx);
    cx.run_until_parked();
    cx.simulate_keystrokes("f2");
    cx.simulate_input("Not this");
    cx.simulate_keystrokes("escape");
    assert!(bar.sidebar.read_with(cx, |sidebar, _| sidebar.renaming.is_none()));
    bar.draw(cx);
    cx.simulate_keystrokes("f2");
    cx.simulate_input("New name");
    cx.simulate_keystrokes("enter");
    bar.until(cx, "the name", |bar, _| bar.kept("b").title == "New name");
}

#[gpui_kit::test]
fn escape_leaves_the_name_of_a_double_clicked_thread_while_the_pointer_rests_on_it(cx: &mut TestAppContext) {
    let (bar, cx) = three(cx);
    bar.lists(&["a", "b", "c"], cx);
    bar.point("row:b", cx);
    let position = bar.center("row:b", cx);
    for click_count in [1, 2] {
        cx.simulate_event(MouseDownEvent { position, button: MouseButton::Left, modifiers: Modifiers::none(), click_count, first_mouse: false });
        cx.simulate_event(MouseUpEvent { position, button: MouseButton::Left, modifiers: Modifiers::none(), click_count });
    }
    bar.draw(cx);
    cx.simulate_input("Not this");
    // The thread's card opens after 500 ms.
    cx.executor().advance_clock(Duration::from_millis(600));
    bar.draw(cx);
    cx.simulate_keystrokes("escape");
    assert!(bar.sidebar.read_with(cx, |sidebar, _| sidebar.renaming.is_none()));
    assert_ne!(bar.kept("b").title, "Not this");
}

#[gpui_kit::test]
fn picked_threads_archive_together_and_one_undo_restores_them(cx: &mut TestAppContext) {
    let (bar, cx) = three(cx);
    bar.lists(&["a", "b", "c"], cx);
    let command = if cfg!(target_os = "macos") { Modifiers::command() } else { Modifiers::control() };
    bar.shown.update(cx, |shown, cx| {
        // The first pick would take the open thread along.
        shown.session = None;
        cx.notify();
    });
    bar.draw(cx);
    bar.click("row:b", command, cx);
    bar.click("row:c", Modifiers::shift(), cx);
    assert_eq!(bar.sidebar.read_with(cx, |sidebar, _| sidebar.picked.clone()), ["b", "c"]);
    assert!(bar.went.borrow().is_empty());
    bar.press("archive-selected", cx);
    bar.until(cx, "both archived", |bar, _| bar.kept("b").archived && bar.kept("c").archived);
    bar.lists(&["a"], cx);
    bar.until(cx, "the undo", |bar, cx| bar.sidebar.read_with(cx, |sidebar, _| sidebar.undo.is_some()));
    bar.sidebar.update_in(cx, |sidebar, window, cx| sidebar.run(&"ade::UndoThreadChange".into(), window, cx));
    bar.until(cx, "both back", |bar, _| !bar.kept("b").archived && !bar.kept("c").archived);
}

#[gpui_kit::test]
fn a_press_on_settle_swept_over_rows_settles_them_all_and_escape_drops_it(cx: &mut TestAppContext) {
    let (bar, cx) = three(cx);
    bar.lists(&["a", "b", "c"], cx);
    bar.point("row:a", cx);
    let from = cx.update(|window, _| window.find("settle").bounds().center());
    let c = bar.center("row:c", cx);
    cx.simulate_event(MouseDownEvent { position: from, button: MouseButton::Left, modifiers: Modifiers::none(), click_count: 1, first_mouse: false });
    cx.simulate_event(MouseMoveEvent { position: c, pressed_button: Some(MouseButton::Left), modifiers: Modifiers::none() });
    cx.simulate_keystrokes("escape");
    cx.simulate_event(MouseUpEvent { position: c, button: MouseButton::Left, modifiers: Modifiers::none(), click_count: 1 });
    cx.run_until_parked();
    assert!(!["a", "b", "c"].iter().any(|id| bar.settled(id)));
    bar.point("row:a", cx);
    let from = cx.update(|window, _| window.find("settle").bounds().center());
    bar.drag(from, &["row:b", "row:c"], cx);
    bar.until(cx, "all settled", |bar, _| ["a", "b", "c"].iter().all(|id| bar.settled(id)));
}

#[gpui_kit::test]
fn a_drag_puts_a_thread_above_the_row_it_lands_on(cx: &mut TestAppContext) {
    let (bar, cx) = three(cx);
    bar.lists(&["a", "b", "c"], cx);
    bar.drag(bar.center("row:c", cx), &["row:a"], cx);
    bar.lists(&["c", "a", "b"], cx);
}

#[gpui_kit::test]
fn delete_asks_first_and_cancel_changes_nothing(cx: &mut TestAppContext) {
    let (bar, cx) = three(cx);
    bar.lists(&["a", "b", "c"], cx);
    let delete = |cx: &mut VisualTestContext| {
        bar.sidebar.update_in(cx, |sidebar, window, cx| sidebar.delete(vec!["b".into()], window, cx));
        bar.until(cx, "the question", |_, cx| cx.update(|window, cx| kit::dialog::any_open(window, cx)));
        bar.draw(cx);
    };
    delete(cx);
    cx.simulate_keystrokes("escape");
    bar.draw(cx);
    cx.executor().advance_clock(Duration::from_millis(300));
    bar.draw(cx);
    assert_eq!(bar.kept("b").id, "b");
    delete(cx);
    bar.press("answer", cx);
    bar.until(cx, "b is gone", |bar, _| bar.kept("b").id.is_empty());
    bar.lists(&["a", "c"], cx);
}

#[gpui_kit::test]
fn a_thread_in_the_folded_shelf_leaves_the_keyboard_on_the_next_row(cx: &mut TestAppContext) {
    let (bar, cx) = three(cx);
    bar.lists(&["a", "b", "c"], cx);
    // The open thread would stay in sight under the folded shelf, so `b` only gets the keyboard.
    bar.click("row:a", Modifiers::none(), cx);
    cx.simulate_keystrokes("down");
    bar.sidebar.update_in(cx, |sidebar, window, cx| sidebar.settle(vec!["b".into()], window, cx));
    bar.lists(&["a", "c"], cx);
    bar.enter(cx);
    bar.until(cx, "c opens", |bar, cx| bar.shown.read_with(cx, |shown, _| shown.session.as_deref() == Some("c")));
}

#[gpui_kit::test]
fn shift_f10_opens_the_focused_rows_menu_and_the_arrows_reach_its_entries(cx: &mut TestAppContext) {
    let (bar, cx) = three(cx);
    bar.lists(&["a", "b", "c"], cx);
    bar.click("row:a", Modifiers::none(), cx);
    cx.simulate_keystrokes("down shift-f10");
    bar.draw(cx);
    // It opens on its first entry, Pin; Snooze and Settle follow.
    cx.simulate_keystrokes("down down enter");
    bar.until(cx, "b settled", |bar, _| bar.settled("b"));
    bar.lists(&["a", "c"], cx);
}

#[gpui_kit::test]
fn left_folds_and_right_unfolds_the_threads_under_one(cx: &mut TestAppContext) {
    let child = SessionMeta { parent: "root".into(), ..meta("child", 2) };
    let (bar, cx) = open([meta("root", 3), child, meta("last", 1)], Value::Null, cx);
    bar.lists(&["root", "child", "last"], cx);
    bar.click("row:root", Modifiers::none(), cx);
    // Asked twice it changes once, and the keyboard stays on the parent.
    cx.simulate_keystrokes("left left");
    bar.lists(&["root", "last"], cx);
    cx.simulate_keystrokes("right right");
    bar.lists(&["root", "child", "last"], cx);
    cx.simulate_keystrokes("down");
    bar.enter(cx);
    bar.until(cx, "the child opens", |bar, cx| bar.shown.read_with(cx, |shown, _| shown.session.as_deref() == Some("child")));
}

#[gpui_kit::test]
fn cards_stand_55_px_apart_and_the_shelves_at_the_bottom(cx: &mut TestAppContext) {
    let settled = SessionMeta { section: Section::Settled, ..meta("s", 1) };
    let (bar, cx) = open([meta("a", 4), meta("b", 3), meta("c", 2), settled], Value::Null, cx);
    bar.lists(&["a", "b", "c"], cx);
    let bounds = |key: &str, cx: &mut VisualTestContext| bar.sidebar.read_with(cx, |sidebar, _| sidebar.list.bounds(key));
    let tops = ["row:a", "row:b", "row:c"].map(|key| bounds(key, cx).top());
    assert_eq!([tops[1] - tops[0], tops[2] - tops[1]], [px(55.); 2]);
    let (shelf, view) = (bounds("shelf:settled", cx), bar.sidebar.read_with(cx, |sidebar, _| sidebar.list.handle.bounds()));
    assert_eq!(view.bottom() - shelf.bottom(), px(8.));
    // Nothing moves once it is laid out.
    bar.draw(cx);
    assert_eq!(bounds("shelf:settled", cx), shelf);
}

#[gpui_kit::test]
fn a_discarded_draft_waits_for_its_undo(cx: &mut TestAppContext) {
    let draft = SessionMeta { title: String::new(), draft: "a draft to throw away".into(), ..meta("d", 2) };
    let (bar, cx) = open([meta("a", 3), draft], Value::Null, cx);
    bar.lists(&["d", "a"], cx);
    bar.sidebar.update_in(cx, |sidebar, window, cx| sidebar.discard("d", window, cx));
    bar.lists(&["a"], cx);
    assert_eq!(bar.kept("d").draft, "a draft to throw away");
    bar.until(cx, "the undo", |bar, cx| bar.sidebar.read_with(cx, |sidebar, _| sidebar.undo.is_some()));
    bar.sidebar.update_in(cx, |sidebar, window, cx| sidebar.run(&"ade::UndoThreadChange".into(), window, cx));
    bar.lists(&["d", "a"], cx);
}

#[gpui_kit::test]
fn the_scope_narrows_the_list_to_a_project(cx: &mut TestAppContext) {
    let other = SessionMeta { cwd: "/work/site".into(), project: "/work/site".into(), ..meta("b", 2) };
    let (bar, cx) = open([meta("a", 3), other], json!({ "projectScope": ["/work/site"] }), cx);
    bar.lists(&["b"], cx);
    cx.update(|_, cx| prefs::set(prefs::key::PROJECT_SCOPE, json!([]), cx));
    bar.lists(&["a", "b"], cx);
}

#[gpui_kit::test]
fn the_view_options_flip_the_lists_switches_and_close(cx: &mut TestAppContext) {
    let archived = SessionMeta { archived: true, ..meta("old", 1) };
    let (bar, cx) = open([meta("a", 3), meta("b", 2), archived], Value::Null, cx);
    bar.lists(&["a", "b"], cx);
    bar.press("view-options-trigger", cx);
    bar.draw(cx);
    // A letter goes to the first entry that starts with it: Show archived.
    cx.simulate_keystrokes("s enter");
    bar.until(cx, "the archive is listed", |bar, cx| bar.rows(cx).contains(&"old".to_string()));
    assert!(bar.sidebar.read_with(cx, |sidebar, _| sidebar.view.show_archived && !sidebar.view.by_project && !sidebar.chips));
}

#[gpui_kit::test]
fn a_folded_group_hides_its_threads_and_keeps_them_together(cx: &mut TestAppContext) {
    let group = json!({ "id": "g", "name": "Launch", "icon": "🚀", "color": "blue", "collapsed": false, "later": 1 });
    let (bar, cx) = open([meta("a", 3), meta("b", 2), meta("c", 1)], json!({ "threadGroupsEnabled": true, "threadGroups": [group] }), cx);
    bar.lists(&["a", "b", "c"], cx);
    for id in ["a", "c"] {
        let patch = serde_json::from_value(json!({ "group": "g" })).unwrap();
        ade_host::sidebar::views::sidebar_views_update(bar.app.clone(), bar.app.state(), vec![id.into()], patch, None, None, None).unwrap();
    }
    cx.update(|_, cx| crate::query::invalidate(data::VIEWS, cx));
    bar.lists(&["a", "c", "b"], cx);
    bar.sidebar.update_in(cx, |sidebar, _, cx| sidebar.toggle_group("g", cx));
    // The open thread stays in sight.
    bar.lists(&["a", "b"], cx);
    // What a later build keeps with the group stays.
    bar.until(cx, "the group is stored folded", |bar, _| {
        let kept = ade_host::sidebar::views::sidebar_views_state(bar.app.state()).prefs["threadGroups"][0].clone();
        kept["collapsed"] == true && kept["later"] == 1
    });
}

/// A window with room for the dialogs, in which group `g` has the thread `m`.
fn grouped(cx: &mut TestAppContext) -> (Bar, &mut VisualTestContext) {
    let group = json!({ "id": "g", "name": "Launch", "icon": "🚀", "color": "blue", "collapsed": false });
    let (bar, cx) = open([meta("a", 4), meta("b", 3), meta("c", 2), meta("m", 1)], json!({ "threadGroupsEnabled": true, "threadGroups": [group] }), cx);
    cx.simulate_resize(size(px(900.), px(700.)));
    bar.lists(&["a", "b", "c", "m"], cx);
    let patch = serde_json::from_value(json!({ "group": "g" })).unwrap();
    ade_host::sidebar::views::sidebar_views_update(bar.app.clone(), bar.app.state(), vec!["m".into()], patch, None, None, None).unwrap();
    cx.update(|_, cx| crate::query::invalidate(data::VIEWS, cx));
    bar.lists(&["m", "a", "b", "c"], cx);
    (bar, cx)
}

#[gpui_kit::test]
fn picked_threads_dropped_on_a_member_join_its_group_above_it(cx: &mut TestAppContext) {
    let (bar, cx) = grouped(cx);
    bar.sidebar.update_in(cx, |sidebar, _, cx| {
        sidebar.picked = vec!["a".into(), "c".into()];
        cx.notify();
    });
    bar.draw(cx);
    let high = |bar: &Bar, cx: &mut VisualTestContext| bar.sidebar.read_with(cx, |sidebar, _| sidebar.list.bounds("row:m")).size.height;
    let closed = high(&bar, cx);
    let from = bar.center("row:a", cx);
    cx.simulate_event(MouseDownEvent { position: from, button: MouseButton::Left, modifiers: Modifiers::none(), click_count: 1, first_mouse: false });
    // The drag starts with the first move, and the boundaries it draws move the lines.
    for _ in 0..3 {
        let position = bar.center("row:m", cx) + point(px(1.), px(0.));
        cx.simulate_event(MouseMoveEvent { position, pressed_button: Some(MouseButton::Left), modifiers: Modifiers::none() });
        bar.draw(cx);
    }
    assert!(high(&bar, cx) > closed + px(40.), "no gap opens: {:?} after {closed:?}", high(&bar, cx));
    let position = bar.center("row:m", cx);
    cx.simulate_event(MouseUpEvent { position, button: MouseButton::Left, modifiers: Modifiers::none(), click_count: 1 });
    bar.lists(&["a", "c", "m", "b"], cx);
    for id in ["a", "c"] {
        bar.until(cx, "it joins", |bar, _| bar.group_of(id) == "g");
    }
}

#[gpui_kit::test]
fn the_picker_makes_a_group_of_the_name_that_is_typed(cx: &mut TestAppContext) {
    let (bar, cx) = grouped(cx);
    bar.sidebar.update_in(cx, |sidebar, window, cx| sidebar.choose_group(vec!["b".into()], window, cx));
    bar.draw(cx);
    cx.simulate_input("Docs");
    bar.draw(cx);
    cx.simulate_keystrokes("enter");
    bar.until(cx, "b is in a new group", |bar, _| {
        let groups = ade_host::sidebar::views::sidebar_views_state(bar.app.state()).prefs["threadGroups"].clone();
        groups[1]["name"] == "Docs" && groups[1]["id"].is_string() && bar.group_of("b") == groups[1]["id"]
    });
}

#[gpui_kit::test]
fn the_editor_refuses_an_empty_name_and_keeps_what_was_picked(cx: &mut TestAppContext) {
    let (bar, cx) = grouped(cx);
    let group = bar.sidebar.read_with(cx, |sidebar, _| sidebar.facts.prefs.groups[0].clone());
    bar.sidebar.update_in(cx, |sidebar, window, cx| sidebar.edit_group(group, window, cx));
    bar.draw(cx);
    cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-a backspace enter" } else { "ctrl-a backspace enter" });
    bar.draw(cx);
    assert!(cx.update(|window, cx| kit::dialog::any_open(window, cx)));
    cx.simulate_input("Ship");
    bar.press("remove", cx);
    bar.press("save", cx);
    bar.until(cx, "the group is stored", |bar, _| {
        let kept = ade_host::sidebar::views::sidebar_views_state(bar.app.state()).prefs["threadGroups"][0].clone();
        kept["name"] == "Ship" && kept["icon"].is_null() && kept["color"] == "blue"
    });
    assert!(!cx.update(|window, cx| kit::dialog::any_open(window, cx)));
}

#[gpui_kit::test]
fn a_custom_snooze_waits_until_tomorrow_unless_told_otherwise(cx: &mut TestAppContext) {
    let (bar, cx) = three(cx);
    bar.lists(&["a", "b", "c"], cx);
    bar.sidebar.update_in(cx, |sidebar, window, cx| sidebar.ask_snooze(vec!["b".into()], window, cx));
    bar.draw(cx);
    assert!(cx.update(|window, cx| kit::dialog::any_open(window, cx)));
    bar.press("snooze", cx);
    bar.lists(&["a", "c"], cx);
    assert!(!cx.update(|window, cx| kit::dialog::any_open(window, cx)));
}

#[gpui_kit::test]
fn in_the_dark_the_rows_are_tints_of_the_text(cx: &mut TestAppContext) {
    let (_bar, cx) = three(cx);
    cx.update(|_, cx| {
        look::choose(Choice { dark: Some(false), ..Choice::default() }, cx);
        assert_eq!(marks::tones(cx).active, gpui_kit::white());
        look::choose(Choice { dark: Some(true), ..Choice::default() }, cx);
        let tones = marks::tones(cx);
        for (tone, share) in [(tones.active, 0.11), (tones.hover, 0.08), (tones.picked, 0.07)] {
            assert_eq!(tone, look::fade(look::look(cx).foreground, share));
        }
    });
}
