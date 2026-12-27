use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::look::mono_family;
use crate::ui::kit::textarea::{Textarea, TextareaState};

pub fn page(window: &mut Window, cx: &mut App) -> AnyElement {
    let mut field = |label: &'static str, text: &'static str, placeholder: &'static str, rows: usize| {
        let state = window.use_keyed_state(label, cx, |window, cx| TextareaState::new(window, cx).placeholder(placeholder).default_value(text).rows(rows));
        Textarea::new(&state, label)
    };
    let fields = [
        field("Message", "", "What changed and why", 2).labelled(),
        field("Notes", "First line\nA longer second line that has to wrap at the end of the field", "", 5).labelled().description("Only you see them."),
        field("Arguments", "--fast", "", 2).labelled().error(Some("One argument in a line.")),
        field("Off", "Not now", "", 2).labelled().disabled(true),
        field("Script", "#!/bin/sh\necho hi", "", 3).font_family(mono_family(cx)).text_size(px(12.)).line_height(px(16.)),
    ];
    div().grid().grid_cols(2).w(px(624.)).gap(px(16.)).p(px(24.)).items_start().children(fields).into_any_element()
}
