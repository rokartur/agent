//! An edit as the conversation recorded it (`recorded-diff.tsx`): it stays readable when Git no longer has the file.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, div, px};

use super::model::recorded;
use crate::look::{fade, look, mono_family, radius};
use crate::ui::forge::parts::xs;
use crate::ui::nav::DiffRequest;

pub fn view(change: &DiffRequest, cx: &App) -> AnyElement {
    let look = look(cx);
    let (old, new) = (change.old.as_deref().unwrap_or_default(), change.new.as_deref().unwrap_or_default());
    let row = |(mark, line): (char, &str)| {
        let (ground, color) = match mark {
            '-' => (Some(fade(look.danger, 0.15)), look.danger),
            '+' => (Some(fade(look.success, 0.15)), look.success),
            _ => (None, look.text_secondary),
        };
        div().px(px(8.)).whitespace_nowrap().when_some(ground, |row, ground| row.bg(ground)).text_color(color).child(format!("{mark} {line}"))
    };
    xs(div())
        .id("recorded")
        .flex()
        .flex_col()
        .items_start()
        .overflow_x_scroll()
        .rounded(radius::MD)
        .bg(look.surface_muted)
        .font_family(mono_family(cx))
        .child(div().flex().w_full().items_center().px(px(8.)).py(px(4.)).child(div().min_w_0().flex_1().truncate().text_color(look.text_secondary).child(change.path.clone())))
        // As wide as its widest line, so that all of it can be scrolled to.
        .child(div().flex().flex_col().flex_none().min_w_full().children(recorded(old, new).into_iter().map(row)))
        .into_any_element()
}
