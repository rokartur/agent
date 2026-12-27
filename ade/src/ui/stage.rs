//! A window for the tests of a view: the app over an empty home, as `main` starts it, with nothing on disk but the
//! home's own files.

use std::cell::RefCell;
use std::rc::Rc;

use ade_core::store::Store;
use gpui_kit::base::Root;
use gpui_kit::prelude::*;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{App, Entity, Render, TestAppContext, VisualTestContext, Window, px, size};

use crate::host::tests::host;
use crate::look::{self, Choice};
use crate::ui::nav;
use crate::{i18n, ui};

/// The home of a test, and what its view asked of the window.
pub struct Home {
    pub asked: Rc<RefCell<Vec<nav::Go>>>,
    _folder: tempfile::TempDir,
}

/// A window of 1100 × 780 with `view` in it. The home lasts as long as what comes with it.
pub fn open<V: Render>(cx: &mut TestAppContext, view: impl FnOnce(&mut Window, &mut App) -> Entity<V>) -> (Home, Entity<V>, &'static mut VisualTestContext) {
    // The host's calls end on threads of their own.
    cx.executor().allow_parking();
    let home = tempfile::tempdir().unwrap();
    host(cx, |app| {
        // Everything the host keeps, and none of its services.
        ade_host::start(app, home.path(), Store::open(home.path()).unwrap(), &[], true).unwrap();
    });
    cx.update(|cx| {
        ui::kit::install(cx);
        ui::appearance::install(cx);
        ui::settings::memory::bind(cx);
        i18n::install(ade_core::store::Language::English, cx);
    });
    let mut shown = None;
    let asked = Rc::<RefCell<Vec<nav::Go>>>::default();
    let hears = asked.clone();
    let window = cx.open_window(size(px(1100.), px(780.)), |window, cx| {
        look::install(Choice { reduced_motion: true, ..ui::appearance::choice(cx) }, window, cx);
        let place = cx.new(|_| nav::Shown::default());
        nav::serve(window, place, cx, move |to, _, _| hears.borrow_mut().push(to));
        let view = view(window, cx);
        shown = Some(view.clone());
        Root::new(view, window, cx)
    });
    let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
    cx.run_until_parked();
    (Home { asked, _folder: home }, shown.expect("the window drew its view"), cx)
}

/// Draws the window until `what` is so. The host's calls run on threads of their own, which the test's clock does not know.
pub fn until(cx: &mut VisualTestContext, says: &str, what: impl Fn(&mut VisualTestContext) -> bool) {
    for _ in 0..500 {
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.render_frame(cx);
            // No screen asks a test's window for its next frame, which a page may wait for.
            window.simulate_next_frame(cx);
        });
        if what(cx) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(4));
    }
    panic!("it never came: {says}");
}

/// A window with nothing in it, for what opens over one.
pub struct Empty;

impl Render for Empty {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui_kit::div()
    }
}
