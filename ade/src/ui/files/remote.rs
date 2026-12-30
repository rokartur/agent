//! A file of a session on another computer (`file-remote.tsx`): read there each time, never kept on a disk here, and
//! edited only while the host permits it.

use std::rc::Rc;

use ade_host::file_preview::{PreviewStat, RemoteRead, remote_read, remote_write};
use ade_host::window::SessionInfo;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, EventEmitter, FocusHandle, Focusable, Role, SharedString, Subscription, Task, Window, base, div, px};

use super::binary::count;
use super::drafts::{self, Left};
use super::editor::{self, FileEditor, Reading};
use super::text::TextView;
use super::view::{Source, failure, waiting};
use crate::host;
use crate::i18n::{tr, tr_with};
use crate::look::{look, radius, text};
use crate::ui::kit::{focus_ring, focus_visible};
use crate::ui::nav::OpenFile;

pub const PERMISSION: &str = "filesystem:write";
const REFUSED: &str = "The host no longer permits this edit. Check filesystem:write and reopen the file.";

/// The host and the folder of a session that works on another computer.
pub fn place(session: &SessionInfo) -> Option<(String, String)> {
    let remote = session.remote_host.as_ref().or(session.remote_cwd.as_ref()).is_some_and(|place| !place.is_empty());
    remote.then(|| (session.remote_host.clone().filter(|host| !host.is_empty()).unwrap_or_else(|| "Remote workspace".into()), session.remote_cwd.clone().unwrap_or_default()))
}

/// The revision an edit of this reading goes over; None where nothing may be written.
fn writable(read: &RemoteRead) -> Option<&str> {
    let whole = read.text.is_some() && !read.large && read.permissions.iter().any(|own| own == PERMISSION);
    read.revision.as_deref().filter(|revision| whole && revision.len() == 64 && revision.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')))
}

pub enum Event {
    Close,
}

/// One file. Another path gets another view, so the consent to load a large file does not travel.
pub struct Document {
    session: String,
    file: OpenFile,
    scope: String,
    focus: FocusHandle,
    visible: bool,
    allow_large: bool,
    read: Option<Rc<RemoteRead>>,
    error: Option<SharedString>,
    /// The host lets this file be written.
    pub editable: bool,
    /// The edit left behind that waited when the view opened. One left later belongs to another tab, whose text this view
    /// must not show.
    offered: Option<Option<u64>>,
    disclosed: Option<u64>,
    discarding: Option<u64>,
    /// The text that shows and the edit it is of, None for the file's own.
    text: Option<(Option<u64>, Entity<TextView>)>,
    editor: Option<Entity<FileEditor>>,
    _reading: Task<()>,
    _hears: Subscription,
    _closes: Option<Subscription>,
}

impl EventEmitter<Event> for Document {}

impl Focusable for Document {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.editor.as_ref().map_or_else(|| self.focus.clone(), |editor| editor.focus_handle(cx))
    }
}

impl Document {
    pub fn new(session: &SessionInfo, file: OpenFile, cx: &mut Context<Document>) -> Document {
        cx.on_release(|document, cx| {
            if let Some(editor) = document.editor.take() {
                FileEditor::close(&editor, cx);
            }
        })
        .detach();
        Document {
            session: session.id.clone(),
            scope: serde_json::json!([session.id, session.remote_host, session.remote_cwd, file.path]).to_string(),
            file,
            focus: cx.focus_handle(),
            visible: false,
            allow_large: false,
            read: None,
            error: None,
            editable: false,
            offered: None,
            disclosed: None,
            discarding: None,
            text: None,
            editor: None,
            _reading: Task::ready(()),
            _hears: drafts::watch(cx),
            _closes: None,
        }
    }

    /// The first time it shows, it reads. An edit left behind is covered again when the view goes away.
    pub fn show(&mut self, visible: bool, cx: &mut Context<Document>) {
        self.visible = visible;
        if visible && self.read.is_none() && self.error.is_none() {
            self.fetch(cx);
        }
        if !visible && self.revision().is_none() {
            (self.disclosed, self.discarding) = (None, None);
        }
        cx.notify();
    }

