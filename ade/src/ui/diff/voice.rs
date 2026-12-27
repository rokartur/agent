//! Dictation into a comment (`review-voice.tsx`).

use gpui_kit::component::input::TextareaState;
use gpui_kit::{AnyElement, App, Entity, Window};

/// The microphone of a comment's field, None where nothing can be dictated.
pub fn comment(_field: &Entity<TextareaState>, _: &mut Window, _: &mut App) -> Option<AnyElement> {
    // shortcut: the recorder is the voice area's, which is not merged yet.
    None
}
