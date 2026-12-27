//! Adding a computer and naming one (`environment-add.tsx`). A computer on the tailnet is added by its Tailscale name
//! and needs nothing else. A host reached over `ssh`, or a WSL distribution on Windows, is added by its route: it is
//! checked and set up over that route, and listed as an environment once it has a Tailscale name.

use std::rc::Rc;

use ade_host::environments::{self as host_side, Distro, EnvironmentsView, HostKind, HostView, Route, SshHost};
use ade_host::shell::AppHandle;
use gpui_kit::base;
use gpui_kit::component::input::InputEvent;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, Role, SharedString, Subscription, Task, Window, div, px};

use super::data::{environments, show};
use super::model::{name_problem, target_problem};
use super::parts::{ICONS, environment_icon, footer, note, problem, sm, small, truncated, wide};
use crate::host;
use crate::look::{look, radius};
use crate::query::{self, Held};
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, Initial, body};
use crate::ui::kit::{focus_ring, focus_visible};
use crate::ui::kit::input::{Input, InputState};

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Tailscale,
    Ssh,
    Wsl,
}

/// `check` hears the id of a host just added by its route, which is to be checked next.
pub fn add(check: impl Fn(String, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| Add::new(Rc::new(check), window, cx));
    let (inside, first) = (view.clone(), view.read(cx).name.focus_handle(cx));
    let asked = view.clone();
    let content = move |dialog: &Handle, _: &mut Window, _: &mut App| div().child(Header::new(dialog).title("Add environment")).child(body().child(inside.clone()));
    let dialog = wide(Dialog::new(content), 34., window).name("Add environment").initial_focus(Initial::This(first)).on_ask(move |_, _, cx| !asked.read(cx).saving).open(window, cx);
    view.update(cx, |view, _| view.dialog = Some(dialog));
}

struct Add {
    dialog: Option<Handle>,
    check: Rc<dyn Fn(String, &mut Window, &mut App)>,
    kind: Kind,
    environments: Held<EnvironmentsView>,
    aliases: Option<Held<Vec<SshHost>>>,
    distros: Option<Held<Vec<Distro>>>,
    name: Entity<InputState>,
    target: Entity<InputState>,
    label: Entity<InputState>,
    error: SharedString,
    saving: bool,
    _hears: Vec<Subscription>,
}

impl Add {
    fn new(check: Rc<dyn Fn(String, &mut Window, &mut App)>, window: &mut Window, cx: &mut Context<Add>) -> Add {
        let mut field = |hint: &'static str| cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        let (name, target, label) = (field("studio"), field("user@example.com"), field(""));
        let environments = environments(cx);
        let mut hears = vec![query::watch(&environments, cx)];
        for typed in [&name, &target, &label] {
            hears.push(cx.subscribe_in(typed, window, |this, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => this.submit(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }));
        }
        Add { dialog: None, check, kind: Kind::Tailscale, environments, aliases: None, distros: None, name, target, label, error: SharedString::default(), saving: false, _hears: hears }
    }

    fn turn(&mut self, kind: Kind, window: &mut Window, cx: &mut Context<Add>) {
        (self.kind, self.error) = (kind, SharedString::default());
        if kind == Kind::Ssh && self.aliases.is_none() {
            let aliases = query::blocking("environment-ssh-hosts", |_| host_side::environment_ssh_hosts(), cx);
            self._hears.push(query::watch(&aliases, cx));
            self.aliases = Some(aliases);
        }
        if kind == Kind::Wsl && self.distros.is_none() {
            let distros = query::query("environment-wsl-distros", |app| async move { host_side::environment_wsl_distros(app.state()).await }, cx);
            self._hears.push(query::watch(&distros, cx));
            self.distros = Some(distros);
        }
        match kind {
            Kind::Tailscale => self.name.update(cx, |name, cx| name.focus(window, cx)),
            Kind::Ssh => self.target.update(cx, |target, cx| target.focus(window, cx)),
            Kind::Wsl => {}
        }
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Add>) {
        let typed = |state: &Entity<InputState>, cx: &App| state.read(cx).value().trim().to_string();
        if self.kind == Kind::Tailscale {
            let name = typed(&self.name, cx);
            if !name.is_empty() && name_problem(&name).is_empty() {
                self.keep(name, window, cx);
            }
        } else {
            let target = typed(&self.target, cx);
            if !target.is_empty() && target_problem(&target).is_empty() {
                self.add_route(Route::Ssh { target }, window, cx);
            }
        }
    }

