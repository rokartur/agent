//! The interface. Each area of it is a module that ports the web interface's modules of the same area, view by view and
//! pixel by pixel: colors come from `look`, icons from `icons`, texts from `i18n`, data from `query` and `live`.
//!
//! A comment that names a `.tsx`, `.ts` or `.css` file means the web interface's module, whose behavior and look the code
//! follows. Those the phone's page does not use are in the history: `git show 7ba96d174:ade/web/src/<file>`.

pub mod activity;
pub mod appearance;
pub mod automations;
pub mod avif;
pub mod bots;
pub mod browser;
pub mod composer;
pub mod data;
pub mod desktop;
pub mod device;
pub mod diagnostics;
pub mod diff;
pub mod dock;
pub mod drafts;
pub mod environments;
pub mod failure;
pub mod files;
pub mod forge;
pub mod icons;
pub mod keys;
pub mod kit;
pub mod mermaid;
pub mod nav;
pub mod navigation;
pub mod onboarding;
pub mod palette;
#[cfg(feature = "pieces")]
pub mod pieces;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub mod primary;
pub mod projects;
pub mod providers;
pub mod quit;
pub mod repeat;
pub mod sessions;
pub mod settings;
pub mod sidebar;
#[cfg(test)]
pub mod stage;
pub mod tabs;
pub mod terminal;
pub mod thread;
pub mod tools;
pub mod usage;
pub mod voice;
pub mod workspace;

use gpui_kit::prelude::*;
use gpui_kit::{App, Div, actions, div, px};

use crate::look::look;

actions!(ade, [OpenApplicationMenu]);

/// 32 hex digits nobody has seen before, from the system's random keys of a hash map.
pub fn random_hex() -> String {
    use std::hash::{BuildHasher as _, RandomState};
    format!("{:016x}{:016x}", RandomState::new().hash_one(0), RandomState::new().hash_one(1))
}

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
