//! "Continue on another machine" and the banner of a thread that moved or is moving (`environment-handoff.tsx`,
//! `handoff-window.tsx`, `move-proposal.tsx`). They drive the CLI's own `/move` over the session's connection and read
//! only its answers: the computers it lists, its question with the commands to answer it, where the thread continues, or
//! why nothing changed. They run no command of this computer and touch no file.

use std::rc::Rc;
use std::time::Duration;

use ade_core::event::{Event, MoveDestination};
use ade_host::environments::EnvironmentsView;
use ade_host::ipc;
use ade_host::window::SessionInfo;
use gpui_kit::base;
use gpui_kit::component::input::InputEvent;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, AnyWindowHandle, App, Context, Div, Entity, FontWeight, Role, SharedString, Stateful, Subscription, Task, Window, div, px};

use super::data::environments;
use super::handoff::{Command, Flow, NOTHING_CHANGED, Offer, PATH_PROBLEM, Props, Reply, Step, Surface, TITLE, TransferState, description, mode_label, transfer_state};
use super::parts::{environment_icon, footer, kept_focus, radio_dot, sm, small, turning, xs};
use crate::look::{fade, look, mono_family, radius, resting, text};
use crate::query::{self, Held};
use crate::ui::composer::attachments::Attachment;
use crate::ui::composer::queue::{Queue, queue_of};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::input::{Input, InputState};
use crate::ui::nav::{Go, Page, go};
use crate::ui::navigation::is_scratch;
use crate::ui::{data, drafts};
use crate::{host, live};

/// Whether the session can move, as its server answers.
#[derive(Clone, Debug, PartialEq)]
enum Support {
    Asking,
    /// Its turn has not finished.
    Waiting,
    Failed(SharedString),
    Known(bool),
}

/// Holds an accepted move until the reply ends; true when it does.
type Defer = Rc<dyn Fn(&Command, &mut Window, &mut App) -> bool>;

/// One move of a session, in the dialog or in the banner.
pub struct Handoff {
    session: SessionInfo,
    /// The view only reads the session, as in a window that does not control it.
    detached: bool,
    surface: Surface,
    support: Support,
    flow: Option<Flow>,
    dialog: Option<Handle>,
    defer: Option<Defer>,
    /// The folder on the other computer that lacks the project.
    path: Entity<InputState>,
    environments: Held<EnvironmentsView>,
    _asking: Task<()>,
    _hears: Vec<Subscription>,
}

/// Opens the dialog for a session. `defer` is asked before the move the owner accepted goes out, `closed` hears that
/// the owner closed the dialog.
pub fn open(session: SessionInfo, defer: Option<Defer>, closed: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) -> Handle {
    let scratch = is_scratch(&session.project);
    let view = cx.new(|cx| Handoff::new(session, false, Surface::Dialog, defer, window, cx));
    let (inside, asked, sized) = (view.clone(), view.clone(), view.clone());
    let content = move |dialog: &Handle, _: &mut Window, cx: &mut App| {
        let known = inside.read(cx).flow.is_some();
        let header = Header::new(dialog).title(TITLE);
        div().child(if known { header.description(description(scratch)) } else { header }).child(body().child(inside.clone()))
    };
    let dialog = Dialog::new(content)
        // Small while it asks the session whether it can move at all.
        .widths(move |cx| px(if sized.read(cx).flow.is_some() { 512. } else { 440. }))
        .name(TITLE)
        .on_ask(move |_, window, cx| asked.update(cx, |view, cx| view.may_close(window, cx)))
        .on_close(closed)
        .open(window, cx);
    view.update(cx, |view, cx| {
        view.dialog = Some(dialog.clone());
        view.begin(window, cx);
    });
    dialog
}

impl Handoff {
    /// The banner over a session's conversation; it draws nothing for an ordinary thread.
    pub fn banner(session: SessionInfo, detached: bool, window: &mut Window, cx: &mut Context<Handoff>) -> Handoff {
        let mut banner = Handoff::new(session, detached, Surface::Banner, None, window, cx);
        banner.begin(window, cx);
        let list = data::sessions(cx);
        // A new state from the session server starts the banner over.
        banner._hears.push(cx.observe_in(&list, window, move |this, list, window, cx| {
            let next = list.read(cx).data.as_ref().and_then(|list| list.iter().find(|session| session.id == this.session.id)).cloned();
            let Some(next) = next else { return };
            let changed = transfer_state(next.transfer.as_ref()) != transfer_state(this.session.transfer.as_ref()) || next.private != this.session.private;
            this.session = next;
            if changed {
                this.flow = None;
                this.begin(window, cx);
            }
        }));
        banner
    }

