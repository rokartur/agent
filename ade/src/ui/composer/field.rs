//! The message field and what its keys do (`composer-field.tsx`, `composer-editor.tsx`, `composer-highlight.tsx`), after
//! T3 Code's `ChatComposer.tsx` and `ComposerPromptEditorTiptap.tsx`: Enter by the send key in effect, Markdown as it is
//! typed, the prompt history on the arrows, the stash and the queue on their keys, a predicted prompt as ghost text, and
//! a large paste as a text attachment. Copyright (c) 2026 T3 Tools Inc. MIT license in
//! ade/web/public/licenses/t3-code-MIT.txt.
//!
//! The field holds the Markdown itself, so the agent gets exactly what was typed. Its colours are decorations of the
//! engine's text; what the engine cannot draw, a rounded ground and a heavier stroke, is painted under and over it. None
//! of them changes a letter's width, so a line breaks where it does without them.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::base::{ElementExt as _, TextSelection};
use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::{self, InputEvent, TextDecoration, TextareaState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, ClipboardItem, Context, DispatchPhase, Entity, EventEmitter, FocusHandle, Focusable, FontFeatures, HighlightStyle, Hsla, Keystroke, MouseButton, Pixels, Role,
    ScrollDelta, ScrollEvent, SharedString, StrikethroughStyle, Subscription, UnderlineStyle, Window, canvas, div, fill, point, size,
};

use super::attachments::{Sized, Source};
use super::history::{self, Direction};
use super::language_picker::LanguagePicker;
use super::limits::{self, Paste};
use super::line_keys::{KillRing, is_undo_key, line_edit};
use super::markdown::{Edit, TokenKind, continue_block, diff_edit, enter_at_fence, fence_at, indent_lines, language_of_info, set_fence_language, surround, tokenize};
use super::mentions::{Known, chip_of};
use super::pastes::{self, Pastes};
use super::send::{self, Enter, EnterState};
use super::vim::{self, Vim};
use super::workspace_paths::{FOLDER, FOLDERS};
use crate::i18n::{tr, tr_with};
use crate::look::elements::{self, Hook};
use crate::look::page::{px, text};
use crate::look::{fade, look, mix_srgb, radius};
use crate::prefs::SendShortcut;
use crate::ui::keys;
use crate::ui::kit::label;
use crate::ui::kit::placeholder::tinted;

/// A longer draft is shown without styles, so the field stays quick to type in.
pub const HIGHLIGHT_LIMIT: usize = 20_000;
/// A chord's second key comes within this time, as in `cli/src/tui/keybindings.rs`.
const CHORD: Duration = Duration::from_millis(1000);
/// The room around the text.
pub(super) fn pad() -> Pixels {
    px(4.)
}
/// The field scrolls past this.
const MOST: Pixels = gpui_kit::px(208.);
const PLACEHOLDER: &str = "Ask Agent…  @ files, / commands, $ skills";

/// How big the text is and how high its line, `leading-relaxed` of the size the settings give the prompt, unless a
/// theme's CSS says it.
pub(super) fn letters(cx: &App) -> (Pixels, Pixels) {
    let (size, own) = (gpui_kit::px(look(cx).choice.fixed(look(cx).choice.prompt_size)), elements::words(Hook::ComposerText, cx));
    let size_now = own.font_size.map_or(size, |size| size.to_pixels(gpui_kit::px(16.)));
    (size_now, own.line_height.map_or(size * 1.625, |line| line.to_pixels(size_now.into(), gpui_kit::px(16.))))
}

/// What the composer knows and the field's keys depend on.
#[derive(Clone, Default, PartialEq)]
pub struct Around {
    /// Whether Markdown is styled and edited as it is typed.
    pub rich: bool,
    pub known: Rc<Known>,
    /// Replaces the usual placeholder, already translated.
    pub placeholder: Option<SharedString>,
    pub shortcut: Option<SendShortcut>,
    /// A turn runs, or a message is on its way.
    pub working: bool,
    pub served: bool,
    /// The session has no history yet.
    pub pristine: bool,
    /// Messages waiting in the window's queue.
    pub queued: usize,
    /// A queued message is open in the field.
    pub editing: bool,
    /// The agent waits for an answer.
    pub request: bool,
    /// The names of the message's files.
    pub files: Vec<String>,
    /// The prompt the agent expects next: ghost text in an empty field.
    pub suggestion: Option<SharedString>,
    /// The CLI's `editor_mode` is vim.
    pub vim: bool,
    /// The arrow down in an empty field opens the background work.
    pub background: bool,
    /// The CLI copies what is selected with the mouse.
    pub copies: bool,
    /// How many lines a notch of the wheel scrolls, as the CLI has it.
    pub scroll_lines: Option<f32>,
    /// Its message is on its way to a new session: nothing is typed until it is there.
    pub disabled: bool,
    /// The key contexts of a served session's field, whose own keys come before the commands that have the same
    /// (`keys/dispatch.rs`).
    pub contexts: Vec<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Suggested {
    Accepted,
    Dismissed,
}

pub enum FieldEvent {
    /// The text is another one.
    Changed,
    Send(Enter),
    EditQueued,
    Stash,
    Stop,
    Background,
    Suggested(Suggested),
    /// Files were pasted, or a text too large for the field.
    Files(Vec<(Sized, Source)>),
    Report(SharedString),
}

/// Whether pasted text went elsewhere, as a key goes to its own dialog.
type PasteText = Rc<dyn Fn(&str, &mut Window, &mut App) -> bool>;

pub struct Field {
    pub state: Entity<TextareaState>,
    pub pastes: Rc<RefCell<Pastes>>,
    around: Around,
    kills: KillRing,
    vim: Vim,
    /// Until when Ctrl+S after Ctrl+X means "send now", as in the CLI.
    chord: Option<Instant>,
    /// Where the arrows are in the thread's prompts. It holds only while the field shows the prompt it was given.
    recalled: Option<history::Position>,
    /// The thread's sent prompts, read when an arrow asks for them.
    prompts: Option<Rc<dyn Fn(&App) -> Vec<history::Entry>>>,
    paste: Option<PasteText>,
    language: Entity<LanguagePicker>,
    /// The field has had the focus: a draft that was only loaded has no caret to name a code block's language by.
    visited: bool,
    /// The text the decorations were made for, and whether they were.
    drawn: Option<(SharedString, Around, [Hsla; 3])>,
    /// What is painted under and over the text.
    marks: Rc<Marks>,
    /// The mouse went down in the field and has not come up in it.
    dragged: bool,
    /// The words of an empty field, and the lines they take with the width they were broken for.
    hint: SharedString,
    broken: Option<(SharedString, Pixels, Pixels)>,
    hint_lines: usize,
    /// How wide the field is.
    width: Pixels,
    /// The row chosen in the list of folders over the field, while it shows.
    listed: Option<usize>,
    _heard: [Subscription; 2],
}

#[derive(Default)]
struct Marks {
    grounds: Vec<(Range<usize>, Ground)>,
    /// Headings and strong text: a stroke around the letters, which leaves their width.
    strokes: Vec<Range<usize>>,
}

#[derive(Clone, Copy, PartialEq)]
enum Ground {
    Code,
    Mention,
}

impl EventEmitter<FieldEvent> for Field {}

impl Focusable for Field {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.state.focus_handle(cx)
    }
}

