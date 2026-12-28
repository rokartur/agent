//! The agent's request for a secret (`secret-request-card.tsx`). Nothing typed here outlives the card: no draft keeps
//! it, and a value that was sent leaves its field at once.

use std::collections::HashMap;

use gpui_kit::component::input::{self, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, FocusHandle, Focusable, Global, MouseButton, Role, SharedString, Subscription, WeakEntity, Window, div, px};
use serde_json::{Map, Value, json};

use super::pill::Pill;
use super::question::{SecretField, SecretRequest, decline};
use super::question_form::Send;
use crate::host;
use crate::i18n::{tr, tr_with};
use crate::look::{look, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::selectable::{selectable, words};
use crate::ui::kit::toast_stack::{self, Toast};
use crate::ui::kit::{focus_ring, focus_visible};

const PRIVACY: &str = "The value goes to a private file on this computer for about 24 hours. The agent's commands can read the file. It is never saved in the conversation.";

struct Line {
    field: SecretField,
    state: Entity<InputState>,
    revealed: bool,
    eye: FocusHandle,
    _heard: Subscription,
}

pub struct SecretCard {
    session: String,
    reason: SharedString,
    request: SecretRequest,
    send: Send,
    lines: Vec<Line>,
    /// The value is given as a 1Password reference.
    reference: bool,
    busy: bool,
    error: SharedString,
}

/// The open cards by their session: where a pasted key goes.
#[derive(Default)]
struct Cards(HashMap<String, WeakEntity<SecretCard>>);

impl Global for Cards {}

/// Puts a pasted key into the first empty hidden field of the session's open card; false when there is none.
pub fn fill(session: &str, value: &str, window: &mut Window, cx: &mut App) -> bool {
    let card = cx.try_global::<Cards>().and_then(|cards| cards.0.get(session)).and_then(WeakEntity::upgrade);
    card.is_some_and(|card| card.update(cx, |card, cx| card.fill(value, window, cx)))
}

impl Focusable for SecretCard {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.lines[0].state.focus_handle(cx)
    }
}

impl SecretCard {
    pub fn new(session: &str, reason: &str, request: SecretRequest, send: Send, window: &mut Window, cx: &mut Context<SecretCard>) -> SecretCard {
        let this = cx.entity().downgrade();
        cx.default_global::<Cards>().0.insert(session.into(), this);
        let lines = lines(&request, false, window, cx);
        SecretCard { session: session.into(), reason: reason.to_string().into(), request, send, lines, reference: false, busy: false, error: SharedString::default() }
    }

    fn fill(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.reference || self.busy {
            return false;
        }
        let Some(line) = self.lines.iter().find(|line| line.field.secret && line.state.read(cx).value().is_empty()) else { return false };
        let state = line.state.clone();
        state.update(cx, |state, cx| state.set_value(value.to_string(), window, cx));
        state.focus_handle(cx).focus(window, cx);
        self.error = SharedString::default();
        cx.notify();
        true
    }

    fn ready(&self, cx: &App) -> bool {
        let filled = |line: &Line| !line.state.read(cx).value().is_empty();
        self.lines.iter().all(|line| line.field.optional || filled(line)) && self.lines.iter().any(filled)
    }

    fn turn(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reference = !self.reference;
        self.lines = lines(&self.request, self.reference, window, cx);
        self.error = SharedString::default();
        cx.notify();
    }

