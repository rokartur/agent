//! The address of a webhook task and the requests that reached it (`AddressDialog` and `DeliveriesDialog` of
//! `automations-tasks.tsx`).

use std::collections::HashSet;

use ade_host::automations as host_automations;
use ade_host::automations::model::{Delivery, Task, WebhookAddress};
use gpui_kit::base;
use gpui_kit::component::scroll::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, Role, SharedString, Subscription, Window, div, relative};

use super::model::{curl_example, delivery_badge, format_when, relative_time};
use super::parts::{KEY, code_line, empty_note, now};
use crate::host;
use crate::look::page::{px, text};
use crate::look::{look, radius};
use crate::query::{self, Held};
use crate::ui::kit::badge::Badge;
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::tooltip::tip;
use crate::ui::kit::{focus_ring, focus_visible};
use crate::ui::projects::raw::{alert, footer, heading, mono, note, small, small_button};

fn show<V: Render>(title: String, about: &'static str, width: f32, view: gpui_kit::Entity<V>, window: &mut Window, cx: &mut App) -> Handle {
    let title: SharedString = title.into();
    let name = title.clone();
    Dialog::new(move |handle, _, _| {
        let closes = handle.clone();
        let done = Button::new("done").variant(Variant::Secondary).label("Done").on_click(move |_, window, cx| closes.close(window, cx));
        let content = div().flex().flex_col().gap(px(12.)).child(view.clone()).child(footer().child(done));
        div().child(Header::new(handle).title(title.clone()).description(about)).child(body().child(content))
    })
    .name(name)
    .w(px(width))
    .max_w(relative(0.96))
    .open(window, cx)
}

/// Shows the address of a webhook task, and replaces it when asked.
pub fn address(task: &Task, window: &mut Window, cx: &mut App) {
    let id = task.id.clone();
    let key = format!("{KEY}/address/{id}");
    // An address is not kept: it may have been replaced since.
    query::invalidate(&key, cx);
    let view = cx.new(|cx| {
        let of = id.clone();
        let held = query::query(key, move |app| host_automations::automation_webhook_address(app, of.clone()), cx);
        Address { task: id, _watching: query::watch(&held, cx), held, confirming: false, failure: None }
    });
    show(format!("Address of {}", task.title), "Whoever can send a request to it can start the task. It works on this computer only.", 640., view, window, cx);
}

struct Address {
    task: String,
    held: Held<WebhookAddress>,
    confirming: bool,
    failure: Option<SharedString>,
    _watching: Subscription,
}

