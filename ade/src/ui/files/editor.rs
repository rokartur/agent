//! A text file in the editor (`file-editor.tsx`). It saves itself a second after the last key and when it loses the
//! keyboard. A save that finds other text on disk stops, and so does a reading over unsaved text: both versions stay until
//! a person picks one.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use ade_core::store::EditorDraft;
use ade_host::files::{file_blame, format_file, read_editor_draft, read_text_file, write_text_file};
use gpui_kit::base::input::RopeExt as _;
use gpui_kit::component::input::{Editor, EditorState, GutterStyle, InputEvent, TabSize};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, AsyncApp, AvailableSpace, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, InspectedPart, KeyDownEvent, MouseButton, Pixels, Role, SharedString,
    Subscription, Task, Window, canvas, div, point, px, rgb,
};
use unicode_segmentation::UnicodeSegmentation as _;

use super::drafts::Draft;
use super::grounds::Grounds;
use super::search::Finder;
use super::{columns, comments, editor_keys, review};
use crate::host;
use crate::i18n::{tr, tr_with};
use crate::look::{look, mono_family, text};
use crate::ui::keys;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::placeholder::unmarked;
use crate::ui::kit::scroll_area::{Kind, Scrollbars};
use crate::ui::nav::OpenFile;

/// What the kit's editor keeps left of its numbers and over its lines.
const PADDING: f32 = 6.;
const TOP: f32 = 8.;
/// What it keeps right of its lines more than the web's does.
const RIGHT: f32 = 18.;
const AUTOSAVE: Duration = Duration::from_millis(1000);
/// How long the caret rests on a line before Git is asked whose it is.
const RESTS: Duration = Duration::from_millis(200);

/// Where the text stands against the disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status {
    Saved,
    Unsaved,
    Conflict,
}

/// A file's text as its host has it now, None when it is gone. The revision is another computer's.
pub type Reading = Task<Result<(Option<String>, Option<String>), String>>;

/// A file of another computer: how it is read and written there.
#[derive(Clone)]
pub struct Remote {
    pub scope: String,
    /// The edit of an editor that is gone, to go on with.
    pub resume: Option<u64>,
    pub text: String,
    pub revision: String,
    pub read: Rc<dyn Fn(&mut App) -> Reading>,
    pub write: Rc<dyn Fn(String, String, &mut App) -> Task<Result<String, String>>>,
}

pub enum Event {
    /// The file is given up: the view goes back to the tree.
    Close,
}

struct Open {
    editor: Entity<EditorState>,
    finder: Entity<Finder>,
    /// The text last read or written, None when the file is gone.
    saved: Option<String>,
    crlf: bool,
    dirty: bool,
    /// Nothing is written until a person picks a version.
    blocked: bool,
    draft: Entity<Draft>,
    revision: Option<String>,
    /// Held during a save.
    turn: Arc<async_lock::Mutex<()>>,
    _hears: [Subscription; 3],
}

pub struct FileEditor {
    session: String,
    file: OpenFile,
    remote: Option<Remote>,
    window: AnyWindowHandle,
    focus: FocusHandle,
    open: Option<Open>,
    status: Status,
    deleted: bool,
    recovered: bool,
    error: Option<SharedString>,
    wrap: bool,
    uncommitted: bool,
    /// Counts the readings: a late answer to an old one is dropped.
    readings: usize,
    line: u32,
    attribution: Option<SharedString>,
    /// What the attribution was asked for.
    attributed: Option<(u32, usize, Status, bool)>,
    /// The line of a link that is not shown yet, and whether the keyboard goes there.
    reveal: Option<bool>,
    _loading: Task<()>,
    _autosave: Task<()>,
    _blame: Task<()>,
    _hears: [Subscription; 3],
}

impl EventEmitter<Event> for FileEditor {}

impl Focusable for FileEditor {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.open.as_ref().map_or_else(|| self.focus.clone(), |open| open.editor.focus_handle(cx))
    }
}

/// Where a link's line and column, both from 1 and the column in UTF-16 units, are in `text`: the start of the letter there.
pub fn source_position(text: &str, row: u32, column: u32) -> usize {
    let row = row.max(1) as usize - 1;
    let start = if row == 0 { 0 } else { text.match_indices('\n').nth(row - 1).map_or_else(|| text.rfind('\n').map_or(0, |at| at + 1), |(at, _)| at + 1) };
    let line = &text[start..text[start..].find('\n').map_or(text.len(), |end| start + end)];
    let wanted = column.max(1) as usize - 1;
    let mut units = 0;
    for (at, letter) in line.grapheme_indices(true) {
        units += letter.encode_utf16().count();
        if units > wanted {
            return start + at;
        }
    }
    start + line.len()
}

/// Puts the caret at `at`, and its line in the middle of the view.
pub(super) fn show_in_middle(editor: &mut EditorState, at: usize, cx: &mut Context<EditorState>) {
    editor.set_selected_range(at..at, cx);
    if let Some(line) = editor.line_height() {
        let line = f64::from(f32::from(line));
        let shown = editor.display_map().offset_to_display_row(at, false) as f64;
        let height = f64::from(f32::from(editor.input_bounds().size.height));
        let most = (editor.content_height_f64() - height).max(0.);
        editor.set_scroll_y_f64(-((shown + 0.5) * line - height / 2.).clamp(0., most), cx);
    }
}