    /// Shows another line of the same file.
    pub fn reveal(&mut self, file: OpenFile, cx: &mut Context<Document>) {
        self.file = file.clone();
        if let Some(editor) = &self.editor {
            editor.update(cx, |editor, cx| editor.reveal(file, true, cx));
        } else if let Some((_, text)) = &self.text {
            text.update(cx, |text, cx| text.go_to(file.line, cx));
        }
    }

    fn revision(&self) -> Option<&str> {
        self.read.as_deref().filter(|_| self.error.is_none()).and_then(writable)
    }

    fn fetch(&mut self, cx: &mut Context<Document>) {
        let (id, path, large) = (self.session.clone(), self.file.path.clone(), self.allow_large);
        let reading = host::call(move |app| async move { remote_read(app, id, path, large).await }, cx);
        self._reading = cx.spawn(async move |this, cx| {
            let read = reading.await;
            let _ = this.update(cx, |document, cx| {
                match read {
                    Ok(read) => (document.read, document.error) = (Some(Rc::new(read)), None),
                    Err(error) => document.error = Some(error.into()),
                }
                document.text = None;
                document.editable = document.revision().is_some();
                if document.offered.is_none() {
                    document.offered = Some(drafts::waiting(Some(&document.scope), cx).first().map(|left| left.id));
                }
                cx.notify();
            });
        });
    }

    fn load_anyway(&mut self, cx: &mut Context<Document>) {
        (self.allow_large, self.read, self.error) = (true, None, None);
        self.fetch(cx);
        cx.notify();
    }

    fn edit(&mut self, text: String, revision: String, window: &mut Window, cx: &mut Context<Document>) -> Entity<FileEditor> {
        let (id, path, large, this) = (self.session.clone(), self.file.path.clone(), self.allow_large, cx.weak_entity());
        let read = {
            let (id, path, this) = (id.clone(), path.clone(), this.clone());
            move |cx: &mut App| -> Reading {
                let (id, path, this) = (id.clone(), path.clone(), this.clone());
                let reading = host::call(move |app| async move { remote_read(app, id, path, large).await }, cx);
                cx.spawn(async move |cx| {
                    let read = reading.await?;
                    let revision = writable(&read).map(String::from);
                    permit(&this, revision.is_some(), cx);
                    if revision.is_none() { Err(REFUSED.to_string()) } else { Ok((read.text, revision)) }
                })
            }
        };
        let write = move |revision: String, text: String, cx: &mut App| {
            let (id, path, this) = (id.clone(), path.clone(), this.clone());
            let writing = host::call(move |app| async move { remote_write(app, id, path, revision, text).await }, cx);
            cx.spawn(async move |cx| {
                let written = writing.await;
                match &written {
                    Ok(_) => permit(&this, true, cx),
                    Err(error) if error.contains(PERMISSION) => permit(&this, false, cx),
                    Err(_) => {}
                }
                written
            })
        };
        let remote = editor::Remote { scope: self.scope.clone(), resume: self.disclosed, text, revision, read: Rc::new(read), write: Rc::new(write) };
        let (session, file, focus) = (self.session.clone(), self.file.clone(), self.focus.clone());
        let editor = cx.new(|cx| FileEditor::new(session, file, Some(remote), true, focus, window, cx));
        self._closes = Some(cx.subscribe(&editor, |_, _, event: &editor::Event, cx| match event {
            editor::Event::Close => cx.emit(Event::Close),
        }));
        editor
    }

