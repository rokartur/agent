//! The message field of a conversation with its controls, attachments, queue, voice and questions (`composer*.ts*`, `dictation.tsx`,
//! `question*.ts*`, `model-picker.tsx`).

use std::path::PathBuf;

use gpui_kit::{App, Window};

use super::unbuilt::unbuilt;

unbuilt!(
    /// The composer of a session; `lane` is one beside the chat.
    Composer(session: String, lane: bool)
);

/// The messages that wait for the session's turn to end wait for the user from now on.
pub fn pause_queue(_session: &str, _: &mut App) {}

/// Empties the composer of the session in front, with an undo.
pub fn discard_draft(_session: &str, _: &mut Window, _: &mut App) {}

/// Files were dropped on the row of the session in front: its composer attaches them.
pub fn attach(_session: &str, _files: Vec<PathBuf>, _: &mut Window, _: &mut App) {}
