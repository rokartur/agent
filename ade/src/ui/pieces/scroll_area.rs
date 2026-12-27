use gpui_kit::base::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::look::{look, text};
use crate::ui::kit::scroll_area::ScrollArea;

pub fn page(_: &mut Window, cx: &mut App) -> AnyElement {
    let look = look(cx);
    let framed = |area: ScrollArea| div().w(px(180.)).border_1().border_color(look.border).child(area);
    let rows = |rest: &'static str| (0..24).map(move |row| text(div(), 400, 14., 20.).px(px(12.)).whitespace_nowrap().child(format!("Row {}{rest}", row + 1)));
    div()
        .flex()
        .flex_wrap()
        .gap(px(24.))
        .p(px(24.))
        .child(framed(ScrollArea::new("down", ScrollbarAxis::Vertical, look.background).name("Down").max_h(px(180.)).children(rows(""))))
        .child(framed(
            ScrollArea::new("both", ScrollbarAxis::Both, look.background)
                .name("Both ways")
                .max_h(px(180.))
                .child(div().w(px(400.)).children(rows(" goes on past the edge of the area to its end"))),
        ))
        .child(framed(ScrollArea::new("across", ScrollbarAxis::Horizontal, look.background).name("Across").child(
            text(div(), 400, 14., 20.).w(px(400.)).p(px(12.)).whitespace_nowrap().child("One line that goes on past the edge of the area to its end"),
        )))
        .child(framed(ScrollArea::plain("plain", ScrollbarAxis::Vertical).h(px(118.)).children(rows(""))))
        .into_any_element()
}
