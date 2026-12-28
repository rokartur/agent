//! A file of the session in a dialog over the chat, where a link to it opens (`FilePreviewDialog.tsx` of T3 Code). The side
//! panel stays as it is, until the file is taken there.

use std::collections::HashMap;

use ade_core::layout::Tab;
use gpui_kit::prelude::*;
use gpui_kit::{App, Entity, Global, SharedString, Window, WindowId, div, px};

use super::tab::Files;
use crate::i18n::tr;
use crate::prefs::{self, FileLinks};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dialog::{Dialog, Dismiss, Handle};
use crate::ui::nav::{Go, OpenFile, go};
use crate::ui::tabs::TabContent as _;

const WIDE: f32 = 1024.;
const HIGH: f32 = 896.;

/// The dialog of each window.
#[derive(Default)]
struct Open(HashMap<WindowId, (Entity<Files>, Handle)>);

impl Global for Open {}

/// Opens the file a link in the chat of `session` names, where the user has such links open.
pub fn open_link(session: String, file: OpenFile, window: &mut Window, cx: &mut App) {
    if prefs::get(cx).file_link_open_target == FileLinks::Panel || matches!(file.path.as_str(), "" | ".") || file.path.ends_with('/') {
        return go(Go::FileTab { owner: session, file, document: false }, window, cx);
    }
    open(session, file, window, cx);
}

pub fn open(session: String, file: OpenFile, window: &mut Window, cx: &mut App) {
    close(window, cx);
    let (owner, path) = (session.clone(), file.path.clone());
    let tab = Tab::File { id: "dialog".into(), session, path, line: file.line, column: file.column, preview: file.preview, document: false };
    let files = cx.new(|cx| Files::in_dialog(owner, tab, window, cx));
    files.update(cx, |files, cx| files.show(true, window, cx));
    let (named, gone) = (files.clone(), files.clone());
    let dialog = Dialog::of(&files, |files, dialog, window, cx| {
        let high = (window.viewport_size().height * 0.85).min(px(HIGH));
        let panel = {
            let (owner, file) = files.for_panel(cx);
            Button::new("open-in-panel").variant(Variant::Ghost).size_of(Size::Sm).icon("panel-right", 14.).label(tr("Open in panel", cx)).on_click(move |_, window, cx| {
                if let Some(file) = file.clone() {
                    go(Go::FileTab { owner: owner.clone(), file, document: false }, window, cx);
                }
            })
        };
        let shown = cx.entity();
        div()
            .id("file-dialog")
            .data("testid", "file-dialog")
            .flex()
            .flex_col()
            .h(high - px(2.))
            // The dialog opens with the keyboard at its head, and what looks for text in the file is the file's.
            .on_key_down(cx.listener(|files, event: &gpui_kit::KeyDownEvent, window, cx| {
                let keys = &event.keystroke;
                let find = keys.key == "f" && keys.modifiers.secondary(cx) && !keys.modifiers.shift && !keys.modifiers.alt;
                if find && files.take_find(window, cx) {
                    cx.stop_propagation();
                    let keys = keys.clone();
                    window.defer(cx, move |window, cx| {
                        window.dispatch_keystroke(keys, cx);
                    });
                }
            }))
            .child(div().flex().flex_none().items_center().justify_end().gap(px(4.)).p(px(8.)).child(panel).child(Dismiss(dialog.clone())))
            .child(div().flex_1().min_h_0().child(shown))
    });
    let handle = dialog
        .names(move |cx| named.read(cx).name().unwrap_or_else(|| SharedString::from("File")))
        .fades()
        .on_close(move |window, cx| gone.update(cx, |files, cx| files.show(false, window, cx)))
        .w(px(WIDE))
        .open(window, cx);
    if !cx.has_global::<Open>() {
        cx.on_window_closed(|cx, closed| drop(cx.global_mut::<Open>().0.remove(&closed))).detach();
    }
    cx.default_global::<Open>().0.insert(window.window_handle().window_id(), (files, handle));
}

/// Something else comes into view in the window, which the dialog would cover.
pub fn close(window: &mut Window, cx: &mut App) {
    if !cx.has_global::<Open>() {
        return;
    }
    if let Some((_, handle)) = cx.global_mut::<Open>().0.remove(&window.window_handle().window_id()) {
        handle.close(window, cx);
    }
}

/// Whether going there shows something the dialog would lie over.
pub fn gives_way(to: &Go) -> bool {
    match to {
        Go::Subagent { automatic, .. } => !automatic,
        Go::Session(_)
        | Go::Lane { .. }
        | Go::Related { .. }
        | Go::Reveal(_)
        | Go::Tab(_)
        | Go::Page(_)
        | Go::Back
        | Go::Forward
        | Go::New { .. }
        | Go::Browser { .. }
        | Go::WebPage(_)
        | Go::BrowserTab { .. }
        | Go::Terminal { .. }
        | Go::AddTerminal(_)
        | Go::File { .. }
        | Go::FileTab { .. }
        | Go::Diff { .. }
        | Go::Linked { .. }
        | Go::Insert { .. } => true,
        _ => false,
    }
}
