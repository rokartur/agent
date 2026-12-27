//! Themes, colors, fonts and backdrops: the page of the settings and what it writes into `look` (`appearance*.ts*`,
//! `backdrop*.ts*`, `editor-appearance.ts`).

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, SharedString, Window};

use super::settings::Place;

pub fn settings_page(_: &Place, _: &mut Window, cx: &mut App) -> AnyElement {
    super::unbuilt::note("appearance", cx).into_any_element()
}

/// The themes to choose from: the id, the name, and whether it is the dark or the light half of it.
pub fn choices(_: &App) -> Vec<(SharedString, SharedString, bool)> {
    Vec::new()
}

/// Shows the half of a theme from now on.
pub fn choose(_id: &str, _dark: bool, _: &mut App) {}