impl Field {
    pub fn new(session: &str, draft: &str, window: &mut Window, cx: &mut Context<Field>) -> Field {
        let state = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx).auto_grow(1, 9).placeholder(tr(PLACEHOLDER, cx)).default_value(draft.to_string());
            // Writing goes on where the draft ends.
            state.set_selected_range(draft.len()..draft.len(), cx);
            // A long one shows its beginning all the same.
            state.set_scroll_offset(point(px(0.), px(0.)), cx);
            state
        });
        let heard = cx.subscribe_in(&state, window, |this: &mut Field, _, event, window, cx| {
            if let InputEvent::Change = event {
                this.changed(window, cx);
            }
            if matches!(event, InputEvent::Change | InputEvent::Focus | InputEvent::Blur) {
                cx.notify();
            }
        });
        // The caret moves without an event of its own.
        let moved = cx.observe(&state, |_, _, cx| cx.notify());
        let field = cx.entity().downgrade();
        let language = cx.new(|_| {
            LanguagePicker::new(move |language, window, cx| {
                let _ = field.update(cx, |field, cx| {
                    let (value, selection) = field.text(cx);
                    if let Some(edit) = set_fence_language(&value, selection.end, language) {
                        field.apply(edit, window, cx);
                    }
                    field.focus(window, cx);
                });
            })
        });
        Field {
            state,
            pastes: pastes::pastes_of(session, cx),
            around: Around::default(),
            kills: KillRing::default(),
            vim: Vim::default(),
            visited: false,
            dragged: false,
            chord: None,
            recalled: None,
            prompts: None,
            paste: None,
            language,
            drawn: None,
            marks: Rc::default(),
            hint: tr(PLACEHOLDER, cx),
            broken: None,
            hint_lines: 1,
            width: px(0.),
            listed: None,
            _heard: [heard, moved],
        }
    }

    /// Says what the composer knows now.
    pub fn around(&mut self, around: Around, cx: &mut Context<Field>) {
        let ghost = around.files.is_empty() && !around.working && !around.editing && !around.request;
        self.hint = around.suggestion.clone().filter(|_| ghost).or_else(|| around.placeholder.clone()).unwrap_or_else(|| tr(PLACEHOLDER, cx));
        self.around = around;
        self.draw(cx);
        cx.notify();
    }

    /// Says which row of the list of folders the arrows are on, None without the list.
    pub fn lists(&mut self, row: Option<usize>, cx: &mut Context<Field>) {
        if self.listed != row {
            self.listed = row;
            cx.notify();
        }
    }

    pub fn history(&mut self, prompts: impl Fn(&App) -> Vec<history::Entry> + 'static) {
        self.prompts = Some(Rc::new(prompts));
    }

    /// Whether a menu over the field may have a key before the field: in NORMAL mode the message is not being typed, and
    /// an input method that composes has every key.
    pub fn leads_menus(&self, cx: &App) -> bool {
        !self.around.disabled && !self.state.read(cx).is_composing() && !(self.around.vim && self.vim.normal)
    }

    pub fn on_paste(&mut self, takes: impl Fn(&str, &mut Window, &mut App) -> bool + 'static) {
        self.paste = Some(Rc::new(takes));
    }

    pub fn value(&self, cx: &App) -> SharedString {
        self.state.read(cx).value()
    }

    /// The text with every paste written out: what is sent and saved.
    pub fn full(&self, cx: &App) -> String {
        pastes::expand(&self.value(cx), &self.pastes.borrow())
    }

    /// The text and its selection, in bytes.
    pub fn text(&self, cx: &App) -> (SharedString, Range<usize>) {
        let state = self.state.read(cx);
        (state.value(), state.selected_range())
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.state.focus_handle(cx).focus(window, cx);
    }

    /// Another draft: nothing of the one before can be brought back.
    pub fn set(&mut self, text: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Field>) {
        let text = text.into();
        if self.value(cx) == text {
            return;
        }
        let end = text.len();
        self.state.update(cx, |state, cx| {
            state.set_value(text, window, cx);
            state.set_selected_range(end..end, cx);
            state.set_scroll_offset(point(px(0.), px(0.)), cx);
        });
        self.changed(window, cx);
    }

    /// Gives the field the text and selection of `edit`, as one change its undo takes back.
    pub fn apply(&mut self, edit: Edit, window: &mut Window, cx: &mut Context<Field>) {
        self.state.update(cx, |state, cx| {
            let before = state.value();
            if let Some((over, with)) = diff_edit(&before, &edit.text) {
                state.set_selected_range(over, cx);
                state.replace(SharedString::from(with.to_string()), window, cx);
            }
            state.set_selected_range(edit.start..edit.end, cx);
        });
    }

    /// Writes `text` over `range` and leaves the caret after it.
    pub fn insert(&mut self, text: &str, range: Range<usize>, window: &mut Window, cx: &mut Context<Field>) {
        self.state.update(cx, |state, cx| {
            state.set_selected_range(range, cx);
            state.replace(SharedString::from(text.to_string()), window, cx);
        });
    }

    fn changed(&mut self, window: &mut Window, cx: &mut Context<Field>) {
        self.draw(cx);
        keys::release_undo(window, cx);
        cx.emit(FieldEvent::Changed);
        cx.notify();
    }

    /// The predicted prompt shows only in a composer at rest: empty, with no turn running and nothing being edited.
    fn ghost(&self, cx: &App) -> Option<SharedString> {
        let around = &self.around;
        let rests = around.files.is_empty() && !around.working && !around.editing && !around.request;
        around.suggestion.clone().filter(|_| rests && self.value(cx).is_empty())
    }

    // --- Keys ------------------------------------------------------------------------------------------------------

    /// What a key does in the field while it has the focus, once no menu over it took it; false leaves it to the
    /// engine's own.
    pub fn key(&mut self, stroke: &Keystroke, window: &mut Window, cx: &mut Context<Field>) -> bool {
        // While an input method composes, every key is its own.
        if self.around.disabled || self.state.read(cx).is_composing() {
            return false;
        }
        let (value, selection) = self.text(cx);
        let held = &stroke.modifiers;
        let plain = !held.modified();
        let repeats = keys::held(cx);
        let caret = selection.end;
        let normal = self.around.vim && self.vim.normal;
        if normal {
            let typed = pastes::types(stroke).and_then(|typed| typed.chars().next()).filter(|_| !held.alt && !held.platform && !held.control);
            if let Some(typed) = typed {
                let step = vim::on_tags(&self.pastes.borrow(), &self.vim, &value, selection.start, |vim, text, caret| vim::key(vim, typed, text, caret));
                self.vim = step.vim;
                if step.undo {
                    self.undo(window, cx);
                } else if let Some(edit) = step.edit {
                    self.apply(edit, window, cx);
                }
                cx.notify();
                return true;
            }
            self.vim.pending = None;
        }
        let vim_enter = normal && stroke.key == "enter" && plain;
        if self.around.vim && !normal && stroke.key == "escape" && plain {
            let step = vim::on_tags(&self.pastes.borrow(), &self.vim, &value, selection.start, vim::normal);
            self.vim = step.vim;
            if let Some(edit) = step.edit {
                self.apply(edit, window, cx);
            }
            cx.notify();
            return true;
        }

        let live = self.around.served && self.around.working && !self.around.request && !self.around.editing;
        let armed = self.chord.take().is_some_and(|until| Instant::now() < until);
        let ctrl = |key: &str| held.control && !held.shift && !held.alt && !held.platform && stroke.key.eq_ignore_ascii_case(key);
        if live && ctrl("x") {
            // With a selection it is the platform's Cut, and starts nothing.
            if selection.is_empty() {
                self.chord = Some(Instant::now() + CHORD);
            }
            return false;
        }
        if armed && ctrl("s") {
            cx.emit(FieldEvent::Send(Enter::Now));
            return true;
        }

        let edit = line_edit(stroke, &value, selection.clone(), &self.pastes.borrow());
        if let Some(line) = edit {
            self.kills.push(&line.killed, &self.pastes.borrow());
            self.apply(line.edit, window, cx);
            return true;
        }
        let yanked = self.kills.key(stroke, &value, selection.clone(), &self.pastes.borrow());
        if let Some(edit) = yanked {
            self.apply(edit, window, cx);
            return true;
        }
        if is_undo_key(stroke) {
            self.undo(window, cx);
            return true;
        }
        let at_tag = pastes::paste_key(stroke, &value, selection.clone(), &self.pastes.borrow());
        if let Some(at) = at_tag {
            self.apply(at.edit, window, cx);
            return !at.keep;
        }

        if let Some(ghost) = self.ghost(cx).filter(|_| plain) {
            match stroke.key.as_str() {
                "tab" | "right" => {
                    self.accept(ghost, window, cx);
                    return true;
                }
                "escape" => {
                    cx.emit(FieldEvent::Suggested(Suggested::Dismissed));
                    return true;
                }
                _ => {}
            }
        }

        // A held key stashes once and never reaches the window's own mod+S.
        if send::is_stash_key(stroke) {
            if !repeats {
                cx.emit(FieldEvent::Stash);
            }
            return true;
        }
        // From the start of the field: elsewhere alt+up is the caret's.
        if self.around.queued > 0 && !self.around.editing && selection == (0..0) && send::is_edit_queued_key(stroke) {
            cx.emit(FieldEvent::EditQueued);
            return true;
        }

        let at_rest = self.around.files.is_empty() && !self.around.request && !self.around.editing;
        if let Some(direction) = history::direction(stroke) {
            if at_rest && self.on_edge(direction, &value, &selection, cx) && self.recall(direction, &value, window, cx) {
                return true;
            }
            if held.control {
                // Away from the edge, or with nothing to recall, they move the caret by a row as the arrows do.
                let row: Box<dyn gpui_kit::Action> = if direction == Direction::Backward { Box::new(input::MoveUp) } else { Box::new(input::MoveDown) };
                window.dispatch_action(row, cx);
                return true;
            }
            if direction == Direction::Forward && value.is_empty() && at_rest && self.around.background {
                if !repeats {
                    cx.emit(FieldEvent::Background);
                }
                return true;
            }
        }

        let shortcut = if vim_enter { SendShortcut::Enter } else { self.around.shortcut.unwrap_or(SendShortcut::Enter) };
        let state = EnterState { shortcut, prompt: &value, working: self.around.working, pristine: self.around.pristine, queued: self.around.queued, live };
        match send::enter(stroke, repeats, &state) {
            Some(Enter::Swallow) => return true,
            Some(Enter::Newline) => {
                // A list goes on, a code block keeps its indentation; anywhere else the line only breaks.
                let edit = if self.around.rich { enter_at_fence(&value, selection.start, caret).or_else(|| continue_block(&value, selection.start, caret)) } else { None };
                match edit {
                    Some(edit) => self.apply(edit, window, cx),
                    None => self.insert("\n", selection, window, cx),
                }
                return true;
            }
            Some(intent) => {
                // Enter alone at a code block edits the block: opens it, goes on in it, leaves it. It never sends there.
                let edit = if intent == Enter::Send && self.around.rich && plain && !vim_enter { enter_at_fence(&value, selection.start, caret) } else { None };
                if vim_enter {
                    self.vim = Vim { normal: false, pending: None, ..std::mem::take(&mut self.vim) };
                }
                match edit {
                    Some(edit) => self.apply(edit, window, cx),
                    None => cx.emit(FieldEvent::Send(intent)),
                }
                return true;
            }
            None => {}
        }

        if self.around.rich && !held.alt && !held.platform && !held.control {
            let edit = match stroke.key.as_str() {
                "tab" => indent_lines(&value, selection.start, caret, held.shift),
                _ if selection.is_empty() => None,
                _ => pastes::types(stroke).and_then(|typed| surround(&value, selection.start, caret, typed)),
            };
            if let Some(edit) = edit {
                self.apply(edit, window, cx);
                return true;
            }
        }
        if stroke.key == "tab" && !held.alt && !held.platform && !held.control {
            // The engine would indent with it: here it leaves the field.
            if held.shift {
                window.focus_prev(cx)
            } else {
                window.focus_next(cx)
            }
            return true;
        }

        // The CLI stops even with a newer draft. Other agents reserve Escape for an empty field.
        if stroke.key == "escape" && plain && !repeats && self.around.working && (self.around.served || (value.trim().is_empty() && self.around.files.is_empty())) {
            cx.emit(FieldEvent::Stop);
            return true;
        }
        false
    }

    fn undo(&self, window: &mut Window, cx: &mut Context<Field>) {
        window.dispatch_action(Box::new(input::Undo), cx);
    }

    fn accept(&mut self, ghost: SharedString, window: &mut Window, cx: &mut Context<Field>) {
        self.apply(Edit::at(ghost.to_string(), ghost.len()), window, cx);
        cx.emit(FieldEvent::Suggested(Suggested::Accepted));
    }

    /// Whether the caret is on the field's first or last row, rows a long line wraps into included: only there does an
    /// arrow leave the text for the prompt history.
    fn on_edge(&self, direction: Direction, value: &str, selection: &Range<usize>, cx: &App) -> bool {
        if !selection.is_empty() {
            return false;
        }
        let caret = selection.end;
        let (edge, between) = match direction {
            Direction::Backward => (0, 0..caret),
            Direction::Forward => (value.len(), caret..value.len()),
        };
        // A line break between the caret and the edge settles it without measuring.
        if caret == edge || value[between].contains('\n') {
            return caret == edge;
        }
        let top = |at: usize| self.state.read(cx).range_to_bounds(&(at..at)).map(|bounds| bounds.top());
        top(caret).is_some_and(|here| top(edge) == Some(here))
    }

    /// Steps through the sent prompts; false when the arrow is the caret's.
    fn recall(&mut self, direction: Direction, value: &str, window: &mut Window, cx: &mut Context<Field>) -> bool {
        let Some(prompts) = self.prompts.clone() else { return false };
        let entries = history::entries(prompts(cx));
        let Some(position) = history::step(direction, &entries, self.recalled.as_ref(), value) else { return false };
        let text = position.as_ref().map_or(String::new(), |position| position.text.clone());
        self.recalled = position;
        let end = text.len();
        self.apply(Edit::at(text, end), window, cx);
        true
    }

    // --- The clipboard ---------------------------------------------------------------------------------------------

    /// Whether the paste is not the engine's to write.
    fn pasted(this: &Entity<Field>, window: &mut Window, cx: &mut App) -> bool {
        let files = super::question_form::clipboard_files(cx);
        if !files.is_empty() {
            this.update(cx, |_, cx| cx.emit(FieldEvent::Files(files)));
            return true;
        }
        let Some(plain) = cx.read_from_clipboard().and_then(|item| item.text()) else { return false };
        // Not from inside the field: what is not a key goes back into it at once.
        let takes = this.read(cx).paste.clone();
        takes.is_some_and(|takes| takes(&plain, window, cx)) || this.update(cx, |field, cx| field.paste_text(&plain, window, cx))
    }

    /// Writes pasted text by the composer's rules; false for a short one, which is the engine's to write.
    fn paste_text(&mut self, plain: &str, window: &mut Window, cx: &mut Context<Field>) -> bool {
        let (value, selection) = self.text(cx);
        let disposition = {
            let pastes = self.pastes.borrow();
            let full = |part: &str| pastes::expand(part, &pastes);
            let (before, chosen) = (full(&value[..selection.start]), full(&value[selection.clone()]));
            let whole = full(&value);
            let selected = before.len().min(whole.len())..(before.len() + chosen.len()).min(whole.len());
            limits::paste_disposition(plain, &whole, selected, self.around.files.len())
        };
        match disposition {
            Paste::Inline => {
                let edit = pastes::paste_edit(&value, selection.clone(), plain, &mut self.pastes.borrow_mut());
                if let Some((over, with)) = edit {
                    self.insert(&with, over, window, cx);
                    return true;
                }
                let over = pastes::whole_tags(&value, selection.clone(), &self.pastes.borrow());
                if over != selection {
                    self.state.update(cx, |state, cx| state.set_selected_range(over, cx));
                }
                false
            }
            Paste::Reject => {
                let (title, description) = limits::PASTE_REJECTED;
                cx.emit(FieldEvent::Report(format!("{title}. {description}").into()));
                true
            }
            Paste::Attachment => {
                let name = limits::pasted_file_name(self.around.files.iter().map(String::as_str));
                let sized = Sized { name, size: plain.len() as u64, kind: "text/plain".into() };
                cx.emit(FieldEvent::Files(vec![(sized, Source::Bytes(plain.as_bytes().into()))]));
                true
            }
        }
    }

    /// The mouse may have selected something: "copy on select" has it on the clipboard, Linux in its primary selection.
    fn selected(&self, copies: bool, cx: &mut Context<Field>) {
        let (value, selection) = self.text(cx);
        let words = &value[selection];
        if words.trim().is_empty() {
            return;
        }
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        cx.write_to_primary(ClipboardItem::new_string(words.to_string()));
        if copies {
            cx.write_to_clipboard(ClipboardItem::new_string(words.to_string()));
        }
    }

    /// Copy and Cut hand over the pasted text: its tag means nothing in another field. False without a tag.
    fn copy(&mut self, cut: bool, window: &mut Window, cx: &mut Context<Field>) -> bool {
        let (value, selection) = self.text(cx);
        if selection.is_empty() {
            // As in a page, where one selection stands for the whole window: the transcript's, when the field has none.
            let elsewhere = if cut { String::new() } else { TextSelection::selected_text(window, cx) };
            if !elsewhere.is_empty() {
                cx.write_to_clipboard(ClipboardItem::new_string(elsewhere));
                return true;
            }
            return false;
        }
        let (range, full) = {
            let pastes = self.pastes.borrow();
            let range = pastes::whole_tags(&value, selection, &pastes);
            let full = pastes::expand(&value[range.clone()], &pastes);
            (range, full)
        };
        if full == value[range.clone()] {
            return false;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(full));
        if cut {
            self.insert("", range, window, cx);
        }
        true
    }

    /// A double click on a tag writes the paste out.
    fn open_tag(&mut self, window: &mut Window, cx: &mut Context<Field>) {
        let (value, selection) = self.text(cx);
        let at = pastes::paste_at(&value, &selection, &self.pastes.borrow()).map(|(at, paste)| (at, paste.to_string()));
        if let Some((at, paste)) = at {
            self.insert(&paste, at, window, cx);
        }
    }

    // --- Drawing ---------------------------------------------------------------------------------------------------

    /// Colours the text, once for each text and theme.
    fn draw(&mut self, cx: &mut Context<Field>) {
        let value = self.value(cx);
        let inks = [look(cx).foreground, look(cx).text_muted, look(cx).accent_ink];
        let known = |around: &Around, before: &Around| around.rich == before.rich && Rc::ptr_eq(&around.known, &before.known);
        if self.drawn.as_ref().is_some_and(|(text, before, colors)| *text == value && known(&self.around, before) && *colors == inks) {
            return;
        }
        self.drawn = Some((value.clone(), self.around.clone(), inks));
        let mut marks = Marks::default();
        let mut decorations = Vec::new();
        if self.around.rich && limits::units(&value) <= HIGHLIGHT_LIMIT {
            let [foreground, muted, accent] = inks;
            let colored = |color: Hsla| HighlightStyle { color: Some(color), ..HighlightStyle::default() };
            for token in tokenize(&value) {
                let style = match token.kind {
                    TokenKind::Heading | TokenKind::Strong => {
                        marks.strokes.push(token.range);
                        continue;
                    }
                    TokenKind::Code | TokenKind::CodeBlock => {
                        marks.grounds.push((token.range, Ground::Code));
                        continue;
                    }
                    TokenKind::Mention(kind) => {
                        // A word that only looks like a mention (`@alice`, `$HOME`) is text.
                        if chip_of(kind, &value[token.range.clone()], &token.value, &self.around.known).is_some_and(|chip| chip.kind != super::mentions::ChipKind::Project) {
                            marks.grounds.push((token.range, Ground::Mention));
                        }
                        continue;
                    }
                    // Slanted only where the font's italic is as wide as its upright, which the window's fonts are not.
                    TokenKind::Em => colored(mix_srgb(foreground, 0.82, accent)),
                    TokenKind::Strike => HighlightStyle { strikethrough: Some(StrikethroughStyle { thickness: px(1.), color: None }), ..colored(muted) },
                    TokenKind::Fence | TokenKind::Quote | TokenKind::Rule | TokenKind::Task => colored(muted),
                    TokenKind::Marker | TokenKind::TaskDone => colored(accent),
                    TokenKind::Link | TokenKind::Url => HighlightStyle { underline: Some(UnderlineStyle { thickness: px(1.), color: None, wavy: false }), ..colored(accent) },
                };
                decorations.push(TextDecoration::new(token.range, style));
            }
        }
        self.marks = Rc::new(marks);
        self.state.update(cx, |state, cx| state.set_decorations(decorations, cx));
    }

    fn wheel(&mut self, event: &ScrollEvent, cx: &mut Context<Field>) -> bool {
        let (Some(lines), ScrollDelta::Lines(delta)) = (self.around.scroll_lines, event.delta) else { return false };
        if delta.y == 0. || event.modifiers.control || event.modifiers.shift {
            return false;
        }
        let line = letters(cx).1;
        self.state.update(cx, |state, cx| {
            let room = px(state.content_height_f64() as f32) - state.input_bounds().size.height;
            if room <= px(0.) {
                return false;
            }
            let mut offset = state.scroll_offset();
            offset.y = (offset.y + line * delta.y * lines).clamp(-room, px(0.));
            state.set_scroll_offset(offset, cx);
            true
        })
    }
}

