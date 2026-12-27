use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::ui::kit::streaming::StreamingText;

const TEXT: &str = "The words come in as they are written, and the last ones fade in.\n\nA caret stands after them while more is on its way.";

pub fn page(_: &mut Window, _: &mut App) -> AnyElement {
    let column = div().flex().flex_col().gap(px(24.)).w(px(400.)).p(px(24.));
    column.child(StreamingText::new("whole", TEXT, false)).child(StreamingText::new("coming", TEXT, true)).into_any_element()
}
