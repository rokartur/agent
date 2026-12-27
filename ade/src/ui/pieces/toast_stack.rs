use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div};

use crate::ui::kit::toast_stack::{Stays, Toast, show, stack};

pub fn page(window: &mut Window, cx: &mut App) -> AnyElement {
    let shown = window.use_keyed_state("shown", cx, |_, _| false);
    if !shown.read(cx) {
        shown.update(cx, |shown, _| *shown = true);
        let toasts = [
            Toast::loading("Cloning agent").id("clone").description("Receiving objects: 42 %").action("Cancel", |_, _, _| {}),
            Toast::error("Failed to clone gpui")
                .description("The host closed the connection before it sent everything that was asked for.")
                .action("Retry", |_, _, _| {}),
            Toast::warning("Low disk space").stays(Stays::UntilClosed),
            Toast::success("Cloned kit").description("~/Developer/kit").stays(Stays::UntilClosed),
        ];
        for toast in toasts {
            show(toast, window, cx);
        }
    }
    div().child(stack(window, cx)).into_any_element()
}
