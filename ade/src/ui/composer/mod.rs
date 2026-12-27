//! The message field with its mentions, menus, queue, attachments and pickers (`composer*.ts*`, `question*.ts*`,
//! `parallel-models.tsx`, `model-picker.tsx`).

use super::unbuilt::unbuilt;

pub mod attachments;
pub mod background;
pub mod citations;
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
pub mod pull_request;
pub mod question;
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
