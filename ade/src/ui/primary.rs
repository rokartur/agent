//! The primary selection of a Linux desktop, which the web's fields had from their engine: what the mouse selects is
//! pasted by a middle click, in Agent and in every other program. The terminal has its own (`terminal/mod.rs`).

use std::cell::RefCell;

use gpui_kit::base::TextSelection;
use gpui_kit::prelude::*;
use gpui_kit::{App, ClipboardItem, DispatchPhase, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput, Window, canvas};

use crate::host;

thread_local! {
    /// What the transcript gave last: a click elsewhere must not take the selection back from another program.
    static GIVEN: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Whether the desktop's own setting leaves it on.
pub fn pastes(cx: &App) -> bool {
    ade_host::desktop::primary_paste(&host::app(cx))
}

/// Listens in the whole window, after everything in it.
pub fn listener() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |_, (), window, _| {
            window.on_mouse_event(|event: &MouseDownEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble && event.button == MouseButton::Middle && window.points_at_text() && pastes(cx) {
                    paste(event.clone(), window, cx);
                }
            });
            window.on_mouse_event(|event: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                    window.defer(cx, |window, cx| give(TextSelection::selected_text(window, cx), cx));
                }
            });
        },
    )
    .absolute()
    .size_0()
}

fn give(text: String, cx: &App) {
    GIVEN.with_borrow_mut(|given| {
        if *given != text && !text.trim().is_empty() {
            cx.write_to_primary(ClipboardItem::new_string(text.clone()));
        }
        *given = text;
    });
}

/// A left click puts the caret there first, as in a page.
fn paste(event: MouseDownEvent, window: &mut Window, cx: &mut App) {
    let Some(text) = cx.read_from_primary().and_then(|item| item.text()).filter(|text| !text.is_empty()) else { return };
    window.defer(cx, move |window, cx| {
        let MouseDownEvent { position, modifiers, .. } = event;
        window.dispatch_event(PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Left, click_count: 1, ..event }), cx);
        window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position, modifiers, click_count: 1 }), cx);
        // The field types only from the frame that shows it focused.
        window.draw(cx).clear(cx);
        window.type_at(position, &text, cx);
    });
}
