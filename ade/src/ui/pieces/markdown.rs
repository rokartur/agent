use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::ui::kit::markdown::Markdown;

const TEXT: &str = include_str!("../../../web/look/pieces/markdown.md");
const BLOCKS: &str = include_str!("../../../web/look/pieces/markdown_blocks.md");

fn answer(text: &'static str) -> AnyElement {
    div().w(px(592.)).p(px(24.)).child(Markdown::new("answer", text).transcript(true, true)).into_any_element()
}

pub fn page(_: &mut Window, _: &mut App) -> AnyElement {
    answer(TEXT)
}

pub fn blocks(_: &mut Window, _: &mut App) -> AnyElement {
    answer(BLOCKS)
}

pub fn kit(_: &mut Window, _: &mut App) -> AnyElement {
    let small = div().w(px(400.)).child(Markdown::new("small", TEXT));
    let base = div().w(px(640.)).child(Markdown::new("base", TEXT).base().anchors());
    div().flex().items_start().gap(px(32.)).p(px(24.)).child(small).child(base).into_any_element()
}