    fn new(session: SessionInfo, detached: bool, surface: Surface, defer: Option<Defer>, window: &mut Window, cx: &mut Context<Handoff>) -> Handoff {
        let environments = environments(cx);
        let path = cx.new(|cx| InputState::new(window, cx));
        let hears = vec![
            query::watch(&environments, cx),
            cx.subscribe(&path, |_, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify()
                }
            }),
        ];
        Handoff { session, detached, surface, support: Support::Asking, flow: None, dialog: None, defer, path, environments, _asking: Task::ready(()), _hears: hears }
    }

    fn may_change(&self) -> bool {
        !self.detached && !matches!(transfer_state(self.session.transfer.as_ref()), Some(TransferState::Moved(_) | TransferState::Unreadable))
    }

    /// Asks whether the session can move, unless its state says it already did, and starts the flow with the answer.
    fn begin(&mut self, window: &mut Window, cx: &mut Context<Handoff>) {
        let ordinary = self.session.transfer.as_ref().is_none_or(|transfer| transfer_state(Some(transfer)).is_none());
        if self.surface == Surface::Banner && ordinary {
            return cx.notify();
        }
        if !self.may_change() {
            return self.know(false, window, cx);
        }
        // A banner stands without waiting; its buttons come with the answer.
        if self.surface == Surface::Banner {
            self.know(false, window, cx);
        }
        self.support = Support::Asking;
        cx.notify();
        // Only the dialog a user opened waits for the turn to end.
        let wait = self.surface == Surface::Dialog && self.defer.is_none();
        let id = self.session.id.clone();
        self._asking = cx.spawn_in(window, async move |this, cx| {
            loop {
                let id = id.clone();
                let Ok(asked) = this.update(cx, |_, cx| host::call(move |app| ipc::session_handoff_status(app, id, Some(wait)), cx)) else { return };
                let answer = asked.await;
                let waits = this.update_in(cx, |this, window, cx| {
                    match answer {
                        Ok(Some(capable)) => this.know(capable, window, cx),
                        Ok(None) => this.support = Support::Waiting,
                        Err(error) => this.support = Support::Failed(error.into()),
                    }
                    cx.notify();
                    this.support == Support::Waiting
                });
                if !matches!(waits, Ok(true)) {
                    return;
                }
                cx.background_executor().timer(Duration::from_millis(750)).await;
            }
        });
    }

    fn know(&mut self, capable: bool, window: &mut Window, cx: &mut Context<Handoff>) {
        self.support = Support::Known(capable);
        let mut flow = Flow::new(Props {
            scratch: self.surface == Surface::Dialog && is_scratch(&self.session.project),
            capable,
            owner: !self.detached && self.session.private != Some(true),
            transfer: self.session.transfer.clone(),
            surface: self.surface,
        });
        let first = if self.surface == Surface::Dialog { flow.start() } else { None };
        self.flow = Some(flow);
        self.send(first, window, cx);
    }

    /// Does `press` on the flow and sends the command it gives.
    fn press(&mut self, press: impl FnOnce(&mut Flow) -> Option<Command>, window: &mut Window, cx: &mut Context<Handoff>) {
        let command = self.flow.as_mut().and_then(press);
        self.send(command, window, cx);
    }

    fn send(&mut self, command: Option<Command>, window: &mut Window, cx: &mut Context<Handoff>) {
        cx.notify();
        let Some(command) = command else {
            if self.flow.as_ref().is_some_and(|flow| *flow.step() == Step::Closed) {
                self.shut(window, cx);
            }
            return;
        };
        let confirms = command.text.starts_with("/move confirm ");
        if confirms && self.defer.clone().is_some_and(|defer| defer(&command, window, cx)) {
            return self.shut(window, cx);
        }
        // What was typed goes along with the conversation.
        let saved = if confirms { drafts::flush(cx) } else { Task::ready(Ok(())) };
        // The view stays until the answer: a question that comes after its dialog closed must still be cancelled.
        let (this, id) = (cx.entity(), self.session.id.clone());
        cx.spawn_in(window, async move |_, cx| {
            let answer = match saved.await {
                Ok(()) => match cx.update(|_, cx| host::call(move |app| ipc::session_handoff(app, id, command.text, Some(command.options.into())), cx)) {
                    Ok(asked) => asked.await.map(Reply::from),
                    Err(_) => return,
                },
                Err(error) => Err(error),
            };
            let _ = this.update_in(cx, |this, window, cx| {
                // A lost answer can mean a pending move: the state is read again, the command is never repeated.
                query::invalidate("sessions", cx);
                this.press(|flow| flow.answer(answer), window, cx);
            });
        })
        .detach();
    }

    /// Whether the dialog may close now, after what closing it sends.
    fn may_close(&mut self, window: &mut Window, cx: &mut Context<Handoff>) -> bool {
        let Some(flow) = &mut self.flow else { return true };
        let (may, command) = flow.dismiss();
        self.send(command, window, cx);
        may
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Handoff>) {
        if self.may_close(window, cx) {
            self.shut(window, cx);
        }
    }

    fn shut(&mut self, window: &mut Window, cx: &mut Context<Handoff>) {
        if let Some(dialog) = self.dialog.take() {
            window.defer(cx, move |window, cx| dialog.close(window, cx));
        }
    }

    /// This device's name for a computer the session lists, or the session's own name for it.
    fn label(&self, host: &str, cx: &App) -> String {
        let label = self.environments.data(cx).and_then(|view| view.hosts.iter().find(|entry| entry.name.as_deref().unwrap_or(&entry.id) == host)).map(|entry| entry.label.clone());
        label.filter(|label| !label.is_empty()).unwrap_or_else(|| host.into())
    }

    fn machine_icon(&self, host: &str, size: f32, cx: &App) -> impl IntoElement + use<> {
        let entry = self.environments.data(cx).and_then(|view| view.hosts.iter().find(|entry| entry.name.as_deref().unwrap_or(&entry.id) == host));
        environment_icon(entry.map_or("", |entry| &entry.icon), "desktop", size)
    }

    fn allowed(&self) -> bool {
        self.support == Support::Known(true) && self.session.private != Some(true)
    }

    fn button(&self, id: &'static str, label: impl Into<SharedString>, press: impl Fn(&mut Flow) -> Option<Command> + 'static, cx: &mut Context<Handoff>) -> Button {
        small(id, Variant::Primary, label).on_click(cx.listener(move |this, _, window, cx| this.press(&press, window, cx)))
    }

    fn closes(&self, label: &'static str, cx: &mut Context<Handoff>) -> Button {
        small("close", Variant::Secondary, label).on_click(cx.listener(|this, _, window, cx| this.close(window, cx)))
    }

    fn opens(&self, destination: &MoveDestination, variant: Variant, cx: &mut Context<Handoff>) -> Button {
        let label = format!("Open on {}", self.label(&destination.host, cx));
        let destination = destination.clone();
        small("open", variant, label).on_click(cx.listener(move |this, _, window, cx| {
            if this.surface == Surface::Dialog {
                this.close(window, cx);
            }
            open_destination(destination.clone(), window, cx);
        }))
    }

    /// The dialog's body for one step of the move.
    fn panel(&self, step: &Step, window: &mut Window, cx: &mut Context<Handoff>) -> AnyElement {
        let muted = look(cx).text_muted;
        let end = || footer().mt(px(16.));
        let said = |id: &'static str, alert: bool| div().id(id).role(if alert { Role::Alert } else { Role::Status }).flex().flex_col();
        match step {
            Step::Listing => div().child(busy("Asking your computers…", cx)).child(end().child(self.closes("Cancel", cx)).child(small("move", Variant::Primary, "Move thread").disabled(true))),
            Step::Pick(offer) => {
                let label = offer.chosen.as_ref().map_or("Move thread".into(), |host| format!("Move to {}", self.label(host, cx)));
                let go = self.button("move", label, Flow::go, cx).disabled(offer.chosen.is_none());
                self.offer(offer, window, cx).child(end().child(self.closes("Cancel", cx)).child(go))
            }
            Step::Asking { host, normal } => {
                let there = self.label(host, cx);
                let (line, label) = if *normal {
                    ("Asking to make this a normal thread…".into(), "Make it a normal thread".into())
                } else {
                    (format!("Preparing the move to {there}…"), format!("Move to {there}"))
                };
                div().child(busy(line, cx)).child(end().child(self.closes("Cancel", cx)).child(small("move", Variant::Primary, label).disabled(true)))
            }
            Step::Confirm { question, .. } => {
                div().child(question.text.clone()).child(end().child(self.button("decline", question.cancel.label.clone(), Flow::decline, cx).variant(Variant::Secondary)).child(self.button(
                    "accept",
                    question.accept.label.clone(),
                    Flow::accept,
                    cx,
                )))
            }
            Step::Moving { host, normal } => {
                let line = if *normal { "Making this a normal thread…".into() } else { format!("Moving to {}…", self.label(host, cx)) };
                div().child(busy(line, cx)).child(end().child(self.closes("Cancel", cx).disabled(true)))
            }
            Step::Moved { text, destination } => {
                let there = self.label(&destination.host, cx);
                let line = if text.is_empty() { format!("Moved the conversation to {there}.") } else { text.clone() };
                div().child(said("moved", false).gap(px(8.)).child(line).child(arrived(destination, &there, cx))).child(end().child(self.closes("Done", cx)).child(self.opens(
                    destination,
                    Variant::Primary,
                    cx,
                )))
            }
            Step::Missing { host, text, problem } => {
                let empty = self.path.read(cx).value().trim().is_empty();
                let at = |press: fn(&mut Flow, &str) -> Option<Command>| {
                    cx.listener(move |this, _, window, cx| {
                        let path = this.path.read(cx).value();
                        this.press(|flow| press(flow, &path), window, cx);
                    })
                };
                let (checkout, project) = (at(Flow::use_checkout), at(Flow::add_project));
                div()
                    .child(said("missing", true).text_color(look(cx).danger).child(text.clone()))
                    .child(
                        div().mt(px(12.)).child(
                            Input::new(&self.path, format!("Project folder on {}", self.label(host, cx)))
                                .labelled()
                                .description("Enter an absolute path on the destination computer.")
                                .error(problem.then_some(PATH_PROBLEM)),
                        ),
                    )
                    .child(
                        end()
                            .child(self.button("back", "Back", Flow::back, cx).variant(Variant::Secondary))
                            .child(small("checkout", Variant::Secondary, "Use this checkout").disabled(empty).on_click(checkout))
                            .child(small("add-project", Variant::Primary, "Add project and move").disabled(empty).on_click(project)),
                    )
            }
            Step::Pending { host, text } => {
                let there = self.label(host, cx);
                let line = if text.is_empty() { format!("The move to {there} is not confirmed yet.") } else { text.clone() };
                let hint = format!("Check the transfer to ask {there} for its receipt. Nothing will be sent again.");
                let check = self.allowed().then(|| self.button("check", "Check transfer", Flow::check, cx));
                div()
                    .child(said("pending", !text.is_empty()).gap(px(4.)).child(line).when(text.is_empty(), |said| said.child(div().text_color(muted).child(hint))))
                    .child(end().child(self.closes("Close", cx)).children(check))
            }
            Step::Failed { text, .. } => div()
                .child(said("failed", true).gap(px(4.)).child(div().text_color(look(cx).danger).child(text.clone())).child(div().text_color(muted).child(NOTHING_CHANGED)))
                .child(end().child(self.closes("Close", cx)).child(self.button("retry", "Try again", Flow::retry, cx))),
            Step::Done(text) => div().child(said("done", false).child(text.clone())).child(end().child(self.closes("Close", cx)).child(self.button("retry", "Try again", Flow::retry, cx))),
            Step::Owner => div().child("Only the window that controls this session can move it.").child(end().child(self.closes("Close", cx))),
            Step::Update => {
                let here = self.session.remote_host.as_deref().unwrap_or("this computer");
                div().child(format!("Update Agent on {here} to move this thread.")).child(end().child(self.closes("Close", cx)))
            }
            Step::Continues(destination) => {
                let there = self.label(&destination.host, cx);
                div().child(said("continues", false).child(format!("This thread continues on {there}. This copy is read-only."))).child(end().child(self.closes("Done", cx)).child(self.opens(
                    destination,
                    Variant::Primary,
                    cx,
                )))
            }
            Step::Unreadable => {
                div().child(said("unreadable", true).child("This thread's transfer state is unreadable. Check the original session before continuing.")).child(end().child(self.closes("Close", cx)))
            }
            Step::Limited(mode) => {
                let mode = mode_label(mode);
                let normal = self.allowed().then(|| self.button("normal", "Make it a normal thread", Flow::normal, cx));
                let limited = format!("This thread was moved here with limited access. It runs at most in {mode} mode until you make it a normal thread.");
                div()
                    .child(div().flex().flex_col().gap(px(4.)).child(limited).child(div().text_color(muted).child("Make this a normal thread on its host before moving it again.")))
                    .child(end().child(self.closes("Close", cx)).children(normal))
            }
            Step::Closed => div(),
        }
        .into_any_element()
    }

    /// The computers as radios, named and drawn as this device knows them, or how to get one.
    fn offer(&self, offer: &Offer, window: &mut Window, cx: &mut Context<Handoff>) -> Div {
        let look = look(cx).tokens.clone();
        if offer.targets.is_empty() {
            let settings = cx.listener(|this, _: &gpui_kit::ClickEvent, window, cx| {
                this.close(window, cx);
                go(Go::Page(Page::Settings(Some("Environments".into()))), window, cx);
            });
            let link = base::Button::new("manage").accessibility_label("Add one in Settings").cursor_pointer().text_color(look.foreground).underline().on_click(settings).child("Add one in Settings");
            let setup = ["Your other computers need Tailscale with your login and the agent listener, which ", "agent service install", " sets up."];
            let setup = gpui_kit::StyledText::new(setup.concat()).with_font_family_overrides([(setup[0].len()..setup[0].len() + setup[1].len(), mono_family(cx))]);
            return div()
                .child(div().flex().flex_wrap().gap_x(px(4.)).text_color(look.text_muted).child(offer.text.clone()).child(link))
                .child(xs().mt(px(8.)).text_color(look.text_muted).child(setup));
        }
        let this = cx.weak_entity();
        let count = offer.targets.len();
        let targets = offer.targets.iter().enumerate().map(|(index, host)| {
            let chosen = offer.chosen.as_ref() == Some(host);
            let focus = kept_focus(("machine-focus", index), window, cx);
            let label = self.label(host, cx);
            let (this, name) = (this.clone(), host.clone());
            base::Radio::new(("machine", index))
                .checked(chosen)
                .set_position(index + 1, count)
                .accessibility_label(label.clone())
                .track_focus(&focus)
                .on_change(move |_, _, window, cx| {
                    let _ = this.update(cx, |this, cx| {
                        this.press(
                            |flow| {
                                flow.choose(&name);
                                None
                            },
                            window,
                            cx,
                        )
                    });
                })
                .flex()
                .items_start()
                .gap(px(10.))
                .child(radio_dot(("machine-dot", index), chosen, &focus, window, cx))
                .child(
                    text(div(), 500, 14., 20.)
                        .flex()
                        .min_w_0()
                        .items_center()
                        .gap(px(6.))
                        .child(div().flex_none().child(self.machine_icon(host, 14., cx)))
                        .child(div().min_w_0().truncate().child(label)),
                )
        });
        let machines = base::RadioGroup::new("machines").aria_label("Machine to continue on").flex().flex_col().gap(px(12.)).children(targets.collect::<Vec<_>>());
        let limits = if is_scratch(&self.session.project) {
            "Up to 10,000 files and 50 MiB. Environment files, node_modules and private keys stay here."
        } else {
            "Up to 50 MiB. Ignored files and private credentials stay here."
        };
        div().child(machines).child(xs().mt(px(12.)).text_color(look.text_muted).child(limits))
    }

    /// The banner for one step of its flow.
    fn notice(&self, step: &Step, cx: &mut Context<Handoff>) -> Option<AnyElement> {
        let quiet = |id: &'static str, label: SharedString, press: fn(&mut Flow) -> Option<Command>, cx: &mut Context<Handoff>| self.button(id, label, press, cx).variant(Variant::Ghost);
        let say = |glyph: &str| Notice { icon: icon(glyph, 16.).into_any_element(), danger: false, alert: false, title: None, detail: None, actions: Vec::new() };
        let turns = || turning("loader-circle", 16.).into_any_element();
        let notice = match step {
            Step::Continues(destination) | Step::Moved { destination, .. } => Notice {
                icon: self.machine_icon(&destination.host, 16., cx).into_any_element(),
                title: Some(format!("This thread continues on {}", self.label(&destination.host, cx))),
                detail: Some("This copy is read-only.".into_any_element()),
                actions: vec![self.opens(destination, Variant::Ghost, cx)],
                ..say("info")
            },
            Step::Pending { host, text } => {
                let there = self.label(host, cx);
                let detail = if text.is_empty() { format!("Check whether {there} received it; nothing is sent again.") } else { text.clone() };
                let icon = if text.is_empty() { self.machine_icon(host, 16., cx).into_any_element() } else { icon("triangle-alert", 16.).into_any_element() };
                let check = self.allowed().then(|| quiet("check", "Check transfer".into(), Flow::check, cx));
                Notice {
                    icon,
                    alert: !text.is_empty(),
                    title: Some(format!("Transfer to {there} not confirmed")),
                    detail: Some(detail.into_any_element()),
                    actions: check.into_iter().collect(),
                    ..say("info")
                }
            }
            Step::Unreadable => {
                Notice { title: Some("This thread's transfer state is unreadable".into()), detail: Some("Check the original session before continuing.".into_any_element()), ..say("triangle-alert") }
            }
            Step::Limited(mode) => Notice {
                title: Some("This thread was moved here with limited access".into()),
                detail: Some(format!("It runs at most in {} mode until you make it a normal thread.", mode_label(mode)).into_any_element()),
                actions: self.allowed().then(|| quiet("normal", "Make it a normal thread".into(), Flow::normal, cx)).into_iter().collect(),
                ..say("info")
            },
            Step::Asking { .. } => Notice { icon: turns(), title: Some("Asking to make this a normal thread…".into()), ..say("info") },
            Step::Moving { host, normal } => {
                let line = if *normal { "Making this a normal thread…".into() } else { format!("Checking the transfer to {}…", self.label(host, cx)) };
                Notice { icon: turns(), title: Some(line), ..say("info") }
            }
            Step::Confirm { question, .. } => Notice {
                detail: Some(sm().text_color(look(cx).foreground).child(question.text.clone()).into_any_element()),
                actions: vec![quiet("decline", question.cancel.label.clone().into(), Flow::decline, cx), self.button("accept", question.accept.label.clone(), Flow::accept, cx)],
                ..say("info")
            },
            Step::Failed { text, .. } | Step::Missing { text, .. } => {
                // `retry` of a banner only ever goes back to the thread's state, which a missing project does too.
                let back = if matches!(step, Step::Failed { .. }) { Flow::retry } else { Flow::back };
                Notice { danger: true, alert: true, title: Some(text.clone()), actions: vec![quiet("back", "Back".into(), back, cx)], ..say("circle-alert") }
            }
            Step::Done(text) => Notice { title: Some(text.clone()), ..say("circle-check") },
            _ => return None,
        };
        Some(notice.draw(cx).into_any_element())
    }
}