impl Field {
    /// Whether the text takes more than one row; None while it is not laid out.
    pub fn wraps(&self, cx: &App) -> Option<bool> {
        let state = self.state.read(cx);
        let end = state.value().len();
        let (first, last) = (state.range_to_bounds(&(0..0))?, state.range_to_bounds(&(end..end))?);
        Some(last.top() - first.top() > letters(cx).1 / 2.)
    }
}

/// The rows of the screen that `range` stands in, with the place of its part of each: what is laid out and shows.
fn rows(state: &TextareaState, value: &str, range: &Range<usize>, line_height: Pixels, window: &Window) -> Vec<(Range<usize>, Bounds<Pixels>)> {
    let place = |at: usize| state.range_to_bounds(&(at..at));
    let mut found = Vec::new();
    let mut start = range.start;
    // The marks are of the last value read: one that has just been emptied no longer has them.
    for line in value.get(range.clone()).unwrap_or_default().split('\n') {
        let end = start + line.len();
        let mut from = start;
        while from < end {
            let Some(first) = place(from) else { break };
            // The rows go down, so the end of this one is found by halves, between characters.
            let ends: Vec<usize> = value[from..end].char_indices().map(|(at, letter)| from + at + letter.len_utf8()).collect();
            let here = ends.partition_point(|at| *at < end && place(*at).is_some_and(|there| there.top() <= first.top()));
            // The character that ends the row stands in it, and the next one below it.
            let to = ends[here.min(ends.len() - 1)];
            let shaped = shape(&value[from..to], window);
            found.push((from..to, Bounds::new(first.origin, size(shaped.width, first.size.height.max(line_height)))));
            from = to;
        }
        start = end + 1;
    }
    found
}

