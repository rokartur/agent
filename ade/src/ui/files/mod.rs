//! The file tree, the editor and the previews (`file*.ts*`, `editor-*.ts`, `pdf-*.ts*`, `outside-file.tsx`,
//! `annotate*.ts*`).

mod annotate;
mod archive;
mod binary;
pub mod comments;
mod crypto;
mod csv;
mod database;
mod disk;
mod documents;
pub mod editors;
mod explorer;
mod find;
mod font;
mod hex;
pub mod image;
mod kind;
mod lines;
pub mod link;
mod markdown;
mod notebook;
mod office;
mod outside;
mod package;
mod password;
mod pdf;
pub mod ports;
pub mod review;
mod rows;
mod text;
mod view;
mod xml;
mod zip;

use ade_core::layout::Tab;
use gpui_kit::{App, Task, Window};

use super::unbuilt::unbuilt;

unbuilt!(
    /// The files of a session's folder, or one of them in a tab of its own (`pinned`).
    Files(session: String, pinned: Option<Tab>)
);
unbuilt!(
    /// A page of HTML from the session's folder, without access to the app.
    Document(session: String, path: String)
);

/// Opens the folder, or `file` in it, in the editor the user prefers; false without one that can.
pub fn open_in_editor(_session: &str, _file: Option<&super::nav::OpenFile>, _: &mut Window, _: &mut App) -> Task<Result<bool, String>> {
    Task::ready(Ok(false))
}

/// Edits of remote files whose saving failed, to look at before the app quits; None without any (`file-remote-recovery.tsx`).
pub fn recover_drafts(_: &mut App) -> Option<gpui_kit::AnyElement> {
    None
}
