//! Ends the worktree of a session: merges its branch or drops it, once what goes with it was read
//! (`review-finish.tsx`).

use ade_host::worktrees::finish::{Finished, worktree_finish};
use gpui_kit::base::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, Context, Entity, EventEmitter, Role, SharedString, Task, Window, div, px};

use super::model::visible_script;
use crate::host;
use crate::i18n::tr;
use crate::look::{look, mono_family};
use crate::ui::forge::parts::{sm, xs};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::toast_stack::{self, Toast};

/// The worktree was removed; a session of this repository takes the place of its own.
pub struct Removed(pub String);

pub struct Finish {
    session: String,
    /// The review changes the checkout.
    pub busy: bool,
    preview: Option<(bool, Finished)>,
    dialog: Option<Handle>,
    pending: Option<Task<()>>,
    error: SharedString,
}

impl EventEmitter<Removed> for Finish {}

impl Finish {
    pub fn new(session: String) -> Finish {
        Finish { session, busy: false, preview: None, dialog: None, pending: None, error: SharedString::default() }
    }

    /// Without `confirmed` the host only says what would go; it removes what was read, and nothing that changed since.
    fn finish(&mut self, merge: bool, confirmed: bool, window: &mut Window, cx: &mut Context<Finish>) {
        self.error = SharedString::default();
        let confirmed = self.preview.as_ref().filter(|_| confirmed).map(|(_, preview)| preview.snapshot.clone());
        let session = self.session.clone();
        let asked = host::call(move |app| worktree_finish(app, session, merge, confirmed), cx);
        self.pending = Some(cx.spawn_in(window, async move |this, cx| {
            let answer = asked.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.pending = None;
                match answer {
                    Ok(done) if done.removed => {
                        this.close(window, cx);
                        if let Some(notice) = done.notice {
                            toast_stack::show(Toast::warning(tr("Worktree removed", cx)).description(notice), window, cx);
                        }
                        cx.emit(Removed(done.repo));
                    }
                    Ok(preview) => {
                        this.preview = Some((merge, preview));
                        if this.dialog.is_none() {
                            let this = cx.entity();
                            window.defer(cx, move |window, cx| ask(&this, window, cx));
                        }
                    }
                    Err(error) => {
                        this.close(window, cx);
                        this.error = error.into();
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Finish>) {
        self.preview = None;
        if let Some(dialog) = self.dialog.take() {
            window.defer(cx, move |window, cx| dialog.close(window, cx));
        }
    }
}

fn ask(finish: &Entity<Finish>, window: &mut Window, cx: &mut App) {
    let (shown, held, closed) = (finish.clone(), finish.clone(), finish.clone());
    let merge = finish.read(cx).preview.as_ref().is_some_and(|(merge, _)| *merge);
    let dialog = Dialog::new(move |dialog, _, cx| {
        // The page forgets the preview as the dialog closes.
        let Some((merge, preview)) = shown.read(cx).preview.clone() else {
            return div().child(Header::new(dialog).title("Discard worktree?").description("This removes the checkout and archives this thread.")).child(body());
        };
        let pending = shown.read(cx).pending.is_some();
        let look = look(cx).tokens.clone();
        let title = if merge { "Merge and remove worktree?" } else { "Discard worktree?" };
        let told = if preview.threads > 1 {
            format!("This removes the checkout and archives all {} threads using it.", preview.threads)
        } else {
            "This removes the checkout and archives this thread.".into()
        };
        let mono = mono_family(cx);
        let list = |id: &'static str, title: String, text: String, height: f32| {
            div().child(title).child(ScrollArea::plain(id, ScrollbarAxis::Vertical).name(id).focusable().max_h(px(height)).child(xs(div()).font_family(mono.clone()).child(text)))
        };
        let of = &preview.snapshot;
        let details = sm(div())
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(div().font_family(mono.clone()).child(format!("{} · {}", of.branch, of.path)))
            .children(preview.notice.clone().map(|notice| div().id("notice").role(Role::Status).child(notice)))
            .when(!of.risk.is_empty(), |details| details.child(list("Changes that will be lost", "Changes that will be lost".into(), of.risk.join("\n"), 112.)))
            .when(!of.ignored.is_empty(), |details| details.child(list("Ignored files that will be deleted", "Ignored files that will be deleted".into(), of.ignored.join("\n"), 112.)))
            .children(of.cleanup.as_deref().map(|script| {
                let title = format!("Run this cleanup script from {}", preview.file.as_deref().unwrap_or_default());
                let text = xs(div()).p(px(8.)).font_family(mono.clone()).child(visible_script(script));
                div().child(title).child(ScrollArea::plain("script", ScrollbarAxis::Vertical).name("Cleanup script").focusable().max_h(px(160.)).bg(look.background).child(text))
            }));
        let (no, act) = (dialog.clone(), shown.clone());
        let buttons = div()
            .flex()
            .justify_end()
            .gap(px(8.))
            .child(Button::new("cancel").variant(Variant::Ghost).label(tr("Cancel", cx)).disabled(pending).on_click(move |_, window, cx| no.close(window, cx)))
            .child(
                Button::new("confirm")
                    .label(if merge { "Merge and remove" } else { "Discard and remove" })
                    .disabled(pending)
                    .on_click(move |_, window, cx| act.update(cx, |this, cx| this.finish(merge, true, window, cx))),
            );
        div().child(Header::new(dialog).title(title).description(told)).child(body().child(details.child(buttons)))
    })
    .alert()
    .fades()
    .name(if merge { "Merge and remove worktree?" } else { "Discard worktree?" })
    .w(px(512.))
    // What runs is not left while it runs.
    .on_ask(move |_, _, cx| held.read(cx).pending.is_none())
    .on_close(move |_, cx| {
        closed.update(cx, |this, cx| {
            (this.preview, this.dialog) = (None, None);
            cx.notify();
        })
    })
    .open(window, cx);
    finish.update(cx, |this, _| this.dialog = Some(dialog));
}

impl Render for Finish {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Finish>) -> impl IntoElement {
        let disabled = self.busy || self.pending.is_some();
        let danger = look(cx).danger;
        let button = |id: &'static str, label: &'static str, merge: bool| {
            Button::new(id)
                .variant(Variant::Ghost)
                .size_of(Size::Sm)
                .label(label)
                .disabled(disabled)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.finish(merge, false, window, cx)))
        };
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child(button("merge", "Merge worktree", true))
            .child(button("discard", "Discard worktree", false))
            .when(!self.error.is_empty(), |row| row.child(xs(div()).id("error").role(Role::Alert).aria_label(self.error.clone()).w_full().text_color(danger).child(self.error.clone())))
    }
}
