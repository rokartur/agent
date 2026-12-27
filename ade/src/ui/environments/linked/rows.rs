//! The rows of the computers this one links to, of those linked to it, and of the invitations that wait
//! (`linked-hosts-views.tsx`).

use ade_host::linked_hosts::{self as host_side, InboundView, InvitationView, LinkView, LinkedHostsView, Pr, RouteView, Status};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, Role, SharedString, Stateful, Window, div, px};

use super::data::show;
use super::forms::pr_select;
use super::model::{self, address_problem, ended, forget_note, forgotten_notice, inbound_status, invitation_left, plural, pr_sharing, revoke_note, since, until};
use super::session::show_sessions;
use super::settings::LinkedHostsSettings;
use crate::host;
use crate::look::{look, text};
use crate::ui::environments::confirm::Question;
use crate::ui::environments::naming::{Naming, name};
use crate::ui::environments::parts::{code, environment_icon, note, sm, small, truncated, xs};
use crate::ui::kit::badge::{Badge, Tone};
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::input::Input;
use crate::ui::kit::tooltip::tip;

/// A badge that says more under the pointer.
fn told(id: &'static str, badge: Badge, about: &'static str) -> impl IntoElement {
    tip(div().id(id), about.into()).child(badge)
}

fn row(id: String, label: SharedString) -> Stateful<Div> {
    div().id(SharedString::from(id)).aria_label(label).flex().flex_col().px(px(12.)).py(px(8.))
}

/// `flex flex-wrap items-center gap-2`.
fn line() -> Div {
    div().flex().flex_wrap().items_center().gap(px(8.))
}

/// `text-xs font-medium text-secondary`.
fn heading(words: &'static str, cx: &gpui_kit::App) -> Div {
    text(div(), 500, 12., 16.).text_color(look(cx).text_secondary).child(words)
}

impl LinkedHostsSettings {
    fn does(&self, id: impl Into<gpui_kit::ElementId>, variant: Variant, label: &'static str, off: bool, does: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static, cx: &mut Context<Self>) -> Button {
        small(id, variant, label).disabled(off).on_click(cx.listener(move |this, _, window, cx| does(this, window, cx)))
    }

    /// A computer this one links to: its name and icon, how it stands, its routes, pull request sharing and what can
    /// be done with it.
    pub(super) fn link_row(&self, link: &LinkView, view: &LinkedHostsView, cx: &mut Context<Self>) -> Stateful<Div> {
        let (tone, stands) = model::link_status(link);
        let gone = ended(link);
        // A change of this computer's own settings waits only for a managed policy; what reaches the computer needs
        // linked environments on. Forgetting needs neither: a link can always be ended.
        let locked = self.busy || !view.locked.is_empty();
        let off = self.busy || !view.enabled;
        let state = match (link.status, link.expires_in_days) {
            (Status::Reachable, Some(days)) => format!("Expires in {}", plural(days.into(), "day")),
            (Status::Reachable, None) => "Reachable".into(),
            (Status::Unchecked, _) => "Not checked".into(),
            (Status::Unreachable, _) => "Not answering".into(),
            (Status::Failing, _) => "Failing".into(),
            (Status::Expired, _) => "Expired".into(),
            (Status::Revoked, _) => "Revoked".into(),
        };
        let own = (!link.own_label.is_empty() && link.own_label != link.label).then(|| note(format!("calls itself {}", link.own_label), cx).ml(px(4.)).truncate());
        let top = line()
            .child(environment_icon(&link.icon, "desktop", 16.))
            .child(text(div(), 500, 14., 20.).flex_1().min_w_0().flex().items_baseline().child(truncated(link.label.clone())).children(own))
            .child(Badge::new("state", state).tone(tone).small())
            .child(told("access", Badge::new("badge", link.access.title()).tone(Tone::Info).small(), "What agents here may do there"))
            .when(link.often_offline, |top| top.child(told("offline", Badge::new("badge", "Often offline").small(), "Picked for a new session only when no other computer can take it.")));
        let says = (link.status != Status::Reachable || link.expires_in_days.is_some())
            .then(|| sm().text_color(if tone == Tone::Danger { look(cx).danger } else { look(cx).text_secondary }).child(stands));
        let mut facts = vec![format!("Linked {}", since(link.created, view.now))];
        if link.reached > 0 {
            facts.push(format!("Last reached {}", since(link.reached, view.now)));
        }
        if link.started > 0 {
            facts.push(format!("{} started there", plural(link.started.into(), "session")));
        }
        if link.busy > 0 {
            facts.push(format!("{} working now", link.busy));
        }
        if !gone {
            facts.push(format!("Ends {} unless used", until(link.expires, view.now)));
        }
        let sharing = (!gone).then(|| {
            let (tone, says) = pr_sharing(link);
            let (this, id) = (cx.weak_entity(), link.id.clone());
            let share = move |pr: Pr, cx: &mut gpui_kit::App| {
                let id = id.clone();
                let _ = this.update(cx, |this, cx| this.change(move |app| async move { host_side::linked_hosts_share_prs(app.state(), id, pr).await }, cx));
            };
            let color = if tone == Tone::Warning { look(cx).warning } else { look(cx).text_secondary };
            line()
                .child(heading("Pull requests", cx))
                .child(pr_select(format!("Pull request sharing with {}", link.label), link.pr, locked, share, cx))
                .child(xs().text_color(color).child(says))
        });
        let label = &link.label;
        let (id, again, renamed, forgotten) = (link.id.clone(), link.id.clone(), link.clone(), link.clone());
        let first = if gone {
            self.does("again", Variant::Primary, "Link again", off, move |this, window, cx| this.link(Some(&again), window, cx), cx)
        } else {
            let link = link.clone();
            self.does("sessions", Variant::Secondary, "Sessions", off, move |_, window, cx| show_sessions(&link, window, cx), cx)
        };
        
        let buttons = div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .child(first)
            .child(self.does("rename", Variant::Ghost, "Rename", locked, move |_, window, cx| rename(&renamed, window, cx), cx).name(format!("Rename {label}")))
            .child(self.does("forget", Variant::Danger, "Forget", self.busy, move |this, window, cx| this.forget(&forgotten, window, cx), cx).name(format!("Forget {label}")));
        row(id, label.clone().into())
            .gap(px(8.))
            .child(top)
            .children(says)
            .child(note(facts.join(" · "), cx))
            .child(self.routes(link, locked, off, cx))
            .children(sharing)
            .child(buttons)
    }