    fn keep(&mut self, name: String, window: &mut Window, cx: &mut Context<Add>) {
        self.apply(move |app| host_side::environment_save(app.state(), app.state(), name), None, window, cx);
    }

    fn add_route(&mut self, route: Route, window: &mut Window, cx: &mut Context<Add>) {
        let id = match &route {
            Route::Ssh { target } => format!("ssh:{target}"),
            Route::Wsl { distro } => format!("wsl:{distro}"),
        };
        let label = self.label.read(cx).value().to_string();
        self.apply(move |app| host_side::environment_add_route(app.state(), app.state(), route, label), Some(id), window, cx);
    }

    fn apply(&mut self, work: impl FnOnce(AppHandle) -> Result<EnvironmentsView, String> + Send + 'static, check: Option<String>, window: &mut Window, cx: &mut Context<Add>) {
        if std::mem::replace(&mut self.saving, true) {
            return;
        }
        cx.notify();
        let saved: Task<Result<EnvironmentsView, String>> = host::blocking(work, cx);
        cx.spawn_in(window, async move |this, cx| {
            let saved = saved.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.saving = false;
                cx.notify();
                match saved {
                    Ok(view) => {
                        show(view, cx);
                        this.close(window, cx);
                        if let Some(id) = check {
                            let check = this.check.clone();
                            window.defer(cx, move |window, cx| check(id, window, cx));
                        }
                    }
                    Err(error) => this.error = error.into(),
                }
            });
        })
        .detach();
    }

    fn close(&self, window: &mut Window, cx: &mut App) {
        if let Some(dialog) = &self.dialog {
            dialog.close(window, cx);
        }
    }

    fn cancel(&self, cx: &mut Context<Add>) -> Button {
        Button::new("cancel").variant(Variant::Ghost).label("Cancel").on_click(cx.listener(|this, _, window, cx| this.close(window, cx)))
    }

    /// The fields' button; it does what Enter in a field does.
    fn end(&self, label: &'static str, ready: bool, cx: &mut Context<Add>) -> impl IntoElement {
        let submit = Button::new("submit").label(label).disabled(self.saving || !ready).on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)));
        footer().child(self.cancel(cx)).child(submit)
    }

    fn tailscale(&self, view: &EnvironmentsView, cx: &mut Context<Add>) -> impl IntoElement {
        let typed = self.name.read(cx).value();
        let wrong = name_problem(&typed);
        // The computers the listener here would accept from, not yet in the list: one click adds them.
        let found: Vec<_> = view.devices.iter().filter(|device| device.admitted && device.desktop && !view.hosts.iter().any(|host| host.id == device.name)).collect();
        let rows = found.iter().enumerate().map(|(index, device)| {
            let about = format!("{}{}", device.os, if device.online { "" } else { " · offline" });
            let name = device.name.clone();
            sm().flex()
                .items_center()
                .gap(px(8.))
                .child(div().flex_1().min_w_0().flex().items_baseline().child(truncated(device.name.clone())).child(note(about, cx).ml(px(8.)).flex_none()))
                .child(
                    small(("add", index), Variant::Ghost, "Add")
                        .disabled(self.saving)
                        .on_click(cx.listener(move |this, _, window, cx| this.keep(name.clone(), window, cx))),
                )
        });
        let rows: Vec<_> = rows.collect();
        let hint = "A computer signed in to your tailnet as you, running agent's listener. Your online computers are listed by themselves; adding one keeps it in the list while it is offline.";
        form()
            .child(note(hint, cx))
            .when(!rows.is_empty(), |form| form.child(div().id("found").role(Role::List).aria_label("Found on your tailnet").flex().flex_col().gap(px(2.)).children(rows)))
            .child(Input::new(&self.name, "Tailscale machine name").labelled().error((!wrong.is_empty()).then_some(wrong.clone())))
            .child(self.end("Add", !typed.trim().is_empty() && wrong.is_empty(), cx))
    }

    fn ssh(&self, cx: &mut Context<Add>) -> impl IntoElement {
        let typed = self.target.read(cx).value();
        let wrong = target_problem(&typed);
        let hosts = self.aliases.as_ref().and_then(|aliases| aliases.data(cx).cloned()).unwrap_or_default();
        let hint = "ssh is used to check the host and to install agent and its listener there. It forwards no port, and an unknown host key is shown for you to confirm. Sessions then reach the host over your tailnet.";
        let aliases = hosts.iter().enumerate().map(|(index, host)| {
            let (user, port) = (if host.user.is_empty() { "" } else { "@" }, if host.port.is_empty() { "" } else { ":" });
            let reaches = format!("{}{user}{}{port}{}", host.user, host.hostname, host.port);
            let alias = host.alias.clone();
            let button = small(("alias", index), Variant::Ghost, host.alias.clone());
            let button = if reaches.is_empty() { button } else { button.tooltip(reaches) };
            button.on_click(cx.listener(move |this, _, window, cx| this.target.update(cx, |target, cx| target.set_value(alias.clone(), window, cx))))
        });
        let aliases: Vec<_> = aliases.collect();
        form()
            .child(note(hint, cx))
            .child(Input::new(&self.target, "Host or SSH alias").labelled().error((!wrong.is_empty()).then_some(wrong)))
            .when(!aliases.is_empty(), |form| {
                form.child(div().id("aliases").role(Role::List).aria_label("Hosts in ~/.ssh/config").flex().flex_wrap().gap(px(4.)).max_h(px(112.)).overflow_y_scroll().children(aliases))
            })
            .child(Input::new(&self.label, "Name (optional)").labelled())
            .child(self.end("Add and check", !typed.trim().is_empty() && wrong.is_empty(), cx))
    }

    fn wsl(&self, cx: &mut Context<Add>) -> impl IntoElement {
        let hint = "A WSL distribution of this computer. agent and its listener are installed inside it; with Tailscale running in the distribution it becomes an environment like any other computer.";
        let distros = self.distros.as_ref().and_then(|distros| distros.data(cx).cloned());
        let failed = self.distros.as_ref().and_then(|distros| distros.error(cx).cloned());
        let none = distros.as_ref().is_some_and(|distros| distros.is_empty());
        let rows = distros.iter().flat_map(|distros| distros.iter()).enumerate().map(|(index, distro)| {
            let two = distro.version == "2";
            let about = format!("WSL {} · {}{}", distro.version, distro.state, if distro.default { " · default" } else { "" });
            let name = distro.name.clone();
            let add = small(("wsl", index), Variant::Ghost, "Add and check").disabled(self.saving || !two);
            let add = if two { add } else { add.tooltip("Tailscale and systemd need WSL 2.") };
            sm().flex()
                .items_center()
                .gap(px(8.))
                .child(div().flex_1().min_w_0().flex().items_baseline().child(truncated(distro.name.clone())).child(note(about, cx).ml(px(8.)).flex_none()))
                .child(add.on_click(cx.listener(move |this, _, window, cx| this.add_route(Route::Wsl { distro: name.clone() }, window, cx))))
        });
        let rows: Vec<_> = rows.collect();
        form()
            .child(note(hint, cx))
            .children(failed.map(|error| problem("unread", error, cx)))
            .when(none, |form| form.child(sm().text_color(look(cx).text_secondary).child("No distribution is installed.")))
            .child(div().id("distros").role(Role::List).aria_label("WSL distributions").flex().flex_col().gap(px(2.)).children(rows))
            .child(footer().child(self.cancel(cx)))
    }
}

