//! An agent's request to link a computer (`LinkRequests` and `RequestCard` of `linked-hosts-settings.tsx`,
//! `linked-hosts-request-gate.tsx`): a card over its session's composer and in the settings, with the owner's two
//! answers. The agent never sees a code: the owner links here, or declines.

use std::collections::HashMap;

use ade_host::linked_hosts::{self as host_side, Answer, LinkedHostsView, RequestState, RequestView};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Div, Role, SharedString, Stateful, Subscription, Task, Window, div, px};
use serde::Deserialize;

use super::data;
use super::forms;
use super::model::{request_outcome, request_title};
use crate::host;
use crate::look::{look, radius, text};
use crate::query::{self, Held};
use crate::ui::environments::parts::{note, problem, sm, small, status};
use crate::ui::kit::button::Variant;

/// The card of one request. `reviewable` says that a computer can be linked now; declining needs nothing.
pub fn card(
    index: usize,
    request: &RequestView,
    busy: bool,
    error: &str,
    reviewable: bool,
    review: impl Fn(&mut Window, &mut App) + 'static,
    decline: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> Stateful<Div> {
    let look = look(cx);
    let title = request_title(request);
    let reason = request.reason.trim();
    let address = if request.address.is_empty() { String::new() } else { format!("{} · ", request.address) };
    let about = div()
        .flex()
        .flex_col()
        .min_w_0()
        .gap(px(4.))
        .child(text(div(), 500, 14., 20.).child(title.clone()))
        .when(!reason.is_empty(), |about| about.child(sm().text_color(look.text_secondary).child(reason.to_string())))
        .child(note(format!("{address}Suggested access: {}", request.access.title()), cx));
    let end = if request.state == RequestState::Pending {
        let off = "Linked environments are off here: turn them on to link a computer.";
        div()
            .flex()
            .flex_wrap()
            .min_w_0()
            .items_center()
            .justify_end()
            .gap(px(8.))
            .when(!reviewable, |row| row.child(note(off, cx).flex_1().min_w_0()))
            .child(small("decline", Variant::Ghost, "Decline").disabled(busy).on_click(move |_, window, cx| decline(window, cx)))
            .child(small("review", Variant::Primary, "Review link…").disabled(busy || !reviewable).on_click(move |_, window, cx| review(window, cx)))
            .into_any_element()
    } else {
        status("outcome", sm().text_color(look.text_secondary).child(request_outcome(request))).into_any_element()
    };
    div()
        .id(("request", index))
        .role(Role::Group)
        .aria_label(title)
        .flex()
        .flex_col()
        .min_w_0()
        .gap(px(12.))
        .rounded(radius::XL)
        .border_1()
        .border_color(look.border)
        .bg(look.surface)
        .p(px(16.))
        .child(about)
        .children((!error.is_empty()).then(|| problem("problem", error.to_string(), cx)))
        .child(end)
}

/// Declines a request; its cards read the answer from the host's event.
pub fn decline(id: String, cx: &App) -> Task<Result<RequestView, String>> {
    host::call(move |app| async move { host_side::linked_hosts_answer_request(app.state(), id, Answer::Decline).await }, cx)
}

/// The requests of a session's agent, over its composer. It draws and asks nothing until the agent has asked while the
/// window listened: the host keeps requests in memory alone, so a start has none to read, and every session's tab has
/// one of these. Once there the cards stay, with what was answered.
pub struct LinkRequests {
    session: String,
    read: Option<Read>,
    busy: bool,
    errors: HashMap<String, SharedString>,
    _hears: Subscription,
}

/// What it reads once the agent has asked.
struct Read {
    requests: Held<Vec<RequestView>>,
    hosts: Held<LinkedHostsView>,
    _hears: [Subscription; 2],
}

#[derive(Deserialize)]
struct Asked {
    session: String,
}

impl LinkRequests {
    pub fn new(session: String, cx: &mut Context<LinkRequests>) -> LinkRequests {
        let hears = host::on(host_side::REQUEST, cx, |this: &mut LinkRequests, asked: Asked, cx| {
            if asked.session == this.session && this.read.is_none() {
                this.begin(cx);
            }
        });
        LinkRequests { session, read: None, busy: false, errors: HashMap::new(), _hears: hears }
    }

    fn begin(&mut self, cx: &mut Context<LinkRequests>) {
        let (requests, hosts) = (data::requests(&self.session, cx), data::view(cx));
        let hears = [query::watch(&requests, cx), query::watch(&hosts, cx)];
        self.read = Some(Read { requests, hosts, _hears: hears });
        cx.notify();
    }

    fn decline(&mut self, id: String, cx: &mut Context<LinkRequests>) {
        self.busy = true;
        cx.notify();
        let declined = decline(id.clone(), cx);
        cx.spawn(async move |this, cx| {
            let declined = declined.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match declined {
                    Ok(_) => this.errors.remove(&id),
                    Err(error) => this.errors.insert(id, error.into()),
                };
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for LinkRequests {
    fn render(&mut self, _: &mut Window, cx: &mut Context<LinkRequests>) -> impl IntoElement {
        let read = self.read.as_ref().and_then(|read| Some((read.requests.data(cx)?.clone(), read.hosts.data(cx)?.enabled)));
        let Some((requests, enabled)) = read.filter(|(requests, _)| !requests.is_empty()) else { return div().id("none") };
        let cards = requests.iter().enumerate().map(|(index, request)| {
            let (this, id, asked) = (cx.weak_entity(), request.id.clone(), request.clone());
            let error = self.errors.get(&request.id).cloned().unwrap_or_default();
            card(
                index,
                request,
                self.busy,
                &error,
                enabled,
                move |window, cx| forms::answer(asked.clone(), |_, _| {}, window, cx),
                move |_, cx| {
                    let _ = this.update(cx, |this, cx| this.decline(id.clone(), cx));
                },
                cx,
            )
        });
        let cards: Vec<_> = cards.collect();
        div()
            .id("link-requests")
            .role(Role::Region)
            .aria_label("Requests to link a computer")
            .mx_auto()
            .flex()
            .flex_col()
            .w_full()
            .max_w(px(768.))
            .gap(px(8.))
            .px(px(12.))
            .pb(px(8.))
            .children(cards)
    }
}
