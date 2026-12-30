//! The edits of files on other computers that only this window still has (`file-remote-recovery.tsx`). A deleted file, a
//! changed folder or a connection that ended can take away the tree they were opened from.

use std::collections::{HashMap, HashSet};

use gpui_kit::base::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, FocusHandle, Focusable as _, Role, Subscription, Window, div, px};

use super::drafts::{self, Left};
use crate::i18n::{tr, tr_with};
use crate::look::{look, mono_family, radius, text};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, Initial, body};
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::textarea::{Textarea, TextareaState};

struct Recovery {
    dialog: Option<Handle>,
    /// The fields of the edits that show, by the edit.
    fields: HashMap<u64, Entity<TextareaState>>,
    asking: HashSet<u64>,
    done: FocusHandle,
    _hears: Subscription,
}

impl Recovery {
    fn toggle(&mut self, left: &Left, window: &mut Window, cx: &mut Context<Recovery>) {
        if self.fields.remove(&left.id).is_none()
            && let Some(edit) = left.reveal(cx)
        {
            let field = cx.new(|cx| TextareaState::new(window, cx).rows(8).default_value(edit));
            // The whole edit is chosen when the field gets the keyboard, ready to be copied.
            cx.on_focus(&field.focus_handle(cx), window, {
                let field = field.clone();
                move |_, window, cx| {
                    let field = field.clone();
                    window.defer(cx, move |window, cx| {
                        field.update(cx, |field, cx| field.select_all(window, cx));
                    });
                }
            })
            .detach();
            self.fields.insert(left.id, field);
        }
        cx.notify();
    }

    fn item(&self, left: Left, index: usize, cx: &mut Context<Recovery>) -> impl IntoElement + use<> {
        let id = left.id;
        let label = tr_with("Unsaved remote edit {number}", &[("number", &(index + 1))], cx);
        let field = self.fields.get(&id);
        let shown = field.is_some();
        let small = |id: &'static str, variant: Variant, label: &str, cx: &App| Button::new(id).size_of(Size::Sm).variant(variant).label(tr(label, cx));
        let row = div().flex().flex_wrap().gap(px(8.));
        let row = if self.asking.contains(&id) {
            row.child(text(div(), 400, 14., 20.).w_full().child(tr("Discard the only copy of this edit? This cannot be undone.", cx)))
                .child(small("keep", Variant::Secondary, "Keep edit", cx).on_click(cx.listener(move |this, _, _, cx| {
                    this.asking.remove(&id);
                    cx.notify();
                })))
                .child(small("discard", Variant::Danger, "Confirm discard", cx).on_click(move |_, _, cx| left.discard(cx)))
        } else {
            row.child(
                small("show", Variant::Secondary, if shown { "Hide unsaved edit" } else { "Show unsaved edit" }, cx).on_click(cx.listener(move |this, _, window, cx| this.toggle(&left, window, cx))),
            )
            .when(shown, |row| {
                row.child(small("give-up", Variant::Danger, "Discard unsaved edit", cx).on_click(cx.listener(move |this, _, _, cx| {
                    this.asking.insert(id);
                    cx.notify();
                })))
            })
        };
        let look = look(cx);
        div()
            .id(("edit", id))
            .role(Role::Group)
            .aria_label(label.clone())
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(8.))
            .rounded(radius::LG)
            .border_1()
            .border_color(look.border)
            .p(px(12.))
            .child(text(div(), 500, 14., 20.).child(label.clone()))
            .children(field.map(|field| {
                Textarea::new(field, label)
                    .read_only(true)
                    .h(px(144.))
                    .w_full()
                    .rounded(radius::SM)
                    .border_color(look.border)
                    .bg(look.background)
                    .plain(px(8.))
                    .font_family(mono_family(cx))
                    .text_size(px(12.))
                    .line_height(px(16.))
            }))
            .child(row)
    }
}

impl Render for Recovery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Recovery>) -> impl IntoElement {
        let waiting = drafts::waiting(None, cx);
        self.fields.retain(|id, _| waiting.iter().any(|left| left.id == *id));
        let items: Vec<_> = waiting.into_iter().enumerate().map(|(index, left)| self.item(left, index, cx)).collect();
        if let Some(dialog) = self.dialog.clone().filter(|_| items.is_empty()) {
            window.on_next_frame(move |window, cx| dialog.close(window, cx));
        }
        let done = Button::new("done").track_focus(&self.done).variant(Variant::Secondary).label(tr("Done", cx)).on_click(cx.listener(|this, _, window, cx| {
            if let Some(dialog) = this.dialog.clone() {
                window.defer(cx, move |window, cx| dialog.close(window, cx));
            }
        }));
        let content = body().flex().flex_col().gap(px(12.)).children(items).child(div().flex().justify_end().child(done));
        ScrollArea::plain("edits", ScrollbarAxis::Vertical).max_h(window.viewport_size().height * 0.65).child(content)
    }
}

/// The button that opens them, None without any.
pub fn button(cx: &mut App) -> Option<gpui_kit::AnyElement> {
    if drafts::waiting(None, cx).is_empty() {
        return None;
    }
    let button = Button::new("review-edits").size_of(Size::Sm).variant(Variant::Secondary).label(tr("Review unsaved edits", cx)).on_click(|_, window, cx| open(window, cx));
    Some(button.into_any_element())
}

fn open(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| Recovery { dialog: None, fields: HashMap::new(), asking: HashSet::new(), done: cx.focus_handle(), _hears: drafts::watch(cx) });
    let done = view.read(cx).done.clone();
    let shown = view.clone();
    let title = tr("Unsaved remote edits", cx);
    let name = title.clone();
    let dialog = Dialog::new(move |dialog, _, cx| {
        let description = tr("These edits exist only in this window. Reopen the remote file to save an edit, or copy its text before discarding it.", cx);
        div().flex().flex_col().child(Header::new(dialog).title(title.clone()).description(description)).child(shown.clone())
    })
    .name(name)
    .initial_focus(Initial::This(done))
    .w(px(480.))
    .max_w(gpui_kit::relative(0.94))
    .open(window, cx);
    view.update(cx, |view, _| view.dialog = Some(dialog));
}