/// `grid gap-3`.
fn form() -> gpui_kit::Div {
    div().flex().flex_col().gap(px(12.))
}

impl Render for Add {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Add>) -> impl IntoElement {
        let Some(view) = self.environments.data(cx).cloned() else { return form() };
        let wsl = (view.platform == "windows").then_some((Kind::Wsl, "wsl", "WSL"));
        let kinds = [(Kind::Tailscale, "tailscale", "Tailscale"), (Kind::Ssh, "ssh", "SSH")].into_iter().chain(wsl).map(|(kind, id, label)| {
            let variant = if self.kind == kind { Variant::Secondary } else { Variant::Ghost };
            small(id, variant, label).on_click(cx.listener(move |this, _, window, cx| this.turn(kind, window, cx)))
        });
        let kinds = div().id("kinds").role(Role::TabList).aria_label("How to reach it").flex().gap(px(4.)).children(kinds.collect::<Vec<_>>());
        let fields = match self.kind {
            Kind::Tailscale => self.tailscale(&view, cx).into_any_element(),
            Kind::Ssh => self.ssh(cx).into_any_element(),
            Kind::Wsl => self.wsl(cx).into_any_element(),
        };
        form().child(kinds).child(fields).children((!self.error.is_empty()).then(|| problem("problem", self.error.clone(), cx)))
    }
}

