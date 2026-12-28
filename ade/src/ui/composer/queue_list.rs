//! The messages that wait for the agent, above the composer, after T3 Code's `QueuedRunsControl.tsx` at 3f4e5a2: each can
//! go now, be opened in the composer, move or leave; a held queue says so and has Resume; a long one folds. Copyright (c)
//! 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, EventEmitter, Role, SharedString, Window, div, px};

use super::actions::{keys, small, tool};
use super::attachments::Attachment;
use super::queue::Queue;
use crate::i18n::{tr, tr_with};
use crate::look::{fade, look, radius, text};
use crate::ui::kit::tabular;

pub enum QueueEvent {
    SendNow(u64),
    Edit(u64),
    CancelEdit,
    Resume,
}

pub struct QueueList {
    queue: Entity<Queue<Attachment>>,
    unfolded: bool,
    /// What Send now does with a message as things are, and the key that sends the oldest one.
    pub send_now: SharedString,
    pub shortcut: Option<SharedString>,
}

impl EventEmitter<QueueEvent> for QueueList {}

pub fn attachments(count: usize, cx: &gpui_kit::App) -> SharedString {
    tr_with(if count == 1 { "{count} attachment" } else { "{count} attachments" }, &[("count", &count)], cx)
}

impl QueueList {
    pub fn new(queue: Entity<Queue<Attachment>>, cx: &mut Context<QueueList>) -> QueueList {
        cx.observe(&queue, |_, _, cx| cx.notify()).detach();
        QueueList { queue, unfolded: false, send_now: SharedString::default(), shortcut: None }
    }
}

