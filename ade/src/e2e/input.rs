//! Input that the kit's driver has no line for: a key held down, a trackpad's gesture, a mouse's thumb button, and text
//! an input method composes.

use gpui_kit::prelude::*;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    App, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, NavigationDirection, PlatformInput, ScrollDelta, ScrollEvent, TouchPhase, Window,
    point, px,
};
use serde_json::Value;

use crate::ui::keys;

/// One half of a key press; `held` for a key that repeats, `composing` for one an input method takes.
pub fn key(request: &Value, window: &mut Window, cx: &mut App) -> Result<(), String> {
    let name = request["key"].as_str().unwrap_or_default();
    let keystroke = Keystroke::parse_with_os(name, cx.platform_info().os).map_err(|error| error.to_string())?;
    // A key that writes nothing is the input method's: every other one says what it would write.
    let keystroke = if request["composing"] == true { keystroke } else { keystroke.with_simulated_ime() };
    let press = keys::Press { held: request["held"] == true, composing: request["composing"] == true, ..keys::Press::of(&keystroke) };
    let event = if request["up"] == true {
        PlatformInput::KeyUp(KeyUpEvent { keystroke })
    } else {
        PlatformInput::KeyDown(KeyDownEvent { keystroke, is_held: request["held"] == true, prefer_character_input: false })
    };
    keys::sent(press, || {
        window.dispatch_event(event, cx);
    });
    window.render_frame(cx);
    Ok(())
}

/// One event of a wheel or of two fingers, in the app's direction: down and right are negative.
pub fn wheel(request: &Value, window: &mut Window, cx: &mut App) -> Result<(), String> {
    let number = |name: &str| request[name].as_f64().unwrap_or_default() as f32 / super::grown(cx);
    let (dx, dy) = (number("dx"), number("dy"));
    let event = ScrollEvent {
        position: point(px(number("x")), px(number("y"))),
        delta: if request["lines"] == true { ScrollDelta::Lines(point(dx, dy)) } else { ScrollDelta::Pixels(point(px(dx), px(dy))) },
        modifiers: Modifiers { control: request["ctrl"] == true, shift: request["shift"] == true, ..Modifiers::default() },
        touch_phase: match request["phase"].as_str() {
            Some("started") => TouchPhase::Started,
            Some("ended") => TouchPhase::Ended,
            _ => TouchPhase::Moved,
        },
        ..ScrollEvent::default()
    };
    window.dispatch_event(PlatformInput::Scroll(event), cx);
    window.render_frame(cx);
    Ok(())
}

/// The pointer outside the window while it holds the left button, or lets go of it there.
pub fn beyond(request: &Value, window: &mut Window, cx: &mut App) -> Result<(), String> {
    let number = |name: &str| request[name].as_f64().unwrap_or_default() as f32 / super::grown(cx);
    let position = point(px(number("x")), px(number("y")));
    window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: Some(MouseButton::Left), modifiers: Modifiers::default() }), cx);
    if request["up"] == true {
        window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position, click_count: 1, ..MouseUpEvent::default() }), cx);
    }
    window.render_frame(cx);
    Ok(())
}

/// A press of a thumb button at a point of the window.
pub fn thumb(request: &Value, window: &mut Window, cx: &mut App) -> Result<(), String> {
    let number = |name: &str| request[name].as_f64().unwrap_or_default() as f32 / super::grown(cx);
    let position = point(px(number("x")), px(number("y")));
    let button = MouseButton::Navigate(if request["forward"] == true { NavigationDirection::Forward } else { NavigationDirection::Back });
    let modifiers = Modifiers::default();
    window.dispatch_event(PlatformInput::MouseDown(MouseDownEvent { button, position, modifiers, click_count: 1, ..MouseDownEvent::default() }), cx);
    window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button, position, modifiers, click_count: 1, ..MouseUpEvent::default() }), cx);
    window.render_frame(cx);
    Ok(())
}

/// The window's view, which the system's input method talks to.
#[cfg(target_os = "macos")]
pub fn composes(window: &Window) -> Result<objc2::rc::Retained<objc2_app_kit::NSView>, String> {
    use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = HasWindowHandle::window_handle(window).map_err(|error| error.to_string())?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else { return Err("the window has no view".into()) };
    // SAFETY: the window's own view, alive while the window is.
    unsafe { objc2::rc::Retained::retain(handle.ns_view.as_ptr().cast()) }.ok_or_else(|| "the window has no view".into())
}

/// What an input method does: shows `text` while it is composed, or commits it. The view asks the app back, so this runs
/// outside of an update.
#[cfg(target_os = "macos")]
pub fn compose(view: &objc2_app_kit::NSView, text: &str, commit: bool) {
    use objc2::msg_send;
    use objc2_foundation::{NSNotFound, NSRange, NSString};
    let (anywhere, end) = (NSRange::new(NSNotFound as usize, 0), NSRange::new(text.encode_utf16().count(), 0));
    let text = NSString::from_str(text);
    // SAFETY: gpui's view is an NSTextInputClient, which has both with these arguments.
    unsafe { if commit { msg_send![view, insertText: &*text, replacementRange: anywhere] } else { msg_send![view, setMarkedText: &*text, selectedRange: end, replacementRange: anywhere] } }
}
