use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::look::{look, text};
use crate::ui::kit::text_shimmer::TextShimmer;

pub fn page(_: &mut Window, cx: &mut App) -> AnyElement {
    let line = || text(div(), 400, 13., 20.).flex();
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .p(px(24.))
        .child(line().child(TextShimmer::new("whole", "Running cargo nextest run --locked")))
        .child(line().w(px(140.)).child(TextShimmer::new("cut", "Running cargo nextest run --locked")))
        .child(line().text_color(look(cx).text_secondary).child(TextShimmer::new("quiet", "Reading 14 files")))
        .into_any_element()
}
