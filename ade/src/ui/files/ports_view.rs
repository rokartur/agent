//! The dialog that forwards a port of the session's computer to this one (`preview-ports.tsx`).

use std::rc::Rc;

use ade_host::browser::preview::browser_forward;
use gpui_kit::component::input as kit;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, Role, SharedString, Subscription, Task, Window, div, px, relative};
use serde::Deserialize;

use super::ports::{local, loopback};
use crate::host;
use crate::i18n::{tr, tr_with};
use crate::look::text;
use crate::query::{self, Held};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::input::{Input, InputState};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub struct Port {
    pub port: u16,
    pub local: u16,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Ports {
    /// Why none can be forwarded.
    pub reason: Option<String>,
    pub items: Vec<Port>,
}

fn key(session: &str) -> String {
    format!("preview-ports/{session}")
}

fn ask(session: &str, action: &'static str, port: Option<u16>, window: &Window, cx: &mut App) -> Task<Result<Ports, String>> {
    let (caller, id) = (host::caller(window, cx), session.to_string());
    let asked = host::blocking(move |app| browser_forward(caller, app.state(), app.state(), app.state(), id, action.into(), port), cx);
    cx.background_spawn(async move { serde_json::from_value(asked.await?).map_err(|error| error.to_string()) })
}

/// The ports this window forwards for `session`: whether it can is known by its `reason`.
pub fn forwarded(session: &str, window: &Window, cx: &mut App) -> Held<Ports> {
    let (caller, id) = (host::caller(window, cx), session.to_string());
    query::blocking(
        key(session),
        move |app| serde_json::from_value(browser_forward(caller.clone(), app.state(), app.state(), app.state(), id.clone(), "list".into(), None)?).map_err(|error| error.to_string()),
        cx,
    )
}

fn port_of(text: &str) -> Option<u16> {
    text.trim().parse().ok().filter(|port| *port > 0)
}

type Open = Rc<dyn Fn(String, &mut Window, &mut App)>;

struct Forwarded {
    session: String,
    /// The link that was pressed, whose path the page on this computer keeps.
    url: Option<String>,
    ports: Held<Ports>,
    field: Entity<InputState>,
    busy: bool,
    problem: Option<SharedString>,
    open: Open,
    dialog: Option<Handle>,
    _changing: Task<()>,
    _hears: [Subscription; 2],
}

impl Forwarded {
    fn show(&self, item: Port, window: &mut Window, cx: &mut App) {
        let (open, url, dialog) = (self.open.clone(), local(self.url.as_deref(), item.port, item.local), self.dialog.clone());
        window.defer(cx, move |window, cx| {
            if let Some(dialog) = dialog {
                dialog.close(window, cx);
            }
            open(url, window, cx);
        });
    }

    fn change(&mut self, action: &'static str, port: u16, window: &mut Window, cx: &mut Context<Forwarded>) {
        if self.busy {
            return;
        }
        (self.busy, self.problem) = (true, None);
        cx.notify();
        let changing = ask(&self.session, action, Some(port), window, cx);
        self._changing = cx.spawn_in(window, async move |this, cx| {
            let changed = changing.await;
            let _ = this.update_in(cx, |view, window, cx| {
                view.busy = false;
                match changed {
                    Ok(ports) => {
                        let item = ports.items.iter().find(|item| item.port == port).copied();
                        query::set(&key(&view.session), ports, cx);
                        query::invalidate(&format!("browser-servers/{}", view.session), cx);
                        if let Some(item) = item.filter(|_| action == "start") {
                            view.show(item, window, cx);
                        }
                    }
                    Err(error) => view.problem = Some(error.into()),
                }
                cx.notify();
            });
        });
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Forwarded>) {
        if let Some(port) = port_of(&self.field.read(cx).value()) {
            self.change("start", port, window, cx);
        }
    }

    fn row(&self, item: Port, cx: &mut Context<Forwarded>) -> AnyElement {
        let open = Button::new("open").size_of(Size::Sm).label(tr("Open", cx)).disabled(self.busy).on_click(cx.listener(move |view, _, window, cx| view.show(item, window, cx)));
        let stop = Button::new("stop")
            .size_of(Size::Sm)
            .variant(Variant::Secondary)
            .label(tr("Stop", cx))
            .disabled(self.busy)
            .on_click(cx.listener(move |view, _, window, cx| view.change("stop", item.port, window, cx)));
        div()
            .id(("port", usize::from(item.port)))
            .mt(px(12.))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(text(div(), 400, 14., 20.).flex_1().child(format!(":{} → 127.0.0.1:{}", item.port, item.local)))
            .child(open)
            .child(stop)
            .into_any_element()
    }
}

impl Render for Forwarded {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Forwarded>) -> impl IntoElement {
        let line = |id: &'static str, role: Role, line: SharedString| div().id(id).role(role).aria_label(line.clone()).child(line);
        let ports = self.ports.data(cx).cloned();
        let state = match (&ports, self.ports.error(cx)) {
            (_, Some(_)) => Some((Role::Alert, tr("This device cannot forward ports.", cx))),
            (None, None) => Some((Role::Status, tr("Checking the SSH route…", cx))),
            (Some(ports), None) => ports.reason.clone().map(|reason| (Role::Status, reason.into())),
        };
        if let Some((role, state)) = state {
            return body().child(line("state", role, state)).children(self.problem.clone().map(|problem| line("problem", Role::Alert, problem)));
        }
        let valid = port_of(&self.field.read(cx).value()).is_some();
        let forward = Button::new("forward").label(tr("Forward and open", cx)).disabled(self.busy || !valid).on_click(cx.listener(|view, _, window, cx| view.start(window, cx)));
        let form = div()
            .flex()
            .items_end()
            .gap(px(8.))
            .child(text(div(), 400, 14., 20.).flex_1().child(Input::new(&self.field, tr("Remote port", cx)).number(1. ..=65535., 1.).labelled().disabled(self.busy)))
            .child(forward);
        let rows: Vec<_> = ports.iter().flat_map(|ports| ports.items.clone()).map(|item| self.row(item, cx)).collect();
        body().child(form).children(rows).children(self.problem.clone().map(|problem| line("problem", Role::Alert, problem)))
    }
}