impl Address {
    fn replace(&mut self, cx: &mut Context<Address>) {
        self.failure = None;
        cx.notify();
        let id = self.task.clone();
        let replacing = host::call(move |app| host_automations::automation_webhook_rotate(app, id), cx);
        cx.spawn(async move |this, cx| {
            let replaced = replacing.await;
            let _ = this.update(cx, |address, cx| {
                match replaced {
                    Ok(new) => {
                        query::set(&format!("{KEY}/address/{}", address.task), new, cx);
                        address.confirming = false;
                    }
                    Err(error) => address.failure = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn face(&self, address: &WebhookAddress, cx: &mut Context<Address>) -> Div {
        let place = match &address.url {
            Some(url) => code_line("copy-address", url.clone(), cx).into_any_element(),
            None => super::super::projects::raw::sentence(
                "Webhooks are off, so nothing listens. Turn on \"Receive webhooks on this computer\" to get the full address; its path is ",
                &address.path,
                ".",
                cx,
            )
            .into_any_element(),
        };
        let rule = if address.has_secret {
            "A request must be a POST signed with the task's secret; one without a valid signature is refused."
        } else {
            "A request must be a POST. No signature is checked: the address alone starts the task."
        };
        let curl = curl_example(address).filter(|_| !address.has_secret).map(|curl| code_line("copy-curl", curl, cx));
        let replace = if self.confirming {
            let keep = small_button("keep", "Keep it", Variant::Ghost).on_click(cx.listener(|address, _, _, cx| {
                address.confirming = false;
                cx.notify();
            }));
            let replace = small_button("replace", "Replace the address", Variant::Danger).on_click(cx.listener(|address, _, _, cx| address.replace(cx)));
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .child(small(div()).flex_1().min_w_0().child("The old address stops working at once. Senders need the new one."))
                .child(keep)
                .child(replace)
        } else {
            let ask = small_button("ask-replace", "Replace the address…", Variant::Ghost).on_click(cx.listener(|address, _, _, cx| {
                address.confirming = true;
                cx.notify();
            }));
            div().flex().child(ask)
        };
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(small(div()).child(place))
            .child(note(format!("{rule} A request from a web page is refused."), cx))
            .children(curl)
            .children(self.failure.clone().map(|failure| alert("not-replaced", failure, cx)))
            .child(replace)
    }
}

impl Render for Address {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Address>) -> impl IntoElement {
        let error = self.held.error(cx).cloned().map(|error| small(div()).id("unread").role(Role::Alert).child(error));
        let address = self.held.data(cx).cloned();
        div().children(error).children(address.map(|address| self.face(&address, cx)))
    }
}

/// Shows the last requests that reached a webhook task.
pub fn deliveries(task: &Task, window: &mut Window, cx: &mut App) {
    let id = task.id.clone();
    let view = cx.new(|cx| {
        let of = id.clone();
        let held = query::query(format!("{KEY}/deliveries/{id}"), move |app| host_automations::automation_deliveries(app, of.clone()), cx);
        Deliveries { _watching: query::watch(&held, cx), held, open: HashSet::new() }
    });
    show(format!("Deliveries to {}", task.title), "The last 50 requests and what became of each. Credentials in headers and the query are left out.", 704., view, window, cx);
}

struct Deliveries {
    held: Held<Vec<Delivery>>,
    open: HashSet<String>,
    _watching: Subscription,
}

impl Deliveries {
    fn line(&self, at: usize, delivery: &Delivery, window: &mut Window, cx: &mut Context<Deliveries>) -> AnyElement {
        let secondary = look(cx).text_secondary;
        let (label, tone) = delivery_badge(delivery.outcome);
        let focus = window.use_keyed_state(("delivery-focus", at), cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::MD, 0., 1., cx));
        let detail = if delivery.detail.is_empty() { delivery.method.clone() } else { delivery.detail.clone() };
        let when = div().id(("when", at)).child(text(div(), 400, 12., 18.).flex_none().text_color(secondary).child(relative_time(delivery.at, now())));
        let is_open = self.open.contains(&delivery.id);
        let id = delivery.id.clone();
        let summary = text(base::Button::new(("delivery", at)), 400, 13., 20.)
            .data("tag", "summary")
            .track_focus(&focus)
            .accessibility_label(format!("{label}, {detail}"))
            .relative()
            .flex()
            .w_full()
            .items_center()
            .gap(px(10.))
            .px(px(12.))
            .py(px(8.))
            .on_click(cx.listener(move |deliveries, _, _, cx| {
                if !deliveries.open.remove(&id) {
                    deliveries.open.insert(id.clone());
                }
                cx.notify();
            }))
            .child(Badge::new(("outcome", at), label).tone(tone).small())
            .child(div().flex_1().min_w_0().truncate().child(detail))
            .child(tip(when, format_when(delivery.at).into()))
            .children(ring);
        let title = |title: &'static str| heading(4, title, text(div(), 600, 11., 16.).mt(px(6.)).text_color(secondary));
        let content = is_open.then(|| {
            let mut content = div().flex().flex_col().gap(px(4.)).px(px(12.)).pb(px(12.));
            if !delivery.query.is_empty() {
                content = content.child(title("Query")).child(code_block(("query", at), &delivery.query, cx));
            }
            if !delivery.headers.is_empty() {
                content = content.child(title("Headers")).child(code_block(("headers", at), &delivery.headers.join("\n"), cx));
            }
            let body = if delivery.body.is_empty() { "Empty" } else { &delivery.body };
            content = content.child(title(if delivery.truncated { "Body, first part" } else { "Body" })).child(code_block(("body", at), body, cx));
            if let Some(prompt) = delivery.prompt.as_ref().filter(|prompt| !prompt.is_empty()) {
                content = content.child(title("Prompt it became")).child(code_block(("prompt", at), prompt, cx));
            }
            content
        });
        div().id(("request", at)).role(Role::ListItem).when(at > 0, |line| line.border_t_1().border_color(look(cx).border)).child(summary).children(content).into_any_element()
    }
}

/// `.automations-pre`: what was received or written, wrapped, in a box that scrolls.
pub fn code_block(id: impl Into<gpui_kit::ElementId>, content: &str, cx: &App) -> ScrollArea {
    let content = mono(text(div(), 400, 12., 16.), cx).px(px(10.)).py(px(8.)).whitespace_normal().text_color(look(cx).foreground).child(content.to_string());
    ScrollArea::plain(id, ScrollbarAxis::Vertical).max_h(gpui_kit::px(224.)).rounded(radius::LG).bg(look(cx).surface_muted).child(content)
}

impl Render for Deliveries {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Deliveries>) -> impl IntoElement {
        let error = self.held.error(cx).cloned().map(|error| small(div()).id("unread").role(Role::Alert).child(error));
        let border = look(cx).border;
        let list = self.held.data(cx).cloned().map(|deliveries| {
            if deliveries.is_empty() {
                return empty_note("No request has arrived yet.", cx);
            }
            let lines: Vec<AnyElement> = deliveries.iter().enumerate().map(|(at, delivery)| self.line(at, delivery, window, cx)).collect();
            let list = div().id("requests").role(Role::List).aria_label("Deliveries").children(lines);
            ScrollArea::plain("deliveries", ScrollbarAxis::Vertical).max_h(window.viewport_size().height * 0.6).border_1().border_color(border).rounded(px(10.)).child(list).into_any_element()
        });
        div().children(error).children(list)
    }
}