    fn send(&mut self, accept: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || (accept && !self.ready(cx)) {
            return;
        }
        let typed: Vec<(Entity<InputState>, String, String)> = self.lines.iter().map(|line| (line.state.clone(), line.field.name.clone(), line.state.read(cx).value().to_string())).collect();
        (self.busy, self.error) = (true, SharedString::default());
        for (state, ..) in &typed {
            state.update(cx, |state, cx| state.set_value("", window, cx));
        }
        let answer = if accept {
            let content: Map<String, Value> = typed.iter().filter(|(.., value)| !value.is_empty()).map(|(_, name, value)| (name.clone(), value.clone().into())).collect();
            json!({ "action": "accept", "content": content })
        } else {
            decline()
        };
        let sent = (self.send)(answer, cx);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let Err(reason) = sent.await else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                for (state, _, value) in &typed {
                    state.update(cx, |state, cx| state.set_value(value.clone(), window, cx));
                }
                let leaks = typed.iter().any(|(.., value)| !value.is_empty() && reason.contains(value.as_str()));
                this.error = if leaks { tr("The value was not saved.", cx) } else { reason.into() };
                this.busy = false;
                cx.notify();
            });
        })
        .detach();
    }

    fn line(&self, at: usize, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let line = &self.lines[at];
        let focused = line.state.focus_handle(cx).is_focused(window);
        let ring = focused.then(|| focus_ring(radius::MD, 1., 0., cx));
        let eye_ring = focus_visible(&line.eye, window).then(|| focus_ring(radius::SM, 0., 1., cx));
        let name = if line.field.optional { tr_with("{label} (optional)", &[("label", &line.field.label)], cx) } else { line.field.label.clone().into() };
        let look = look(cx);
        let (secondary, foreground) = (look.text_secondary, look.foreground);
        let label = (!self.request.single).then(|| text(div(), 500, 12., 16.).text_color(secondary).child(name.clone()));
        let eye = line.field.secret.then(|| {
            div()
                .id("eye")
                .relative()
                .flex()
                .flex_none()
                .p(px(4.))
                .rounded(radius::SM)
                .text_color(secondary)
                .hover(move |style| style.text_color(foreground))
                .role(Role::Button)
                .aria_label(tr_with("Show {label}", &[("label", &line.field.label)], cx))
                .aria_toggled(if line.revealed { gpui_kit::Toggled::True } else { gpui_kit::Toggled::False })
                .track_focus(&line.eye.clone().tab_stop(!self.busy))
                // The caret stays in the field.
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                })
                .when(!self.busy, |eye| {
                    eye.cursor_pointer().on_click(cx.listener(move |this, _, window, cx| {
                        let line = &mut this.lines[at];
                        line.revealed = !line.revealed;
                        let masked = !line.revealed;
                        line.state.update(cx, |state, cx| state.set_masked(masked, window, cx));
                        cx.notify();
                    }))
                })
                .child(icon(if line.revealed { "eye-off" } else { "eye" }, 16.))
                .children(eye_ring)
        });
        let mut field = input::Input::new(&line.state).appearance(false).bordered(false).focus_bordered(false).disabled(self.busy).aria_label(name);
        field.style().refine(&text(gpui_kit::StyleRefinement::default(), 400, 14., 20.).h_auto().px(px(10.)).py(px(6.)).font(look.mono.clone()));
        // The end to end tests read it here: a hidden field tells nobody what it holds.
        let value = if window.is_inspected() { line.state.read(cx).value() } else { SharedString::default() };
        div().id(("field", at)).flex().flex_col().min_w_0().gap(px(4.)).children(label).child(
            div()
                .data("field", "")
                .data("value", value)
                .relative()
                .flex()
                .items_center()
                .gap(px(4.))
                .rounded(radius::MD)
                .border_1()
                .border_color(look.border)
                .bg(look.background)
                .pr(px(4.))
                .child(div().flex_1().min_w_0().child(field))
                .children(eye)
                .children(ring),
        )
    }
}

fn lines(request: &SecretRequest, reference: bool, window: &mut Window, cx: &mut Context<SecretCard>) -> Vec<Line> {
    let own = SecretField { name: "reference".into(), label: request.label.clone(), placeholder: "op://vault/item/field".into(), secret: false, optional: false };
    let fields = if reference { vec![own] } else { request.fields.clone() };
    let made = fields.into_iter().map(|field| {
        let state = cx.new(|cx| InputState::new(window, cx).placeholder(field.placeholder.clone()).masked(field.secret));
        let heard = cx.subscribe_in(&state, window, |this: &mut SecretCard, _, event, window, cx| match event {
            // The card empties its fields as it sends them, and an error is about the values that were in them.
            InputEvent::Change if !this.busy => {
                this.error = SharedString::default();
                cx.notify();
            }
            InputEvent::PressEnter { .. } => this.send(true, window, cx),
            InputEvent::Focus | InputEvent::Blur => cx.notify(),
            _ => {}
        });
        Line { field, state, revealed: false, eye: cx.focus_handle(), _heard: heard }
    });
    made.collect()
}

