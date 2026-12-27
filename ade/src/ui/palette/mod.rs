//! The command palette and what it searches (`palette*.ts*`, `quick-open.ts`).

mod model;
mod quick_open;

use gpui_kit::{App, Window};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Commands,
    Sessions,
    Files,
    /// The text of the files.
    Search,
    /// The text of the sessions.
    Found,
}

/// Opens it at `kind`; one that is open changes to it.
pub fn open(_kind: Kind, _: &mut Window, _: &mut App) {}

pub fn close(_: &mut Window, _: &mut App) {}

/// The kind of the palette that is open in the window.
pub fn shown(_: &Window, _: &App) -> Option<Kind> {
    None
}

/// Chooses the entry at `index` of the open palette, as the keys of its first nine do.
pub fn pick(_index: usize, _: &mut Window, _: &mut App) {}
