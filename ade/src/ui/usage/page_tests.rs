//! The page of the usage in a window, before anybody was asked about other agents: nothing outside the home of the test
//! is read, and the keys work all the same. The figures are in `web/e2e/usage.e2e.ts`, with journals of its own.

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Entity, TestAppContext, VisualTestContext};

use super::*;
use crate::ui::stage::{self, Home};

fn open(cx: &mut TestAppContext) -> (Home, Entity<UsagePage>, &'static mut VisualTestContext) {
    let (home, page, cx) = stage::open(cx, |window, cx| cx.new(|cx| UsagePage::new(window, cx)));
    cx.update(|window, cx| page.focus_handle(cx).focus(window, cx));
    settle(cx);
    (home, page, cx)
}

fn settle(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(|window, cx| window.render_frame(cx));
    }
}

fn chosen(page: &Entity<UsagePage>, cx: &mut VisualTestContext) -> (Metric, u16) {
    page.read_with(cx, |page, _| (page.preferences.metric, page.preferences.window_days))
}

#[gpui_kit::test]
fn nothing_is_read_before_the_question_is_answered(cx: &mut TestAppContext) {
    let (_home, page, cx) = open(cx);
    cx.simulate_keystrokes("1");
    settle(cx);
    assert!(page.read_with(cx, |page, _| page.summary.is_none() && page.limits.is_none()));
}

#[gpui_kit::test]
fn the_keys_choose_the_view_and_the_period_and_it_is_kept(cx: &mut TestAppContext) {
    let (_home, page, cx) = open(cx);
    assert_eq!(chosen(&page, cx).0, Metric::Limits);
    for (key, metric) in [("1", Metric::Cost), ("2", Metric::Tokens), ("3", Metric::Limits), ("t", Metric::Tokens), ("c", Metric::Cost)] {
        cx.simulate_keystrokes(key);
        assert_eq!(chosen(&page, cx).0, metric, "{key}");
    }
    let days = chosen(&page, cx).1;
    cx.simulate_keystrokes("]");
    assert!(chosen(&page, cx).1 > days);
    cx.simulate_keystrokes("[ [");
    assert!(chosen(&page, cx).1 < days);
    let kept = cx.update(|_, cx| Preferences::read(cx));
    assert_eq!((kept.metric, kept.window_days), chosen(&page, cx));
}

#[gpui_kit::test]
fn escape_goes_back_to_the_session(cx: &mut TestAppContext) {
    let (home, _page, cx) = open(cx);
    cx.simulate_keystrokes("escape");
    assert!(matches!(home.asked.borrow().as_slice(), [Go::Panes]));
}