    /// The text of the file, or of the edit `of`, line by line.
    fn lines(&mut self, of: Option<u64>, shown: String, size: u64, window: &mut Window, cx: &mut Context<Document>) -> Entity<TextView> {
        if let Some((own, view)) = &self.text
            && *own == of
        {
            return view.clone();
        }
        let stat = PreviewStat { path: self.file.path.clone(), absolute: String::new(), directory: false, size, binary: false, modified_ms: None, executable: false };
        let source = Source { session: self.session.clone(), stat: Rc::new(stat), open: Rc::new(|_, _, _| ()), focus: self.focus.clone() };
        let line = self.file.line;
        let view = cx.new(|cx| TextView::new(source, None, line, Some(shown), window, cx));
        self.text = Some((of, view.clone()));
        view
    }

    /// An edit that is only in this window, and what can be done with it.
    fn unsaved(&mut self, left: Left, window: &mut Window, cx: &mut Context<Document>) -> AnyElement {
        let revealed = if self.visible && self.disclosed == Some(left.id) { left.reveal(cx) } else { None };
        let (large, writable) = (self.read.as_ref().filter(|_| self.error.is_none()).is_some_and(|read| read.large), self.revision().is_some());
        let mut line = tr("Unsaved edit in this window.", cx).to_string();
        if large {
            line = format!("{line} {}", tr("The host file is larger than 256 KiB. Load it to compare the versions.", cx));
        } else if !writable {
            line = format!("{line} {}", tr("Reconnect with write permission to resume editing.", cx));
        }
        let (id, shown) = (left.id, revealed.is_some());
        let row = div().flex().flex_wrap().gap(px(8.));
        let row = if self.discarding == Some(id) {
            row.child(div().w_full().child(tr("Discard the only copy of this edit? This cannot be undone.", cx)))
                .child(Choice::new("keep", "Keep edit", cx).on_click(cx.listener(|this, _, _, cx| {
                    this.discarding = None;
                    cx.notify();
                })))
                .child(Choice::new("discard", "Confirm discard", cx).on_click(cx.listener(move |_, _, _, cx| left.discard(cx))))
        } else {
            let label = match (writable, shown) {
                (true, _) => "Resume editing",
                (false, true) => "Hide unsaved edit",
                (false, false) => "Show unsaved edit",
            };
            row.child(Choice::new("disclose", label, cx).on_click(cx.listener(move |this, _, _, cx| {
                this.disclosed = if shown { None } else { Some(id) };
                cx.notify();
            })))
            .when(large, |row| row.child(Choice::new("load", "Load anyway", cx).on_click(cx.listener(|this, _, _, cx| this.load_anyway(cx)))))
            .when(!large && !writable, |row| row.child(Choice::new("retry", "Retry", cx).on_click(cx.listener(|this, _, _, cx| this.fetch(cx)))))
            .when(shown, |row| {
                row.child(Choice::new("give-up", "Discard unsaved edit", cx).on_click(cx.listener(move |this, _, _, cx| {
                    this.discarding = Some(id);
                    cx.notify();
                })))
            })
        };
        let note = text(div(), 400, 14., 20.).id("unsaved").role(Role::Alert).aria_label(SharedString::from(line.clone())).flex_none().p(px(12.)).child(line).child(row);
        let view = revealed.map(|edit| {
            let size = edit.len() as u64;
            self.lines(Some(id), edit, size, window, cx)
        });
        div().flex().flex_col().size_full().child(note).children(view.map(|view| div().flex().flex_col().flex_1().min_h_0().child(view))).into_any_element()
    }
}

fn permit(this: &gpui_kit::WeakEntity<Document>, editable: bool, cx: &mut gpui_kit::AsyncApp) {
    let _ = this.update(cx, |document, cx| {
        if document.editable != editable {
            document.editable = editable;
            cx.notify();
        }
    });
}