impl Render for QueueList {
    fn render(&mut self, _: &mut Window, cx: &mut Context<QueueList>) -> impl IntoElement {
        let queue = self.queue.read(cx).clone();
        let total = queue.entries.len();
        if total == 0 {
            return div().into_any_element();
        }
        let (accent, look) = (look(cx).system_accent, look(cx).tokens.clone());
        let editing = queue.editing.as_ref().map(|(id, _)| *id);
        // The message open in the composer is always in view: opening one of the folded ones unfolds the list.
        let hidden = editing.is_some_and(|id| !queue.shown(false).iter().any(|entry| entry.id == id));
        let open = self.unfolded || hidden;
        let rows: Vec<_> = queue
            .shown(open)
            .iter()
            .enumerate()
            .map(|(at, entry)| {
                let id = entry.id;
                let edited = editing == Some(id);
                let line = if edited {
                    fade(accent, 0.7)
                } else if entry.error.is_some() {
                    fade(look.danger, 0.7)
                } else {
                    fade(look.text_muted, 0.55)
                };
                let words: SharedString = if entry.text.is_empty() { attachments(entry.files.len(), cx) } else { entry.text.clone().into() };
                let body = div()
                    .flex_1()
                    .min_w_0()
                    .py(px(2.))
                    .child(div().w_full().line_clamp(3).child(words))
                    .when(!entry.text.is_empty() && !entry.files.is_empty(), |body| body.child(text(div(), 400, 12., 16.).text_color(look.text_muted).child(attachments(entry.files.len(), cx))))
                    .children(entry.error.clone().map(|error| text(div(), 400, 12., 16.).id("error").role(Role::Alert).text_color(look.danger).child(error)));
                let tools = div().flex().flex_none().items_center().gap(px(2.));
                let tools = if edited {
                    tools
                        .child(text(div(), 400, 12., 16.).px(px(4.)).text_color(look.text_muted).child(tr("Editing in the composer", cx)))
                        .child(small(("cancel", id)).child(tr("Cancel", cx)).name(tr("Cancel editing queued message", cx)).on_click(cx.listener(|_, _, _, cx| cx.emit(QueueEvent::CancelEdit))))
                } else {
                    let list = self.queue.clone();
                    let step = move |by: isize| {
                        let queue = list.clone();
                        move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut gpui_kit::App| {
                            queue.update(cx, |queue, cx| {
                                queue.move_by(id, by);
                                cx.notify();
                            });
                        }
                    };
                    tools
                        .when(total > 1, |tools| {
                            let (up, down) = (tr("Move queued message up", cx), tr("Move queued message down", cx));
                            tools
                                .child(tool(("up", id), up.clone(), up, "arrow-up").disabled(at == 0).on_click(step(-1)))
                                .child(tool(("down", id), down.clone(), down, "arrow-down").disabled(at + 1 == total).on_click(step(1)))
                        })
                        .child(
                            small(("send", id))
                                .child(tr("Send now", cx))
                                .children(self.shortcut.as_ref().filter(|_| at == 0).map(|shortcut| div().relative().top(px(-0.5)).ml(px(2.)).child(keys(shortcut, look.text_muted))))
                                .name(tr("Send now", cx))
                                .tooltip(self.send_now.clone())
                                .on_click(cx.listener(move |_, _, _, cx| cx.emit(QueueEvent::SendNow(id)))),
                        )
                        .child(
                            tool(("edit", id), tr("Edit queued message", cx), tr("Edit in the composer", cx), "pencil")
                                .disabled(editing.is_some())
                                .on_click(cx.listener(move |_, _, _, cx| cx.emit(QueueEvent::Edit(id)))),
                        )
                        .child(tool(("remove", id), tr("Remove from queue", cx), tr("Remove from queue", cx), "close").on_click(cx.listener(move |this, _, _, cx| {
                            this.queue.update(cx, |queue, cx| {
                                queue.take(id);
                                cx.notify();
                            });
                        })))
                };
                text(div(), 400, 14., 20.)
                    .id(("entry", id))
                    .role(Role::ListItem)
                    .aria_label(tr_with("Queued message {position} of {total}, not sent", &[("position", &(at + 1)), ("total", &total)], cx))
                    .aria_position_in_set(at + 1)
                    .aria_size_of_set(total)
                    .flex()
                    .min_w_0()
                    .items_start()
                    .gap(px(8.))
                    .py(px(4.))
                    .pl(px(12.))
                    .pr(px(4.))
                    .rounded(radius::PANEL)
                    .border_1()
                    .border_dashed()
                    .border_color(line)
                    .text_color(if edited { look.foreground } else { look.text_secondary })
                    .child(text(div(), 400, 12., 16.).flex_none().pt(px(4.)).text_color(look.text_muted).font_features(tabular()).child((at + 1).to_string()))
                    .child(body)
                    .child(tools)
            })
            .collect();
        let name = if total == 1 { tr_with("{count} queued message", &[("count", &total)], cx) } else { tr_with("{count} queued messages", &[("count", &total)], cx) };
        div()
            .id("queue")
            .role(Role::Region)
            .aria_label(name)
            .flex()
            .flex_col()
            .min_w_0()
            .gap(px(4.))
            .px(px(4.))
            .pt(px(4.))
            .child(text(div(), 400, 12., 16.).flex().min_h(px(24.)).items_center().gap(px(8.)).px(px(8.)).text_color(look.text_muted).child(tr_with("{count} queued", &[("count", &total)], cx)).when(
                queue.paused,
                |head| {
                    head.child(div().data("queue-paused", "").rounded_full().border_1().border_color(look.border).px(px(6.)).text_color(look.text_secondary).child(tr("Paused", cx)))
                        .child(div().ml_auto().child(small("resume").child(tr("Resume", cx)).on_click(cx.listener(|_, _, _, cx| cx.emit(QueueEvent::Resume)))))
                },
            ))
            .child(div().id("rows").role(Role::List).aria_label(tr("Queued messages", cx)).flex().flex_col().min_w_0().gap(px(4.)).children(rows))
            .when(queue.folds(), |list| {
                // The fold cannot close over the message being edited.
                let stuck = open && !self.unfolded;
                let (over, bright) = (look.surface_muted, look.foreground);
                list.child(
                    text(div(), 400, 12., 16.)
                        .id("fold")
                        .role(Role::Button)
                        .aria_expanded(open)
                        .tab_index(0)
                        .self_start()
                        .rounded(radius::MD)
                        .px(px(8.))
                        .py(px(2.))
                        .text_color(look.text_secondary)
                        .map(|fold| {
                            if stuck {
                                fold.opacity(0.5)
                            } else {
                                fold.cursor_pointer().hover(move |style| style.bg(over).text_color(bright)).on_click(cx.listener(move |this, _, _, cx| {
                                    this.unfolded = !open;
                                    cx.notify();
                                }))
                            }
                        })
                        .child(if open { tr("Show fewer", cx) } else { tr_with("Show all {count} queued", &[("count", &total)], cx) }),
                )
            })
            .into_any_element()
    }
}
