//! The comment on a citation, written in a panel beside the cited text or beside its chip: T3 Code's
//! `AssistantCitationCommentEditor` at 3f4e5a2. Copyright (c) 2026 T3 Tools Inc. MIT license in
//! ade/web/public/licenses/t3-code-MIT.txt. What is saved becomes the paragraph under the quote.

use std::ops::Range;

use gpui_kit::base::ElementExt as _;
use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::prelude::*;
use gpui_kit::{App, Bounds, Context, Entity, FocusHandle, Focusable as _, Pixels, Role, SharedString, Subscription, Window, div, px};

use super::actions::keys;
use super::citations::{MAX_CHARS, comment_place, quote_blocks, with_comment};
use super::limits;
use super::send::Enter;
use super::view::Composer;
use crate::i18n::tr;
use crate::look::{look, text};
use crate::ui::diff::voice;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::overlay::Close;
use crate::ui::kit::popover::{Align, Initial, Popover, Side};
use crate::ui::kit::textarea::Textarea;
use crate::ui::thread::ground::Said;

const SEND_KEYS: &str = if cfg!(target_os = "macos") { "mod+enter" } else { "ctrl+enter" };

pub(super) struct Comment {
    /// The lines of its quote, and where they were: the draft may change while the panel is open.
    markdown: String,
    start: usize,
    /// The comment the panel opened with, None under a quote that was just made.
    was: Option<String>,
    text: Entity<TextareaState>,
    anchor: Bounds<Pixels>,
    /// "Discard your comment?" is asked.
    asks: bool,
    keep: FocusHandle,
    _heard: Subscription,
}

impl Comment {
    #[cfg(test)]
    pub(super) fn asks(&self) -> bool {
        self.asks
    }

    fn changed(&self, cx: &App) -> bool {
        self.text.read(cx).value().trim() != self.was.as_deref().unwrap_or_default().trim()
    }

    fn too_long(&self, cx: &App) -> bool {
        limits::units(self.text.read(cx).value().trim()) > MAX_CHARS
    }

    fn quote(&self, draft: &str) -> Option<Range<usize>> {
        quote_blocks(draft).into_iter().filter(|block| draft[block.clone()] == self.markdown).min_by_key(|block| block.start.abs_diff(self.start))
    }
}

impl Composer {
    /// Asks for the comment on the quote at `quote`. `fresh`: the quote was just made, and what follows it is no comment.
    pub(super) fn open_comment(&mut self, quote: &Range<usize>, fresh: bool, anchor: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let draft = self.field.read(cx).value(cx);
        let was = (!fresh).then(|| {
            let place = comment_place(&draft, quote.end);
            place.text[place.start..place.end].to_string()
        });
        let (hint, value) = (tr("Add an optional comment…", cx), was.clone().unwrap_or_default());
        let text = cx.new(|cx| {
            let end = value.len();
            let mut state = TextareaState::new(window, cx).auto_grow(2, 7).submit_on_enter(true).placeholder(hint).default_value(value);
            state.set_selected_range(end..end, cx);
            state
        });
        let heard = cx.subscribe_in(&text, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { secondary: true, .. } => this.send_comment(window, cx),
            InputEvent::PressEnter { shift: false, .. } => this.save_comment(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        });
        self.comment = Some(Comment { markdown: draft[quote.clone()].into(), start: quote.start, was, text, anchor, asks: false, keep: cx.focus_handle(), _heard: heard });
        cx.notify();
    }

