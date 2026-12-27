//! A line the web draws itself, such as the check mark of a checkbox on its way to a dash: the icons are `ui::icons`.

use gpui_kit::prelude::*;
use gpui_kit::{App, Pixels, Window, px, svg};

/// An outline in the color of the text around it, as `currentColor`.
#[derive(IntoElement)]
pub struct LineIcon {
    data: String,
    size: Pixels,
}

/// The outline `path` of a box of `view`, `size` px large, with lines of `stroke` in the box.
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
