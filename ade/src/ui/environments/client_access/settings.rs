//! Settings → Client access (`client-access-settings.tsx`): the owner turns it on, lets networks in, declares the
//! addresses devices use, pairs a device and revokes one. A change that ends live connections is asked about first.

use std::future::Future;
use std::rc::Rc;
use std::time::Duration;

use ade_host::client_access::{self as host_side, ClientAccessView, ClientView, NetworkAddressView, PairingView};
use ade_host::shell::AppHandle;
use gpui_kit::component::input::InputEvent;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Div, ElementId, Entity, Role, ScrollHandle, SharedString, Stateful, Subscription, Task, Window, div, px};

use super::model::{client_name, client_status, network_note, network_off_note, parse_port, port_note, remove_address_note, since, ssh_forward, suggested_networks, switch_note, until};
use super::pairing::{self, scope_badges};
use crate::clipboard;
use crate::host;
use crate::look::{look, mono_family, text};
use crate::query::{self, Held};
use crate::ui::environments::confirm::{Choices, Offered, Question, choose, confirm};
use crate::ui::environments::parts::{about, details, mixed, panel_text, problem, rows, sm, small, status, truncated, words};
use crate::ui::kit::alert::{self, Alert};
use crate::ui::kit::badge::{Badge, Tone};
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::input::{Input, InputState};
use crate::ui::kit::switch::Switch;
use crate::ui::kit::tooltip::tip;
use crate::ui::terminal::paired::PairedTerminals;

const VIEW: &str = "client-access";

/// What devices may reach here, read again as the host says it changed.
pub fn view(cx: &mut App) -> Held<ClientAccessView> {
    query::refresh_on(host_side::CHANGED, VIEW, cx);
    query::query(VIEW, |app| async move { host_side::client_access_view(app.state()).await }, cx)
}

pub fn show(view: ClientAccessView, cx: &mut App) {
    query::set(VIEW, view, cx);
}

pub fn reread(cx: &mut App) {
    query::invalidate(VIEW, cx);
}

/// Reads again in five seconds while a pairing waits, so its time left and its end show without a change to wait for.
pub fn follow(view: &ClientAccessView, cx: &App) -> Task<()> {
    if view.pairings.is_empty() {
        return Task::ready(());
    }
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_secs(5)).await;
        cx.update(reread);
    })
}

/// A change of the host's that answers with the view as it is then; the view is read again when it failed, as a
/// listener that could not start says why in it.
fn change<F: Future<Output = Result<ClientAccessView, String>> + Send + 'static>(work: impl FnOnce(AppHandle) -> F + Send + 'static, cx: &mut App) -> Task<Result<(), String>> {
    let changed = host::call(work, cx);
    cx.spawn(async move |cx| {
        let changed = changed.await;
        cx.update(|cx| match changed {
            Ok(view) => {
                show(view, cx);
                Ok(())
            }
            Err(error) => {
                reread(cx);
                Err(error)
            }
        })
    })
}

/// A device whose name is being typed.
struct Renaming {
    id: String,
    text: Entity<InputState>,
    _hears: Subscription,
}

pub struct ClientAccessSettings {
    access: Held<ClientAccessView>,
    busy: bool,
    error: SharedString,
    port: Entity<InputState>,
    port_error: SharedString,
    /// The port the empty field shows.
    hinted: Option<u16>,
    address: Entity<InputState>,
    renaming: Option<Renaming>,
    terminals: Option<Entity<PairedTerminals>>,
    /// Its bounds are where the list of devices is, which outside apps' Manage scrolls the settings to.
    pub clients: ScrollHandle,
    _follow: Task<()>,
    _hears: [Subscription; 3],
}

