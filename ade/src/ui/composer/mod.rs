//! The message field of a conversation with its controls, attachments, queue, voice and questions (`composer*.ts*`,
//! `question*.ts*`, `model-picker.tsx`).

use std::path::PathBuf;

use gpui_kit::{App, BoxShadow, Hsla, Styled, Window, px};

use crate::look::{look, radius};

pub mod actions;
pub mod answers;
pub mod attachments;
pub mod background;
pub mod chips;
mod citation_comment;
pub mod citations;
mod commands;
pub mod field;
pub mod file_card;
pub mod files;
pub mod goals;
pub mod history;
pub mod language_picker;
pub mod layout;
pub mod limits;
pub mod line_keys;
mod linked;
pub mod markdown;
pub mod mentions;
pub mod menu_items;
pub mod models;
pub mod parallel;
pub mod parts;
mod pasted_key_dialog;
pub mod pasted_keys;
pub mod pastes;
pub mod pickers;
pub mod pill;
pub mod pull_request;
pub mod question;
pub mod question_files;
pub mod question_form;
pub mod queue;
pub mod queue_list;
pub mod secret_card;
pub mod send;
mod sending;
mod shell_review;
mod side_question;
pub mod stash;
pub mod stash_drawer;
pub mod tokens;
mod trigger_menu;
pub mod triggers;
pub mod view;
pub mod vim;
pub mod workspace_paths;

pub use view::Composer;

/// The surface of what stands on the composer's top edge: the menu of a trigger, the stash and its tab. Its line is
/// inside it, and it has none where it meets the composer.
fn drawer<E: Styled>(element: E, cx: &App) -> E {
    let look = look(cx);
    let line = if look.choice.high_contrast { look.border_strong } else { look.composer_outline };
    let side = |x: f32, y: f32| {
        let mut side = crate::look::shadow(1., y, 0., 0.);
        (side.color, side.offset.x, side.inset) = (line, px(x), true);
        side
    };
    let mut lines = vec![side(1., 0.), side(-1., 0.), side(0., 1.)];
    if !look.choice.high_contrast {
        lines.push(crate::look::shadow(0.05, 1., 2., 0.));
    }
    crate::look::glass(element, cx).min_w_0().overflow_hidden().border_0().rounded(px(0.)).rounded_t(radius::XL2).shadow(lines)
}

/// `0 0 0 1px`: a line around a box that takes no room.
fn outline(color: Hsla) -> BoxShadow {
    BoxShadow { color, ..crate::look::shadow(0., 0., 0., 1.) }
}

/// Gives files and folders that were dropped on a conversation to its composer. Folders are only named, so they need a
/// composer that shows; files wait for one.
pub fn attach(id: &str, paths: Vec<PathBuf>, window: &mut Window, cx: &mut App) {
    let shown = view::shown(id, Some(window.window_handle().window_id()), cx);
    if let Some(form) = shown.as_ref().and_then(|composer| composer.read(cx).form().cloned())
        && form.update(cx, |form, cx| form.drop_files(&paths, window.mouse_position(), cx))
    {
        return;
    }
    let (folders, files) = files::sort_dropped(paths);
    attachments::attach_to_composer(id, files, cx);
    if let Some(composer) = shown.filter(|_| !folders.is_empty()) {
        composer.update(cx, |composer, cx| composer.add_folders(folders, window, cx));
    }
}

/// Holds the messages that wait for the agent of session `id`, as Stop does.
pub fn pause_queue(id: &str, cx: &mut App) {
    queue::queue_of::<attachments::Attachment>(id, cx).update(cx, |queue, cx| {
        queue.pause();
        cx.notify();
    });
}

/// Empties the message field of session `id` when it shows: its text and its files.
pub fn discard_draft(id: &str, window: &mut Window, cx: &mut App) {
    if let Some(composer) = view::shown(id, Some(window.window_handle().window_id()), cx) {
        composer.update(cx, |composer, cx| {
            composer.files.update(cx, |files, cx| drop(files.take_all(cx)));
            composer.field.update(cx, |field, cx| field.set("", window, cx));
        });
    }
}

/// Whether the composer of session `id` shows and can start its agent again: a server names the command for it, and any
/// other agent but the terminal can.
pub fn restarts(id: &str, window: &Window, cx: &mut App) -> bool {
    let Some(composer) = view::shown(id, Some(window.window_handle().window_id()), cx) else { return false };
    let facts = &composer.read(cx).facts;
    if facts.state.served { facts.has("reload") } else { !facts.private() && facts.agent.first().is_none_or(|program| program != "terminal") }
}

/// Starts the agent of session `id` again. False when its composer does not show.
pub fn restart(id: &str, window: &mut Window, cx: &mut App) -> bool {
    let Some(composer) = view::shown(id, Some(window.window_handle().window_id()), cx) else { return false };
    composer.update(cx, |composer, cx| composer.restart(window, cx));
    true
}
