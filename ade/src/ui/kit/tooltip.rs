//! Not ported yet: the kit's own tooltip.

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::*;
use gpui_kit::SharedString;

/// Shows `text` over `element` once the pointer rests on it.
pub fn tip<E: StatefulInteractiveElement>(element: E, text: SharedString) -> E {
    element.tooltip(move |window, cx| Tooltip::new(text.clone()).build(window, cx))
}
