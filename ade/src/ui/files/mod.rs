//! The file tree, the editor and the previews (`file*.ts*`, `editor-*.ts`, `pdf-*.ts*`, `outside-file.tsx`,
//! `annotate*.ts*`).

mod annotate;
mod archive;
mod binary;
mod columns;
pub mod comments;
mod crypto;
mod csv;
mod database;
mod database_view;
mod disk;
mod document_view;
mod documents;
mod download;
mod drafts;
mod editor;
pub mod editors;
pub mod explorer;
pub mod explorer_view;
mod find;
mod font;
mod hex;
pub mod image;
mod kind;
mod lines;
pub mod link;
mod markdown;
mod mermaid;
mod notebook;
mod office;
mod outside;
mod package;
mod page;
mod password;
mod pdf;
mod pdf_view;
pub mod ports;
pub mod review;
mod rows;
mod text;
mod view;
mod watch;
mod xml;
mod zip;

use ade_core::layout::Tab;
use gpui_kit::{App, Task, Window};

pub use self::page::Document;
use super::unbuilt::unbuilt;

unbuilt!(
    /// The files of a session's folder, or one of them in a tab of its own (`pinned`).
    Files(session: String, pinned: Option<Tab>)
);

/// Opens the folder, or `file` in it, in the editor the user prefers; false without one that can.
pub fn open_in_editor(_session: &str, _file: Option<&super::nav::OpenFile>, _: &mut Window, _: &mut App) -> Task<Result<bool, String>> {
    Task::ready(Ok(false))
}

/// Edits of remote files whose saving failed, to look at before the app quits; None without any (`file-remote-recovery.tsx`).
pub fn recover_drafts(_: &mut App) -> Option<gpui_kit::AnyElement> {
    None
}
