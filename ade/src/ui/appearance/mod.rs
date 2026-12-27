//! Themes, colors, fonts and backdrops: the page of the settings and what it writes into `look` (`appearance*.ts*`,
//! `backdrop*.ts*`, `editor-appearance.ts`).

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window};

use super::settings::Place;

pub fn settings_page(_: &Place, _: &mut Window, cx: &mut App) -> AnyElement {
    super::unbuilt::note("appearance", cx).into_any_element()
}