/// An icon, what happened, and its actions, over the thread.
struct Notice {
    icon: AnyElement,
    danger: bool,
    alert: bool,
    title: Option<String>,
    detail: Option<AnyElement>,
    actions: Vec<Button>,
}

impl Notice {
    fn draw(self, cx: &App) -> impl IntoElement {
        let look = look(cx);
        let (border, color) = if self.danger { (fade(look.danger, 0.32), look.danger) } else { (look.border, look.text_secondary) };
        let titled = self.title.is_some();
        let words = div()
            .id("words")
            .role(if self.alert { Role::Alert } else { Role::Status })
            .flex_1()
            .min_w_0()
            .children(self.title.map(|title| div().font_weight(FontWeight::MEDIUM).child(title)))
            .children(self.detail.map(|detail| xs().when(titled, |detail| detail.mt(px(4.))).text_color(look.text_secondary).child(detail)));
        let actions = (!self.actions.is_empty()).then(|| div().flex().flex_none().flex_wrap().items_center().justify_end().gap(px(4.)).children(self.actions));
        let card = sm()
            .flex()
            .items_start()
            .gap(px(10.))
            .rounded(radius::CONTROL)
            .border_1()
            .border_color(border)
            .bg(look.surface)
            .p(px(12.))
            .shadow(resting())
            .child(div().flex().flex_none().h(px(20.)).w(px(16.)).items_center().justify_center().text_color(color).child(self.icon))
            .child(words)
            .children(actions);
        div().id("transfer").role(Role::Region).aria_label("Thread transfer").mx_auto().w_full().max_w(px(768.)).px(px(12.)).pt(px(12.)).child(card)
    }
}

