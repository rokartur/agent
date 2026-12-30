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

#[gpui_kit::test]
fn nothing_is_read_before_the_question_is_answered(cx: &mut TestAppContext) {
    let (_home, page, cx) = open(cx);
    cx.simulate_keystrokes("1");
    settle(cx);
    assert!(page.read_with(cx, |page, _| page.summary.is_none() && page.limits.is_none()));
}
