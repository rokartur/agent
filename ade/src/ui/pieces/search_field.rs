use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::ui::kit::input::InputState;
use crate::ui::kit::search_field::SearchField;

pub fn page(window: &mut Window, cx: &mut App) -> AnyElement {
    let mut state = |id: &'static str, value: &'static str| window.use_keyed_state(id, cx, |window, cx| InputState::new(window, cx).placeholder("Search sessions").default_value(value)).clone();
    let (empty, filled) = (state("empty", ""), state("filled", "worktree"));
    div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .p(px(24.))
        .w(px(320.))
        .child(SearchField::new(&empty, "Sessions").labelled())
        .child(SearchField::new(&filled, "Filled"))
        .into_any_element()
}