fn busy(line: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    let line = div().min_w_0().child(line.into());
    sm().id("busy").role(Role::Status).flex().items_center().gap(px(8.)).text_color(look(cx).text_muted).child(div().flex_none().child(turning("loader-circle", 14.))).child(line)
}

/// Where a moved thread continues and what the other computer did with it.
fn arrived(destination: &MoveDestination, there: &str, cx: &App) -> Div {
    let look = look(cx);
    // `font-mono text-xs text-foreground` inside a line of the body; a run has no size of its own here.
    let mixed = |before: &str, code: &str, after: String| {
        let range = before.len()..before.len() + code.len();
        gpui_kit::StyledText::new(format!("{before}{code}{after}"))
            .with_highlights([(range.clone(), gpui_kit::HighlightStyle { color: Some(look.foreground), ..Default::default() })])
            .with_font_family_overrides([(range, mono_family(cx))])
    };
    let detached = "Its branch is in use there or it had none, so the new worktree starts without a branch, on the thread's commit.";
    let branches = destination.branches.as_ref().filter(|branches| !branches.is_empty());
    let mode = destination.max_mode.as_ref().map(|mode| format!("It runs at most in {} mode there until you make it a normal thread on {there}.", mode_label(mode)));
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .text_color(look.text_muted)
        .child(mixed("Continues in ", &destination.cwd, format!(" on {there}.")))
        .when(destination.scratch, |about| about.child("It has its own folder under No project there."))
        .when(destination.detached == Some(true), |about| about.child(detached))
        .children(branches.map(|branches| mixed("Its subagents' branches came along: ", &branches.join(", "), ".".into())))
        .children(mode)
}

