//! What the sidebar does in a window over a real store: clicks, keys, drags, and what the index keeps of them.

use std::cell::RefCell;
use std::sync::Mutex;

use ade_core::store::{Section, SessionMeta, Store};
use ade_host::shell::AppHandle;
use gpui_kit::base::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, TestAppContext, VisualTestContext, point, size};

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
        app.manage(Mutex::new(store));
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
        let shown = cx.new(|_| Shown { session: Some("a".into()), sidebar: true, sidebar_width: 256., ..Shown::default() });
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

    fn drag(&self, from: Point<Pixels>, to: &[Point<Pixels>], cx: &mut VisualTestContext) {
        cx.simulate_event(MouseDownEvent { position: from, button: MouseButton::Left, modifiers: Modifiers::none(), click_count: 1, first_mouse: false });
        for at in to {
            // The drag starts with the first move and the list draws its boundaries; the next one aims.
            for step in [point(px(1.), px(0.)), point(px(0.), px(0.))] {
                cx.simulate_event(MouseMoveEvent { position: *at + step, pressed_button: Some(MouseButton::Left), modifiers: Modifiers::none() });
                self.draw(cx);
            }
        }
        let position = *to.last().unwrap();
        cx.simulate_event(MouseUpEvent { position, button: MouseButton::Left, modifiers: Modifiers::none(), click_count: 1 });
    }

    fn kept(&self, id: &str) -> SessionMeta {
        self.app.state::<Mutex<Store>>().lock().unwrap().session(id).unwrap_or_default()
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
    cx.simulate_keystrokes("down down up enter");
    bar.until(cx, "b opens again", |bar, _| bar.went.borrow().iter().filter(|go| matches!(go, Go::Session(id) if id == "b")).count() == 2);
    cx.simulate_keystrokes("end enter");
    bar.until(cx, "c opens", |bar, cx| bar.shown.read_with(cx, |shown, _| shown.session.as_deref() == Some("c")));
}

#[gpui_kit::test]
fn settle_files_a_thread_under_its_shelf_and_undo_brings_it_back(cx: &mut TestAppContext) {
    let (bar, cx) = three(cx);
    bar.lists(&["a", "b", "c"], cx);
    bar.point("row:b", cx);
    bar.press("settle", cx);
    bar.until(cx, "b settled", |bar, _| bar.settled("b"));
    bar.until(cx, "the shelf", |bar, cx| bar.keys(cx).contains(&"shelf:settled".to_string()));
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
fn picked_threads_archive_together_and_one_undo_restores_them(cx: &mut TestAppContext) {
    let (bar, cx) = three(cx);
    bar.lists(&["a", "b", "c"], cx);
    let command = if cfg!(target_os = "macos") { Modifiers::command() } else { Modifiers::control() };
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
    let (b, c) = (bar.center("row:b", cx), bar.center("row:c", cx));
    cx.simulate_event(MouseDownEvent { position: from, button: MouseButton::Left, modifiers: Modifiers::none(), click_count: 1, first_mouse: false });
    cx.simulate_event(MouseMoveEvent { position: c, pressed_button: Some(MouseButton::Left), modifiers: Modifiers::none() });
    cx.simulate_keystrokes("escape");
    cx.simulate_event(MouseUpEvent { position: c, button: MouseButton::Left, modifiers: Modifiers::none(), click_count: 1 });
    cx.run_until_parked();
    assert!(!["a", "b", "c"].iter().any(|id| bar.settled(id)));
    bar.point("row:a", cx);
    let from = cx.update(|window, _| window.find("settle").bounds().center());
    bar.drag(from, &[b, c], cx);
    bar.until(cx, "all settled", |bar, _| ["a", "b", "c"].iter().all(|id| bar.settled(id)));
}

#[gpui_kit::test]
fn a_drag_puts_a_thread_above_the_row_it_lands_on(cx: &mut TestAppContext) {
    let (bar, cx) = three(cx);
    bar.lists(&["a", "b", "c"], cx);
    let (from, to) = (bar.center("row:c", cx), bar.center("row:a", cx));
    bar.drag(from, &[to], cx);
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
    cx.run_until_parked();
    assert_eq!(bar.kept("b").id, "b");
    delete(cx);
    bar.press("answer", cx);
    bar.until(cx, "b is gone", |bar, _| bar.kept("b").id.is_empty());
    bar.lists(&["a", "c"], cx);
}

#[gpui_kit::test]
fn a_search_without_a_match_says_so_and_escape_empties_it(cx: &mut TestAppContext) {
    let (bar, cx) = three(cx);
    bar.lists(&["a", "b", "c"], cx);
    bar.sidebar.update_in(cx, |sidebar, window, cx| sidebar.search.update(cx, |search, cx| search.focus(window, cx)));
    bar.draw(cx);
    cx.simulate_input("nothing like it");
    bar.lists(&[], cx);
    cx.simulate_keystrokes("escape");
    bar.lists(&["a", "b", "c"], cx);
}

#[gpui_kit::test]
fn a_thread_in_the_folded_shelf_leaves_the_keyboard_on_the_next_row(cx: &mut TestAppContext) {
    let (bar, cx) = three(cx);
    bar.lists(&["a", "b", "c"], cx);
    bar.click("row:b", Modifiers::none(), cx);
    bar.sidebar.update_in(cx, |sidebar, window, cx| sidebar.settle(vec!["b".into()], window, cx));
    bar.lists(&["a", "c"], cx);
    cx.simulate_keystrokes("enter");
    bar.until(cx, "c opens", |bar, cx| bar.shown.read_with(cx, |shown, _| shown.session.as_deref() == Some("c")));
}
