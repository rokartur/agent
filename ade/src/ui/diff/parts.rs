//! The small pieces the review's bars share.

use gpui_kit::prelude::*;
use gpui_kit::{App, Div, div};

use crate::look::{fade, look, text};

/// Text of 11 px.
pub fn tiny<E: Styled>(element: E) -> E {
    crate::look::page::text(element, 400, 11., 16.5)
}

/// What a field of the review says while it is empty. A page's own field gives it half the text's color and wraps it,
/// which the engine's placeholder does not.
pub fn hint(words: &'static str, cx: &App) -> Div {
    text(div(), 400, 12., 16.).absolute().text_color(fade(look(cx).foreground, 0.5)).child(words)
}