impl Render for Handoff {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Handoff>) -> impl IntoElement {
        let step = self.flow.as_ref().map(|flow| flow.step().clone());
        if self.surface == Surface::Banner {
            return div().children(step.and_then(|step| self.notice(&step, cx)));
        }
        if let Some(step) = step {
            return div().child(self.panel(&step, window, cx));
        }
        let cancel = Button::new("cancel").variant(Variant::Ghost).label("Cancel").on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        let retry = |cx: &mut Context<Handoff>| Button::new("retry").variant(Variant::Secondary).label("Retry").on_click(cx.listener(|this, _, window, cx| this.begin(window, cx)));
        let line = |line: SharedString, alert| div().id("support").role(if alert { Role::Alert } else { Role::Status }).child(line);
        match self.support.clone() {
            Support::Failed(error) => div().child(line(error, true)).child(div().flex().child(retry(cx)).child(cancel)),
            Support::Waiting => div().child(line("Waiting for the current turn to finish. You can choose a machine afterward.".into(), false)).child(div().flex().child(cancel)),
            _ => div().child(line("Checking this session…".into(), false)).child(div().flex().child(cancel)),
        }
    }
}

/// Opens the session a receipt names. The receipt is only a destination: the session is looked up on that computer.
fn open_destination(destination: MoveDestination, window: &mut Window, cx: &mut App) {
    let host = Some(destination.host).filter(|host| host != "local");
    let opened = host::call(move |app| async move { ade_host::cli_sessions::open_cli_session(app.state(), app.state(), host, destination.session, None).await }, cx);
    window
        .spawn(cx, async move |cx| {
            let opened = opened.await;
            let _ = cx.update(|window, cx| match opened {
                Ok(id) => {
                    for key in ["sessions", "sidebar", "cli-sessions"] {
                        query::invalidate(key, cx);
                    }
                    go(Go::Session(id), window, cx);
                }
                Err(error) => {
                    let failed = format!("Could not open the destination. Reconnect and open it from the original thread. {error}");
                    go(Go::Problem(failed.into()), window, cx);
                }
            });
        })
        .detach();
}

