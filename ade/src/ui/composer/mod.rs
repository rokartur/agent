//! The message field of a conversation with its controls, attachments, queue, voice and questions (`composer*.ts*`, `dictation.tsx`,
//! `question*.ts*`, `model-picker.tsx`).

use super::unbuilt::unbuilt;

pub mod background;

unbuilt!(
    /// The composer of a session; `lane` is one beside the chat.
    Composer(session: String, lane: bool)
);