impl ClientAccessSettings {
    pub fn new(window: &mut Window, cx: &mut Context<ClientAccessSettings>) -> ClientAccessSettings {
        let access = view(cx);
        let port = cx.new(|cx| InputState::new(window, cx));
        let address = cx.new(|cx| InputState::new(window, cx).placeholder("https://my-computer.example.ts.net"));
        let hears = [
            cx.observe(&*access, |this: &mut ClientAccessSettings, _, cx| this.changed(cx)),
            cx.subscribe_in(&port, window, |this, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => this.submit_port(window, cx),
                InputEvent::Change => {
                    this.port_error = SharedString::default();
                    cx.notify();
                }
                _ => {}
            }),
            cx.subscribe_in(&address, window, |this, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => this.add_address(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }),
        ];
        let mut page = ClientAccessSettings {
            access,
            busy: false,
            error: SharedString::default(),
            port,
            port_error: SharedString::default(),
            hinted: None,
            address,
            renaming: None,
            terminals: None,
            clients: ScrollHandle::new(),
            _follow: Task::ready(()),
            _hears: hears,
        };
        page.changed(cx);
        page
    }

    fn changed(&mut self, cx: &mut Context<ClientAccessSettings>) {
        self._follow = self.access.data(cx).map_or(Task::ready(()), |view| follow(view, cx));
        cx.notify();
    }

    /// Runs a change, the page's buttons off until it is made; `done` is told when it was.
    fn run<F: Future<Output = Result<ClientAccessView, String>> + Send + 'static>(
        &mut self,
        work: impl FnOnce(AppHandle) -> F + Send + 'static,
        done: impl FnOnce(&mut ClientAccessSettings, &mut Window, &mut Context<ClientAccessSettings>) + 'static,
        window: &mut Window,
        cx: &mut Context<ClientAccessSettings>,
    ) {
        self.busy = true;
        cx.notify();
        let changed = change(work, cx);
        self.after(changed, |this, (), window, cx| done(this, window, cx), window, cx);
    }

    /// Waits for `work`: its error goes over the page, its answer to `done`.
    fn after<T: 'static>(
        &mut self,
        work: Task<Result<T, String>>,
        done: impl FnOnce(&mut ClientAccessSettings, T, &mut Window, &mut Context<ClientAccessSettings>) + 'static,
        window: &mut Window,
        cx: &mut Context<ClientAccessSettings>,
    ) {
        self.busy = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let answer = work.await;
            let _ = this.update_in(cx, |this, window, cx| {
                (this.busy, this.error) = (false, SharedString::default());
                match answer {
                    Ok(answer) => done(this, answer, window, cx),
                    Err(error) => this.error = error.into(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn submit_port(&mut self, window: &mut Window, cx: &mut Context<ClientAccessSettings>) {
        let (Some(view), typed) = (self.access.data(cx).cloned(), self.port.read(cx).value()) else { return };
        if self.busy || view.locked || typed.trim().is_empty() {
            return;
        }
        let clear = |this: &mut ClientAccessSettings, window: &mut Window, cx: &mut Context<ClientAccessSettings>| this.port.update(cx, |port, cx| port.set_value("", window, cx));
        cx.notify();
        let port = match parse_port(&typed) {
            Ok(port) => port,
            Err(error) => return self.port_error = error.into(),
        };
        self.port_error = SharedString::default();
        if port == view.port {
            return clear(self, window, cx);
        }
        let set = move |app: AppHandle| async move { host_side::client_access_set_port(app.clone(), app.state(), port).await };
        // Nothing is connected to a server that does not run: the port is set without asking.
        if !view.running {
            return self.run(set, clear, window, cx);
        }
        let this = cx.weak_entity();
        let restart = move |window: &mut Window, cx: &mut App| {
            let (changed, this) = (change(set, cx), this.clone());
            window.spawn(cx, async move |cx| {
                changed.await?;
                let _ = this.update_in(cx, clear);
                Ok(())
            })
        };
        confirm(asks("Change the port?", port_note(&view, port), "Restart on the new port", true), restart, window, cx);
    }

    fn add_address(&mut self, window: &mut Window, cx: &mut Context<ClientAccessSettings>) {
        let typed = self.address.read(cx).value().to_string();
        if self.busy || typed.trim().is_empty() || self.access.data(cx).is_none_or(|view| view.locked) {
            return;
        }
        let add = move |app: AppHandle| async move { host_side::client_access_add_address(app.clone(), app.state(), typed).await };
        self.run(add, |this, window, cx| this.address.update(cx, |address, cx| address.set_value("", window, cx)), window, cx);
    }

    fn suggest_address(&mut self, window: &mut Window, cx: &mut Context<ClientAccessSettings>) {
        let found = host::call(|_| ade_host::environments::environment_tailscale_https(), cx);
        self.after(found, |this, found, window, cx| this.address.update(cx, |address, cx| address.set_value(found, window, cx)), window, cx);
    }

    fn show_link(&mut self, id: String, window: &mut Window, cx: &mut Context<ClientAccessSettings>) {
        let ticket = host::call(move |app| async move { host_side::client_access_ticket(app.state(), id).await }, cx);
        // A pairing that is over meanwhile is gone from the list too.
        self.after(ticket, |_, ticket, window, cx| pairing::show(ticket, window, cx), window, cx);
        reread(cx);
    }

    fn rename(&mut self, client: &ClientView, window: &mut Window, cx: &mut Context<ClientAccessSettings>) {
        let label = client.label.clone();
        let text = cx.new(|cx| InputState::new(window, cx).default_value(label).validate(|text, _| text.encode_utf16().count() <= 80));
        text.update(cx, |text, cx| text.focus(window, cx));
        let hears = cx.subscribe_in(&text, window, |this, _, event, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.save_name(window, cx);
            }
        });
        self.renaming = Some(Renaming { id: client.id.clone(), text, _hears: hears });
        cx.notify();
    }

    fn save_name(&mut self, window: &mut Window, cx: &mut Context<ClientAccessSettings>) {
        let Some(renaming) = self.renaming.as_ref().filter(|_| !self.busy) else { return };
        let (id, label) = (renaming.id.clone(), renaming.text.read(cx).value().trim().to_string());
        let save = move |app: AppHandle| async move { host_side::client_access_rename(app.clone(), app.state(), id, label).await };
        self.run(save, |this, _, _| this.renaming = None, window, cx);
    }

    /// The question before networks are let in; between several the owner chooses.
    fn ask_networks(view: &Rc<ClientAccessView>, offered: Vec<NetworkAddressView>, chosen: Vec<String>, window: &mut Window, cx: &mut App) {
        let more = view.network.enabled;
        let question = asks(if more { "Allow this network?" } else { "Turn on network access?" }, String::new(), if more { "Allow this network" } else { "Turn on" }, true);
        let of = |address: &NetworkAddressView| {
            if address.software { "A program made this adapter: for virtual machines, containers or a VPN." } else { "On this computer's own network hardware." }
        };
        let offer = |address: &NetworkAddressView| Offered { id: address.network.clone(), label: format!("{} ({})", address.address, address.interface).into(), about: of(address).into() };
        let listed = if offered.len() > 1 { offered.iter().map(offer).collect() } else { Vec::new() };
        let seen = view.clone();
        let note = move |chosen: &[String]| {
            let addresses: Vec<_> = offered.iter().filter(|address| chosen.contains(&address.network)).collect();
            network_note(&seen, &addresses)
        };
        let choices = Choices { legend: "Networks".into(), offered: listed, chosen, note: Box::new(note) };
        let allow = |chosen: &[String], _: &mut Window, cx: &mut App| {
            let networks = chosen.to_vec();
            change(move |app| async move { host_side::client_access_set_networks(app.clone(), app.state(), networks).await }, cx)
        };
        choose(question, choices, allow, window, cx);
    }

    fn copies(&self, id: impl Into<ElementId>, label: &'static str, words: String, cx: &Context<ClientAccessSettings>) -> Button {
        small(id, Variant::Ghost, label).on_click(cx.listener(move |this, _, _, cx| {
            this.error = if clipboard::copy(&words, cx) { "" } else { "Could not copy. Select the text and copy it yourself." }.into();
            cx.notify();
        }))
    }

    /// The switch, what it does, and where the server listens while it is on.
    fn switch(&self, view: &Rc<ClientAccessView>, cx: &Context<ClientAccessSettings>) -> Div {
        let seen = view.clone();
        let switch = Switch::new("client-access", view.enabled).label("Client access").disabled(self.busy || view.locked).on_change(move |enable, window, cx| {
            let (title, action) = if enable { ("Turn on client access?", "Turn on") } else { ("Turn off client access?", "Turn off") };
            let turn = move |_: &mut Window, cx: &mut App| change(move |app| async move { host_side::client_access_enable(app.clone(), app.state(), enable).await }, cx);
            confirm(asks(title, switch_note(&seen, enable), action, !enable), turn, window, cx);
        });
        let what = "Lets devices you pair reach this computer's sessions. The server listens on this computer only (127.0.0.1): nothing on your network connects to it until you route an address to it yourself, such as Tailscale HTTPS or an SSH forward, or turn on network access. Off, nothing listens.";
        let wrong = (!view.problem.is_empty()).then(|| {
            let title = if view.locked { "The client access settings cannot be used" } else { "Client access is not running" };
            Alert::new("not-running", alert::Tone::Danger).title(title).description(panel_text("why", view.problem.clone(), cx))
        });
        let restricted = (!view.restricted.is_empty()).then(|| sm().text_color(look(cx).text_secondary).child(panel_text("restricted", view.restricted.clone(), cx)));
        let listens = view.running.then(|| {
            let line = mixed(&[("Listening on ", false), (&view.local, true)], look(cx).foreground, cx);
            let line = line_of().child(Badge::new("running", "Running").tone(Tone::Success)).child(sm().child(line)).child(self.copies("copy-local", "Copy address", view.local.clone(), cx));
            status("listens", line)
        });
        let bare = "This build has no mobile client: a paired device's browser gets the pairing page only.";
        stack().child(div().flex().child(switch)).child(about(what, cx)).children(wrong).children(restricted).children(listens).when(view.running && !view.mobile, |part| part.child(about(bare, cx)))
    }

    /// The switch, this computer's addresses on its networks, and what each does now.
    fn network(&self, view: &Rc<ClientAccessView>, cx: &Context<ClientAccessSettings>) -> Stateful<Div> {
        let network = &view.network;
        let (enabled, addresses) = (network.enabled, &network.addresses);
        let off = self.busy || view.locked;
        let seen = view.clone();
        let nowhere = !enabled && (!view.running || addresses.is_empty());
        let switch = Switch::new("network-access", enabled).label("Network access").disabled(off || nowhere).on_change(move |enable, window, cx| {
            if enable {
                let offered = seen.network.addresses.clone();
                let chosen = suggested_networks(&offered);
                return Self::ask_networks(&seen, offered, chosen, window, cx);
            }
            let close = |_: &mut Window, cx: &mut App| change(|app| async move { host_side::client_access_set_networks(app.clone(), app.state(), Vec::new()).await }, cx);
            confirm(asks("Turn off network access?", network_off_note(&seen), "Turn off", true), close, window, cx);
        });
        let what = "Lets devices on this computer's local network open Agent without a route of yours, over plain HTTP that others on the network can read. Off, the port is closed to the network.";
        let none = "This computer has no address on a private network now. Public addresses, your tailnet and most VPNs are left out.";
        let elsewhere = "This computer is not on a network you allowed, so the port is closed to every network. It opens again by itself when the computer is back.";
        let away = enabled && view.running && !addresses.iter().any(|address| address.allowed);
        let listed = addresses.iter().enumerate().map(|(index, address)| {
            let shown = if address.listening { &address.origin } else { &address.address };
            let by = format!("{}{}", address.interface, if address.software { ", made by a program" } else { "" });
            let stands = if address.listening {
                let open = Badge::new("open", "Not encrypted").tone(Tone::Warning);
                tip(div().id("open"), "Others on this network can read what passes.".into()).child(open).into_any_element()
            } else {
                Badge::new("closed", "Closed").into_any_element()
            };
            let (seen, allowed) = (view.clone(), address.clone());
            let allow = small("allow", Variant::Ghost, "Allow this network")
                .name(format!("Allow the network of {}", address.address))
                .disabled(off || !view.running)
                .on_click(move |_, window, cx| Self::ask_networks(&seen, vec![allowed.clone()], vec![allowed.network.clone()], window, cx));
            wrapped(("address", index), address.origin.clone())
                .child(address_code("origin", shown.clone(), cx))
                .child(about(by, cx))
                .child(stands)
                .when(address.listening, |row| row.child(self.copies("copy", "Copy", address.origin.clone(), cx)))
                .when(!address.allowed, |row| row.child(allow))
        });
        let listed: Vec<_> = listed.collect();
        stack()
            .id("network-access")
            .role(Role::Region)
            .aria_label("Network access")
            .child(div().flex().child(switch))
            .child(about(what, cx))
            .when(!enabled && view.running && addresses.is_empty(), |part| part.child(about(none, cx)))
            .when(!network.problem.is_empty(), |part| part.child(problem("network-problem", network.problem.clone(), cx)))
            .when(away, |part| part.child(status("away", about(elsewhere, cx))))
            .when(enabled && !listed.is_empty(), |part| part.child(rows("network-addresses", "Network addresses", listed, cx)))
    }

    fn terminals(&self, view: &Rc<ClientAccessView>, cx: &App) -> Stateful<Div> {
        let off = self.busy || view.locked;
        let enable = !view.terminals;
        let ask = move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
            let question = if enable {
                let note = "Devices with a dedicated terminal link can read sessions and run shell commands as your user. Existing devices keep their current permissions.";
                asks("Allow terminal pairing?", note.into(), "Allow terminal pairing", true)
            } else {
                asks("Turn off terminal access?", "Terminal links and terminal grants will stop working. Pair those devices again to restore access.".into(), "Turn off", true)
            };
            let set = move |_: &mut Window, cx: &mut App| change(move |app| async move { host_side::client_access_set_terminals(app.clone(), app.state(), enable, true).await }, cx);
            confirm(question, set, window, cx);
        };
        let turn = small("terminals", Variant::Secondary, if enable { "Allow terminal pairing" } else { "Turn off terminal access" }).disabled(off || !view.running && enable).on_click(ask);
        let link = small("terminal-link", Variant::Secondary, "Create terminal link").disabled(off || !view.running).on_click(|_, window, cx| pairing::pair(true, window, cx));
        let what = "Only devices paired with a terminal link can run commands. Use HTTPS or a local connection.";
        line_of()
            .id("terminal-access")
            .role(Role::Region)
            .aria_label("Terminal access")
            .child(div().flex_1().min_w_0().child(heading("Terminal access")).child(about(what, cx)))
            .child(turn)
            .when(view.terminals, |part| part.child(link))
    }

    /// The listener's port. A change is asked about first, because a running server restarts.
    fn port_field(&self, view: &ClientAccessView, cx: &mut Context<ClientAccessSettings>) -> Div {
        let off = self.busy || view.locked;
        let what = if view.port > 0 { "Kept between starts, so a forward or proxy you set up keeps working." } else { "The system picks a free port the first time. It is kept from then on." };
        let error = Some(self.port_error.clone()).filter(|error| !error.is_empty());
        let typed = !self.port.read(cx).value().trim().is_empty();
        line_of()
            .items_end()
            .child(Input::new(&self.port, "Port").labelled().description(what).error(error).disabled(off).w(px(112.)))
            .child(small("change-port", Variant::Secondary, "Change port").disabled(off || !typed).on_click(cx.listener(|this, _, window, cx| this.submit_port(window, cx))))
    }

    /// The addresses devices reach this computer under, and how to route one to the port.
    fn addresses(&self, view: &Rc<ClientAccessView>, window: &mut Window, cx: &mut Context<ClientAccessSettings>) -> Div {
        let off = self.busy || view.locked;
        let what = "Agent answers only under this computer's own name, the addresses listed here and, with network access on, its address on your network. Route an address you control to the port, then add it. Agent runs no command and starts no tunnel for you.";
        let listed = view.addresses.iter().enumerate().map(|(index, address)| {
            let (seen, origin) = (view.clone(), address.origin.clone());
            let remove = move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
                let removed = origin.clone();
                let run = move |_: &mut Window, cx: &mut App| {
                    let url = removed.clone();
                    change(move |app| async move { host_side::client_access_remove_address(app.clone(), app.state(), url).await }, cx)
                };
                confirm(asks("Remove this address?", remove_address_note(&seen, &origin), "Remove", true), run, window, cx);
            };
            let safe = if address.https {
                Badge::new("https", "HTTPS").tone(Tone::Success).into_any_element()
            } else {
                let plain = Badge::new("plain", "Not encrypted").tone(Tone::Warning);
                tip(div().id("plain"), "Not encrypted on the way: use it only inside a network you trust.".into()).child(plain).into_any_element()
            };
            wrapped(("declared", index), address.origin.clone())
                .child(address_code("origin", address.origin.clone(), cx))
                .child(safe)
                .child(self.copies("copy", "Copy", address.origin.clone(), cx))
                .child(small("remove", Variant::Ghost, "Remove").name(format!("Remove {}", address.origin)).disabled(off).on_click(remove))
        });
        let listed: Vec<_> = listed.collect();
        let none = format!("No address yet: only this computer itself{} can open the server.", if view.network.enabled { " and your local network" } else { "" });
        let list = if listed.is_empty() { about(none, cx).into_any_element() } else { rows("addresses", "Addresses", listed, cx).into_any_element() };
        let typed = !self.address.read(cx).value().trim().is_empty();
        let add = line_of()
            .items_end()
            .child(Input::new(&self.address, "Address").labelled().disabled(off).w(px(256.)))
            .child(small("add-address", Variant::Secondary, "Add address").disabled(off || !typed).on_click(cx.listener(|this, _, window, cx| this.add_address(window, cx))));
        let hint = "Checks this computer’s MagicDNS name. Set up Tailscale Serve for this port before adding the address.";
        let find = line_of()
            .child(small("find", Variant::Secondary, "Find Tailscale HTTPS address").disabled(off || typed).on_click(cx.listener(|this, _, window, cx| this.suggest_address(window, cx))))
            .child(crate::ui::environments::parts::note(hint, cx).min_w(px(208.)).flex_1());
        let how = (view.port > 0).then(|| {
            let (forward, local) = (ssh_forward(view.port), view.local.clone());
            let copy = self.copies("copy-forward", "Copy command", forward.clone(), cx);
            let inside = move |_: &mut Window, cx: &mut App| {
                let secondary = look(cx).text_secondary;
                let serve = [
                    ("Tailscale HTTPS: serve ", false),
                    (local.as_str(), true),
                    (" on this computer's tailnet name with Tailscale Serve, then add that ", false),
                    ("https://", true),
                    (" name above. Keep it inside your tailnet: do not use Funnel.", false),
                ];
                let ssh = [
                    ("SSH from another computer of yours: run ", false),
                    (forward.as_str(), true),
                    (" there and open ", false),
                    (local.as_str(), true),
                    (" on it. This needs no address here.", false),
                ];
                let item = |inside: Div| div().flex().child(sm().w(px(20.)).pl(px(6.)).flex_none().text_color(secondary).child("•")).child(inside.flex_1().min_w_0());
                stack().mt(px(8.)).child(item(sm().child(mixed(&serve, secondary, cx)))).child(item(sm().child(mixed(&ssh, secondary, cx)).child(div().flex().child(copy))))
            };
            details("routes", about("How to route an address to this computer", cx), inside, window, cx)
        });
        stack().child(heading("Reachable at")).child(about(what, cx)).child(list).child(add).child(find).children(how)
    }

    /// A pairing link that waits for its device. Its code is not here: Show asks the host for it again.
    fn pairing_row(&self, pairing: &PairingView, view: &ClientAccessView, cx: &mut Context<ClientAccessSettings>) -> Stateful<Div> {
        let name = if pairing.label.is_empty() { "Pairing link".to_string() } else { pairing.label.clone() };
        let (shown, cancelled) = (pairing.id.clone(), pairing.id.clone());
        let show = match pairing.kind.as_deref() {
            Some(kind) => {
                let of = if kind == "agent" {
                    "External app"
                } else if kind == "link" {
                    "Linked computer"
                } else {
                    "Other client"
                };
                Badge::new("kind", of).tone(Tone::Info).into_any_element()
            }
            None => small("show", Variant::Ghost, "Show")
                .name(format!("Show {name}"))
                .disabled(self.busy)
                .on_click(cx.listener(move |this, _, window, cx| this.show_link(shown.clone(), window, cx)))
                .into_any_element(),
        };
        let cancel = small("cancel", Variant::Ghost, "Cancel").name(format!("Cancel {name}")).disabled(self.busy || view.locked).on_click(cx.listener(move |this, _, window, cx| {
            let id = cancelled.clone();
            this.run(move |app| async move { host_side::client_access_cancel_pairing(app.clone(), app.state(), id).await }, |_, _, _| {}, window, cx);
        }));
        let scopes: Vec<_> = pairing.scopes.iter().map(|scope| scope.name().to_string()).collect();
        let times = format!("Opens {} · Created {} · Expires {}", pairing.address, since(pairing.created, view.now), until(pairing.expires, view.now));
        listed(format!("pairing:{}", pairing.id), name.clone())
            .child(line_of().child(named(name)).child(Badge::new("waiting", "Waiting").tone(Tone::Info)).child(show).child(cancel))
            .child(allowed(pairing.level, &scopes, view))
            .child(about(times, cx))
    }

    /// A paired device: what it is, what it may do, when it was used, and the buttons that rename and revoke it.
    fn client_row(&self, client: &ClientView, view: &ClientAccessView, cx: &mut Context<ClientAccessSettings>) -> Stateful<Div> {
        let name = client_name(client);
        let off = self.busy || view.locked;
        let renaming = self.renaming.as_ref().filter(|renaming| renaming.id == client.id);
        let top = match renaming {
            None => named(name.clone()),
            Some(renaming) => div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_end()
                .gap(px(8.))
                .child(Input::new(&renaming.text, format!("Name for {name}")))
                .child(small("save", Variant::Primary, "Save").disabled(self.busy).on_click(cx.listener(|this, _, window, cx| this.save_name(window, cx))))
                .child(small("cancel", Variant::Ghost, "Cancel").on_click(cx.listener(|this, _, _, cx| {
                    this.renaming = None;
                    cx.notify();
                }))),
        };
        let (renamed, revoked) = (client.clone(), client.id.clone());
        let rename = small("rename", Variant::Ghost, "Rename").name(format!("Rename {name}")).disabled(off).on_click(cx.listener(move |this, _, window, cx| this.rename(&renamed, window, cx)));
        let revoke = small("revoke", Variant::Danger, "Revoke").name(format!("Revoke {name}")).disabled(off).on_click(cx.listener(move |this, _, window, cx| {
            let id = revoked.clone();
            this.run(move |app| async move { host_side::client_access_revoke(app.clone(), app.state(), id).await }, |_, _, _| {}, window, cx);
        }));
        let through = if client.via.is_empty() { String::new() } else { format!(" through {}", client.via) };
        let own = if client.label.is_empty() || client.device.is_empty() || client.device == client.label { String::new() } else { format!(" · {}", client.device) };
        let used = format!("{} · Paired {}{through}{own}", client_status(client, view.now), since(client.created, view.now));
        let (again, days) = (until(client.expires, view.now), view.idle_days);
        let ends = match client.level {
            Some(_) => format!("Signs in again {again}, used or not ({days} days after it signed in)."),
            None => format!("Pairs again {again} unless it is used before ({days} days unused)."),
        };
        let top = line_of()
            .child(top)
            .when(!client.kind.is_empty(), |top| top.child(Badge::new("kind", client.kind.clone()).tone(Tone::Info)))
            .when(client.connected > 0, |top| top.child(Badge::new("connected", "Connected").tone(Tone::Success)))
            .when(renaming.is_none(), |top| top.child(rename).child(revoke));
        listed(format!("client:{}", client.id), name).child(top).child(allowed(client.level, &client.scopes, view)).child(about(used, cx)).child(about(ends, cx))
    }

    fn devices(&self, view: &ClientAccessView, cx: &mut Context<ClientAccessSettings>) -> Stateful<Div> {
        let off = self.busy || view.locked;
        let nobody = view.clients.is_empty() && view.pairings.is_empty();
        let revoke = |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
            let note = "Every paired device stops working with this, what they have open ends, and every waiting pairing link is cancelled. Each device has to be paired again.";
            let all = |_: &mut Window, cx: &mut App| change(|app| async move { host_side::client_access_revoke_all(app.clone(), app.state()).await }, cx);
            confirm(asks("Revoke every device?", note.into(), "Revoke all", true), all, window, cx);
        };
        let top = line_of()
            .child(heading("Authorized clients").flex_1())
            .child(small("revoke-all", Variant::Ghost, "Revoke all").disabled(off || nobody).on_click(revoke))
            .child(small("create-link", Variant::Primary, "Create link").disabled(off || !view.running).on_click(|_, window, cx| pairing::pair(false, window, cx)));
        let mut known: Vec<_> = view.pairings.iter().map(|pairing| self.pairing_row(pairing, view, cx)).collect();
        known.extend(view.clients.iter().map(|client| self.client_row(client, view, cx)));
        let list = if nobody { about("No pairing links or paired devices.", cx).into_any_element() } else { rows("clients", "Authorized clients", known, cx).into_any_element() };
        let last = format!("A revoked device loses access with the click. A device unused for {} days has to pair again.", view.idle_days);
        stack()
            .id("authorized-clients")
            .track_scroll(&self.clients)
            .child(top)
            .when(!view.running, |part| part.child(about("Turn client access on to pair a device.", cx)))
            .child(list)
            .child(about(last, cx))
    }
}