#[derive(serde::Deserialize)]
struct Signal {
    session: String,
    state: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Offer,
    Review,
    Waiting,
    Moving,
}

/// The agent's suggestion to continue a thread on another machine, over its composer (`move-proposal.tsx`). It is
/// transient. Only this window holds the confirmation, and only after the owner has reviewed the scope and pressed
/// Move thread.
pub struct MoveProposal {
    session: String,
    stage: Option<Stage>,
    /// The reply that suggested the move has ended.
    ready: bool,
    accepted: Option<Command>,
    /// Which suggestion this is: what was started for an older one ends without effect.
    round: usize,
    /// The dialog of the review, and its window.
    review: Option<(Handle, AnyWindowHandle)>,
    /// The messages that wait for the agent: one of them cancels the move, as a sent one does.
    queue: Entity<Queue<Attachment>>,
    _hears: [Subscription; 3],
}

impl MoveProposal {
    pub fn new(session: String, window: &mut Window, cx: &mut Context<MoveProposal>) -> MoveProposal {
        let signals = host::on_in("move-proposal", window, cx, |this: &mut MoveProposal, signal: Signal, window, cx| {
            if signal.session != this.session {
                return;
            }
            match signal.state.as_str() {
                _ if this.queued(cx) => this.cancel(cx),
                "offer" => {
                    this.cancel(cx);
                    this.stage = Some(Stage::Offer);
                }
                "ready" if this.stage.is_some() && !this.ready => {
                    this.ready = true;
                    if let Some(command) = this.accepted.clone() {
                        this.go(command, window, cx);
                    }
                }
                "cancel" => this.cancel(cx),
                _ => {}
            }
            cx.notify();
        });
        // A message, and a rewind, make the suggestion old.
        let records = live::on_every(cx, |this, updates, cx| {
            if updates.iter().any(|update| update.session == this.session && matches!(update.record.event, Event::User { .. } | Event::Replay)) {
                this.cancel(cx);
            }
        });
        let queue = queue_of::<Attachment>(&session, cx);
        let waits = cx.observe(&queue, |this, _, cx| {
            if this.queued(cx) {
                this.cancel(cx);
            }
        });
        MoveProposal { session, stage: None, ready: false, accepted: None, round: 0, review: None, queue, _hears: [signals, records, waits] }
    }