    fn routes(&self, link: &LinkView, locked: bool, off: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let last = link.routes.len().saturating_sub(1);
        let routes: Vec<_> = link.routes.iter().enumerate().map(|(at, route)| self.route(link, at, last, route, locked, cx).into_any_element()).collect();
        let field = self.routes.get(&link.id).filter(|_| !ended(link)).map(|route| {
            let typed = route.text.read(cx).value();
            let hint = address_problem(&typed);
            let ready = !typed.trim().is_empty() && hint.is_empty();
            let wrong = if route.error.is_empty() { hint.into() } else { route.error.clone() };
            let id = link.id.clone();
            div()
                .flex()
                .flex_wrap()
                .items_end()
                .gap(px(8.))
                .child(div().flex_1().min_w(px(224.)).child(Input::new(&route.text, format!("Another address of {}", link.label)).disabled(off).error((!wrong.is_empty()).then_some(wrong))))
                .child(self.does("add-route", Variant::Secondary, "Add route", off || !ready, move |this, window, cx| this.add_route(&id, window, cx), cx))
        });
        let how = format!("Each look tries every route at once and uses the first that answers as {}. A route that does not answer is passed over.", link.label);
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(heading("Routes", cx))
            .child(div().id("routes").role(Role::List).aria_label(format!("Routes to {}", link.label)).flex().flex_col().gap(px(4.)).children(routes))
            .children(field)
            .child(note(how, cx))
    }

