use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::look::{look, text};

pub fn page(_: &mut Window, cx: &mut App) -> AnyElement {
    let look = look(cx);
    let words = "The quick brown fox, primary 0123";
    let sizes = [(11., 14.), (12., 16.), (12., 18.), (13., 20.), (14., 20.), (14., 22.75), (16., 24.), (18., 28.), (30., 36.)];
    div()
        .flex()
        .p(px(16.))
        .gap(px(16.))
        .children([400, 500, 600].map(|weight| div().flex().flex_col().items_start().children(sizes.map(|(size, line)| text(div().whitespace_nowrap(), weight, size, line).child(words)))))
        .child(div().flex().flex_col().items_start().font(look.mono.clone()).children(sizes.map(|(size, line)| text(div().whitespace_nowrap(), 400, size, line).child(words))))
        .child(div().flex().flex_col().items_start().font(look.popup.clone()).children(sizes.map(|(size, line)| text(div().whitespace_nowrap(), 500, size, line).child(words))))
        .into_any_element()
}
