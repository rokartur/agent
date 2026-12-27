//! The small pieces the review's bars share.

use gpui_kit::prelude::*;
use gpui_kit::{App, SharedString, Window, px};

use crate::look::{look, radius, text};
use crate::ui::kit::select::{Choice, Select};

/// Text of 11 px.
pub fn tiny<E: Styled>(element: E) -> E {
    text(element, 400, 11., 16.5)
}

/// A select of the review's bars: small, with a border.
pub fn small_pick(id: &'static str, label: &'static str, value: impl Into<SharedString>, choices: impl IntoIterator<Item = Choice>, change: impl Fn(&SharedString, &mut Window, &mut App) + 'static, cx: &App) -> Select {
    let look = look(cx);
    let select = Select::new(id, label, value).options(choices).on_change(change);
    text(select, 400, 12., 16.).w_auto().h(px(22.)).min_h(px(22.)).px(px(8.)).gap(px(4.)).rounded(radius::SM).border_1().border_color(look.border).bg(look.background).text_color(look.foreground)
}
