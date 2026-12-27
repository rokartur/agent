//! A press that is followed until the button comes up, wherever the pointer goes: a divider, a tab, a slider. It is the
//! web's `setPointerCapture`.

use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{App, CursorStyle, DispatchPhase, IntoElement, MouseButton, MouseMoveEvent, MouseUpEvent, Pixels, Point, Window, canvas, div};

/// Draw it, in the window's root, for as long as the press lasts: `moved` hears each place of the pointer, `ended` where
/// it came up. It covers the window, so nothing under it reacts and the cursor stays.
pub fn follow(cursor: CursorStyle, moved: impl Fn(Point<Pixels>, &mut Window, &mut App) + 'static, ended: impl Fn(Point<Pixels>, &mut Window, &mut App) + 'static) -> impl IntoElement {
    let (moved, ended) = (Rc::new(moved), Rc::new(ended));
    let listen = canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            let (follow, lost) = (moved.clone(), ended.clone());
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                // The button came up where the window did not hear it.
                if event.pressed_button != Some(MouseButton::Left) {
                    return lost(event.position, window, cx);
                }
                follow(event.position, window, cx);
                cx.stop_propagation();
            });
            let ended = ended.clone();
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                    ended(event.position, window, cx);
                    cx.stop_propagation();
                }
            });
        },
    );
    div().absolute().inset_0().occlude().cursor(cursor).child(listen.size_full())
}