/// Asks which port of `host`, the computer of `session`, to forward, and shows its page with `open`. `url` is the link that
/// led here.
pub fn forward_ports(session: String, host: &str, url: Option<String>, open: impl Fn(String, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    let ports = forwarded(&session, window, cx);
    if ports.data(cx).is_some() || ports.error(cx).is_some() {
        ports.update(cx, |ports, cx| ports.refetch(cx));
    }
    let asked = url.as_deref().and_then(loopback).map(|(port, _)| port.to_string()).unwrap_or_default();
    let view = cx.new(|cx| {
        let field = cx.new(|cx| InputState::new(window, cx).default_value(asked));
        let typed = cx.subscribe_in(&field, window, |view: &mut Forwarded, _, event: &kit::InputEvent, window, cx| match event {
            kit::InputEvent::Change => cx.notify(),
            kit::InputEvent::PressEnter { .. } => view.start(window, cx),
            _ => {}
        });
        let changed = query::watch(&ports, cx);
        Forwarded { session, url, ports, field, busy: false, problem: None, open: Rc::new(open), dialog: None, _changing: Task::ready(()), _hears: [typed, changed] }
    });
    let title = tr("Forwarded ports", cx);
    let about = tr_with("Preview a web server running on {host}. The local port is accessible to other apps on this computer until you stop it or close this window.", &[("host", &host)], cx);
    let (shown, asked, name) = (view.clone(), view.clone(), title.clone());
    let dialog = Dialog::new(move |dialog, _, _| div().child(Header::new(dialog).title(title.clone()).description(about.clone())).child(shown.clone()))
        .name(name)
        .on_ask(move |_, _, cx| !asked.read(cx).busy)
        .w(px(480.))
        .max_w(relative(0.94))
        .open(window, cx);
    view.update(cx, |view, _| view.dialog = Some(dialog));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_port_is_a_number_a_server_can_have() {
        assert_eq!(["8080", " 1 ", "0", "65536", "", "80.5", "x"].map(port_of), [Some(8080), Some(1), None, None, None, None, None]);
        let ports: Ports = serde_json::from_value(serde_json::json!({ "items": [{ "port": 3000, "local": 5000 }], "reason": null })).unwrap();
        assert_eq!(ports, Ports { reason: None, items: vec![Port { port: 3000, local: 5000 }] });
    }
}