impl Render for Document {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Document>) -> impl IntoElement {
        let frame = div().size_full().min_h_0();
        if let Some(editor) = &self.editor {
            return frame.child(editor.clone());
        }
        let pending = self.read.is_none() && self.error.is_none();
        let revision = self.revision().map(String::from);
        let left = self.offered.flatten().and_then(|id| drafts::waiting(Some(&self.scope), cx).into_iter().find(|left| left.id == id));
        if let Some(left) = left.filter(|_| !pending && (revision.is_none() || self.disclosed.is_none())) {
            return frame.track_focus(&self.focus).child(self.unsaved(left, window, cx));
        }
        if let Some(error) = self.error.clone() {
            let retry = Choice::new("retry", "Retry", cx).on_click(cx.listener(|this, _, _, cx| this.fetch(cx)));
            let line = div().text_color(look(cx).danger).child(error.clone());
            return frame.track_focus(&self.focus).child(text(div(), 400, 14., 20.).id("failure").role(Role::Alert).aria_label(error).p(px(16.)).child(line).child(div().flex().child(retry)));
        }
        let Some(read) = self.read.clone() else { return frame.track_focus(&self.focus).child(waiting(tr("Loading…", cx), cx)) };
        if read.large {
            let line = tr_with("This file is larger than 256 KiB. Load {size} KiB from the remote workspace?", &[("size", &count(read.size.div_ceil(1024)))], cx);
            let load = Choice::new("load", "Load anyway", cx).on_click(cx.listener(|this, _, _, cx| this.load_anyway(cx)));
            return frame.track_focus(&self.focus).child(text(div(), 400, 14., 20.).p(px(16.)).text_color(look(cx).text_secondary).child(line).child(div().flex().child(load)));
        }
        let Some(shown) = read.text.clone() else { return frame.track_focus(&self.focus).child(failure(tr("The remote file is unavailable.", cx), cx)) };
        match revision {
            Some(revision) => {
                let editor = self.edit(shown, revision, window, cx);
                self.editor = Some(editor.clone());
                frame.child(editor)
            }
            None => {
                let view = self.lines(None, shown, read.size, window, cx);
                frame.flex().flex_col().child(view)
            }
        }
    }
}

/// The outlined buttons of these notes.
#[derive(IntoElement)]
struct Choice {
    id: &'static str,
    label: SharedString,
    click: Option<Box<dyn Fn(&gpui_kit::ClickEvent, &mut Window, &mut App)>>,
}

impl Choice {
    fn new(id: &'static str, label: &str, cx: &App) -> Choice {
        Choice { id, label: tr(label, cx), click: None }
    }

    fn on_click(mut self, click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static) -> Choice {
        self.click = Some(Box::new(click));
        self
    }
}

impl RenderOnce for Choice {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = window.use_keyed_state(self.id, cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::MD, 1., 1., cx));
        let look = look(cx);
        let over = look.surface_muted;
        text(base::Button::new(self.id), 400, 14., 20.)
            .track_focus(&focus)
            .accessibility_label(self.label.clone())
            .relative()
            .mt(px(8.))
            .rounded(radius::MD)
            .border_1()
            .border_color(look.border_subtle)
            .px(px(12.))
            .py(px(4.))
            .text_color(look.foreground)
            .hover(move |style| style.bg(over))
            .when_some(self.click, |button, click| button.on_click(move |event, window, cx| click(event, window, cx)))
            .child(self.label)
            .children(ring)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(text: Option<&str>, large: bool, permission: &str, revision: &str) -> RemoteRead {
        RemoteRead { cwd: "/srv".into(), path: "a".into(), size: 1, text: text.map(String::from), large, permissions: vec![permission.into()], revision: Some(revision.into()) }
    }

    #[test]
    fn a_whole_text_with_a_grant_and_a_revision_may_be_written() {
        let revision = "0a".repeat(32);
        assert_eq!(writable(&reading(Some("x"), false, PERMISSION, &revision)), Some(revision.as_str()));
        for refused in [
            reading(None, false, PERMISSION, &revision),
            reading(Some("x"), true, PERMISSION, &revision),
            reading(Some("x"), false, "filesystem:read", &revision),
            reading(Some("x"), false, PERMISSION, "0A"),
        ] {
            assert_eq!(writable(&refused), None);
        }
    }
}
