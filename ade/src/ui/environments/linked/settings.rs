//! Settings → Environments → Linked environments (`linked-hosts-settings.tsx`): the switch, the computers this one
//! links to and those linked to it, as a list or a map, an agent's requests, load balancing and pull request sharing.
//! Ending a link never waits for the switch: Forget, Revoke and Cancel work while linked environments are off, and
//! under a managed policy.

use std::collections::HashMap;
use std::future::Future;
use std::rc::Rc;
use std::time::Duration;

use ade_host::linked_hosts::{self as host_side, LinkedHostsView, Placement, RequestState};
use ade_host::shell::AppHandle;
use gpui_kit::component::input::InputEvent;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, Entity, FontWeight, Role, SharedString, StyledText, Subscription, Task, Window, div, px};

use super::data::{self, show};
use super::forms::{self, Known};
use super::layout::LOCAL;
use super::map::{Asks, LinkedMap};
use super::model::{PR_NOTE, Said, address_problem, ended, fold_weight, interval, off_note, pr_summary, several_draft, weight_summary, weight_title};
use super::requests::{card, decline};
use crate::host;
use crate::look::{look, text};
use crate::query::{self, Held};
use crate::ui::environments::confirm::{Question, confirm};
use crate::ui::environments::model::WEIGHTS;
use crate::ui::environments::parts::{Section, note, panel_text, plain, problem, rows, sm, small, status, truncated, xs};
use crate::ui::kit::alert::{self, Alert};
use crate::ui::kit::badge::Tone;
use crate::ui::kit::button::Variant;
use crate::ui::kit::input::InputState;
use crate::ui::kit::segmented_control::SegmentedControl;
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::switch::Switch;

/// The address being typed for a new route of a link.
pub(super) struct Route {
    pub text: Entity<InputState>,
    pub error: SharedString,
    _hears: Subscription,
}

pub struct LinkedHostsSettings {
    hosts: Held<LinkedHostsView>,
    /// The view the placement was asked for: a new one asks again.
    seen: Option<Rc<LinkedHostsView>>,
    placement: Option<Held<Placement>>,
    pub(super) busy: bool,
    checking: bool,
    error: SharedString,
    notice: Option<Said>,
    shows_map: bool,
    map: Entity<LinkedMap>,
    pub(super) routes: HashMap<String, Route>,
    _poll: Task<()>,
    _hears: [Subscription; 3],
}

impl LinkedHostsSettings {
    pub fn new(window: &mut Window, cx: &mut Context<LinkedHostsSettings>) -> LinkedHostsSettings {
        let hosts = data::view(cx);
        let map = cx.new(|cx| LinkedMap::new(window, cx));
        let hears = [
            cx.observe(&*hosts, |this: &mut LinkedHostsSettings, _, cx| this.changed(cx)),
            cx.observe(&map, |_, _, cx| cx.notify()),
            cx.subscribe_in(&map, window, |this, _, asks, window, cx| match asks {
                Asks::Link(target) => this.link(target.as_deref(), window, cx),
                Asks::Several(ids) => this.link_several(ids, window, cx),
            }),
        ];
        let mut page = LinkedHostsSettings {
            hosts,
            seen: None,
            placement: None,
            busy: false,
            checking: false,
            error: SharedString::default(),
            notice: None,
            shows_map: false,
            map,
            routes: HashMap::new(),
            _poll: Task::ready(()),
            _hears: hears,
        };
        page.changed(cx);
        page
    }

    /// The list changed: the placement is asked for again, and the next reading set.
    fn changed(&mut self, cx: &mut Context<LinkedHostsSettings>) {
        cx.notify();
        let Some(view) = self.hosts.data(cx).cloned() else { return };
        if self.seen.as_ref().is_some_and(|seen| Rc::ptr_eq(seen, &view)) {
            return;
        }
        self.seen = Some(view.clone());
        match &self.placement {
            _ if !view.enabled || !view.balancing => self.placement = None,
            Some(placement) => placement.update(cx, |placement, cx| placement.refetch(cx)),
            None => {
                let placement = query::query("linked-place", |app| async move { host_side::linked_hosts_place(app.state()).await }, cx);
                cx.observe(&*placement, |_, _, cx| cx.notify()).detach();
                self.placement = Some(placement);
            }
        }
        self._poll = match interval(Some(&view)) {
            None => Task::ready(()),
            Some(every) => cx.spawn(async move |_, cx| {
                cx.background_executor().timer(Duration::from_millis(every)).await;
                cx.update(data::reread);
            }),
        };
    }

