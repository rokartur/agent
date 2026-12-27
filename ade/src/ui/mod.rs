//! The interface. Each area of it is a module that ports the web interface's modules of the same area, view by view and
//! pixel by pixel: colors come from `look`, icons from `icons`, texts from `i18n`, data from `query` and `live`.

pub mod icons;
pub mod kit;
pub mod nav;
#[cfg(feature = "driver")]
pub mod pieces;
pub mod quit;
pub mod tabs;
pub mod workspace;

use gpui_kit::prelude::*;
use gpui_kit::{App, Div, actions, div, px};

use crate::look::look;

actions!(ade, [OpenApplicationMenu]);

/// The ground of a window: the web's `body`, whose type every view inherits.
pub fn root(cx: &App) -> Div {
    let look = look(cx);
    div().size_full().bg(look.background).text_color(look.foreground).font(look.sans.clone()).text_size(px(16.)).line_height(px(24.))
}

/// The ground of what opens over the window, which starts over from the web's own type: `[popover]` in its styles.
pub fn popup(cx: &App) -> Div {
    let look = look(cx);
    div().text_color(look.foreground).font(look.popup.clone()).text_size(px(16.)).line_height(px(24.))
}
