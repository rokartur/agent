//! The message field of a conversation with its controls, attachments, queue, voice and questions (`composer*.ts*`,
//! `question*.ts*`, `model-picker.tsx`).

use gpui_kit::App;

use super::unbuilt::unbuilt;

pub mod answers;
pub mod attachments;
pub mod citations;
pub mod file_card;
pub mod history;
pub mod layout;
pub mod limits;
pub mod line_keys;
pub mod markdown;
pub mod mentions;
pub mod menu_items;
pub mod models;
pub mod pasted_keys;
pub mod pastes;
pub mod pill;
pub mod pull_request;
pub mod question;
pub mod question_files;
pub mod question_form;
pub mod queue;
pub mod send;
pub mod stash;
pub mod tokens;
pub mod triggers;
pub mod vim;

unbuilt!(
    /// The composer of a session; `lane` is one beside the chat.
    Composer(session: String, lane: bool)
);

/// Whether the key press being handled repeats one that is held down.
fn held(_: &App) -> bool {
    false
}