/// This device's name and icon for a host.
pub fn describe(host: HostView, window: &mut Window, cx: &mut App) {
    let title = format!("Rename {}", host.label);
    let view = cx.new(|cx| Describe::new(host, window, cx));
    let (inside, first) = (view.clone(), view.read(cx).label.focus_handle(cx));
    let name = title.clone();
    let content = move |dialog: &Handle, _: &mut Window, _: &mut App| {
        let header = Header::new(dialog).title(title.clone()).description("A name and an icon on this device. The computer keeps its Tailscale name.");
        div().child(header).child(body().child(inside.clone()))
    };
    let dialog = wide(Dialog::new(content), 28., window).name(name).initial_focus(Initial::This(first)).open(window, cx);
    view.update(cx, |view, _| view.dialog = Some(dialog));
}

/// The icon a host has when none was picked for it.
pub fn icon_of(kind: HostKind) -> &'static str {
    match kind {
        HostKind::Tailnet => "desktop",
        HostKind::Ssh => "terminal",
        HostKind::Wsl => "box",
    }
}

struct Describe {
    dialog: Option<Handle>,
    host: HostView,
    label: Entity<InputState>,
    icon: String,
    error: SharedString,
    _enter: Subscription,
}

impl Describe {
    fn new(host: HostView, window: &mut Window, cx: &mut Context<Describe>) -> Describe {
        let fallback = host.id.split_once(':').map_or(host.id.as_str(), |(_, name)| name).to_string();
        let given = if host.label == fallback { String::new() } else { host.label.clone() };
        let label = cx.new(|cx| InputState::new(window, cx).placeholder(fallback).default_value(given).validate(|text, _| text.encode_utf16().count() <= 64));
        let enter = cx.subscribe_in(&label, window, |this, _, event, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.save(window, cx);
            }
        });
        Describe { dialog: None, icon: host.icon.clone(), host, label, error: SharedString::default(), _enter: enter }
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Describe>) {
        let (id, label, icon) = (self.host.id.clone(), self.label.read(cx).value().to_string(), self.icon.clone());
        let saved = host::blocking(move |app| host_side::environment_describe(app.state(), app.state(), id, label, icon), cx);
        cx.spawn_in(window, async move |this, cx| {
            let saved = saved.await;
            let _ = this.update_in(cx, |this, window, cx| match saved {
                Ok(view) => {
                    show(view, cx);
                    this.close(window, cx);
                }
                Err(error) => {
                    this.error = error.into();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn close(&self, window: &mut Window, cx: &mut App) {
        if let Some(dialog) = &self.dialog {
            dialog.close(window, cx);
        }
    }
}

impl Render for Describe {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Describe>) -> impl IntoElement {
        let look = look(cx);
        let count = ICONS.len() + 1;
        let icons = std::iter::once("").chain(ICONS.iter().map(|(name, _)| *name)).enumerate().map(|(index, name)| {
            let chosen = self.icon == name;
            let focus = window.use_keyed_state(("icon-focus", index), cx, |_, cx| cx.focus_handle()).read(cx).clone();
            let ring = focus_visible(&focus, window).then(|| focus_ring(radius::MD, 1., 0., cx));
            let this = cx.weak_entity();
            base::Radio::new(("icon", index))
                .checked(chosen)
                .set_position(index + 1, count)
                .accessibility_label(if name.is_empty() { "Default icon" } else { name })
                .track_focus(&focus)
                .on_change(move |_, _, _, cx| {
                    let _ = this.update(cx, |this, cx| {
                        this.icon = name.into();
                        cx.notify();
                    });
                })
                .relative()
                .rounded(radius::MD)
                .border_1()
                .border_color(if chosen { look.accent } else { gpui_kit::transparent_black() })
                .when(chosen, |icon| icon.bg(look.surface_muted))
                .hover(move |style| style.bg(look.surface_muted))
                .p(px(8.))
                .child(environment_icon(name, icon_of(self.host.kind), 16.))
                .children(ring)
        });
        let icons: Vec<_> = icons.collect();
        form()
            .child(Input::new(&self.label, "Name").labelled())
            .child(div().id("icons").role(Role::RadioGroup).aria_label("Icon").flex().flex_wrap().gap(px(4.)).children(icons))
            .children((!self.error.is_empty()).then(|| problem("problem", self.error.clone(), cx)))
            .child(
                footer()
                    .child(Button::new("cancel").variant(Variant::Ghost).label("Cancel").on_click(cx.listener(|this, _, window, cx| this.close(window, cx))))
                    .child(Button::new("save").label("Save").on_click(cx.listener(|this, _, window, cx| this.save(window, cx)))),
            )
    }
}
