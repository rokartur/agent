//! The environments page (`environment-page.tsx`): this computer and whether it accepts sessions, the computers sessions
//! can run on, who this computer's listener admits, and how new sessions are spread. It needs no account and no relay:
//! computers find each other on the user's tailnet, and `ssh` or WSL only set a host up.

use std::collections::HashSet;

use ade_host::environments::{self as host_side, Action, Backend, EnvironmentsView, HostView, Route, Service};
use ade_host::shell::AppHandle;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, Role, SharedString, Subscription, Window, div, px};

use super::add::{add, describe, icon_of};
use super::data::{environments, launch, refresh, show};
use super::job::HostAction;
use super::model::{AUTO, LOCAL, Status, WEIGHTS, ago, now_ms, host_status, local_status, weight_summary};
use super::parts::{Section, environment_icon, framed, note, problem, sm, small, status, truncated, xs};
use crate::i18n::{tr, tr_with};
use crate::look::{look, radius, text};
use crate::query::{self, Held};
use crate::ui::kit::badge::{Badge, Tone};
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::switch::Switch;
use crate::ui::kit::tooltip::tip;
use crate::ui::nav::{Go, go};
use crate::host;

/// The page as the settings show it.
pub struct EnvironmentsSettings {
    /// The folder a session started here opens in; without it the rows offer no start.
    project: Option<String>,
    environments: Held<EnvironmentsView>,
    action: Entity<HostAction>,
    refreshing: bool,
    changing_mode: bool,
    error: SharedString,
    /// The computers whose rows are open.
    open: HashSet<String>,
    _hears: [Subscription; 2],
}

impl EnvironmentsSettings {
    /// Opening the page is the request to look: it asks Tailscale and the hosts once, then only on Refresh.
    pub fn new(project: Option<String>, window: &mut Window, cx: &mut Context<EnvironmentsSettings>) -> EnvironmentsSettings {
        let environments = environments(cx);
        let this = cx.weak_entity();
        let action = cx.new(|_| {
            HostAction::new(move |window, cx| {
                let _ = this.update(cx, |this, cx| this.refresh(window, cx));
            })
        });
        let hears = [query::watch(&environments, cx), cx.observe(&action, |_, _, cx| cx.notify())];
        let mut page = EnvironmentsSettings { project, environments, action, refreshing: false, changing_mode: false, error: SharedString::default(), open: HashSet::new(), _hears: hears };
        page.refresh(window, cx);
        page
    }

    fn refresh(&mut self, window: &mut Window, cx: &mut Context<EnvironmentsSettings>) {
        self.refreshing = true;
        cx.notify();
        let asked = host::call(refresh, cx);
        cx.spawn_in(window, async move |this, cx| {
            let asked = asked.await;
            let _ = this.update(cx, |this, cx| {
                this.refreshing = false;
                this.took(asked, cx);
            });
        })
        .detach();
    }

    /// A change answers with the page as it is now; its error shows over the page.
    fn took(&mut self, changed: Result<EnvironmentsView, String>, cx: &mut Context<EnvironmentsSettings>) {
        match changed {
            Ok(view) => {
                show(view, cx);
                self.error = SharedString::default();
            }
            Err(error) => self.error = error.into(),
        }
        cx.notify();
    }

    fn change(&mut self, work: impl FnOnce(AppHandle) -> Result<EnvironmentsView, String> + Send + 'static, cx: &mut Context<EnvironmentsSettings>) {
        let changed = host::blocking(work, cx);
        cx.spawn(async move |this, cx| {
            let changed = changed.await;
            let _ = this.update(cx, |this, cx| {
                this.changing_mode = false;
                this.took(changed, cx);
            });
        })
        .detach();
    }

    fn run(&mut self, action: Action, window: &mut Window, cx: &mut Context<EnvironmentsSettings>) {
        self.action.update(cx, |host, cx| host.start(action, window, cx));
    }