    /// Writes the comment under its quote and closes the panel; false while it is too long to keep.
    fn write_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(comment) = self.comment.take_if(|comment| !comment.too_long(cx)) else { return false };
        cx.notify();
        if comment.changed(cx) {
            let draft = self.field.read(cx).value(cx);
            if let Some(quote) = comment.quote(&draft) {
                let edit = with_comment(&draft, quote.end, &comment.text.read(cx).value(), comment.was.is_some());
                self.write(edit, window, cx);
            }
        }
        true
    }

    fn save_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.write_comment(window, cx) {
            self.leave_comment(window, cx);
        }
    }

    fn send_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.write_comment(window, cx) {
            self.leave_comment(window, cx);
            self.send(Enter::Send, window, cx);
        }
    }

    /// Cancel and Escape: the citation stays, and a comment that was changed is asked about first.
    fn cancel_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(comment) = &mut self.comment else { return };
        cx.notify();
        if comment.asks {
            comment.asks = false;
            comment.text.focus_handle(cx).focus(window, cx);
        } else if comment.changed(cx) {
            comment.asks = true;
            comment.keep.focus(window, cx);
        } else {
            self.drop_comment(window, cx);
        }
    }

    fn drop_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.comment = None;
        self.leave_comment(window, cx);
    }

    fn leave_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_field(window, cx);
        self.ground.update(cx, |_, cx| cx.emit(Said::Cited));
    }

    pub(super) fn comment_panel(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let comment = self.comment.as_ref()?;
        let (field, keep, asks, long) = (comment.text.clone(), comment.keep.clone(), comment.asks, comment.too_long(cx));
        let act = |act: fn(&mut Composer, &mut Window, &mut Context<Composer>)| {
            let this = cx.weak_entity();
            move |window: &mut Window, cx: &mut App| drop(this.update(cx, |this, cx| act(this, window, cx)))
        };
        let (cancel, save, send, stay, discard, escape) =
            (act(Self::cancel_comment), act(Self::save_comment), act(Self::send_comment), act(Self::cancel_comment), act(Self::drop_comment), act(Self::cancel_comment));
        let this = cx.weak_entity();
        let panel = Popover::new("citation-comment")
            .springs()
            .side(Side::Top)
            .align(Align::Center)
            .offset(8.)
            .anchor(comment.anchor)
            .open(true)
            // A press beside the panel keeps what was written, and the focus and the selection are that press's.
            .on_change(move |open, window, cx| {
                if !open {
                    let _ = this.update(cx, |this, cx| this.write_comment(window, cx));
                }
            })
            .initial_focus(Initial::This(field.focus_handle(cx)))
            .w(px(320.))
            .p(px(8.))
            .name(tr("Comment on selected text", cx))
            .content(move |_, window, cx| {
                let microphone = voice::comment(&field, window, cx);
                let small = |id: &'static str, label: &str, cx: &App| Button::new(id).size_of(Size::Sm).label(tr(label, cx));
                let ink = look(cx).text_muted;
                let buttons = if asks {
                    vec![
                        text(div(), 400, 14., 20.).id("question").role(Role::Alert).w_full().px(px(8.)).child(tr("Discard your comment?", cx)).into_any_element(),
                        small("keep", "Keep editing", cx).variant(Variant::Ghost).track_focus(&keep).on_click(move |_, window, cx| stay(window, cx)).into_any_element(),
                        small("discard", "Discard", cx).variant(Variant::Danger).on_click(move |_, window, cx| discard(window, cx)).into_any_element(),
                    ]
                } else {
                    let accent = look(cx).accent_foreground;
                    let save = small("save", if long { "Shorten comment" } else { "Save" }, cx).disabled(long).tooltip(tr("Save to composer", cx)).on_click(move |_, window, cx| save(window, cx));
                    let send = small("send", "Send", cx).variant(Variant::Secondary).disabled(long).tooltip(tr("Save and send", cx)).on_click(move |_, window, cx| send(window, cx));
                    vec![
                        small("cancel", "Cancel", cx).variant(Variant::Ghost).on_click(move |_, window, cx| cancel(window, cx)).into_any_element(),
                        save.when(!long, |save| save.child(keys("enter", accent))).into_any_element(),
                        send.child(keys(SEND_KEYS, ink)).into_any_element(),
                    ]
                };
                let label = tr("Comment on selected text", cx);
                let help: SharedString = tr("Enter to save the citation comment; Command/Ctrl+Enter to save and send; Shift+Enter for a new line.", cx);
                let field = Textarea::new(&field, label).fixed().bare().plain(px(8.)).min_h(px(64.)).described_by(help);
                let field = field.error(long.then(|| tr("Comments can contain up to 8,000 characters.", cx)));
                div()
                    .id("comment")
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .on_action(move |_: &Close, window, cx| escape(window, cx))
                    .keep_text_selection("keeps")
                    .child(field)
                    .child(div().flex().flex_wrap().items_center().justify_end().gap(px(4.)).children(microphone.filter(|_| !asks)).children(buttons))
            });
        Some(panel)
    }
}
