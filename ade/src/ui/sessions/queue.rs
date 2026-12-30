//! The messages an outside app, or this computer's own command line, left for a session to take when its turn ends
//! (`host-queue.tsx`, `host/src/client_access/queue.rs`). Agent sends them whether or not the window is open; here the
//! user sees whose they are, sends one on, or takes it out. The composer's own queue is another one and goes first.

use ade_host::client_access::{self, QueuedMessage};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Render, Role, SharedString, Subscription, Window, div, px};

use crate::host;
use crate::i18n::{tr, tr_with};
use crate::look::{fade, look, radius, text};
use crate::query::{self, Held};
use crate::ui::kit::button::{Button, Size, Variant};

/// The app's event when the messages of a session, its payload, changed.
const CHANGED: &str = "queued-messages";

/// Stands over the composer of `session`, and is nothing while no message waits.
pub struct HostQueue {
    session: String,
    messages: Held<Vec<QueuedMessage>>,
    /// Why the last action did nothing; empty when it did.
    error: SharedString,
    _heard: [Subscription; 2],
}

impl HostQueue {
    pub fn new(session: String, cx: &mut Context<Self>) -> HostQueue {
        let id = session.clone();
        let messages = query::blocking(format!("{CHANGED}/{session}"), move |app| Ok(client_access::queued_messages(app.state(), id.clone())), cx);
        let watch = query::watch(&messages, cx);
        let changed = host::on(CHANGED, cx, |queue: &mut HostQueue, session: String, cx| {
            if session == queue.session {
                queue.messages.update(cx, |query, cx| query.refetch(cx));
            }
        });
        HostQueue { session, messages, error: SharedString::default(), _heard: [watch, changed] }
    }

    /// Whether a message waits, for the place it stands in.
    pub fn waits(&self, cx: &App) -> bool {
        self.messages.data(cx).is_some_and(|messages| !messages.is_empty())
    }

    fn act(&mut self, id: String, sends: bool, cx: &mut Context<Self>) {
        let session = self.session.clone();
        let done =
            host::call(move |app| async move { if sends { client_access::queued_message_send(app, session, id).await } else { client_access::queued_message_cancel(app.state(), session, id) } }, cx);
        cx.spawn(async move |this, cx| {
            let done = done.await;
            let _ = this.update(cx, |queue, cx| {
                queue.error = done.err().unwrap_or_default().into();
                cx.notify();
            });
        })
        .detach();
    }

    fn message(&self, message: &QueuedMessage, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = look(cx);
        let (muted, danger, secondary) = (look.text_muted, look.danger, look.text_secondary);
        let named = |key: &'static str, cx: &gpui_kit::App| tr_with(key, &[("name", &message.from)], cx);
        let small = |button: Button| button.size_of(Size::Sm).variant(Variant::Ghost).h(px(24.)).min_h(px(24.)).text_size(px(12.)).line_height(px(16.));
        let (send, cancel) = (message.id.clone(), message.id.clone());
        let send = small(Button::new("send"))
            .px(px(8.))
            .label(tr("Send now", cx))
            .name(named("Send the message from {name} now", cx))
            .tooltip(tr("Into the turn that runs, or as the next one", cx))
            .on_click(cx.listener(move |queue, _, _, cx| queue.act(send.clone(), true, cx)));
        let remove = small(Button::new("remove"))
            .w(px(24.))
            .p_0()
            .icon("close", 14.)
            .name(named("Remove the message from {name}", cx))
            .tooltip(tr("Remove from queue", cx))
            .on_click(cx.listener(move |queue, _, _, cx| queue.act(cancel.clone(), false, cx)));
        let error = (!message.error.is_empty()).then(|| text(div(), 400, 12., 16.).id("refused").role(Role::Alert).text_color(danger).child(message.error.clone()));
        div()
            .id(SharedString::from(message.id.clone()))
            .role(Role::ListItem)
            .flex()
            .min_w_0()
            .items_start()
            .gap(px(8.))
            .rounded(radius::PANEL)
            .border_1()
            .border_dashed()
            .border_color(if message.error.is_empty() { fade(muted, 0.55) } else { fade(danger, 0.7) })
            .py(px(4.))
            .pl(px(12.))
            .pr(px(4.))
            .text_color(secondary)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .py(px(2.))
                    .child(text(div(), 400, 14., 20.).line_clamp(3).child(message.text.clone()))
                    .child(text(div(), 400, 12., 16.).text_color(muted).child(named("From {name}", cx)))
                    .children(error),
            )
            .child(div().flex().flex_none().items_center().gap(px(2.)).child(send).child(remove))
    }
}

impl Render for HostQueue {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(messages) = self.messages.data(cx).filter(|messages| !messages.is_empty()).cloned() else { return div().into_any_element() };
        let waiting = tr_with("{count} waiting from outside", &[("count", &messages.len().to_string())], cx);
        let (muted, secondary, border, danger) = (look(cx).text_muted, look(cx).text_secondary, look(cx).border, look(cx).danger);
        let held = (messages.iter().any(|message| message.held)).then(|| div().rounded_full().border_1().border_color(border).px(px(6.)).text_color(secondary).child(tr("Paused", cx)));
        let head = text(div(), 400, 12., 16.).flex().items_center().min_h(px(24.)).gap(px(8.)).px(px(8.)).text_color(muted).child(waiting.clone()).children(held);
        let list = div().id("messages").role(Role::List).aria_label(tr("Messages waiting from outside", cx)).flex().flex_col().min_w_0().gap(px(4.));
        let list = list.children(messages.iter().map(|message| self.message(message, cx)).collect::<Vec<_>>());
        let error = (!self.error.is_empty()).then(|| text(div(), 400, 12., 16.).id("error").role(Role::Alert).px(px(8.)).text_color(danger).child(self.error.clone()));
        let queue = div().id("host-queue").role(Role::Region).aria_label(waiting).flex().flex_col().min_w_0().gap(px(4.)).px(px(4.)).pt(px(4.));
        queue.child(head).child(list).children(error).into_any_element()
    }
}