/// The language of a file, by its extension or its whole name.
fn language(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    name.rsplit_once('.').map_or(name.clone(), |(_, extension)| extension.to_string())
}

/// Files that indent with tabs go on with them, the others with two blanks.
fn tabs(text: &str) -> TabSize {
    if text.contains("\n\t") { TabSize { tab_size: 4, hard_tabs: true } } else { TabSize { tab_size: 2, hard_tabs: false } }
}

impl FileEditor {
    pub fn new(session: String, file: OpenFile, remote: Option<Remote>, wrap: bool, focus: FocusHandle, window: &mut Window, cx: &mut Context<FileEditor>) -> FileEditor {
        // What an agent wrote shows when the window comes back to the front.
        let woken = cx.observe_window_activation(window, |view, window, cx| {
            if window.is_window_active() {
                view.reread(cx);
            }
        });
        // Heard before the text's own keys: Cmd+D, Cmd+F and Cmd+/ belong to an editor that has the keyboard, unless a
        // command has them there.
        let this = cx.weak_entity();
        let pressed = cx.intercept_keystrokes(move |event, window, cx| {
            if keys::taken(cx) {
                return;
            }
            let _ = this.update(cx, |view, cx| {
                let Some(open) = &view.open else { return };
                let typing = open.editor.focus_handle(cx).is_focused(window);
                if open.finder.update(cx, |finder, cx| finder.press(&event.keystroke, typing, window, cx)) {
                    return cx.stop_propagation();
                }
                let Some(key) = editor_keys::key(&event.keystroke, cfg!(target_os = "macos"), cx).filter(|_| typing) else { return };
                let language = language(&view.file.path);
                open.editor.update(cx, |editor, cx| editor_keys::press(key, &language, editor, window, cx));
                cx.stop_propagation();
            });
        });
        let mut view = FileEditor {
            session,
            reveal: file.line.map(|_| false),
            file,
            remote,
            window: window.window_handle(),
            focus,
            open: None,
            status: Status::Saved,
            deleted: false,
            recovered: false,
            error: None,
            wrap,
            uncommitted: false,
            readings: 0,
            line: 1,
            attribution: None,
            attributed: None,
            _loading: Task::ready(()),
            _autosave: Task::ready(()),
            _blame: Task::ready(()),
            _hears: [woken, pressed, comments::watch(cx)],
        };
        view.load(cx);
        view
    }

    fn load(&mut self, cx: &mut Context<FileEditor>) {
        (self.error, self.status, self.recovered) = (None, Status::Saved, false);
        cx.notify();
        let reading = match &self.remote {
            Some(remote) => Task::ready(Ok((Some(remote.text.clone()), None))),
            None => {
                let (session, path) = (self.session.clone(), self.file.path.clone());
                host::call(
                    move |app| async move {
                        let text = read_text_file(app.state(), session.clone(), path.clone()).await?;
                        Ok::<_, String>((text, read_editor_draft(app.state(), session, path).await?))
                    },
                    cx,
                )
            }
        };
        let window = self.window;
        self._loading = cx.spawn(async move |this, cx| {
            let read = reading.await;
            let _ = window.update(cx, |_, window, cx| {
                this.update(cx, |view, cx| {
                    match read {
                        Ok((None, None)) => view.error = Some(tr("This file was deleted.", cx)),
                        Ok((text, draft)) => view.show(text, draft, window, cx),
                        Err(error) => view.error = Some(error.into()),
                    }
                    cx.notify();
                })
            });
        });
    }

    fn show(&mut self, text: Option<String>, draft: Option<EditorDraft>, window: &mut Window, cx: &mut Context<FileEditor>) {
        let draft = match &self.remote {
            Some(remote) => {
                let this = cx.weak_entity();
                let save = move |cx: &mut App| this.upgrade().map_or_else(|| Task::ready(()), |this| FileEditor::save(&this, cx));
                Draft::remote(&remote.scope, remote.resume, save, cx)
            }
            None => Draft::local(&self.session, &self.file.path, draft, cx),
        };
        let previous = draft.read(cx).text().map(String::from);
        let restore = previous.is_some() && previous != text;
        (self.deleted, self.recovered) = (text.is_none(), restore);
        if restore {
            self.status = Status::Conflict;
        } else if previous.is_some() {
            // The file has this edit already.
            self.keep(&draft, None, cx);
        }
        let shown = previous.or_else(|| text.clone()).unwrap_or_default();
        let crlf = shown.contains("\r\n");
        let (plain, wrap, language) = (shown.replace("\r\n", "\n"), self.wrap, language(&self.file.path));
        let editor = cx.new(|cx| {
            let mut editor = EditorState::new(window, cx)
                .language(language)
                .tab_size(tabs(&plain))
                .indent_with_tab(false)
                .indent_guides(false)
                .soft_wrap(wrap)
                .scroll_beyond_last_line(Some(0))
                .searchable(false)
                .active_line_only_when_focused(true);
            editor.set_highlighter_factory(crate::highlight::editor(), cx);
            editor.set_scrollbar_renderer(Some(Rc::new(|context, _, _| {
                let bars = Scrollbars::new("bars", &context, context.axis(), Kind::System);
                div().relative().size_full().child(div().absolute().top_0().bottom_0().left_0().right(px(RIGHT)).child(bars)).into_any_element()
            })));
            // CodeMirror's `.cm-foldPlaceholder`, the same in the dark.
            editor.set_fold_placeholder_renderer(
                Some(Rc::new(|_| {
                    let mark = div().mx(px(1.)).px(px(1.)).rounded(px(3.)).border_1().border_color(rgb(0xdddddd)).bg(rgb(0xeeeeee)).text_color(rgb(0x888888));
                    mark.cursor_pointer().child("…").into_any_element()
                })),
                cx,
            );
            editor.set_value(plain, window, cx);
            editor
        });
        let typed = cx.subscribe(&editor, |view: &mut FileEditor, _, event: &InputEvent, cx| match event {
            InputEvent::Change => view.edited(cx),
            InputEvent::Blur => FileEditor::save(&cx.entity(), cx).detach(),
            _ => {}
        });
        let moved = cx.observe(&editor, |view: &mut FileEditor, editor, cx| {
            let line = editor.read(cx).cursor_position().line + 1;
            if view.line != line {
                view.line = line;
                cx.notify();
            }
        });
        let finder = cx.new(|cx| Finder::new(&editor, window, cx));
        let finds = cx.observe(&finder, |_, _, cx| cx.notify());
        let revision = self.remote.as_ref().map(|remote| remote.revision.clone());
        if self.focus.is_focused(window) && self.file.line.is_some() {
            editor.update(cx, |editor, cx| editor.focus(window, cx));
        }
        self.open = Some(Open { editor, finder, saved: text, crlf, dirty: restore, blocked: restore, draft, revision, turn: Arc::default(), _hears: [typed, moved, finds] });
    }

