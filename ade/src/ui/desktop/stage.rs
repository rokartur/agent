//! A window over a throwaway host, for the tests of this area and of the palette: what it says, what it was asked to
//! show, and its controls by name.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Mutex;
use std::time::Duration;

use ade_core::store::Store;
use ade_host::shell::AppHandle;
use ade_host::window::SessionInfo;
use gpui_kit::base::Root;
use gpui_kit::prelude::*;
use gpui_kit::{AnyView, App, Context, Entity, KeyUpEvent, Keystroke, TestAppContext, VisualTestContext, Window, div};
use serde_json::Value;

use crate::ui::nav::{self, Go, Shown};
use crate::ui::{data, kit};
use crate::{look, query};

pub struct Stage {
    pub app: AppHandle,
    pub shown: Entity<Shown>,
    went: Rc<RefCell<Vec<Go>>>,
    _root: tempfile::TempDir,
}

struct Page(Option<AnyView>);

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Page>) -> impl IntoElement {
        div().size_full().children(self.0.clone()).child(kit::toast_stack::stack(window, cx))
    }
}

/// Opens the window with `sessions`; `ready` puts more into the host, and `view` is what the window holds.
pub fn stage<'a>(
    cx: &'a mut TestAppContext,
    sessions: Vec<SessionInfo>,
    ready: impl FnOnce(&AppHandle, &std::path::Path),
    view: impl FnOnce(&mut Window, &mut App) -> Option<AnyView>,
) -> (Stage, &'a mut VisualTestContext) {
    // The host answers from threads of its own.
    cx.executor().allow_parking();
    let root = tempfile::tempdir().unwrap();
    let app = crate::host::tests::host(cx, |app| {
        app.manage(Mutex::new(Store::open(root.path()).unwrap()));
        ready(app, root.path());
    });
    let went = Rc::<RefCell<Vec<Go>>>::default();
    let shown = cx.new(|_| Shown { session: sessions.first().map(|session| session.id.clone()), front: vec!["chat".into()], ..Shown::default() });
    cx.update(|cx| {
        kit::install(cx);
        // Held for as long as the app, so nothing asks the empty store instead.
        std::mem::forget(data::sessions(cx));
        query::set(data::SESSIONS, sessions, cx);
    });
    let (goes, stands) = (went.clone(), shown.clone());
    let (_, cx) = cx.add_window_view(|window, cx| {
        look::install(look::Choice::default(), window, cx);
        nav::serve(window, stands, cx, move |to, _, _| goes.borrow_mut().push(to));
        let inside = view(window, cx);
        let page = cx.new(|_| Page(inside));
        Root::new(page, window, cx)
    });
    cx.simulate_accessibility_activation();
    (Stage { app, shown, went, _root: root }, cx)
}

impl Stage {
    /// Where the window was asked to go since the last time.
    pub fn went(&self) -> Vec<Go> {
        self.went.take()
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

/// Every text the window draws, and every name, value and description of its controls.
pub fn said(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|window, _| window.inspect(true));
    tree(cx);
    cx.update(|window, _| {
        let named = |node: &gpui_kit::accesskit::Node| [node.label(), node.value(), node.description()].map(|text| text.map(str::to_string));
        window.inspected().iter().flat_map(|drawn| drawn.text.clone().into_iter().chain(drawn.node.iter().flat_map(named).flatten())).collect()
    })
}

pub fn says(what: &str, cx: &mut VisualTestContext) -> bool {
    said(cx).iter().any(|line| line.contains(what))
}

/// The names of the rows of the open list, in the order they stand.
pub fn rows(cx: &mut VisualTestContext) -> Vec<String> {
    let tree = tree(cx);
    let nodes = &tree["nodes"];
    let list = nodes.as_object().unwrap().values().find(|node| node["aria"]["role"] == "ListBox").expect("no list is open");
    let (mut names, mut left) = (Vec::new(), list["children"].as_array().cloned().unwrap_or_default());
    while !left.is_empty() {
        let node = &nodes[left.remove(0).as_str().unwrap()];
        if node["aria"]["role"] == "ListBoxOption" {
            names.push(node["aria"]["label"].as_str().unwrap_or_default().to_string());
        } else {
            left.splice(0..0, node["children"].as_array().cloned().unwrap_or_default());
        }
    }
    names
}

/// Goes to the control `name` with Tab and presses it.
pub fn press(name: &str, cx: &mut VisualTestContext) {
    let mut passed = Vec::new();
    for _ in 0..40 {
        let tree = tree(cx);
        let focused = tree["gpui_focus"].as_str().and_then(|key| tree["nodes"][key]["aria"]["label"].as_str());
        if focused == Some(name) {
            cx.simulate_keystrokes("enter");
            // A button is clicked as the key comes up.
            return cx.simulate_event(KeyUpEvent { keystroke: Keystroke::parse("enter").unwrap() });
        }
        passed.push(format!("{focused:?}"));
        cx.simulate_keystrokes("tab");
    }
    panic!("no control {name:?} among {}", passed.join(", "));
}

/// Waits for an answer of the host, which the test's clock does not know.
pub fn until(cx: &mut VisualTestContext, what: impl Fn(&mut VisualTestContext) -> bool) {
    for _ in 0..500 {
        cx.run_until_parked();
        if what(cx) {
            return;
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    panic!("it never came: {:?}", said(cx));
}

pub fn wait(cx: &mut VisualTestContext, millis: u64) {
    cx.executor().advance_clock(Duration::from_millis(millis));
    cx.run_until_parked();
}