    #[cfg(test)]
    pub fn offered(session: &str, window: &mut Window, cx: &mut Context<MoveProposal>) -> MoveProposal {
        MoveProposal { stage: Some(Stage::Offer), ..MoveProposal::new(session.into(), window, cx) }
    }

    fn queued(&self, cx: &App) -> bool {
        let queue = self.queue.read(cx);
        !queue.entries.is_empty() || queue.editing.is_some()
    }

    /// Forgets the suggestion.
    fn cancel(&mut self, cx: &mut Context<MoveProposal>) {
        if self.stage.take().is_some() {
            (self.ready, self.accepted) = (false, None);
            self.round += 1;
            if let Some((dialog, window)) = self.review.take() {
                cx.defer(move |cx| drop(window.update(cx, |_, window, cx| dialog.close(window, cx))));
            }
            cx.notify();
        }
    }

    /// The owner turned it down: a confirmation already given is taken back.
    fn dismiss(&mut self, cx: &mut Context<MoveProposal>) {
        if let Some(command) = self.accepted.take() {
            let id = self.session.clone();
            let text = command.text.replace("/move confirm ", "/move cancel ");
            host::call(move |app| ipc::session_handoff(app, id, text, Some(Default::default())), cx).detach();
        }
        self.cancel(cx);
    }