    fn route(&self, link: &LinkView, at: usize, last: usize, route: &RouteView, locked: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let moves = |to: usize| {
            let (id, order) = (link.id.clone(), link.routes.iter().map(|route| route.origin.clone()).collect::<Vec<_>>());
            move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                let (id, mut order) = (id.clone(), order.clone());
                order.swap(at, to);
                this.change(move |app| async move { host_side::linked_hosts_reorder_routes(app.state(), id, order).await }, cx);
            }
        };
        let origin = &route.origin;
        let (id, removed) = (link.id.clone(), origin.clone());
        let remove = move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            let (id, origin) = (id.clone(), removed.clone());
            this.change(move |app| async move { host_side::linked_hosts_remove_route(app.state(), id, origin).await }, cx);
        };
        line()
            .id(("route", at))
            .role(Role::ListItem)
            .child(code("origin", origin.clone(), cx).flex_1())
            .when(route.in_use, |row| row.child(Badge::new("in-use", "In use").tone(Tone::Success).small()))
            .when(route.refused, |row| row.child(told("refused", Badge::new("badge", "Refused").tone(Tone::Danger).small(), "That computer refused the link's key at this address.")))
            .child(self.does("up", Variant::Ghost, "Up", locked || at == 0, moves(at.saturating_sub(1)), cx).name(format!("Try {origin} sooner")))
            .child(self.does("down", Variant::Ghost, "Down", locked || at == last, moves(at + 1), cx).name(format!("Try {origin} later")))
            .child(self.does("remove", Variant::Ghost, "Remove", locked || last == 0, remove, cx).name(format!("Remove {origin}")))
    }

    fn forget(&mut self, link: &LinkView, window: &mut Window, cx: &mut Context<Self>) {
        let question = Question {
            title: format!("Forget {}?", link.label).into(),
            note: forget_note(&link.label).into(),
            action: "Forget".into(),
            doing: "Forgetting…".into(),
            danger: true,
            width: 32.,
        };
        let id = link.id.clone();
        let end = move |app: ade_host::shell::AppHandle| {
            let id = id.clone();
            async move { host_side::linked_hosts_forget(app.state(), id).await.map(|forgotten| forgotten_notice(&forgotten)) }
        };
        self.ends(link.id.clone(), question, end, window, cx);
    }

    fn revoke(&mut self, inbound: &InboundView, window: &mut Window, cx: &mut Context<Self>) {
        let question = Question {
            title: format!("Revoke {}?", inbound.label).into(),
            note: revoke_note(&inbound.label).into(),
            action: "Revoke".into(),
            doing: "Revoking…".into(),
            danger: true,
            width: 32.,
        };
        let (id, said) = (inbound.id.clone(), format!("Revoked {}. Agents there no longer work here.", inbound.label));
        let end = move |app: ade_host::shell::AppHandle| {
            let (id, said) = (id.clone(), said.clone());
            async move { host_side::linked_hosts_revoke_inbound(app.state(), id).await.map(|_| (Tone::Success, said)) }
        };
        self.ends(format!("in:{}", inbound.id), question, end, window, cx);
    }

    /// A computer linked to this one: what it may do here, when it was used, its pull request sharing, and Revoke.
    pub(super) fn inbound_row(&self, inbound: &InboundView, view: &LinkedHostsView, cx: &mut Context<Self>) -> Stateful<Div> {
        let locked = self.busy || !view.locked.is_empty();
        let label = &inbound.label;
        let revoked = inbound.clone();
        let (this, id) = (cx.weak_entity(), inbound.id.clone());
        let share = move |pr: Pr, cx: &mut gpui_kit::App| {
            let id = id.clone();
            let _ = this.update(cx, |this, cx| this.change(move |app| async move { host_side::linked_hosts_inbound_pr(app.state(), id, pr).await }, cx));
        };
        let id = inbound.id.clone();
        let stop = move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            let id = id.clone();
            this.change(move |app| async move { host_side::linked_hosts_withdraw_settings(app.state(), id).await }, cx);
        };
        let settings = inbound.settings.then(|| {
            let stop = self.does("stop", Variant::Ghost, "Stop", locked, stop, cx).name(format!("Stop {label} from changing settings")).tooltip("It is allowed again only with a new pairing code.");
            line().child(note("May change this computer's settings", cx)).child(stop)
        });
        row(format!("in:{}", inbound.id), label.clone().into())
            .gap(px(4.))
            .child(
                line()
                    .child(environment_icon("", "laptop", 16.))
                    .child(text(truncated(label.clone()), 500, 14., 20.).flex_1())
                    .child(told("access", Badge::new("badge", inbound.access.title()).tone(Tone::Info).small(), "What agents there may do here"))
                    .child(self.does("revoke", Variant::Danger, "Revoke", self.busy, move |this, window, cx| this.revoke(&revoked, window, cx), cx).name(format!("Revoke {label}"))),
            )
            .child(note(inbound_status(inbound, view.now), cx))
            .child(line().child(heading("Pull requests", cx)).child(pr_select(format!("Pull request sharing with {label}"), inbound.pr, locked, share, cx)))
            .children(settings)
    }

    /// An invitation that waits for its computer. Its code is not here: it was shown once, as it was made.
    pub(super) fn invitation_row(&self, invitation: &InvitationView, view: &LinkedHostsView, cx: &mut Context<Self>) -> Stateful<Div> {
        let name = if invitation.label.is_empty() { "Pairing code".to_string() } else { invitation.label.clone() };
        let id = invitation.id.clone();
        let cancel = move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            let id = id.clone();
            this.change(move |app| async move { host_side::linked_hosts_cancel_invite(app.state(), id).await }, cx);
        };
        line()
            .id(SharedString::from(format!("invitation:{}", invitation.id)))
            .aria_label(name.clone())
            .px(px(12.))
            .py(px(8.))
            .child(text(truncated(name.clone()), 500, 14., 20.).flex_1())
            .child(Badge::new("waiting", "Waiting").tone(Tone::Info).small())
            .child(Badge::new("access", invitation.access.title()).small())
            .child(note(invitation_left(invitation, view.now), cx))
            .child(self.does("cancel", Variant::Ghost, "Cancel", self.busy, cancel, cx).name(format!("Cancel {name}")))
    }
}

fn rename(link: &LinkView, window: &mut Window, cx: &mut gpui_kit::App) {
    let naming = Naming {
        title: format!("Rename {}", link.label).into(),
        about: "A name and an icon on this computer. That computer keeps its own name.".into(),
        hint: Some("Empty, it shows the name that computer gives itself.".into()),
        label: if link.label == link.own_label { String::new() } else { link.label.clone() },
        own: if link.own_label.is_empty() { link.label.clone() } else { link.own_label.clone() }.into(),
        icon: link.icon.clone(),
        fallback: "desktop",
        width: 32.,
    };
    let id = link.id.clone();
    let save = move |label: String, icon: String, cx: &mut gpui_kit::App| {
        let id = id.clone();
        let saved = host::call(move |app| async move { host_side::linked_hosts_describe(app.state(), id, label, icon).await }, cx);
        cx.spawn(async move |cx| saved.await.map(|view| cx.update(|cx| show(view, cx))))
    };
    name(naming, save, window, cx);
}