    /// Runs a call that answers with the view as it is now; `fail` keeps its error, empty when there was none.
    pub(super) fn run<F: Future<Output = Result<LinkedHostsView, String>> + Send + 'static>(
        &mut self,
        work: impl FnOnce(AppHandle) -> F + Send + 'static,
        fail: impl FnOnce(&mut LinkedHostsSettings, SharedString) + 'static,
        cx: &mut Context<LinkedHostsSettings>,
    ) {
        self.busy = true;
        cx.notify();
        let changed = host::call(work, cx);
        cx.spawn(async move |this, cx| {
            let changed = changed.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match changed {
                    Ok(view) => {
                        show(view, cx);
                        fail(this, SharedString::default());
                    }
                    Err(error) => {
                        data::reread(cx);
                        fail(this, error.into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn change<F: Future<Output = Result<LinkedHostsView, String>> + Send + 'static>(&mut self, work: impl FnOnce(AppHandle) -> F + Send + 'static, cx: &mut Context<LinkedHostsSettings>) {
        self.run(work, |this, error| this.error = error, cx);
    }

    fn check(&mut self, cx: &mut Context<LinkedHostsSettings>) {
        self.checking = true;
        self.run(
            |app| async move { host_side::linked_hosts_check(app.state()).await },
            |this, error| (this.checking, this.error) = (false, error),
            cx,
        );
        // Looking at the others changes nothing here, so the rest stays usable.
        self.busy = false;
    }

    /// Hears what a dialog did.
    fn says(&self, cx: &Context<LinkedHostsSettings>) -> impl Fn(Said, &mut App) + 'static {
        let this = cx.weak_entity();
        move |said, cx| {
            let _ = this.update(cx, |this, cx| {
                this.notice = Some(said);
                cx.notify();
            });
        }
    }

    fn switch(&mut self, enabled: bool, view: &LinkedHostsView, window: &mut Window, cx: &mut Context<LinkedHostsSettings>) {
        self.notice = None;
        let used = !view.inbound.is_empty() || view.links.iter().any(|link| !ended(link));
        if enabled || !used {
            return self.change(move |app| async move { host_side::linked_hosts_enable(app.state(), enabled).await }, cx);
        }
        let question = Question {
            title: "Turn off linked environments?".into(),
            note: off_note(view).into(),
            action: "Turn off".into(),
            doing: "Turning off…".into(),
            danger: true,
            width: 32.,
        };
        let off = |_: &mut Window, cx: &mut App| {
            let off = host::call(|app| async move { host_side::linked_hosts_enable(app.state(), false).await }, cx);
            cx.spawn(async move |cx| off.await.map(|view| cx.update(|cx| show(view, cx))))
        };
        confirm(question, off, window, cx);
    }

    /// The Link dialog: empty, for a computer this one linked to before, by its address, or for one linked to this one,
    /// by its name. `target` is a computer of the map.
    pub(super) fn link(&mut self, target: Option<&str>, window: &mut Window, cx: &mut Context<LinkedHostsSettings>) {
        self.notice = None;
        let view = self.hosts.data(cx).cloned();
        let known = target.zip(view).map(|(target, view)| known(&view, target)).unwrap_or_default();
        forms::link(known, self.says(cx), window, cx);
        cx.notify();
    }

    fn link_several(&mut self, ids: &[String], window: &mut Window, cx: &mut Context<LinkedHostsSettings>) {
        self.notice = None;
        let draft = self.hosts.data(cx).map(|view| several_draft(view, ids)).unwrap_or_default();
        forms::link_several(draft, window, cx);
        cx.notify();
    }

    /// Asks before a link of `label` ends; `end` ends it and says how that went.
    pub(super) fn ends<F: Future<Output = Result<Said, String>> + Send + 'static>(
        &self,
        id: String,
        question: Question,
        end: impl Fn(AppHandle) -> F + Clone + Send + 'static,
        window: &mut Window,
        cx: &mut Context<LinkedHostsSettings>,
    ) {
        let this = cx.weak_entity();
        let run = move |_: &mut Window, cx: &mut App| {
            let (ended, this, id) = (host::call(end.clone(), cx), this.clone(), id.clone());
            cx.spawn(async move |cx| {
                let ended = ended.await;
                cx.update(|cx| {
                    data::reread(cx);
                    let said = ended?;
                    let _ = this.update(cx, |this, cx| {
                        this.notice = Some(said);
                        this.map.update(cx, |map, cx| map.forget(&id, cx));
                        cx.notify();
                    });
                    Ok(())
                })
            })
        };
        confirm(question, run, window, cx);
    }

    /// The field of a new route for each link that can have one.
    fn fields(&mut self, view: &LinkedHostsView, window: &mut Window, cx: &mut Context<LinkedHostsSettings>) {
        self.routes.retain(|id, _| view.links.iter().any(|link| link.id == *id));
        for link in view.links.iter().filter(|link| !ended(link)) {
            if self.routes.contains_key(&link.id) {
                continue;
            }
            let text = cx.new(|cx| InputState::new(window, cx).placeholder("https://its-other-name.example.ts.net"));
            let id = link.id.clone();
            let hears = cx.subscribe_in(&text, window, move |this, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => this.add_route(&id, window, cx),
                InputEvent::Change => {
                    if let Some(route) = this.routes.get_mut(&id) {
                        route.error = SharedString::default();
                    }
                    cx.notify();
                }
                _ => {}
            });
            self.routes.insert(link.id.clone(), Route { text, error: SharedString::default(), _hears: hears });
        }
    }

    pub(super) fn add_route(&mut self, id: &str, window: &mut Window, cx: &mut Context<LinkedHostsSettings>) {
        let Some(route) = self.routes.get(id) else { return };
        let address = route.text.read(cx).value().trim().to_string();
        if self.busy || address.is_empty() || !address_problem(&address).is_empty() {
            return;
        }
        self.busy = true;
        cx.notify();
        let (link, field) = (id.to_string(), route.text.clone());
        let asked = link.clone();
        let added = host::call(move |app| async move { host_side::linked_hosts_add_route(app.state(), asked, address).await }, cx);
        cx.spawn_in(window, async move |this, cx| {
            let added = added.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match added {
                    Ok(view) => {
                        show(view, cx);
                        field.update(cx, |field, cx| field.set_value("", window, cx));
                    }
                    Err(error) => {
                        data::reread(cx);
                        if let Some(route) = this.routes.get_mut(&link) {
                            route.error = error.into();
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn top(&self, view: &Rc<LinkedHostsView>, cx: &mut Context<LinkedHostsSettings>) -> impl IntoElement + use<> {
        let (this, seen) = (cx.weak_entity(), view.clone());
        let switch = Switch::new("linked", view.enabled).label("Linked environments").disabled(self.busy || !view.locked.is_empty()).on_change(move |enabled, window, cx| {
            let _ = this.update(cx, |this, cx| this.switch(enabled, &seen, window, cx));
        });
        let what = "Link other computers running Agent, such as a build box, so agents here can launch, message and wait on sessions there, each within the access you give the link. Off, this computer reaches no linked computer and answers none; the links stay.";
        let unreached = "Client access is off here, so no other computer can link to this one. This computer can still link to others.";
        let line = |words: &'static str| sm().text_color(look(cx).text_secondary).child(words);
        let locked = (!view.locked.is_empty())
            .then(|| Alert::new("locked", alert::Tone::Warning).title("Linked environments are managed on this computer").description(panel_text("policy", view.locked.clone(), cx)));
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().flex().child(switch))
            .child(line(what))
            .children(locked)
            .when(view.enabled && !view.sharing.on, |top| top.child(line(unreached)))
    }

    fn requests(&self, view: &LinkedHostsView, cx: &mut Context<LinkedHostsSettings>) -> Option<impl IntoElement + use<>> {
        let cards = view.requests.iter().filter(|request| request.state == RequestState::Pending).enumerate().map(|(index, request)| {
            let (this, id, asked, says) = (cx.weak_entity(), request.id.clone(), request.clone(), Rc::new(self.says(cx)));
            let review = move |window: &mut Window, cx: &mut App| {
                let says = says.clone();
                forms::answer(asked.clone(), move |said, cx| says(said, cx), window, cx);
            };
            let refuse = move |_: &mut Window, cx: &mut App| {
                let id = id.clone();
                let _ = this.update(cx, |this, cx| this.decline(id, cx));
            };
            card(index, request, self.busy, "", view.enabled, review, refuse, cx)
        });
        let cards: Vec<_> = cards.collect();
        let about = "An agent asked to work on another computer. It never sees a pairing code: you link the computer here, or decline.";
        (!cards.is_empty()).then(|| Section::new("requests", "Requests from agents", about).child(div().flex().flex_col().gap(px(8.)).children(cards)))
    }

    fn decline(&mut self, id: String, cx: &mut Context<LinkedHostsSettings>) {
        self.busy = true;
        cx.notify();
        let declined = decline(id, cx);
        cx.spawn(async move |this, cx| {
            let declined = declined.await;
            let _ = this.update(cx, |this, cx| {
                (this.busy, this.error) = (false, declined.err().unwrap_or_default().into());
                data::reread(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn computers(&mut self, view: &LinkedHostsView, window: &mut Window, cx: &mut Context<LinkedHostsSettings>) -> impl IntoElement + use<> {
        let off = self.busy || !view.enabled;
        let about = if view.enabled {
            format!("Each link ends after {} days unused, on both computers. Links do not chain: a computer linked to one linked here gets nothing here.", view.link_days)
        } else {
            "Off: these links wait, and no computer is reached or answered. Forget or revoke any of them here at any time.".into()
        };
        let invite = small("invite", Variant::Secondary, "Invite…").disabled(off || !view.sharing.on).on_click(|_, window, cx| forms::invite(window, cx));
        let invite = if view.sharing.on { invite } else { invite.tooltip("Turn on client access first: other computers reach this one through it.") };
        let control = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_end()
            .gap(px(8.))
            .child(
                small("check", Variant::Ghost, if self.checking { "Checking…" } else { "Check now" })
                    .disabled(off || self.checking || view.links.is_empty())
                    .on_click(cx.listener(|this, _, _, cx| this.check(cx))),
            )
            .child(invite)
            .child(small("several", Variant::Secondary, "Link several…").disabled(off).on_click(cx.listener(|this, _, window, cx| this.link_several(&[], window, cx))))
            .child(small("link", Variant::Primary, "Link…").disabled(off).on_click(cx.listener(|this, _, window, cx| this.link(None, window, cx))));
        let this = cx.weak_entity();
        let shown_as = SegmentedControl::new("shown-as", "Show computers as", ["List", "Map"], self.shows_map.into()).idle(look(cx).text_secondary).on_choose(move |chosen, _, cx| {
            let _ = this.update(cx, |this, cx| {
                this.shows_map = chosen == 1;
                cx.notify();
            });
        });
        let shown = if self.shows_map { self.mapped(view, window, cx) } else { self.listed(view, cx).into_any_element() };
        Section::new("linked-computers", "Computers", about).control(control).child(div().flex().child(shown_as)).child(shown)
    }

    fn listed(&self, view: &LinkedHostsView, cx: &mut Context<LinkedHostsSettings>) -> Div {
        let part = |title: &'static str, id: &'static str, listed: Vec<_>, none: &'static str, cx: &App| {
            let secondary = look(cx).text_secondary;
            let list = if listed.is_empty() { sm().text_color(secondary).child(none).into_any_element() } else { rows(id, title, listed, cx).into_any_element() };
            div().flex().flex_col().gap(px(4.)).child(text(div(), 500, 12., 16.).text_color(secondary).child(title)).child(list)
        };
        let links: Vec<_> = view.links.iter().map(|link| self.link_row(link, view, cx)).collect();
        let inbound: Vec<_> = view.inbound.iter().map(|inbound| self.inbound_row(inbound, view, cx)).collect();
        let waiting: Vec<_> = view.invitations.iter().map(|invitation| self.invitation_row(invitation, view, cx)).collect();
        let into = inbound.into_iter().chain(waiting).collect();
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(part("Linked from here", "links", links, "No computer yet. Link one with a pairing code made on it.", cx))
            .child(part("Linked to this computer", "inbound", into, "No computer. Invite one: it links with a code made here, and shows under Authorized clients too.", cx))
    }

    fn mapped(&mut self, view: &LinkedHostsView, window: &mut Window, cx: &mut Context<LinkedHostsSettings>) -> AnyElement {
        let focus = self.map.read(cx).focus.clone().filter(|focus| focus != LOCAL);
        let details = focus.and_then(|focus| {
            let link = view.links.iter().find(|link| link.id == focus);
            let same = |environment: &str| !environment.is_empty() && link.is_some_and(|link| link.environment == environment);
            let inbound = view.inbound.iter().filter(|inbound| focus.strip_prefix("in:") == Some(&inbound.id) || same(&inbound.environment));
            let inbound: Vec<_> = inbound.map(|inbound| self.inbound_row(inbound, view, cx)).collect();
            let shown: Vec<_> = link.map(|link| self.link_row(link, view, cx)).into_iter().chain(inbound).collect();
            (!shown.is_empty()).then(|| rows("details", "Details", shown, cx).into_any_element())
        });
        let map = self.map.clone();
        map.update(cx, |map, cx| map.draw(view, !view.enabled, details, window, cx))
    }

    /// The switch, each computer's weight, and where the next session would start.
    fn balancing(&self, view: &LinkedHostsView, cx: &mut Context<LinkedHostsSettings>) -> impl IntoElement + use<> {
        let locked = self.busy || !view.locked.is_empty();
        let this = cx.weak_entity();
        let switch = Switch::new("balance", view.balancing).name("Balance load with linked computers").disabled(locked || !view.enabled).on_change(move |enabled, _, cx| {
            let _ = this.update(cx, |this, cx| this.change(move |app| async move { host_side::linked_hosts_balance(app.state(), enabled).await }, cx));
        });
        let links = view.links.iter().filter(|link| !ended(link)).map(|link| {
            let why = match link.access.operates() {
                false => "Read only: a session never starts there.",
                true if link.often_offline => "Often offline: picked only when no other computer can take the session.",
                true => "",
            };
            (link.id.as_str(), link.label.as_str(), link.weight, link.busy, why)
        });
        let computers: Vec<_> = std::iter::once((LOCAL, "This computer", view.local_weight, view.local_busy, "")).chain(links).collect();
        let secondary = look(cx).text_secondary;
        let weights = computers.iter().enumerate().map(|(index, (id, label, weight, busy, why))| {
            let (this, id) = (cx.weak_entity(), id.to_string());
            let choices = WEIGHTS.iter().map(|(value, label)| Choice::new(value.to_string(), *label));
            let select = Select::new(("weight", index), format!("{label} load preference"), fold_weight(*weight).to_string())
                .options(choices)
                .on_change(move |value, _, cx| {
                    let (id, weight) = (id.clone(), value.parse().unwrap_or(50));
                    let _ = this.update(cx, |this, cx| this.change(move |app| async move { host_side::linked_hosts_weigh(app.state(), id, weight).await }, cx));
                })
                .disabled(locked);
            let works = if *busy > 0 { format!("{busy} working") } else { "idle".into() };
            let name = div().flex().items_baseline().child(truncated(label.to_string())).child(note(works, cx).ml(px(4.)).flex_none());
            sm().id(("computer", index))
                .role(Role::ListItem)
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().flex_1().min_w_0().child(name).when(!why.is_empty(), |name| name.child(note(*why, cx).truncate())))
                .child(plain(select, cx))
        });
        let weights: Vec<_> = weights.collect();
        let place = self.placement.as_ref().and_then(|placement| placement.data(cx).cloned()).filter(|_| view.balancing).map(|placement| {
            let on = computers.iter().find(|(id, ..)| *id == placement.id).map_or("this computer", |(_, label, ..)| *label);
            let before = "The next session would start on ";
            let end = if placement.reason.is_empty() { ".".into() } else { format!(": {}", placement.reason) };
            let named = gpui_kit::HighlightStyle { font_weight: Some(FontWeight::MEDIUM), color: Some(look(cx).foreground), ..Default::default() };
            let line = StyledText::new(format!("{before}{on}{end}")).with_highlights([(before.len()..before.len() + on.len(), named)]);
            let skipped: Vec<_> = placement.considered.iter().filter(|each| !each.skipped.is_empty()).map(|each| div().child(format!("{}: {} ({})", each.name, each.skipped, weight_title(each.weight)))).collect();
            xs().flex().flex_col().gap(px(4.)).text_color(secondary).child(status("next", div().child(line))).when(!skipped.is_empty(), |place| {
                place.child(div().id("skipped").role(Role::List).aria_label("Passed over").flex().flex_col().gap(px(2.)).children(skipped))
            })
        });
        let about = "New sessions start on the computer with the least work for its weight: this one, or a linked computer whose link may start sessions.";
        Section::new("balancing", "Load balancing with linked computers", about)
            .control(switch)
            .child(note(weight_summary(view), cx))
            .when(view.balancing, |part| part.child(div().id("weights").role(Role::List).aria_label("Weights of linked computers").flex().flex_col().gap(px(4.)).children(weights)))
            .children(place)
    }
}

fn known(view: &LinkedHostsView, target: &str) -> Known {
    if let Some(link) = view.links.iter().find(|link| link.id == target) {
        let address = link.routes.first().map(|route| route.origin.clone()).unwrap_or_default();
        return Known { address, name: link.label.clone(), access: Some(link.access), pr: link.pr };
    }
    let inbound = view.inbound.iter().find(|inbound| target.strip_prefix("in:") == Some(&inbound.id));
    Known { name: inbound.map(|inbound| inbound.label.clone()).unwrap_or_default(), ..Known::default() }
}

impl Render for LinkedHostsSettings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<LinkedHostsSettings>) -> impl IntoElement {
        let Some(view) = self.hosts.data(cx).cloned() else {
            let line = sm().text_color(look(cx).text_secondary);
            return match self.hosts.error(cx) {
                Some(error) => line.child(error.clone()).id("linked-environments").role(Role::Alert),
                None => status("linked-environments", line.child("Reading linked environments…")),
            };
        };
        self.fields(&view, window, cx);
        let look = look(cx).tokens.clone();
        let notice = self.notice.as_ref().map(|(tone, said)| {
            let color = if *tone == Tone::Warning { look.warning } else { look.text_secondary };
            status("notice", sm().text_color(color).child(said.clone()))
        });
        let error = (!self.error.is_empty()).then(|| problem("problem", self.error.clone(), cx));
        let anything = !(view.links.is_empty() && view.inbound.is_empty() && view.invitations.is_empty());
        let requests = self.requests(&view, cx);
        let top = self.top(&view, cx);
        let computers = (view.enabled || anything).then(|| self.computers(&view, window, cx));
        let balancing = view.enabled.then(|| self.balancing(&view, cx));
        let sharing = view.enabled.then(|| Section::new("sharing", "Pull request sharing", PR_NOTE).child(note(pr_summary(&view), cx)));
        // The settings' search scrolls to this id.
        div()
            .id("linked-environments")
            .role(Role::Region)
            .aria_label("Linked environments")
            .max_w(px(768.))
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(top)
            .children(notice)
            .children(error)
            .children(requests)
            .children(computers)
            .children(balancing)
            .children(sharing)
    }
}

#[cfg(test)]
mod tests {
    use ade_host::linked_hosts::{Access, Pr};

    use super::super::model::tests::linked;
    use super::*;

    #[test]
    fn a_computer_linked_before_is_linked_again_by_its_address_and_one_linked_to_this_one_by_its_name() {
        let view = linked();
        let again = known(&view, "l1");
        assert_eq!((again.address.as_str(), again.name.as_str(), again.access, again.pr), ("https://studio.example.ts.net", "Studio", Some(Access::Ask), Pr::Off));
        let back = known(&view, "in:i1");
        assert_eq!((back.address.as_str(), back.name.as_str(), back.access), ("", "Laptop", None));
    }

    #[test]
    fn turning_it_off_says_what_stops_on_both_sides() {
        assert_eq!(off_note(&linked()), "Until it is on again, agents here stop working on 1 linked computer, and 1 computer linked to this one is refused. The links stay, and can be forgotten or revoked at any time.");
    }
}
