//! The review of changes: the diff, comments, staging and commits (`diff-*.ts*`, `review-*.ts*`, `recorded-diff.tsx`).

mod changes;
mod kind;
pub mod voice;

pub use self::changes::ThreadChanges;
use super::unbuilt::unbuilt;

unbuilt!(
    /// The changes of a session's folder. `own` is the panel of one conversation, else the tab that follows the chat.
    Diff(session: String, own: bool)
);
