//! The settings page in a window: its navigation, its search, a key that is written, and the way to a single row.

use std::sync::Mutex;

use ade_core::store::Store;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Entity, TestAppContext, VisualTestContext, size};

use super::*;
use crate::ui::stage::{self, Home};

fn open(at: Option<&str>, cx: &mut TestAppContext) -> (Home, Entity<SettingsPage>, &'static mut VisualTestContext) {
    let at = at.map(str::to_string);
    let (home, page, cx) = stage::open(cx, |window, cx| cx.new(|cx| SettingsPage::new(at, window, cx)));
    // As high as its longest page: a press reaches only what is in view.
    cx.simulate_resize(size(px(1100.), px(3600.)));
    stage::until(cx, "the settings", |cx| page.read_with(cx, |page, cx| page.device.data(cx).is_some()));
    (home, page, cx)
}

fn section(page: &Entity<SettingsPage>, cx: &mut VisualTestContext) -> String {
    page.read_with(cx, |page, _| page.drawn.to_string())
}

/// Lets the page draw until what it asked for is there.
fn settle(cx: &mut VisualTestContext) {
    for _ in 0..4 {
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.simulate_next_frame(cx);
        });
    }
}

#[gpui_kit::test]
fn a_press_in_the_navigation_shows_the_page(cx: &mut TestAppContext) {
    let (_home, page, cx) = open(None, cx);
    settle(cx);
    assert_eq!(section(&page, cx), "general");
    for id in ["chat", "keybindings", "threads", "labs", "background", "about", "archive", "projects", "worktrees", "environment", "notifications", "mcp-servers"] {
        cx.update(|window, cx| window.click(SharedString::from(format!("/settings/{id}")), cx));
        settle(cx);
        assert_eq!(section(&page, cx), id);
    }
}

#[gpui_kit::test]
fn the_search_goes_to_a_row_of_another_page(cx: &mut TestAppContext) {
    let (_home, page, cx) = open(None, cx);
    settle(cx);
    page.update_in(cx, |page, window, cx| page.focus_search(window, cx));
    cx.simulate_input("separate fonts");
    settle(cx);
    cx.simulate_keystrokes("enter");
    stage::until(cx, "the page of the row", |cx| section(&page, cx) == "appearance");
    // The row was folded away, and the page opened its fold.
    assert!(cx.update(|_, cx| page.read(cx).nav_query(cx)).is_empty());
}

#[gpui_kit::test]
fn a_row_that_is_asked_for_comes_into_view(cx: &mut TestAppContext) {
    let (_home, page, cx) = open(Some("/settings/general#quit-confirmation"), cx);
    settle(cx);
    assert_eq!(section(&page, cx), "general");
    page.update_in(cx, |page, window, cx| page.reveal("/settings/labs", window, cx));
    settle(cx);
    assert_eq!(section(&page, cx), "labs");
    // The warning covers the rows of the app itself, not the agents' own above them.
    page.update_in(cx, |page, window, cx| page.reveal("/settings/labs#thread-groups", window, cx));
    settle(cx);
    assert!(page.read_with(cx, |page, _| page.landing.is_some()));
    page.update_in(cx, |page, window, cx| page.reveal("/settings/labs#agent-rtk", window, cx));
    stage::until(cx, "the section above the warning", |cx| page.read_with(cx, |page, _| page.landing.is_none()));
}

#[gpui_kit::test]
fn a_switch_of_a_key_is_written_for_this_device(cx: &mut TestAppContext) {
    let (_home, page, cx) = open(Some("/settings/notifications"), cx);
    settle(cx);
    let store = |cx: &mut VisualTestContext| cx.update(|_, cx| serde_json::to_value(host::app(cx).state::<Mutex<Store>>().lock().unwrap().settings(None)).unwrap());
    let before = store(cx);
    let view = page.read_with(cx, |page, cx| page.device.data(cx).cloned()).expect("the settings were read");
    let field = view.pages.iter().find(|page| page.title == "Notifications").unwrap().fields.iter().find(|field| field.value.is_boolean()).expect("a switch").clone();
    let turned = !field.value.as_bool().unwrap();
    page.update_in(cx, |page, window, cx| page.act(None, None, &field, Ask::Set(Some(turned.into())), window, cx)).detach();
    stage::until(cx, "the change", |cx| store(cx) != before);
    assert_eq!(page.read_with(cx, |page, _| page.error.clone()), "");
    let after = store(cx);
    let at = field.path.iter().fold(&after, |value, key| &value[key]);
    assert_eq!(*at, turned);
}

#[gpui_kit::test]
fn the_order_of_projects_is_chosen(cx: &mut TestAppContext) {
    use crate::ui::sidebar::prefs::{ProjectSort, prefs};
    let (_home, _page, cx) = open(Some("/settings/projects"), cx);
    settle(cx);
    assert_eq!(cx.update(|_, cx| prefs(cx).project_sort), ProjectSort::UpdatedAt);
    cx.update(|window, cx| window.click("project order", cx));
    settle(cx);
    cx.simulate_keystrokes("down enter");
    stage::until(cx, "the order", |cx| cx.update(|_, cx| prefs(cx).project_sort) == ProjectSort::CreatedAt);
}

#[gpui_kit::test]
fn the_page_has_the_keys_as_soon_as_nothing_has_them(cx: &mut TestAppContext) {
    let (_home, page, cx) = open(None, cx);
    settle(cx);
    cx.update(|window, cx| {
        window.click(SharedString::from("/settings/chat"), cx);
        window.blur(cx);
        // Escape may come right after this frame.
        window.render_frame(cx);
        assert!(page.read(cx).focus.is_focused(window));
    });
}

#[gpui_kit::test]
fn the_page_has_the_keys_as_soon_as_its_control_is_gone(cx: &mut TestAppContext) {
    let (_home, page, cx) = open(Some("/settings/notifications"), cx);
    settle(cx);
    cx.update(|window, cx| {
        while page.read(cx).body.is_focused(window) || !page.read(cx).body.contains_focused(window, cx) {
            window.focus_next(cx);
        }
        window.render_frame(cx);
        page.update(cx, |page, cx| {
            page.navigated = Some(Location { section: "about".into(), hash: SharedString::default() });
            cx.notify();
        });
        // Escape may come right after this frame.
        window.render_frame(cx);
        assert!(page.read(cx).focus.is_focused(window));
    });
}
