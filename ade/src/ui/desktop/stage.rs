//! A window over a throwaway host, for the tests of this area and of the palette: what it says, what it was asked to
//! show, and its controls by name.

use std::sync::Mutex;

use ade_core::store::Store;
use ade_host::shell::AppHandle;
use ade_host::window::SessionInfo;
use gpui_kit::base::Root;
use gpui_kit::prelude::*;
use gpui_kit::{AnyView, App, Context, TestAppContext, VisualTestContext, Window, div};

use crate::ui::nav::{self, Shown};
use crate::ui::{data, kit};
use crate::{look, query};

pub struct Stage {
    _root: tempfile::TempDir,
}

struct Page(Option<AnyView>);

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Page>) -> impl IntoElement {
        div().size_full().children(self.0.clone()).child(kit::toast_stack::stack(window, cx))
    }
}

/// Opens the window with `sessions`; `ready` puts more into the host, and `view` is what the window holds.
pub fn stage(
    cx: &mut TestAppContext,
    sessions: Vec<SessionInfo>,
    ready: impl FnOnce(&AppHandle, &std::path::Path),
    view: impl FnOnce(&mut Window, &mut App) -> Option<AnyView>,
) -> (Stage, &mut VisualTestContext) {
    // The host answers from threads of its own.
    cx.executor().allow_parking();
    let root = tempfile::tempdir().unwrap();
    crate::host::tests::host(cx, |app| {
        app.manage(Mutex::new(Store::open(root.path()).unwrap()));
        ready(app, root.path());
    });
    let shown = cx.new(|_| Shown { session: sessions.first().map(|session| session.id.clone()), front: vec!["chat".into()], ..Shown::default() });
    cx.update(|cx| {
        kit::install(cx);
        // Held for as long as the app, so nothing asks the empty store instead.
        std::mem::forget(data::sessions(cx));
        query::set(data::SESSIONS, sessions, cx);
    });
    let (_, cx) = cx.add_window_view(|window, cx| {
        look::install(look::Choice::default(), window, cx);
        nav::serve(window, shown, cx, |_, _, _| {});
        let inside = view(window, cx);
        let page = cx.new(|_| Page(inside));
        Root::new(page, window, cx)
    });
    cx.simulate_accessibility_activation();
    (Stage { _root: root }, cx)
}