/// The host of an address, as a link names it.
fn host_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    authority.rsplit_once('@').map_or(authority, |(_, host)| host)
}

impl Render for SecretCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let fields: Vec<_> = (0..self.lines.len()).map(|at| self.line(at, window, cx).into_any_element()).collect();
        let ready = self.ready(cx);
        let look = look(cx);
        let (secondary, accent, danger) = (look.text_secondary, look.accent, look.danger);
        let link = (!self.request.url.is_empty()).then(|| {
            let (session, url) = (self.session.clone(), self.request.url.clone());
            let link = div().id("link").self_start().role(Role::Link).text_color(accent).underline().cursor_pointer().child(tr_with("Open {host}", &[("host", &host_of(&url))], cx)).on_click(
                move |_, window, cx| {
                    let (session, url) = (session.clone(), url.clone());
                    let opened = host::call(move |app| async move { ade_host::thread::open_link(app.state(), session, url).await }, cx);
                    window
                        .spawn(cx, async move |cx| {
                            if opened.await.is_err() {
                                let _ = cx.update(|window, cx| toast_stack::show(Toast::warning(tr("Could not open this link.", cx)), window, cx));
                            }
                        })
                        .detach();
                },
            );
            crate::ui::kit::tooltip::tip(link, self.request.url.clone().into())
        });
        let error = (!self.error.is_empty()).then(|| text(div(), 400, 12., 16.).id("error").role(Role::Alert).text_color(danger).child(self.error.clone()));
        let other = self.request.references.then(|| {
            let label = if self.reference { "Enter the value" } else { "Use 1Password" };
            Button::new("reference").size_of(Size::Sm).variant(Variant::Ghost).mr_auto().disabled(self.busy).label(tr(label, cx)).on_click(cx.listener(|this, _, window, cx| this.turn(window, cx)))
        });
        let actions = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_end()
            .gap(px(6.))
            .children(other)
            .child(
                Button::new("decline").size_of(Size::Sm).variant(Variant::Ghost).disabled(self.busy).label(tr("Decline", cx)).on_click(cx.listener(|this, _, window, cx| this.send(false, window, cx))),
            )
            .child(
                Button::new("save")
                    .size_of(Size::Sm)
                    .disabled(self.busy || !ready)
                    .label(tr(if self.busy { "Saving…" } else { "Save securely" }, cx))
                    .on_click(cx.listener(|this, _, window, cx| this.send(true, window, cx))),
            );
        let body = crate::look::page::text(div(), 400, 13., 20.)
            .flex()
            .flex_col()
            .min_w_0()
            .gap(px(8.))
            .px(px(4.))
            .child(div().font_weight(gpui_kit::FontWeight::MEDIUM).child(SharedString::from(self.request.label.clone())))
            .child(div().text_color(secondary).child(selectable("reason", words(self.reason.clone(), ""))))
            .children(link)
            .children(fields)
            .child(text(div(), 400, 12., 16.).text_color(secondary).child(tr(PRIVACY, cx)))
            .children(error)
            .child(actions);
        div()
            .id("secret-request")
            .role(Role::Form)
            .aria_label(SharedString::from(self.request.label.clone()))
            .flex()
            .flex_col()
            .flex_none()
            .max_w_full()
            .mx_auto()
            .child(Pill::new("secret", tr("Waiting for a secret", cx)).icon("eye-off").wide().open(true).child(body))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_link_names_only_its_host() {
        assert_eq!(super::host_of("https://example.com/keys?x=1"), "example.com");
        assert_eq!(super::host_of("https://me@example.com:8443"), "example.com:8443");
    }
}
