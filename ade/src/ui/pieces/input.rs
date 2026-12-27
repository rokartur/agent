use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::look::mono_family;
use crate::ui::kit::input::{Input, InputState};

pub fn page(window: &mut Window, cx: &mut App) -> AnyElement {
    let mut field = |label: &'static str, text: &'static str, placeholder: &'static str| {
        let state = window.use_keyed_state(label, cx, |window, cx| InputState::new(window, cx).placeholder(placeholder).default_value(text).masked(label == "Password"));
        Input::new(&state, label)
    };
    let fields = [
        field("Name", "", "My project").labelled(),
        field("Command", "bun run dev", "").labelled().description("Runs in the project's folder."),
        field("Address", "htp:/example", "").labelled().error(Some("This is not an address.")),
        field("Off", "Not now", "").labelled().disabled(true),
        field("Password", "secret word", "").labelled(),
        field("Read only", "agent", "").labelled().read_only(true),
        field("Small", "", "Filter").text_size(px(13.)),
        field("Code", "~/Developer/agent", "").font_family(mono_family(cx)).text_size(px(12.)).line_height(px(16.)),
    ];
    div().grid().grid_cols(2).w(px(624.)).gap(px(16.)).p(px(24.)).items_start().children(fields).into_any_element()
}
