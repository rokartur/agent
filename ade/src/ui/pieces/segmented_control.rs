use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::look::look;
use crate::ui::kit::segmented_control::SegmentedControl;

fn control(id: &'static str, labels: &[&'static str], first: usize, window: &mut Window, cx: &mut App) -> SegmentedControl {
    let chosen = window.use_keyed_state(id, cx, |_, _| first);
    SegmentedControl::new(id, labels[0], labels.iter().copied(), *chosen.read(cx)).on_choose(move |index, _, cx| {
        chosen.update(cx, |chosen, cx| {
            *chosen = index;
            cx.notify();
        })
    })
}

pub fn page(window: &mut Window, cx: &mut App) -> AnyElement {
    let bot = ["Chats", "Work", "Memory", "Computer", "Settings"];
    let secondary = look(cx).text_secondary;
    div()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(16.))
        .p(px(24.))
        .child(control("theme", &["System", "Light", "Dark"], 1, window, cx))
        .child(control("inbox", &["Inbox (3)", "Active work"], 0, window, cx).idle(secondary))
        .child(div().flex().w(px(220.)).child(control("middle", &bot, 2, window, cx)))
        .child(div().flex().w(px(220.)).child(control("start", &bot, 0, window, cx)))
        .into_any_element()
}
