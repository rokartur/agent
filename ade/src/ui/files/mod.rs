//! The file tree, the editor and the previews (`file*.ts*`, `editor-*.ts`, `pdf-*.ts*`, `outside-file.tsx`,
//! `annotate*.ts*`).

mod annotate;
mod annotate_view;
mod archive;
pub mod attached;
mod binary;
mod columns;
pub mod comments;
mod crypto;
mod csv;
mod database;
mod database_view;
pub mod dialog;
mod disk;
mod document_view;
mod documents;
mod download;
mod drafts;
mod editor;
mod editor_keys;
pub mod editors;
pub mod explorer;
pub mod explorer_view;
mod find;
mod font;
mod grounds;
mod hex;
pub mod image;
mod inert;
mod kind;
mod lines;
pub mod link;
mod markdown;
mod mermaid;
mod notebook;
mod office;
pub mod outside;
mod package;
mod page;
mod password;
mod pdf;
mod pdf_view;
pub mod ports;
pub mod ports_view;
mod recovery;
mod remote;
pub mod review;
mod rows;
mod search;
mod tab;
#[cfg(test)]
mod tests;
mod text;
mod view;
mod watch;
mod xml;
mod zip;

use gpui_kit::{AnyElement, App, Task, Window};

pub use self::annotate_view::annotate;
pub use self::kind::mime;
#[cfg(feature = "driver")]
pub use self::page::Pages;
pub use self::page::{Document, Heard, Player};
pub use self::ports_view::{Ports, forward_ports, forwarded};
pub use self::tab::Files;
use super::nav::OpenFile;

/// Opens the folder, or `file` in it, in the editor the user prefers; false without one that can.
pub fn open_in_editor(session: &str, file: Option<&OpenFile>, _: &mut Window, cx: &mut App) -> Task<Result<bool, String>> {
    let on_remote = super::data::session(session, cx).is_some_and(|session| remote::place(&session).is_some());
    editors::open_favorite(session, file, on_remote, cx)
}

/// The button that shows the edits of remote files whose saving failed, before the app quits; None without any.
pub fn recover_drafts(cx: &mut App) -> Option<AnyElement> {
    recovery::button(cx)
}
