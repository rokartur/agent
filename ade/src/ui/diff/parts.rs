//! The small pieces the review's bars share.

use gpui_kit::prelude::*;
use gpui_kit::{App, Div, SharedString, Window, div, px};

use crate::look::{fade, look, text};
use crate::ui::kit::select::{Choice, Select};

/// Text of 11 px.
pub fn tiny<E: Styled>(element: E) -> E {
    crate::look::page::text(element, 400, 11., 16.5)
}

/// What a field of the review says while it is empty. A page's own field gives it half the text's color and wraps it,
/// which the engine's placeholder does not.
pub fn hint(words: &'static str, cx: &App) -> Div {
    text(div(), 400, 12., 16.).absolute().text_color(fade(look(cx).foreground, 0.5)).child(words)
}

/// A `<select>` of the review's bars: small, with a border.
pub fn small_pick(
    id: &'static str,
    label: &'static str,
    value: impl Into<SharedString>,
    choices: impl IntoIterator<Item = Choice>,
    change: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Select {
    let look = look(cx);
    let select = Select::new(id, label, value).options(choices).on_change(change);
    text(select, 400, 12., 16.).native().h(px(22.)).min_h(px(22.)).rounded(px(0.)).border_color(look.border).bg(look.background).text_color(look.foreground)
}