    fn start(&mut self, id: String, window: &mut Window, cx: &mut Context<EnvironmentsSettings>) {
        let Some(project) = self.project.clone() else { return };
        let command = host::call(move |app| launch(app, id), cx);
        cx.spawn_in(window, async move |this, cx| {
            let command = command.await;
            let _ = this.update_in(cx, |this, window, cx| {
                match command {
                    Ok(command) => {
                        this.error = SharedString::default();
                        go(Go::New { project: Some(project), command: Some(command) }, window, cx);
                    }
                    Err(error) => this.error = error.into(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A button that starts a change of `id`.
    fn does(&self, id: &'static str, label: impl Into<SharedString>, off: bool, action: Action, cx: &mut Context<EnvironmentsSettings>) -> Button {
        small(id, Variant::Ghost, label).disabled(off).on_click(cx.listener(move |this, _, window, cx| this.run(action.clone(), window, cx)))
    }

    fn top(&self, view: &EnvironmentsView, cx: &mut Context<EnvironmentsSettings>) -> impl IntoElement {
        let line = match view.checked {
            _ if self.refreshing => "Asking Tailscale and your computers…".into(),
            Some(checked) if view.agent.is_empty() => format!("Checked {}", ago(checked, now_ms())),
            Some(checked) => format!("Checked {} · {}", ago(checked, now_ms()), view.agent),
            None => "Not checked yet.".into(),
        };
        let this = cx.weak_entity();
        let check = move |id: String, window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.run(Action::Check { id }, window, cx));
        };
        let off = self.refreshing || self.changing_mode;
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(status("checked", note(line, cx).flex_1()))
            .child(small("refresh", Variant::Ghost, "Refresh").disabled(off).on_click(cx.listener(|this, _, window, cx| this.refresh(window, cx))))
            .child(small("add", Variant::Secondary, "Add environment").on_click(move |_, window, cx| add(check.clone(), window, cx)))
    }

    fn remote_only(&self, view: &EnvironmentsView, busy: bool, cx: &mut Context<EnvironmentsSettings>) -> impl IntoElement {
        let hint = "Start new Agent sessions on a computer you select. If none is available, Agent asks you to choose another. Existing sessions and CLI defaults stay unchanged. Turn off client access and stop accepting sessions here first.";
        let off = busy || self.refreshing || self.environments.read(cx).loading || self.changing_mode;
        let this = cx.weak_entity();
        let switch = Switch::new("remote-only-switch", view.remote_only).name(tr("Remote only", cx)).disabled(off).on_change(move |enabled, _, cx| {
            let _ = this.update(cx, |this, cx| {
                this.changing_mode = true;
                cx.notify();
                this.change(move |app| host_side::environment_remote_only(app.state(), app.state(), app.state(), enabled), cx);
            });
        });
        let select = "Select a host in Environments or use /env. This computer will not accept new sessions.";
        let chosen = view.remote_only.then(|| note(tr(select, cx), cx));
        Section::new("remote-only", tr("Remote only", cx), tr(hint, cx)).control(switch).children(chosen)
    }

    fn local(&self, view: &EnvironmentsView, busy: bool, cx: &mut Context<EnvironmentsSettings>) -> impl IntoElement {
        let local = &view.local;
        let state = local_status(local, &view.platform);
        let windows = view.platform == "windows";
        let installed = matches!(local.service, Service::Running { .. } | Service::Stopped | Service::NotLoaded | Service::Failed { .. });
        let can_serve = !windows && matches!(local.tailscale, Some(Backend::Running)) && !local.tagged && !view.agent.is_empty();
        let id = || LOCAL.to_string();
        let name = if local.name.is_empty() { "This computer".to_string() } else { local.name.clone() };
        let head = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child(text(truncated(name), 500, 14., 20.))
            .child(Badge::new("local-status", state.label).tone(state.tone).small());
        let start = self.project.is_some() && !view.remote_only;
        let buttons = div()
            .mt(px(4.))
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .when(start, |row| row.child(small("start", Variant::Secondary, "New session here").on_click(cx.listener(|this, _, window, cx| this.start(LOCAL.into(), window, cx)))))
            .when(!view.remote_only && !installed, |row| {
                row.child(self.does("accept", "Accept sessions…", busy || !can_serve, Action::ServiceInstall { id: id() }, cx).variant(Variant::Secondary))
            })
            .when(!view.remote_only && installed, |row| {
                row.child(self.does("repair", "Repair…", busy, Action::ServiceInstall { id: id() }, cx))
                    .child(self.does("restart", "Restart listener…", busy, Action::ServiceRestart { id: id() }, cx))
            })
            .when((installed || local.serve_tailnet) && !windows, |row| {
                row.child(self.does("stop", "Stop accepting…", busy || view.agent.is_empty(), Action::ServiceUninstall { id: id() }, cx))
            });
        let about = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(head)
            .child(note(state.detail, cx))
            .when(!local.login.is_empty(), |about| about.child(note(format!("Tailscale: {} · {}", local.login, local.addresses.join(", ")), cx)))
            .when(!local.service_log.is_empty() && installed, |about| about.child(note(format!("Log: {}", local.service_log), cx).truncate()))
            .child(buttons);
        let hint = "Off by default: until you turn it on, this computer opens no network port and accepts no session from another computer.";
        Section::new("local", "This computer", hint).child(
            framed(cx)
                .flex()
                .items_start()
                .gap(px(12.))
                .p(px(12.))
                .child(div().mt(px(2.)).flex_none().child(environment_icon("", "laptop", 20.)))
                .child(about),
        )
    }

    fn host(&self, index: usize, host: &HostView, view: &EnvironmentsView, busy: bool, cx: &mut Context<EnvironmentsSettings>) -> impl IntoElement {
        let unsupported = host.route.is_some() && host.facts.as_ref().is_some_and(|facts| facts.unsupported);
        let state = if unsupported {
            let detail = tr("Agent runs on macOS and Linux on arm64 or x86_64, so this computer cannot be set up.", cx);
            Status { label: tr("Unsupported system", cx).into(), tone: Tone::Warning, detail: detail.into() }
        } else {
            host_status(host, view.checked.is_some())
        };
        let open = self.open.contains(&host.id);
        let title = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .child(text(truncated(host.label.clone()), 500, 14., 20.))
            .children(host.name.as_ref().filter(|name| **name != host.label).map(|name| note(name.clone(), cx).truncate()))
            .child(Badge::new("status", state.label).tone(state.tone).small())
            .when(host.is_default, |row| row.child(Badge::new("default", "Default").tone(Tone::Info).small()))
            .when(host.discovered, |row| row.child(Badge::new("found", "Found on tailnet").small()));
        let id = host.id.clone();
        let manage = small("manage", Variant::Ghost, "Manage").name(format!("Manage {}", host.label)).on_click(cx.listener(move |this, _, _, cx| {
            if !this.open.remove(&id) {
                this.open.insert(id.clone());
            }
            cx.notify();
        }));
        let id = host.id.clone();
        let start = (self.project.is_some() && host.name.is_some()).then(|| {
            small("start", Variant::Secondary, "New session").disabled(!host.online).on_click(cx.listener(move |this, _, window, cx| this.start(id.clone(), window, cx)))
        });
        let row = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .p(px(8.))
            .child(environment_icon(&host.icon, icon_of(host.kind), 16.))
            .child(div().flex_1().min_w_0().child(title).when(!state.detail.is_empty(), |about| about.child(note(state.detail, cx).truncate())))
            .children(start)
            .child(manage);
        framed(cx)
            .id(("host", index))
            .role(Role::ListItem)
            .aria_label(host.label.clone())
            .child(row)
            .when(open, |row| row.child(self.manage(host, view.remote_only, busy, cx)))
    }

    /// What was found on a computer, and what can be done to it.
    fn manage(&self, host: &HostView, remote_only: bool, busy: bool, cx: &mut Context<EnvironmentsSettings>) -> impl IntoElement {
        let via = match (&host.route, &host.name) {
            (Some(Route::Ssh { target }), _) => Some(format!("ssh {target}")),
            (Some(Route::Wsl { distro }), _) => Some(format!("WSL {distro}")),
            (None, name) => name.as_ref().map(|name| format!("ssh {name}")),
        };
        let or = |text: &str, none: &str| if text.is_empty() { none.to_string() } else { text.to_string() };
        let mut facts: Vec<(&str, String)> = via.map(|via| ("Administered over", via)).into_iter().collect();
        if let Some(found) = &host.facts {
            let newer = found.latest.as_ref().filter(|latest| !latest.is_empty());
            let newer = newer.map_or(String::new(), |latest| format!(" · {}", tr_with("{version} is available", &[("version", latest)], cx)));
            facts.extend([
                ("System", format!("{} {}", found.os, found.arch)),
                ("agent", or(&found.agent, "not installed") + &newer),
                ("Listener", or(&found.service, "none")),
                ("Tailscale name", or(&found.tailscale, "not running")),
                ("Checked", ago(found.checked, now_ms())),
            ]);
        }
        // `grid-cols-[auto_1fr]`: the names make one column as wide as the widest of them.
        let names = xs().flex_none().flex().flex_col().gap(px(2.)).text_color(look(cx).text_secondary).children(facts.iter().map(|(name, _)| div().child(*name)));
        let values = xs().flex_1().min_w_0().flex().flex_col().gap(px(2.)).children(facts.iter().map(|(_, value)| truncated(value.clone())));
        let id = || host.id.clone();
        let (kept, preferred, forgotten, renamed) = (id(), id(), id(), host.clone());
        let is_default = host.is_default;
        let listed = host.saved || host.route.is_some();
        let buttons = div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .child(self.does("check", "Check", busy, Action::Check { id: id() }, cx))
            .child(self.does("set-up", "Set up…", busy, Action::ServiceInstall { id: id() }, cx))
            .child(self.does("update", tr("Update agent…", cx), busy, Action::AgentUpdate { id: id() }, cx))
            .child(self.does("restart", "Restart listener…", busy, Action::ServiceRestart { id: id() }, cx))
            .child(self.does("stop", "Stop listener…", busy, Action::ServiceUninstall { id: id() }, cx))
            .when(host.name.is_some() && !host.saved, |row| {
                row.child(small("keep", Variant::Ghost, "Keep while offline").on_click(cx.listener(move |this, _, _, cx| {
                    let id = kept.clone();
                    this.change(move |app| host_side::environment_save(app.state(), app.state(), id), cx);
                })))
            })
            .when(host.name.is_some(), |row| {
                let label = if is_default { "Stop using as default" } else { "Use as default" };
                row.child(small("prefer", Variant::Ghost, label).on_click(cx.listener(move |this, _, _, cx| {
                    let nothing = if remote_only { AUTO } else { LOCAL };
                    let name = if is_default { nothing.into() } else { preferred.clone() };
                    this.change(move |app| host_side::environment_default(app.state(), app.state(), name), cx);
                })))
            })
            .child(small("rename", Variant::Ghost, "Rename…").on_click(move |_, window, cx| describe(renamed.clone(), window, cx)))
            .when(listed, |row| {
                row.child(small("forget", Variant::Ghost, "Forget").disabled(busy).on_click(cx.listener(move |this, _, _, cx| {
                    let id = forgotten.clone();
                    this.change(move |app| host_side::environment_forget(app.state(), app.state(), id, None), cx);
                })))
            });
        let hint = "Forget removes it from this device's list. It changes nothing on that computer: to stop it accepting sessions, stop its listener first.";
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .border_t_1()
            .border_color(look(cx).border)
            .p(px(8.))
            .child(div().flex().gap(px(12.)).child(names).child(values))
            .child(buttons)
            .when(listed, |more| more.child(note(hint, cx)))
    }

    fn computers(&self, view: &EnvironmentsView, busy: bool, cx: &mut Context<EnvironmentsSettings>) -> impl IntoElement {
        let list = if view.hosts.is_empty() {
            let install = "Install Tailscale from tailscale.com/download on this computer and on your others, sign in to the same account on each, then refresh. Without it no other computer can be reached.";
            let missing = matches!(view.local.tailscale, Some(Backend::Missing));
            let none: SharedString = if missing { tr(install, cx) } else { "No other computer yet. Add one by its Tailscale name, or set one up over ssh.".into() };
            sm().text_color(look(cx).text_secondary).child(none).into_any_element()
        } else {
            let hosts: Vec<_> = view.hosts.iter().enumerate().map(|(index, host)| self.host(index, host, view, busy, cx).into_any_element()).collect();
            div().id("hosts").role(Role::List).aria_label("Environments").flex().flex_col().gap(px(4.)).children(hosts).into_any_element()
        };
        let here = if view.remote_only { tr("Choose a remote computer", cx) } else { "This computer".into() };
        let mut choices = vec![Choice::new(LOCAL, here).disabled(view.remote_only), Choice::new(AUTO, "The least loaded computer")];
        choices.extend(view.hosts.iter().filter(|host| host.name.is_some()).map(|host| Choice::new(host.id.clone(), host.label.clone())));
        let chosen = &view.default_environment;
        let offered = [LOCAL, AUTO].contains(&chosen.as_str()) || view.hosts.iter().any(|host| host.name.is_some() && host.id == *chosen);
        if !offered {
            choices.push(Choice::new(chosen.clone(), format!("{chosen} (not offered)")));
        }
        let select = self.select("default", "Default environment", chosen.clone(), choices, |name| move |app: AppHandle| host_side::environment_default(app.state(), app.state(), name), cx);
        let hint = "Computers on your tailnet signed in as you. A session there uses that computer's files, shell and accounts.";
        Section::new("computers", "Your computers", hint)
            .child(list)
            .child(sm().flex().items_center().gap(px(8.)).child("New sessions start on").child(select))
    }

    /// The page's selects: `rounded-md border border-border bg-background px-2 py-1 text-sm`, as wide as their value.
    fn select<W: FnOnce(AppHandle) -> Result<EnvironmentsView, String> + Send + 'static>(
        &self,
        id: impl Into<gpui_kit::ElementId>,
        label: impl Into<SharedString>,
        value: String,
        choices: Vec<Choice>,
        change: impl Fn(String) -> W + 'static,
        cx: &mut Context<EnvironmentsSettings>,
    ) -> Select {
        let this = cx.weak_entity();
        let look = look(cx);
        Select::new(id, label, value)
            .options(choices)
            .on_change(move |value, _, cx| {
                let work = change(value.to_string());
                let _ = this.update(cx, |this, cx| this.change(work, cx));
            })
            .w_auto()
            .min_h(px(30.))
            .rounded(radius::MD)
            .border_color(look.border)
            .bg(look.background)
            .px(px(8.))
    }

    fn access(&self, view: &EnvironmentsView, cx: &App) -> impl IntoElement {
        let accepting = view.local.listening || matches!(view.local.service, Service::Running { .. });
        let hint = if accepting {
            "This computer's listener lets these devices start, open and message sessions here. It checks each connection with Tailscale; there is no code or token to leak."
        } else {
            "This computer accepts no session now. These devices would be let in if you turned it on."
        };
        let list = if view.devices.is_empty() {
            let running = matches!(view.local.tailscale, Some(Backend::Running));
            let none = if running { "No other device on your tailnet." } else { "Tailscale is not running, so no device can reach this computer." };
            sm().text_color(look(cx).text_secondary).child(none).into_any_element()
        } else {
            let (admitted, refused): (Vec<_>, Vec<_>) = view.devices.iter().partition(|device| device.admitted);
            let rows = admitted.into_iter().chain(refused).enumerate().map(|(index, device)| {
                let about = format!("{}{}", device.os, if device.online { "" } else { " · offline" });
                let badge = match (device.admitted, accepting) {
                    (true, true) => Badge::new("access", "Admitted").tone(Tone::Success).small().into_any_element(),
                    (true, false) => Badge::new("access", "Would be admitted").small().into_any_element(),
                    // The row is narrow and the reason may not be: the whole of it is in the tooltip.
                    (false, _) => tip(div().id("refused"), device.refused.clone().into()).child(Badge::new("access", format!("Refused: {}", device.refused)).small()).into_any_element(),
                };
                sm().id(("device", index))
                    .role(Role::ListItem)
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded(radius::MD)
                    .px(px(8.))
                    .py(px(4.))
                    .child(div().flex_1().min_w_0().flex().items_baseline().child(truncated(device.name.clone())).child(note(about, cx).ml(px(8.)).flex_none()))
                    .child(badge)
            });
            div().id("devices").role(Role::List).aria_label("Devices").flex().flex_col().gap(px(2.)).children(rows).into_any_element()
        };
        let revoke = "To take one device's access away, remove it from your tailnet in the Tailscale admin console: the listener refuses it from its next connection. To refuse every device at once, use Stop accepting above.";
        Section::new("access", "Sharing & access", hint).child(list).child(note(revoke, cx))
    }

    fn balancing(&self, view: &EnvironmentsView, cx: &mut Context<EnvironmentsSettings>) -> impl IntoElement {
        let this = cx.weak_entity();
        let switch = Switch::new("balancing-switch", view.balancing).name("Load balancing").on_change(move |enabled, _, cx| {
            let _ = this.update(cx, |this, cx| this.change(move |app| host_side::environment_balancing(app.state(), app.state(), enabled), cx));
        });
        let summary = match weight_summary(view) {
            _ if !view.balancing => "Off".into(),
            summary if summary.is_empty() => "All computers weigh the same.".into(),
            summary => summary,
        };
        let here = (!view.remote_only).then_some((LOCAL, "This computer", view.local.weight, false));
        let hosts = view.hosts.iter().filter(|host| host.name.is_some()).map(|host| (host.id.as_str(), host.label.as_str(), host.weight, host.often_offline));
        let rows: Vec<AnyElement> = here
            .into_iter()
            .chain(hosts)
            .enumerate()
            .map(|(index, (id, label, weight, often_offline))| {
                let choices = WEIGHTS.iter().map(|(value, label)| Choice::new(value.to_string(), *label)).collect();
                let id = id.to_string();
                let change = move |value: String| {
                    let id = id.clone();
                    move |app: AppHandle| host_side::environment_weight(app.state(), app.state(), id, value.parse().unwrap_or(50))
                };
                let select = self.select(("weight", index), format!("Weight of {label}"), weight.to_string(), choices, change, cx);
                let often = "Often offline: picked only when no other computer can take the session.";
                sm().flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().flex_1().min_w_0().child(truncated(label.to_string())).when(often_offline, |name| name.child(note(often, cx).truncate())))
                    .child(select)
                    .into_any_element()
            })
            .collect();
        let hint = "On this device, a new session in a folder starts on the computer with the least work for its weight, among those that used the folder before.";
        Section::new("balancing", "Load balancing", hint)
            .control(switch)
            .child(note(summary, cx))
            .when(view.balancing, |section| section.child(div().id("weights").role(Role::List).aria_label("Weights").flex().flex_col().gap(px(4.)).children(rows)))
    }
}

impl Render for EnvironmentsSettings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<EnvironmentsSettings>) -> impl IntoElement {
        let Some(view) = self.environments.data(cx).cloned() else {
            let line = sm().text_color(look(cx).text_secondary);
            return match self.environments.error(cx) {
                Some(error) => line.child(error.clone()).id("unread").role(Role::Alert),
                None => status("reading", line.child("Reading environments…")),
            };
        };
        let (busy, failed) = {
            let action = self.action.read(cx);
            (action.busy, action.error.clone())
        };
        let wrong = if self.error.is_empty() { failed } else { self.error.clone() };
        let notices = view.notices.iter().enumerate().map(|(index, notice)| problem(("notice", index), notice.clone(), cx).into_any_element());
        let above: Vec<AnyElement> = (!wrong.is_empty()).then(|| problem("problem", wrong, cx).into_any_element()).into_iter().chain(notices).collect();
        let named = view.hosts.iter().any(|host| host.name.is_some());
        div()
            .id("environments")
            .max_w(px(768.))
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(self.top(&view, cx))
            .children(above)
            .child(self.remote_only(&view, busy, cx))
            .child(self.local(&view, busy, cx))
            .child(self.computers(&view, busy, cx))
            .child(self.access(&view, cx))
            .when(named, |page| page.child(self.balancing(&view, cx)))
    }
}
