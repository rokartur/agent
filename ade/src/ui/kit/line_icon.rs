//! The few line icons the web's components bring themselves, from Tabler Icons (MIT, https://tabler.io/icons) and their
//! own drawings: the app's set of icons is `ui::icons`.

use gpui_kit::prelude::*;
use gpui_kit::{App, Pixels, Window, px, svg};

pub const CHEVRON_LEFT: &str = "M15 6l-6 6l6 6";
pub const CHEVRON_RIGHT: &str = "M9 6l6 6l-6 6";
pub const CROSS: &str = "M18 6l-12 12M6 6l12 12";
pub const CHECK: &str = "M5 12l5 5l10 -10";
pub const INFO_CIRCLE: &str = "M3 12a9 9 0 1 0 18 0a9 9 0 0 0 -18 0M12 9h.01M11 12h1v4h1";
pub const CROSS_CIRCLE: &str = "M3 12a9 9 0 1 0 18 0a9 9 0 1 0 -18 0M10 10l4 4m0 -4l-4 4";
pub const ALERT_TRIANGLE: &str = "M12 9v4M10.363 3.591l-8.106 13.534a1.914 1.914 0 0 0 1.636 2.871h16.214a1.914 1.914 0 0 0 1.636 -2.87l-8.106 -13.536a1.914 1.914 0 0 0 -3.274 0M12 16h.01";

/// An outline in the color of the text around it, as `currentColor`.
#[derive(IntoElement)]
pub struct LineIcon {
    data: String,
    size: Pixels,
}

/// The outline `path` of a box of 24, `size` px large, with lines of `stroke` in the box.
pub fn line_icon(path: &str, size: f32, stroke: f32) -> LineIcon {
    drawing(path, 24., size, stroke)
}

/// The same from a box of `view`.
pub fn drawing(path: &str, view: f32, size: f32, stroke: f32) -> LineIcon {
    let data = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {view} {view}" fill="none" stroke="#000" stroke-width="{stroke}" stroke-linecap="round" stroke-linejoin="round"><path d="{path}"/></svg>"##
    );
    LineIcon { data, size: px(size) }
}

impl RenderOnce for LineIcon {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        svg().data(self.data.as_bytes()).flex_none().size(self.size).text_color(window.text_style().color)
    }
}