    fn review(&mut self, window: &mut Window, cx: &mut Context<MoveProposal>) {
        let Some(session) = data::session(&self.session, cx) else { return };
        self.stage = Some(Stage::Review);
        cx.notify();
        let (held, closed, round) = (cx.weak_entity(), cx.weak_entity(), self.round);
        // The move goes out now when the reply has ended, and with its end when it has not.
        let defer: Defer = Rc::new(move |command, _, cx| {
            held.update(cx, |this, cx| {
                // Cancelled meanwhile: nothing is sent any more.
                if this.round != round {
                    return true;
                }
                if this.ready {
                    return false;
                }
                (this.accepted, this.stage) = (Some(command.clone()), Some(Stage::Waiting));
                cx.notify();
                true
            })
            .unwrap_or(true)
        });
        let closed = move |_: &mut Window, cx: &mut App| {
            let _ = closed.update(cx, |this, cx| {
                if this.round == round && this.stage == Some(Stage::Review) {
                    this.dismiss(cx);
                }
            });
        };
        let me = cx.weak_entity();
        window.defer(cx, move |window, cx| {
            let dialog = open(session, Some(defer), closed, window, cx);
            let _ = me.update(cx, |this, _| this.review = Some((dialog, window.window_handle())));
        });
    }

    fn go(&mut self, command: Command, window: &mut Window, cx: &mut Context<MoveProposal>) {
        self.stage = Some(Stage::Moving);
        let (round, id, saved) = (self.round, self.session.clone(), drafts::flush(cx));
        cx.spawn_in(window, async move |this, cx| {
            let saved = saved.await;
            // A message may have cancelled it while the drafts were saved.
            let asked = this.update(cx, |this, cx| saved.map(|()| (this.round == round).then(|| host::call(move |app| ipc::session_handoff(app, id, command.text, Some(command.options.into())), cx))));
            let moved = match asked {
                Ok(Ok(Some(asked))) => asked.await.and_then(|reply| match reply.moved {
                    Some(true) => Ok(()),
                    _ if reply.text.is_empty() => Err("Could not move the thread. Review the destination again.".into()),
                    _ => Err(reply.text),
                }),
                Ok(Ok(None)) => Ok(()),
                Ok(Err(error)) => Err(error),
                Err(_) => return,
            };
            let _ = this.update_in(cx, |this, window, cx| {
                if let Err(error) = moved {
                    go(Go::Problem(error.into()), window, cx);
                }
                if this.round == round {
                    this.cancel(cx);
                }
                query::invalidate("sessions", cx);
            });
        })
        .detach();
    }
}

impl Render for MoveProposal {
    fn render(&mut self, _: &mut Window, cx: &mut Context<MoveProposal>) -> impl IntoElement {
        let line = match self.stage {
            Some(Stage::Offer) => "The agent suggests continuing this thread on another machine.",
            Some(Stage::Waiting) => "The thread will move after this reply. Sending a message cancels the move.",
            Some(Stage::Moving) => "Moving the thread…",
            Some(Stage::Review) | None => return div().into_any_element(),
        };
        let decline = if self.stage == Some(Stage::Waiting) { "Cancel move" } else { "Decline" };
        sm().id("move-proposal")
            .role(Role::Region)
            .aria_label("Suggested move")
            .mx(px(16.))
            .my(px(8.))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .rounded(px(8.))
            .border_1()
            .border_color(look(cx).border)
            .p(px(12.))
            .child(div().id("line").role(Role::Status).flex_1().child(line))
            .when(self.stage != Some(Stage::Moving), |row| row.child(small("decline", Variant::Secondary, decline).on_click(cx.listener(|this, _, _, cx| this.dismiss(cx)))))
            .when(self.stage == Some(Stage::Offer), |row| row.child(small("choose", Variant::Primary, "Choose machine").on_click(cx.listener(|this, _, window, cx| this.review(window, cx)))))
            .into_any_element()
    }
}