fn shape(part: &str, window: &Window) -> gpui_kit::ShapedLine {
    let style = window.text_style();
    let size = style.font_size.to_pixels(window.rem_size());
    window.text_system().shape_line(SharedString::from(part.to_string()), size, &[style.to_run(part.len())], None)
}

/// Kerning and ligatures are off, as in the web, whose layer cuts its runs where a style starts.
fn even() -> FontFeatures {
    FontFeatures::new([*b"kern", *b"liga", *b"clig", *b"calt"].into_iter().filter_map(gpui_kit::FontFeatureTag::new).map(|tag| (tag, 0)))
}

/// The engine breaks the words of an empty field only at a line end: here they get one wherever the row is full.
pub(super) fn hint_in(hint: &str, width: Pixels, style: &gpui_kit::TextStyle, window: &Window) -> String {
    let mut broken = String::new();
    let mut row = 0;
    for word in hint.split_inclusive(' ') {
        if broken.len() > row && label::width(format!("{}{}", &broken[row..], word.trim_end()), 0., style, window) > width {
            broken.truncate(broken.trim_end().len());
            broken.push('\n');
            row = broken.len();
        }
        broken.push_str(word);
    }
    broken
}

impl Render for Field {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (accent, mono, font, look) = (look(cx).accent_ink, look(cx).mono.clone(), look(cx).composer.clone(), look(cx).tokens.clone());
        let (text_size, line_height) = letters(cx);
        let (value, selection) = self.text(cx);
        let ghost = self.ghost(cx);
        let rich = self.around.rich && limits::units(&value) <= HIGHLIGHT_LIMIT;
        let wanted = (self.hint.clone(), self.width, text_size);
        if self.width > px(0.) && self.broken.as_ref() != Some(&wanted) {
            let mut font = font.clone();
            if rich {
                font.features = even();
            }
            let style = label::styled(window, font, 400, text_size.into(), look.foreground);
            let hint = hint_in(&self.hint, self.width - pad() * 2., &style, window);
            self.hint_lines = hint.lines().count();
            self.state.update(cx, |state, cx| state.set_placeholder(hint, window, cx));
            self.broken = Some(wanted);
        }
        let caret = selection.end;
        let paste = pastes::paste_at(&value, &(caret..caret), &self.pastes.borrow()).map(|(_, paste)| paste.to_string());
        self.visited |= self.state.focus_handle(cx).is_focused(window);
        let fence = if self.around.rich && self.visited { fence_at(&value, caret) } else { None };
        if let Some(fence) = &fence {
            let language = language_of_info(&fence.info).to_string();
            self.language.update(cx, |picker, _| picker.language = language);
        }
        let grounds = {
            let (state, marks, value) = (self.state.clone(), self.marks.clone(), value.clone());
            let code = fade(look.foreground, 0.09);
            let mention = fade(accent, 0.16);
            canvas(
                |_, _, _| {},
                move |bounds, _, window, cx| {
                    let state = state.read(cx);
                    window.with_content_mask(Some(gpui_kit::ContentMask { bounds }), |window| {
                        for (range, ground) in &marks.grounds {
                            for (_, at) in rows(state, &value, range, line_height, window) {
                                // The browser's ground is as high as the font, in the middle of the line.
                                let high = text_size * (17. / 14.);
                                let at = Bounds::new(at.origin + point(px(0.), (at.size.height - high) / 2.), size(at.size.width, high));
                                window.paint_quad(match ground {
                                    Ground::Code => fill(at, code).corner_radii(gpui_kit::Pixels::from(radius::SM)),
                                    Ground::Mention => fill(at.dilate(px(1.)), mention).corner_radii(px(6.)),
                                });
                            }
                        }
                    });
                },
            )
        };
        let strokes = {
            let (state, marks, value) = (self.state.clone(), self.marks.clone(), value.clone());
            canvas(
                |_, _, _| {},
                move |bounds, _, window, cx| {
                    let state = state.clone();
                    window.with_content_mask(Some(gpui_kit::ContentMask { bounds }), |window| {
                        for range in &marks.strokes {
                            for (part, at) in rows(state.read(cx), &value, range, line_height, window) {
                                let line = shape(&value[part], window);
                                // Half of the stroke's 0.035 em stands outside the letters, on each side.
                                for by in [-0.24, 0.24] {
                                    let _ = line.paint(at.origin + point(px(by), px(0.)), line_height, gpui_kit::TextAlign::Left, None, window, cx);
                                }
                            }
                        }
                    });
                },
            )
        };
        let this = cx.entity().downgrade();
        let scrolled = self.state.clone();
        let wheel = canvas(
            move |bounds, window, cx| {
                let state = scrolled.read(cx);
                let room = px(state.content_height_f64() as f32) - state.input_bounds().size.height;
                window.inspects_scroll(state.scroll_offset(), point(px(0.), room.max(px(0.))));
                window.insert_hitbox(bounds, gpui_kit::HitboxBehavior::Normal)
            },
            move |_, hitbox, window, _| {
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture && hitbox.is_hovered(window) && this.update(cx, |field, cx| field.wheel(event, cx)).unwrap_or(false) {
                        cx.stop_propagation();
                    }
                });
            },
        );
        let own = elements::words(Hook::ComposerText, cx);
        let area = input::Textarea::new(&self.state)
            .font_weight(own.font_weight.unwrap_or(gpui_kit::FontWeight::NORMAL))
            .text_size(text_size)
            .line_height(line_height)
            .appearance(false)
            .bordered(false)
            .disabled(self.around.disabled)
            // In English in every language, as the web's field had it.
            .aria_label("Message")
            // The kit's padding of this size stands beside the text, and none over it.
            .xsmall()
            .px(px(0.))
            .py(pad())
            .map(|area| if value.is_empty() && self.hint_lines > 1 { area.h(line_height * self.hint_lines as f32 + pad() * 2.) } else { area.h_auto() });
        let suggestion = ghost.clone().map(|ghost| {
            let words: Vec<SharedString> = ghost.split_inclusive(' ').map(|word| word.to_string().into()).collect();
            let key = text(div(), 500, 11., 18.)
                .px(px(5.))
                .border_1()
                .border_color(fade(look.foreground, 0.15))
                .rounded(px(5.))
                .text_color(look.text_muted)
                .group_hover("suggestion", |key| key.text_color(look.foreground))
                .child("⇥ Tab");
            let take = div()
                .id("suggestion")
                .group("suggestion")
                .relative()
                .top(px(-1.))
                .ml(px(8.))
                .flex()
                .items_center()
                .cursor_pointer()
                .role(Role::Button)
                .aria_label(tr("Use suggested prompt", cx))
                // The field keeps the focus: the click only fills it.
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                })
                .on_click(cx.listener(move |this, _, window, cx| this.accept(ghost.clone(), window, cx)))
                .child(key);
            // The field shows the words as its placeholder: here they only push the key to their end.
            let words = words.into_iter().map(|word| div().opacity(0.).child(word));
            div().absolute().inset_0().overflow_hidden().p(pad()).flex().flex_wrap().content_start().children(words).child(take)
        });
        let empty = value.is_empty();
        let context = {
            let mut context = gpui_kit::KeyContext::default();
            context.add("Composer");
            if empty {
                context.add("ComposerEmpty");
            }
            self.around.contexts.iter().for_each(|own| context.add(*own));
            context
        };
        let field = cx.entity().downgrade();
        let measured = cx.entity().downgrade();
        let copies = self.around.copies;
        // In UTF-16 units, as a page counts them; only the end to end tests ask.
        let units = |at: usize| if window.is_inspected() { value[..at].encode_utf16().count() } else { 0 };
        let editor = div()
            .data("field", "")
            .data("slot", "prompt-input-textarea")
            .data("selection", format_args!("{} {}", units(selection.start), units(selection.end)))
            .when(rich, |editor| editor.data("rich", ""))
            .when_some(self.listed, |editor, row| editor.data("aria-controls", FOLDERS).data("aria-activedescendant", format_args!("{FOLDER}-{row}")))
            .relative()
            .w_full()
            .min_w_0()
            .key_context(context)
            .font(font)
            .when(rich, |editor| editor.font_features(even()))
            .text_size(text_size)
            .line_height(line_height)
            .text_color(look.foreground)
            // Not the textarea's `on_paste`: gpui reads no file list on X11, and the textarea calls it only for what gpui read.
            .when(!self.around.disabled, |editor| {
                editor.capture_action(move |_: &input::Paste, window, cx| {
                    if field.upgrade().is_some_and(|field| Field::pasted(&field, window, cx)) {
                        cx.stop_propagation();
                    }
                })
            })
            .capture_action(cx.listener(|this, _: &input::Copy, window, cx| {
                if this.copy(false, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &input::Cut, window, cx| {
                if this.copy(true, window, cx) {
                    cx.stop_propagation();
                }
            }))
            // A drag over the words may end beside the field: only then is a release outside of it the field's.
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(move |this: &mut Field, _, window, cx| {
                    if std::mem::take(&mut this.dragged) {
                        cx.defer_in(window, move |this: &mut Field, _, cx| this.selected(copies, cx));
                    }
                }),
            )
            .capture_any_mouse_down(cx.listener(|this: &mut Field, event: &gpui_kit::MouseDownEvent, _, _| this.dragged = event.button == MouseButton::Left))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this: &mut Field, event: &gpui_kit::MouseUpEvent, window, cx| {
                    this.dragged = false;
                    let twice = event.click_count == 2;
                    cx.defer_in(window, move |this: &mut Field, window, cx| {
                        if twice {
                            this.open_tag(window, cx);
                        } else {
                            this.selected(copies, cx);
                        }
                    });
                }),
            )
            .child(grounds.absolute().size_full())
            // The engine breaks its lines 10 px before the end of its room.
            .child(div().w_full().max_h(MOST).overflow_hidden().child(div().mr(px(-10.)).child(tinted(area, &self.state, None).exact())).on_prepaint(move |bounds, window, cx| {
                let _ = measured.update(cx, |field, cx| {
                    if field.width != bounds.size.width {
                        field.width = bounds.size.width;
                        window.draw_again();
                        cx.defer_in(window, |_, _, cx| cx.notify());
                    }
                });
            }))
            // Without a place of their own they would stand below the text, where it ends.
            .child(div().absolute().inset_0().when(rich, |strokes| strokes.data("class", "composer-highlight")).child(strokes.size_full()))
            .child(wheel.absolute().inset_0())
            .children(fence.map(|_| div().absolute().top_0().right_0().rounded(radius::MD).bg(look.surface_raised).shadow(vec![super::outline(look.composer_outline)]).child(self.language.clone())))
            .children(suggestion);
        let preview = paste.filter(|_| window.viewport_size().height > px(480.)).map(|paste| paste_preview(&paste, cx));
        let mode = self.around.vim.then(|| {
            let mode = if self.vim.normal { "-- NORMAL --" } else { "-- INSERT --" };
            text(div(), 500, 11., 16.).id("vim").font(mono).pt(px(2.)).px(px(4.)).text_color(look.text_muted).role(Role::Status).aria_label(tr("Vim mode", cx)).child(mode)
        });
        div().flex().flex_col().w_full().min_w_0().children(preview).child(elements::hook(editor, Hook::ComposerText, cx)).children(mode)
    }
}

/// The first lines of the paste whose tag the caret is at.
fn paste_preview(paste: &str, cx: &App) -> AnyElement {
    let look = look(cx);
    let (lines, more) = pastes::preview(paste);
    text(div(), 400, 12., 18.)
        .id("paste-preview")
        .role(Role::Note)
        .aria_label(tr("Pasted text", cx))
        .mt(px(4.))
        .mx(px(4.))
        .px(px(8.))
        .py(px(6.))
        .rounded(radius::MD)
        .shadow(vec![super::outline(look.composer_outline)])
        .text_color(look.text_muted)
        .child(
            div()
                .data("tag", "pre")
                .children(lines.into_iter().map(|line| div().h(px(18.)).font(look.mono.clone()).text_color(look.foreground).truncate().child(SharedString::from(line.to_string())))),
        )
        .when(more > 0, |preview| preview.child(tr_with("… {count} more lines", &[("count", &more)], cx)))
        .child(tr("Paste again or double-click the tag to expand", cx))
        .into_any_element()
}
