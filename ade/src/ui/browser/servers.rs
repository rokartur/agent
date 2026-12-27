//! The servers listening in a session's worktree (`browser-servers.tsx`): the browser's start page lists them, and the
//! workspace's footer offers them while the browser tab is closed. ade/host/src/browser.rs finds them from the
//! worktree's processes, never over the network; a session on another computer has the ports this one forwards.

use std::time::Duration;

use ade_host::browser::{LocalServer, browser_servers};
use gpui_kit::prelude::*;
use gpui_kit::{App, Bounds, Context, KeyDownEvent, Pixels, Role, SharedString, Subscription, Task, Window, div, px};

use super::api::{self, Ports};
use super::views::Server;
use crate::i18n::tr;
use crate::look::{look, radius, text};
use crate::query::{self, Held};
use crate::ui::data;
use crate::ui::kit::context_menu;
use crate::ui::kit::menu::Item;
use crate::ui::nav::{Go, go};

const AGAIN: Duration = Duration::from_secs(5);

enum Source {
    Local(Held<Vec<LocalServer>>),
    Remote(String, Held<Ports>),
}

/// The servers of one session, looked for again every five seconds while somebody shows them.
pub struct Servers {
    pub session: String,
    source: Source,
    _changes: Subscription,
    _again: Option<Task<()>>,
}

impl Servers {
    pub fn new(session: String, window: &mut Window, cx: &mut Context<Servers>) -> Servers {
        let remote = data::session(&session, cx).and_then(|session| session.remote_host);
        let id = session.clone();
        if let Some(remote) = remote {
            let label = crate::host::label(window, cx);
            let held = query::query(format!("preview-ports/{session}"), move |app| api::list_ports(app, label.clone(), id.clone()), cx);
            let changes = query::watch(&held, cx);
            return Servers { session, source: Source::Remote(remote, held), _changes: changes, _again: None };
        }
        let key = format!("browser-servers/{session}");
        let held = query::query(
            key.clone(),
            move |app| {
                let id = id.clone();
                // Under the same key as the thread's details ask for them, so of the same type.
                async move { browser_servers(app.state(), id).await }
            },
            cx,
        );
        let changes = query::watch(&held, cx);
        let again = cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor().timer(AGAIN).await;
                cx.update(|cx| query::invalidate(&key, cx));
            }
        });
        Servers { session, source: Source::Local(held), _changes: changes, _again: Some(again) }
    }

    /// None until the first look ends.
    pub fn list(&self, cx: &App) -> Option<Vec<Server>> {
        match &self.source {
            Source::Local(held) => {
                held.data(cx).map(|list| list.iter().map(|server| Server { port: server.port, command: server.command.clone() }).collect()).or_else(|| held.error(cx).map(|_| Vec::new()))
            }
            Source::Remote(host, held) => {
                let ports = held.data(cx).map(|ports| ports.items.iter().map(|item| Server { port: item.local, command: format!("{host}:{}", item.port) }).collect());
                ports.or_else(|| held.error(cx).map(|_| Vec::new()))
            }
        }
    }
}

/// The worktree's servers in the workspace's footer, each opening in the browser tab. Nothing while there are none.
pub struct ServersStatus {
    servers: gpui_kit::Entity<Servers>,
    place: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    _changes: Subscription,
}

impl ServersStatus {
    pub fn new(session: String, window: &mut Window, cx: &mut Context<ServersStatus>) -> ServersStatus {
        let servers = cx.new(|cx| Servers::new(session, window, cx));
        let changes = cx.observe(&servers, |_, _, cx| cx.notify());
        ServersStatus { servers, place: Default::default(), _changes: changes }
    }
}

fn label(servers: &[Server]) -> Option<String> {
    let first = servers.first()?;
    Some(if servers.len() > 1 { format!(":{} +{}", first.port, servers.len() - 1) } else { format!(":{}", first.port) })
}

impl Render for ServersStatus {
    fn render(&mut self, _: &mut Window, cx: &mut Context<ServersStatus>) -> impl IntoElement {
        use gpui_kit::base::ElementExt as _;
        let servers = self.servers.read(cx).list(cx).unwrap_or_default();
        let Some(shown) = label(&servers) else { return div().into_any_element() };
        let look = look(cx);
        let (border, muted) = (look.border_subtle, look.surface_muted);
        let rows = move |items: crate::ui::kit::menu::Items, _: &mut Window, _: &mut App| {
            items.items(servers.iter().map(|server| {
                let url = format!("http://localhost:{}", server.port);
                Item::new(format!("Open localhost:{} ({})", server.port, server.command)).on_select(move |window, cx| go(Go::Browser { url: Some(url.clone()), remember: true }, window, cx))
            }))
        };
        let (measured, keyed, asked) = (self.place.clone(), self.place.clone(), rows.clone());
        let name: SharedString = tr("Local servers in this worktree", cx);
        let trigger = div()
            .id("servers")
            .role(Role::Button)
            .aria_label(name)
            .tab_index(0)
            .rounded(radius::SM)
            .px(px(4.))
            .hover(move |style| style.bg(muted))
            .on_prepaint(move |bounds, _, _| measured.set(bounds))
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if context_menu::asked_by(event) {
                    cx.stop_propagation();
                    context_menu::open_under(keyed.get(), asked.clone(), window, cx);
                }
            })
            .child(shown);
        text(div(), 400, 12., 16.)
            .id("worktree-status")
            .role(Role::ContentInfo)
            .aria_label(tr("Worktree status", cx))
            .flex()
            .flex_none()
            .justify_end()
            .h(px(20.))
            .border_t_1()
            .border_color(border)
            .px(px(12.))
            .child(context_menu::context_menu(trigger, rows))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_footer_names_the_first_server_and_counts_the_rest() {
        let server = |port| Server { port, command: "bun".into() };
        assert_eq!(label(&[]), None);
        assert_eq!(label(&[server(3000)]).unwrap(), ":3000");
        assert_eq!(label(&[server(3000), server(5173), server(8080)]).unwrap(), ":3000 +2");
    }
}