    pub(super) fn contents(&self, cx: &App) -> String {
        let Some(open) = &self.open else { return String::new() };
        let text = open.editor.read(cx).value();
        if open.crlf { text.replace('\n', "\r\n") } else { text.to_string() }
    }

    /// Writes a recovery copy, or drops it, and says when that fails.
    fn keep(&self, draft: &Entity<Draft>, text: Option<String>, cx: &mut Context<FileEditor>) {
        let writing = Draft::write(draft, text, cx);
        cx.spawn(async move |this, cx| {
            if let Err(error) = writing.await {
                let _ = this.update(cx, |view, cx| view.fail(error, cx));
            }
        })
        .detach();
    }

    fn fail(&mut self, error: impl Into<SharedString>, cx: &mut Context<FileEditor>) {
        self.error = Some(error.into());
        cx.notify();
    }

    fn edited(&mut self, cx: &mut Context<FileEditor>) {
        let next = self.contents(cx);
        let Some(open) = &mut self.open else { return };
        open.dirty = open.saved.as_ref() != Some(&next);
        let (dirty, blocked, draft) = (open.dirty, open.blocked, open.draft.clone());
        if !blocked {
            self.status = if dirty { Status::Unsaved } else { Status::Saved };
        }
        self.keep(&draft, dirty.then_some(next), cx);
        cx.notify();
        self._autosave = if blocked {
            Task::ready(())
        } else {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(AUTOSAVE).await;
                if let Some(this) = this.upgrade() {
                    // Not awaited here: the next key drops this task, and must not cut a save short.
                    cx.update(|cx| FileEditor::save(&this, cx)).detach();
                }
            })
        };
    }

    /// Saves what is not saved. The task holds the editor, so that a closed tab still saves.
    pub fn save(this: &Entity<FileEditor>, cx: &mut App) -> Task<()> {
        let this = this.clone();
        cx.spawn(async move |cx| {
            // Read here: the editor itself may be what asks, in the middle of its own update.
            let Some(turn) = this.read_with(cx, |view, _| view.open.as_ref().map(|open| open.turn.clone())) else { return };
            let _turn = turn.lock().await;
            // With nothing to write it says nothing, so a late autosave leaves a formatter's message where it is.
            if this.read_with(cx, |view, _| view.open.as_ref().is_some_and(|open| open.dirty && !open.blocked)) {
                FileEditor::write_all(&this, cx).await;
            }
        })
    }

    async fn write_all(this: &Entity<FileEditor>, cx: &mut AsyncApp) {
        let written = loop {
            match FileEditor::write_once(this, cx).await {
                Ok(true) => {}
                Ok(false) => break Ok(()),
                Err(error) => break Err(error),
            }
        };
        this.update(cx, |view, cx| {
            let Some(open) = &mut view.open else { return };
            match written {
                Ok(()) if open.blocked => return,
                Ok(()) => {
                    view.status = if open.dirty { Status::Unsaved } else { Status::Saved };
                    (view.error, view.recovered) = (None, false);
                }
                Err(error) => {
                    open.blocked = true;
                    (view.status, view.error) = (Status::Conflict, Some(error.into()));
                }
            }
            cx.notify();
        });
    }

    /// One round of a save; false when there is nothing to save.
    async fn write_once(this: &Entity<FileEditor>, cx: &mut AsyncApp) -> Result<bool, String> {
        let started = this.update(cx, |view, cx| {
            let open = view.open.as_ref().filter(|open| open.dirty && !open.blocked)?;
            let (draft, text) = (open.draft.clone(), view.contents(cx));
            let copying = Draft::write(&draft, Some(text.clone()), cx);
            Some((draft, text, copying))
        });
        let Some((draft, text, copying)) = started else { return Ok(false) };
        copying.await?;
        if this.read_with(cx, |view, cx| view.contents(cx) != text || view.open.as_ref().is_none_or(|open| open.blocked)) {
            return Ok(true);
        }
        let (view, sent) = (this.clone(), text.clone());
        let committed = cx.update(|cx| Draft::commit(&draft, text.clone(), move |copy, cx| FileEditor::send(&view, sent, copy, cx), cx)).await?;
        if !committed {
            return Ok(true);
        }
        let dropping = this.update(cx, |view, cx| {
            let now = view.contents(cx);
            let open = view.open.as_mut()?;
            open.dirty = now != text;
            open.saved = Some(text);
            (!open.dirty).then(|| Draft::write(&draft, None, cx))
        });
        if let Some(dropping) = dropping {
            dropping.await?;
        }
        Ok(true)
    }

    /// Writes the text to the file, here or on its own computer.
    fn send(this: &Entity<FileEditor>, text: String, copy: Option<String>, cx: &mut App) -> Task<Result<(), String>> {
        let view = this.read(cx);
        let Some(open) = &view.open else { return Task::ready(Ok(())) };
        let Some(remote) = &view.remote else {
            let (session, path, saved) = (view.session.clone(), view.file.path.clone(), open.saved.clone());
            return host::call(move |app| async move { write_text_file(app.state(), session, path, saved, text, copy).await }, cx);
        };
        let Some(revision) = open.revision.clone() else { return Task::ready(Err("Reload the file from its host before saving.".into())) };
        let writing = (remote.write.clone())(revision, text, cx);
        let this = this.clone();
        cx.spawn(async move |cx| {
            let next = writing.await?;
            this.update(cx, |view, _| {
                if let Some(open) = &mut view.open {
                    open.revision = Some(next);
                }
            });
            Ok(())
        })
    }

    fn read(&self, cx: &mut App) -> Reading {
        match &self.remote {
            Some(remote) => (remote.read.clone())(cx),
            None => {
                let (session, path) = (self.session.clone(), self.file.path.clone());
                host::call(move |app| async move { Ok((read_text_file(app.state(), session, path).await?, None)) }, cx)
            }
        }
    }

    /// mod+S: saves, and has the project's formatter go over the file. Only then, as it would move the text under the
    /// caret of one who types.
    fn save_and_format(&mut self, cx: &mut Context<FileEditor>) {
        let (saving, this) = (FileEditor::save(&cx.entity(), cx), cx.entity());
        let (session, path, remote) = (self.session.clone(), self.file.path.clone(), self.remote.is_some());
        cx.spawn(async move |_, cx| {
            saving.await;
            let turn = this.update(cx, |view, _| {
                let open = view.open.as_ref().filter(|open| !remote && !open.dirty && !open.blocked)?;
                view.error = None;
                Some(open.turn.clone())
            });
            let Some(turn) = turn else { return };
            let failure = {
                // Keeps the watcher's reading and the autosave out until the formatted text is in.
                let _turn = turn.lock().await;
                let read = cx.update(|cx| {
                    host::call(
                        move |app| async move {
                            let ran = format_file(app.state(), session.clone(), path.clone()).await?;
                            if ran { read_text_file(app.state(), session, path).await } else { Ok(None) }
                        },
                        cx,
                    )
                });
                match read.await {
                    Ok(Some(disk)) => {
                        this.update(cx, |view, cx| match &mut view.open {
                            Some(open) if open.saved.as_ref() == Some(&disk) => {}
                            Some(open) if open.dirty => open.saved = Some(disk),
                            _ => view.show_disk(disk, cx),
                        });
                        None
                    }
                    Ok(None) => None,
                    Err(error) => Some(error),
                }
            };
            // What was typed meanwhile wins over the formatting.
            if this.read_with(cx, |view, _| view.open.as_ref().is_some_and(|open| open.dirty)) {
                cx.update(|cx| FileEditor::save(&this, cx)).await;
            } else if let Some(reading) = this.update(cx, |view, cx| view.rereading(cx)) {
                // Waited for: the reading would clear the failure that is told after it.
                reading.await;
            }
            if let Some(failure) = failure {
                this.update(cx, |view, cx| view.fail(failure, cx));
            }
        })
        .detach();
    }

    /// Takes the disk's text when nothing here is unsaved, else marks the conflict.
    pub fn reread(&mut self, cx: &mut Context<FileEditor>) {
        if let Some(reading) = self.rereading(cx) {
            reading.detach();
        }
    }

    fn rereading(&mut self, cx: &mut Context<FileEditor>) -> Option<Task<()>> {
        self.open.as_ref().filter(|open| open.turn.try_lock().is_some())?;
        self.readings += 1;
        let request = self.readings;
        let reading = self.read(cx);
        Some(cx.spawn(async move |this, cx| {
            let read = reading.await;
            let _ = this.update(cx, |view, cx| {
                if view.readings != request {
                    return;
                }
                match read {
                    Ok((disk, revision)) => view.compare(disk, revision, cx),
                    Err(error) => view.fail(error, cx),
                }
            });
        }))
    }

    fn compare(&mut self, disk: Option<String>, revision: Option<String>, cx: &mut Context<FileEditor>) {
        let mine = self.contents(cx);
        let Some(open) = &mut self.open else { return };
        if open.turn.try_lock().is_none() {
            return;
        }
        self.deleted = disk.is_none();
        cx.notify();
        let Some(disk) = disk.filter(|disk| !open.dirty || open.saved.as_ref() == Some(disk)) else {
            open.blocked = true;
            self.status = Status::Conflict;
            if open.dirty {
                self.error = None;
                let draft = open.draft.clone();
                self.keep(&draft, Some(mine), cx);
            }
            return;
        };
        if open.blocked {
            return;
        }
        open.revision = revision;
        if open.saved.as_ref() != Some(&disk) {
            self.show_disk(disk, cx);
        }
    }

    /// Puts the disk's text in, the caret where it was. Undo brings the old text back.
    fn show_disk(&mut self, disk: String, cx: &mut Context<FileEditor>) {
        let Some(open) = &mut self.open else { return };
        let plain = disk.replace("\r\n", "\n");
        (open.crlf, open.saved, open.dirty, open.blocked) = (disk.contains("\r\n"), Some(disk), false, false);
        (self.deleted, self.recovered, self.error, self.status) = (false, false, None, Status::Saved);
        let editor = open.editor.clone();
        cx.notify();
        let window = self.window;
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                editor.update(cx, |editor, cx| {
                    let (old, scroll) = (editor.value(), editor.scroll_offset());
                    let caret = editor.cursor().min(old.len());
                    let start = old[..caret].rfind('\n').map_or(0, |at| at + 1);
                    let row = old[..start].matches('\n').count() as u32 + 1;
                    let column = old[start..caret].encode_utf16().count() as u32 + 1;
                    let at = source_position(&plain, row, column);
                    editor.replace_all(plain, window, cx);
                    editor.set_selected_range(at..at, cx);
                    editor.set_scroll_offset(scroll, cx);
                });
            });
        });
    }

    /// "Use the disk's version", or gives up a file that is gone.
    fn take_disk(&mut self, cx: &mut Context<FileEditor>) {
        let (reading, before, deleted) = (self.read(cx), self.contents(cx), self.deleted);
        cx.spawn(async move |this, cx| {
            let read = reading.await;
            let dropping = this.update(cx, |view, cx| {
                let (disk, revision) = match read {
                    Ok(read) => read,
                    Err(error) => {
                        view.fail(error, cx);
                        return None;
                    }
                };
                if view.contents(cx) != before {
                    return None;
                }
                if disk.is_none() && !deleted {
                    view.deleted = true;
                    cx.notify();
                    return None;
                }
                let open = view.open.as_mut()?;
                // Given up from here on: a change of the disk that is heard now must not keep the edit once more.
                open.dirty = false;
                let draft = open.draft.clone();
                Some((disk, revision, Draft::write(&draft, None, cx)))
            });
            let Ok(Some((disk, revision, dropping))) = dropping else { return };
            let dropped = dropping.await;
            let _ = this.update(cx, |view, cx| {
                let now = view.contents(cx);
                let Some(open) = &mut view.open else { return };
                if let Err(error) = dropped {
                    open.dirty = open.saved.as_ref() != Some(&now);
                    return view.fail(error, cx);
                }
                if now != before {
                    return;
                }
                open.revision = revision;
                match disk {
                    Some(disk) => view.show_disk(disk, cx),
                    None => cx.emit(Event::Close),
                }
            });
        })
        .detach();
    }

    /// "Keep mine": writes this text over the version the disk has now, not over one that comes later.
    fn keep_mine(&mut self, cx: &mut Context<FileEditor>) {
        let reading = self.read(cx);
        cx.spawn(async move |this, cx| {
            let read = reading.await;
            let saving = this.update(cx, |view, cx| {
                let (disk, revision) = match read {
                    Ok(read) => read,
                    Err(error) => {
                        view.fail(error, cx);
                        return None;
                    }
                };
                if disk.is_none() != view.deleted {
                    view.deleted = disk.is_none();
                    view.fail(tr("The file changed on disk again.", cx), cx);
                    return None;
                }
                let open = view.open.as_mut()?;
                (open.saved, open.revision, open.dirty, open.blocked) = (disk, revision, true, false);
                (view.error, view.status) = (None, Status::Unsaved);
                cx.notify();
                Some(FileEditor::save(&cx.entity(), cx))
            });
            let Ok(Some(saving)) = saving else { return };
            saving.await;
            let _ = this.update(cx, |view, cx| {
                if view.open.as_ref().is_some_and(|open| !open.dirty) {
                    view.deleted = false;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Gives up the edit of another computer's file.
    fn discard(&mut self, cx: &mut Context<FileEditor>) {
        let Some(open) = self.open.as_mut().filter(|open| open.turn.try_lock().is_some()) else { return };
        open.dirty = false;
        let draft = open.draft.clone();
        Draft::write(&draft, None, cx).detach();
        cx.emit(Event::Close);
    }

    /// The view closes: saves what is left; an edit of another computer's file that could not be saved stays in memory.
    pub fn close(this: &Entity<FileEditor>, cx: &mut App) {
        let Some(draft) = this.read(cx).open.as_ref().map(|open| open.draft.clone()) else { return };
        this.update(cx, |view, _| {
            view._autosave = Task::ready(());
            view.readings += 1;
        });
        let saving = FileEditor::save(this, cx);
        cx.spawn(async move |cx| {
            saving.await;
            cx.update(|cx| Draft::detach(&draft, cx));
        })
        .detach();
    }

    pub fn set_wrap(&mut self, wrap: bool, window: &mut Window, cx: &mut Context<FileEditor>) {
        if self.wrap != wrap {
            self.wrap = wrap;
            if let Some(open) = &self.open {
                open.editor.update(cx, |editor, cx| editor.set_soft_wrap(wrap, window, cx));
            }
        }
    }

    /// Git has no commit with this file yet.
    pub fn set_uncommitted(&mut self, uncommitted: bool, cx: &mut Context<FileEditor>) {
        if self.uncommitted != uncommitted {
            self.uncommitted = uncommitted;
            cx.notify();
        }
    }

    /// Shows the line of a link in the middle, with the caret on it; `focus` gives it the keyboard.
    pub fn reveal(&mut self, file: OpenFile, focus: bool, cx: &mut Context<FileEditor>) {
        self.reveal = file.line.map(|_| focus);
        self.file = file;
        cx.notify();
    }

    fn go_to_line(&mut self, window: &mut Window) {
        let (Some(open), Some(row)) = (&self.open, self.file.line) else { return };
        let Some(focus) = self.reveal.take() else { return };
        let (editor, column) = (open.editor.clone(), self.file.column.unwrap_or(1));
        // The rows are only known once they were laid out.
        window.on_next_frame(move |window, cx| {
            editor.update(cx, |editor, cx| {
                let at = source_position(&editor.value(), row, column);
                show_in_middle(editor, at, cx);
                if focus {
                    editor.focus(window, cx);
                }
            });
        });
    }

    /// Asks whose the line of the caret is, once it rests there.
    fn attribute(&mut self, cx: &mut Context<FileEditor>) {
        let key = (self.line, self.readings, self.status, self.uncommitted);
        if self.attributed == Some(key) || self.open.is_none() {
            return;
        }
        (self.attributed, self.attribution) = (Some(key), None);
        self._blame = Task::ready(());
        if self.remote.is_some() || self.status != Status::Saved {
            return;
        }
        let uncommitted = tr("not committed yet", cx);
        if self.uncommitted {
            self.attribution = Some(uncommitted);
            return;
        }
        let (session, path, line) = (self.session.clone(), self.file.path.clone(), self.line);
        self._blame = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(RESTS).await;
            let blame = cx.update(|cx| host::call(move |app| async move { file_blame(app.state(), session, path, line).await }, cx));
            let Ok(Some(blame)) = blame.await else { return };
            let _ = this.update(cx, |view, cx| {
                view.attribution = Some(if blame.uncommitted { uncommitted } else { format!("{} · {}", blame.author, blame.summary).into() });
                cx.notify();
            });
        });
    }

    fn conflict(&self, cx: &mut Context<FileEditor>) -> AnyElement {
        let remote = self.remote.is_some();
        let mut line = String::new();
        if self.recovered {
            line += &tr("Recovered an unsaved edit. ", cx);
        }
        if self.deleted {
            line += &tr("This file was deleted on disk. ", cx);
        }
        match &self.error {
            Some(error) => line += error,
            None if self.deleted => {}
            None if self.recovered => line += &tr("Choose which version to keep.", cx),
            None if remote => line += &tr("The file changed on the host.", cx),
            None => line += &tr("The file changed on disk while it had unsaved edits.", cx),
        }
        let button = |id: &'static str, variant: Variant, label: &str, cx: &App| Button::new(id).size_of(Size::Sm).variant(variant).label(tr(label, cx));
        let take = if self.deleted {
            "Discard and close"
        } else if remote {
            "Use the host's version"
        } else {
            "Use the disk's version"
        };
        let line = SharedString::from(line);
        text(div(), 400, 12., 16.)
            .id("conflict")
            .role(Role::Alert)
            .aria_label(line.clone())
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .bg(look(cx).surface_raised)
            .px(px(12.))
            .py(px(4.))
            .child(div().flex_1().child(line))
            .child(button("take", Variant::Secondary, take, cx).on_click(cx.listener(|this, _, _, cx| this.take_disk(cx))))
            .child(button("keep", Variant::Secondary, if self.deleted { "Restore my version" } else { "Keep mine" }, cx).on_click(cx.listener(|this, _, _, cx| this.keep_mine(cx))))
            .children(remote.then(|| button("discard", Variant::Ghost, "Discard and close", cx).on_click(cx.listener(|this, _, _, cx| this.discard(cx)))))
            .into_any_element()
    }
}

/// Tells the end to end tests the lines that show with the words in them, and what is selected, as the elements of the
/// web's editor did. A frame tells of its elements before it paints them.
fn told(editor: &EditorState, bounds: Bounds<Pixels>, window: &mut Window) {
    if !window.is_inspected() {
        return;
    }
    let (text, selections) = (editor.value(), editor.selections());
    let part = |class: &str, bounds| InspectedPart { data: vec![("class", class.into())], bounds, ..Default::default() };
    // The editor's value says all of this too, so the text of what it stands in leaves it out.
    window.inspects_part(InspectedPart { data: vec![("again", String::new())], bounds, ..Default::default() }, |window| {
        let mut start = 0;
        for (row, line) in text.split('\n').enumerate() {
            let own = start..start + line.len();
            start = own.end + 1;
            let Some(bounds) = editor.row_bounds(row) else { continue };
            for (selected, _) in &selections {
                let here = selected.start.max(own.start)..selected.end.min(own.end);
                if let Some(bounds) = Some(here).filter(|here| here.start < here.end).and_then(|here| editor.range_to_bounds(&here)) {
                    window.inspects_part(part("cm-selectionBackground", bounds), |_| {});
                }
            }
            let caret = selections.iter().map(|(selected, reversed)| if *reversed { selected.start } else { selected.end }).any(|caret| (own.start..=own.end).contains(&caret));
            window.inspects_part(part(if caret { "cm-line cm-activeLine" } else { "cm-line" }, bounds), |window| {
                for (at, word) in line.split_word_bound_indices() {
                    if let Some(bounds) = editor.range_to_bounds(&(own.start + at..own.start + at + word.len())) {
                        window.inspects_part(InspectedPart { text: Some(word.into()), bounds, ..Default::default() }, |_| {});
                    }
                }
            });
        }
    });
}

/// CodeMirror's `foldGutter`: a mark beside every line that folds, `wide` from `at` on, in letters of `size`. The kit
/// shows its own only under the pointer, so these stand in their place.
fn fold_marks(state: &Entity<EditorState>, at: Pixels, wide: f32, size: f32, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let (editor, look) = (state.read(cx), look(cx));
    let color = look.text_secondary;
    let rows = editor.fold_candidates().iter().map(|fold| fold.start_line);
    let rows: Vec<_> = rows.filter_map(|row| Some((row, editor.row_bounds(row)?, editor.display_map().is_folded_at(row)))).collect();
    let mono = mono_family(cx);
    let mark = |(row, line, folded): (usize, Bounds<Pixels>, bool)| {
        let state = state.clone();
        let mut mark = text(div(), 400, size, size + 7.)
            .font_family(mono.clone())
            .id(("fold-mark", row))
            .occlude()
            .cursor_pointer()
            .w(px(wide))
            .pl(px(1.))
            .text_color(color)
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
                state.update(cx, |editor, cx| editor.set_folded(row, !folded, cx));
            })
            .child(if folded { "›" } else { "⌄" })
            .into_any_element();
        mark.prepaint_as_root(point(at, line.top()), AvailableSpace::min_size(), window, cx);
        mark
    };
    rows.into_iter().map(mark).collect()
}

impl Render for FileEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<FileEditor>) -> impl IntoElement {
        self.go_to_line(window);
        self.attribute(cx);
        let conflict = (self.status == Status::Conflict).then(|| self.conflict(cx));
        let ready = self.open.is_some();
        let error = self.error.clone().filter(|_| conflict.is_none()).map(|error| {
            text(div(), 400, 14., 20.)
                .id("problem")
                .role(Role::Alert)
                .aria_label(error.clone())
                .flex()
                .items_center()
                .gap(px(8.))
                .p(px(12.))
                .text_color(look(cx).danger)
                .child(div().flex_1().child(error))
                .children((!ready).then(|| Button::new("retry").size_of(Size::Sm).variant(Variant::Secondary).label(tr("Retry", cx)).on_click(cx.listener(|this, _, _, cx| this.load(cx)))))
        });
        let look = look(cx);
        let (size, mono) = (look.choice.fixed(look.choice.code_size), mono_family(cx));
        // Where the web's editor has its numbers and its text: the kit keeps room for three digits, more on their left and
        // a wide margin on the right of the lines.
        let digits = self.open.as_ref().map_or(1, |open| open.editor.read(cx).text().lines_len().max(9).ilog10() + 1) as f32;
        let digit = f32::from(columns::shaped("0", px(size), gpui_kit::font(mono.clone()), window));
        let left = PADDING + digit * digits.max(3.) - ((digit * digits + 8.).max(27.) - 3.);
        // The web's numbers end with a line of 1 px in light alone.
        let gutter = GutterStyle::default()
            .with_gap(px(if look.dark { -3. } else { -2. }))
            .with_line_number_color(look.text_secondary)
            .with_active_line_number_color(look.text_secondary)
            .with_line_number_font_family(mono.clone())
            .with_line_number_font_size(px(size));
        let editor = self.open.as_ref().map(|open| {
            let editor = Editor::new(&open.editor)
                .appearance(false)
                .bordered(false)
                .h_full()
                .text_color(look.foreground)
                .font_family(mono.clone())
                .text_size(px(size))
                .line_height(px(size + 7.))
                .gutter_style(gutter)
                .role(Role::MultilineTextInput)
                .aria_label(self.file.path.clone());
            // The numbers' column of the web, and the one of the marks: a letter and 1 px on both of its sides.
            let numbers = (digit * digits + 8.).max(27.);
            let focused = open.editor.focus_handle(cx).is_focused(window);
            // With the keyboard in it, the web's editor keeps CodeMirror's own color of a selection.
            let selection = match (focused, look.dark) {
                (false, _) => look.selection,
                (true, false) => gpui_kit::rgb(0xd7d4f0).into(),
                (true, true) => gpui_kit::rgb(0x223333).into(),
            };
            let grounds = Grounds {
                editor: open.editor.clone(),
                marks: open.finder.read(cx).marks().to_vec(),
                selection,
                caret: focused.then_some(look.surface_muted),
                font: gpui_kit::font(mono),
                size: px(size),
                line: px(size + 7.),
                left: px(left + numbers + digit + 4.),
                right: px(RIGHT + if self.wrap { 2. } else { 0. }),
            };
            let editor = unmarked(editor, &open.editor, move |bounds, window, cx| grounds.paint(bounds, window, cx));
            // Its ground ends with its text: under it is the panel's.
            let rows = open.editor.read(cx).display_map().display_row_count();
            let (state, line) = (open.editor.clone(), size + 7.);
            let high = rows as f32 * line + 2. * TOP;
            let rest = canvas(
                move |bounds, window, cx| {
                    let now = state.read(cx).display_map().display_row_count();
                    let high = now as f32 * line + 2. * TOP;
                    window.inspects_scroll(state.read(cx).scroll_offset(), point(px(0.), (px(high) - bounds.size.height).max(px(0.))));
                    // The lines were wrapped anew for this frame: the next one has their height.
                    if now != rows {
                        let state = state.clone();
                        cx.defer(move |cx| state.update(cx, |_, cx| cx.notify()));
                    }
                },
                |_, (), _, _| {},
            );
            let state = open.editor.clone();
            let folds = canvas(
                move |bounds, window, cx| fold_marks(&state, bounds.left() + px(left + numbers), digit + 2., size, window, cx),
                |_, marks, window, cx| marks.into_iter().for_each(|mut mark| mark.paint(window, cx)),
            );
            let folds = folds.absolute().inset_0();
            let state = open.editor.clone();
            let lines = canvas(move |bounds, window, cx| told(state.read(cx), bounds, window), |_, (), _, _| {}).absolute().inset_0();
            let editor = div().data("class", "cm-editor cm-content").relative().h_full().bg(look.background).ml(px(-left)).mr(px(-RIGHT)).child(editor).child(folds).child(lines);
            let text = div().data("class", "overflow-auto").relative().size_full().overflow_hidden().child(editor).child(rest.absolute().inset_0());
            // The panels stand right under the text, or at the end of the view when it is longer.
            let panels = open.finder.read(cx).is_open().then(|| div().flex_none().w_full().child(open.finder.clone()));
            div().flex().flex_col().size_full().child(div().w_full().h(px(high)).min_h_0().flex_shrink_1().child(text)).children(panels)
        });
        let (matches, matched) = self.open.as_ref().map(|open| open.finder.read(cx).found(cx)).unwrap_or_default();
        let attribution = self.attribution.clone().map(|own| {
            let line = tr_with("Line {line}: {attribution}", &[("line", &self.line), ("attribution", &own)], cx);
            text(div(), 400, 12., 16.).flex_none().truncate().px(px(12.)).text_color(look.text_secondary).child(line)
        });
        let bar = self.open.as_ref().map(|open| {
            let state = tr(
                match self.status {
                    Status::Saved => "Saved",
                    Status::Unsaved => "Unsaved",
                    Status::Conflict => "Not saved",
                },
                cx,
            );
            let state = text(div(), 400, 12., 16.).id("state").role(Role::Status).aria_label(state.clone()).flex_none().px(px(4.)).text_color(look.text_secondary).child(state);
            let (editor, path) = (open.editor.clone(), self.file.path.clone());
            let selection = move |cx: &App| {
                let editor = editor.read(cx);
                Some(comments::of_selection(&path, &editor.value(), editor.selected_range()))
            };
            review::bar(&self.session, &self.file.path, "Comment on selected lines", Some(state.into_any_element()), selection, cx)
        });
        div()
            .id("editor")
            .data("testid", "file")
            .data("editor", cx.entity_id())
            .data("line", self.line)
            .data("wrap", self.wrap)
            .data("matches", matches)
            .data("match", matched.unwrap_or_default())
            .key_context("Editor")
            .track_focus(&self.focus)
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let keys = &event.keystroke;
                if keys.key == "s" && keys.modifiers.secondary(cx) && !keys.modifiers.shift && !keys.modifiers.alt {
                    this.save_and_format(cx);
                    cx.stop_propagation();
                    window.prevent_default();
                }
            }))
            .children(conflict)
            .children(error)
            .child(div().flex_1().min_h_0().children(editor))
            .children(attribution)
            .children(bar)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_lands_on_the_start_of_a_letter() {
        let text = "one\nża👩‍👩‍👧b\n\nlast";
        assert_eq!([(1, 1), (1, 3), (1, 90), (3, 5), (4, 2), (90, 2), (0, 0)].map(|(row, column)| source_position(text, row, column)), [0, 2, 3, 27, 29, 29, 0]);
        let family = text.find('👩').unwrap();
        // Every unit of the family leads to its start.
        assert_eq!([3, 5, 10].map(|column| source_position(text, 2, column)), [family; 3]);
        assert_eq!(source_position(text, 2, 11), text.find('b').unwrap());
    }

    #[test]
    fn a_files_name_tells_its_language_and_its_text_how_it_indents() {
        assert_eq!([language("a/b.RS"), language("Dockerfile"), language("x/.gitignore")], ["rs", "dockerfile", "gitignore"]);
        assert!(tabs("a\n\tb").hard_tabs && !tabs("a\n  b").hard_tabs);
    }
}
