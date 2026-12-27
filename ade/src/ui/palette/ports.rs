//! Web servers on the computer of a remote session, brought here through SSH (`preview-ports.tsx`).

use ade_host::browser::preview::browser_forward;
use gpui_kit::component::input::InputEvent;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, Role, Subscription, Window, div, px};
use serde::Deserialize;

use crate::query::{self, Held};
use crate::ui::environments::parts::{problem, sm, small, status, wide};
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::input::{Input, InputState};
use crate::ui::nav::{Go, go};
use crate::host;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub struct Port {
    /// There, and here.
    pub port: u16,
    pub local: u16,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Ports {
    /// Why none can be forwarded.
    pub reason: Option<String>,
    pub items: Vec<Port>,
}

fn key(session: &str) -> String {
    format!("palette-ports/{session}")
}

/// The ports this window forwards for the session.
pub fn ports(session: &str, window: &Window, cx: &mut App) -> Held<Ports> {
    let (id, caller) = (session.to_string(), host::caller(window, cx));
    let ask = move |app: ade_host::shell::AppHandle| {
        let ports = browser_forward(caller.clone(), app.state(), app.state(), app.state(), id.clone(), "list".into(), None)?;
        serde_json::from_value(ports).map_err(|error| error.to_string())
    };
    query::blocking(key(session), ask, cx)
}

pub fn address(port: Port) -> String {
    format!("http://127.0.0.1:{}", port.local)
}

/// A port of 1 to 65535, as the field takes it.
fn port_of(typed: &str) -> Option<u16> {
    typed.trim().parse().ok().filter(|port| *port > 0)
}

struct Forwarded {
    session: String,
    ports: Held<Ports>,
    /// The page a link asked for: its port is in the field, and its path opens on the port here.
    asked: Option<(u16, url::Url)>,
    field: Entity<InputState>,
    busy: bool,
    problem: String,
    handle: Option<Handle>,
    _changes: Vec<Subscription>,
}

/// Asks which port of `host`, the computer of `session`, to open here. `asked` is a link to a server there, with the port
/// it names.
pub fn forwarded_ports(session: String, host: &str, asked: Option<(u16, url::Url)>, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let ports = ports(&session, window, cx);
        if !ports.read(cx).loading {
            ports.update(cx, |ports, cx| ports.refetch(cx));
        }
        let field = cx.new(|cx| InputState::new(window, cx).default_value(asked.as_ref().map(|(port, _)| port.to_string()).unwrap_or_default()));
        let typed = cx.subscribe_in(&field, window, |this: &mut Forwarded, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => this.start(window, cx),
            _ => cx.notify(),
        });
        let _changes = vec![query::watch(&ports, cx), typed];
        Forwarded { session, ports, asked, field, busy: false, problem: String::new(), handle: None, _changes }
    });
    let about = format!("Preview a web server running on {host}. The local port is accessible to other apps on this computer until you stop it or close this window.");
    let (content, asks) = (view.clone(), view.clone());
    let dialog = Dialog::new(move |dialog, _, _| div().child(Header::new(dialog).title("Forwarded ports").description(about.clone())).child(body().child(content.clone())));
    let handle = wide(dialog, 30., window).name("Forwarded ports").on_ask(move |_, _, cx| !asks.read(cx).busy).open(window, cx);
    view.update(cx, |view, _| view.handle = Some(handle));
}

impl Forwarded {
    fn show(&mut self, port: Port, window: &mut Window, cx: &mut Context<Self>) {
        let mut url = address(port);
        if let Some((_, asked)) = self.asked.clone().filter(|(asked, _)| *asked == port.port) {
            let mut here = asked;
            if here.set_host(Some("127.0.0.1")).is_ok() && here.set_port(Some(port.local)).is_ok() {
                url = here.into();
            }
        }
        if let Some(handle) = self.handle.clone() {
            window.defer(cx, move |window, cx| handle.close(window, cx));
        }
        go(Go::Browser { url: Some(url), remember: false }, window, cx);
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(port) = port_of(&self.field.read(cx).value()) {
            self.change("start", port, window, cx);
        }
    }

    fn change(&mut self, action: &'static str, port: u16, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.busy, true) {
            return;
        }
        self.problem.clear();
        cx.notify();
        let (id, caller) = (self.session.clone(), host::caller(window, cx));
        let done = host::blocking(
            move |app| {
                let ports = browser_forward(caller, app.state(), app.state(), app.state(), id, action.into(), Some(port))?;
                serde_json::from_value::<Ports>(ports).map_err(|error| error.to_string())
            },
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let done = done.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                cx.notify();
                match done {
                    Ok(ports) => {
                        let started = ports.items.iter().find(|item| item.port == port).copied().filter(|_| action == "start");
                        query::set(&key(&this.session), ports, cx);
                        if let Some(port) = started {
                            this.show(port, window, cx);
                        }
                    }
                    Err(error) => this.problem = error,
                }
            });
        })
        .detach();
    }
}

impl Render for Forwarded {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.ports.read(cx);
        let page = div().children((!self.problem.is_empty()).then(|| problem("failed", self.problem.clone(), cx)));
        if state.error.is_some() {
            return page.child(sm().id("unable").role(Role::Alert).child("This device cannot forward ports."));
        }
        let Some(ports) = state.data.clone() else { return page.child(status("reading", sm().child("Checking the SSH route…"))) };
        if let Some(reason) = &ports.reason {
            return page.child(status("reason", sm().child(reason.clone())));
        }
        let busy = self.busy;
        let valid = port_of(&self.field.read(cx).value()).is_some();
        let form = div()
            .flex()
            .items_end()
            .gap(px(8.))
            .child(sm().flex_1().child(Input::new(&self.field, "Remote port").labelled().disabled(busy)))
            .child(Button::new("forward").label("Forward and open").disabled(busy || !valid).on_click(cx.listener(|this, _, window, cx| this.start(window, cx))));
        let rows = ports.items.iter().map(|item| {
            let item = *item;
            div()
                .id(("port", usize::from(item.port)))
                .mt(px(12.))
                .flex()
                .items_center()
                .gap(px(8.))
                .child(sm().flex_1().child(format!(":{} → 127.0.0.1:{}", item.port, item.local)))
                .child(small("open", Variant::Primary, "Open").disabled(busy).on_click(cx.listener(move |this, _, window, cx| this.show(item, window, cx))))
                .child(small("stop", Variant::Secondary, "Stop").disabled(busy).on_click(cx.listener(move |this, _, window, cx| this.change("stop", item.port, window, cx))))
        });
        div().child(form).children(rows.collect::<Vec<_>>()).child(page)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_port_is_a_whole_number_from_1_to_65535() {
        assert_eq!(["1", " 8080 ", "65535"].map(port_of), [Some(1), Some(8080), Some(65535)]);
        assert_eq!(["", "0", "65536", "-1", "80.5", "web"].map(port_of), [None; 6]);
    }
}