/// A question of this page: `w-[30rem]`, and its button says "Working…" meanwhile.
fn asks(title: &'static str, note: String, action: &'static str, danger: bool) -> Question {
    Question { title: title.into(), note: note.into(), action: action.into(), doing: "Working…".into(), danger, width: 30. }
}

/// `flex flex-col gap-2`.
fn stack() -> Div {
    div().flex().flex_col().gap(px(8.))
}

/// `flex flex-wrap items-center gap-2`.
fn line_of() -> Div {
    div().flex().flex_wrap().items_center().gap(px(8.))
}

fn heading(words: &'static str) -> Div {
    text(div(), 500, 14., 20.).child(words)
}

fn named(name: String) -> Div {
    text(truncated(name), 500, 14., 20.).flex_1()
}

/// A row of one line that wraps.
fn wrapped(id: (&'static str, usize), name: String) -> Stateful<Div> {
    line_of().id(id).aria_label(name).px(px(12.)).py(px(8.))
}

/// A row of several lines.
fn listed(id: String, name: String) -> Stateful<Div> {
    div().id(SharedString::from(id)).aria_label(name).flex().flex_col().gap(px(4.)).px(px(12.)).py(px(8.))
}

fn address_code(id: &'static str, address: String, cx: &App) -> Div {
    sm().flex_1().min_w_0().font_family(mono_family(cx)).child(words(id, address, cx))
}

/// What a client may do: its level, or a badge for each scope.
fn allowed(level: Option<ade_host::linked_hosts::Access>, scopes: &[String], view: &ClientAccessView) -> Div {
    match level {
        Some(level) => div().flex().child(Badge::new("level", level.title()).small()),
        None => scope_badges(scopes, view),
    }
}

impl Render for ClientAccessSettings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<ClientAccessSettings>) -> impl IntoElement {
        let Some(view) = self.access.data(cx).cloned() else {
            return match self.access.error(cx) {
                Some(error) => problem("client-access", error.clone(), cx),
                None => status("client-access", about("Reading client access…", cx)),
            };
        };
        if self.hinted != Some(view.port) {
            self.hinted = Some(view.port);
            let hint = if view.port > 0 { view.port.to_string() } else { "Chosen at first start".into() };
            self.port.update(cx, |port, cx| port.set_placeholder(hint, window, cx));
        }
        let error = (!self.error.is_empty()).then(|| problem("problem", self.error.clone(), cx));
        if !view.terminals {
            self.terminals = None;
        } else if self.terminals.is_none() {
            self.terminals = Some(cx.new(|cx| PairedTerminals::new(window, cx)));
        }
        div()
            .id("client-access")
            .role(Role::Region)
            .aria_label("Client access")
            .flex()
            .flex_col()
            .gap(px(20.))
            .children(error)
            .child(self.switch(&view, cx))
            .child(self.network(&view, cx))
            .child(self.terminals(&view, cx))
            .children(self.terminals.clone())
            .child(self.port_field(&view, cx))
            .child(self.addresses(&view, window, cx))
            .child(self.devices(&view, cx))
    }
}
