use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::ui::sidebar::{LayoutEditor, Navigation, Part, Rows};

pub fn page(window: &mut Window, cx: &mut App) -> AnyElement {
    let rows = [("threads", Part::Threads), ("confirmations", Part::Confirmations), ("labs", Part::Labs)].map(|(name, part)| window.use_keyed_state(name, cx, |_, cx| Rows::new(part, cx)));
    let navigation = window.use_keyed_state("navigation", cx, |_, cx| Navigation::new(cx));
    let layout = window.use_keyed_state("layout", cx, |_, cx| LayoutEditor::new(cx));
    div().flex().flex_col().gap(px(16.)).p(px(24.)).children(rows).child(div().flex().child(navigation)).child(layout).into_any_element()
}
