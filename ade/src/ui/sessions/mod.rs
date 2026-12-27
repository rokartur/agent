//! The saved sessions of Agent's command line: open, resume, attach (`cli-sessions.tsx`).

use gpui_kit::{App, Window};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Saved {
    Open,
    Resume,
    Attach,
}

/// Lists them, for `from`, the session in front.
pub fn choose(_what: Saved, _from: Option<String>, _: &mut Window, _: &mut App) {}
