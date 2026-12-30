//! A window for the tests of a view: the app over an empty home, as `main` starts it, with nothing on disk but the
//! home's own files.

use ade_core::store::Store;
use gpui_kit::base::Root;
use gpui_kit::prelude::*;
use gpui_kit::{App, Entity, Render, TestAppContext, VisualTestContext, Window, px, size};

use crate::host::tests::host;
use crate::look::{self, Choice};
use crate::ui::nav;
use crate::{i18n, ui};

/// The home of a test.
pub struct Home {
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
    let window = cx.open_window(size(px(1100.), px(780.)), |window, cx| {
        look::install(Choice { reduced_motion: true, ..ui::appearance::choice(cx) }, window, cx);
        let place = cx.new(|_| nav::Shown::default());
        nav::serve(window, place, cx, |_, _, _| {});
        let view = view(window, cx);
        shown = Some(view.clone());
        Root::new(view, window, cx)
    });
    let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
    cx.run_until_parked();
    (Home { _folder: home }, shown.expect("the window drew its view"), cx)
}

/// A window with nothing in it, for what opens over one.
pub struct Empty;

impl Render for Empty {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui_kit::div()
    }
}
