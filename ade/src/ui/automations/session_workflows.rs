//! `/workflows` of a session (`session-workflows.tsx`): its runs with their phases, steps and logs, each with only the
//! commands the session's own server offered for it in the answer on screen.

use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use ade_host::ipc::{SessionAction, SessionReply, SessionWorkflow, SessionWorkflowStep};
use gpui_kit::TestSupportExt as _;
use gpui_kit::component::scroll::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClipboardItem, Context, FocusHandle, Focusable, KeyDownEvent, KeystrokeEvent, Role, ScrollHandle, SharedString, Subscription, Task, Window, div, relative};

use super::parts::reveal;
use crate::host;
use crate::look::page::{px, text};
use crate::look::{look, radius};
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, Initial, body};
use crate::ui::kit::overlay::Reason;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::tooltip::Keys;
use crate::ui::kit::{focus_ring, focus_visible};
use crate::ui::projects::raw::{alert, heading, mono, note, small, small_button};

/// How often a list with a live run is read again.
const EVERY: Duration = Duration::from_millis(1_200);
const SHOW: &str = "/tasks show agent ";

/// Shows what the session answered to `/workflows`, at the run `at` or the first; `closed` hears that it closed.
pub fn open(session: String, initial: Rc<SessionReply>, at: Option<&str>, closed: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) -> Handle {
    let panel = cx.new(|cx| SessionWorkflows::new(session, initial, window, cx));
    let runs = panel.read(cx).runs();
    let first = match runs.iter().find(|run| at == Some(run.id.as_str())).or(runs.first()) {
        Some(run) => panel.read(cx).places[&Place::Run(run.id.clone())].clone(),
        None => panel.read(cx).list.clone(),
    };
    let (content, asked) = (panel.clone(), panel.clone());
    let handle = Dialog::new(move |handle, _, _| div().child(Header::new(handle).title("/workflows")).child(body().child(content.clone())))
        .name("/workflows")
        .w(px(720.))
        .max_w(relative(0.94))
        .initial_focus(Initial::This(first))
        .on_ask(move |reason, window, cx| !matches!(reason, Reason::Escape) || !asked.update(cx, |panel, cx| panel.step_out(window, cx)))
        .on_close(closed)
        .open(window, cx);
    panel.update(cx, |panel, _| panel.handle = Some(handle.clone()));
    handle
}

/// Where the keyboard is in the list.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Place {
    Run(String),
    Phase(String, usize),
    Step(String, usize, usize),
}

impl Place {
    fn run(&self) -> &str {
        match self {
            Place::Run(run) | Place::Phase(run, _) | Place::Step(run, ..) => run,
        }
    }

    fn parent(&self) -> Option<Place> {
        match self {
            Place::Run(_) => None,
            Place::Phase(run, _) => Some(Place::Run(run.clone())),
            Place::Step(run, phase, _) => Some(Place::Phase(run.clone(), *phase)),
        }
    }

    /// The places beside this one, in order.
    fn siblings(&self, runs: &[SessionWorkflow]) -> Vec<Place> {
        let run = |id: &str| runs.iter().find(|run| run.id == id);
        match self {
            Place::Run(_) => runs.iter().map(|run| Place::Run(run.id.clone())).collect(),
            Place::Phase(id, _) => (0..run(id).map_or(0, |run| run.phases.len())).map(|at| Place::Phase(id.clone(), at)).collect(),
            Place::Step(id, phase, _) => {
                let steps = run(id).and_then(|run| run.phases.get(*phase)).map_or(0, |phase| phase.steps.len());
                (0..steps).map(|at| Place::Step(id.clone(), *phase, at)).collect()
            }
        }
    }

    fn first_child(&self, runs: &[SessionWorkflow]) -> Option<Place> {
        let child = match self {
            Place::Run(id) => Place::Phase(id.clone(), 0),
            Place::Phase(id, phase) => Place::Step(id.clone(), *phase, 0),
            Place::Step(..) => return None,
        };
        child.siblings(runs).into_iter().next()
    }

    fn step<'a>(&self, runs: &'a [SessionWorkflow]) -> Option<&'a SessionWorkflowStep> {
        let Place::Step(id, phase, step) = self else { return None };
        runs.iter().find(|run| run.id == *id)?.phases.get(*phase)?.steps.get(*step)
    }
}

fn is_workflow(id: &str) -> bool {
    id.strip_prefix("wf-").is_some_and(|number| !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()))
}

fn is_agent(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

/// Every operation stays on the server that supplied the run: even a key needs the matching command in this answer,
/// with the id of the agent in it.
fn offered(reply: &SessionReply, command: String) -> Option<String> {
    reply.choices.iter().any(|choice| choice.command == command).then_some(command)
}

fn on_run(reply: &SessionReply, run: &SessionWorkflow, operation: &str) -> Option<String> {
    is_workflow(&run.id).then(|| offered(reply, format!("/workflows {operation} {}", run.id))).flatten()
}

fn toggle(reply: &SessionReply, run: &SessionWorkflow) -> Option<String> {
    on_run(reply, run, if run.status == "paused" { "resume" } else { "pause" })
}

fn view_agent(reply: &SessionReply, agent: &str) -> Option<String> {
    is_agent(agent).then(|| offered(reply, format!("{SHOW}{agent}"))).flatten()
}

fn stop_agent(reply: &SessionReply, run: &SessionWorkflow, agent: &str) -> Option<String> {
    (is_agent(agent) && is_workflow(&run.id)).then(|| offered(reply, format!("/workflows stop-agent {} {agent}", run.id))).flatten()
}

struct SessionWorkflows {
    session: String,
    snapshot: Rc<SessionReply>,
    /// Where the focus is, or was last.
    selection: Option<Place>,
    places: HashMap<Place, FocusHandle>,
    list: FocusHandle,
    scroll: ScrollHandle,
    /// The place that has the focus itself, and whether it came there since the last frame and is to be brought into view.
    at: Option<Place>,
    arrived: bool,
    /// The run whose "Save" asks where to.
    saving: Option<String>,
    /// Its two answers.
    destinations: [FocusHandle; 2],
    /// What an agent of a run has said so far.
    details: Option<SharedString>,
    reading: FocusHandle,
    notice: SharedString,
    /// The list could not be read; nothing is done on what is no longer known.
    unread: Option<SharedString>,
    failure: Option<SharedString>,
    copied: bool,
    working: bool,
    fetching: Option<Task<()>>,
    next: Option<Task<()>>,
    handle: Option<Handle>,
    _tab: Subscription,
}

impl SessionWorkflows {
    fn new(session: String, snapshot: Rc<SessionReply>, window: &mut Window, cx: &mut Context<SessionWorkflows>) -> SessionWorkflows {
        let (this, of) = (cx.weak_entity(), window.window_handle());
        // Tab goes to the next control before a view hears the key.
        let _tab = cx.intercept_keystrokes(move |event: &KeystrokeEvent, window, cx| {
            if window.window_handle() == of && event.keystroke.key == "tab" && this.update(cx, |panel, cx| panel.other_destination(window, cx)).unwrap_or_default() {
                cx.stop_propagation();
            }
        });
        let mut panel = SessionWorkflows {
            session,
            snapshot,
            selection: None,
            places: HashMap::new(),
            list: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            at: None,
            arrived: false,
            saving: None,
            destinations: [cx.focus_handle().tab_stop(true), cx.focus_handle().tab_stop(true)],
            details: None,
            reading: cx.focus_handle().tab_stop(true),
            notice: "".into(),
            unread: None,
            failure: None,
            copied: false,
            working: false,
            fetching: None,
            next: None,
            handle: None,
            _tab,
        };
        panel.keep_places(cx);
        panel.plan(cx);
        panel
    }

    fn runs(&self) -> &[SessionWorkflow] {
        self.snapshot.workflows.as_deref().unwrap_or_default()
    }

    /// Every run, phase and step can have the focus; one that is gone loses its handle.
    fn keep_places(&mut self, cx: &mut Context<SessionWorkflows>) {
        let mut places = Vec::new();
        for run in self.runs() {
            places.push(Place::Run(run.id.clone()));
            for (phase, steps) in run.phases.iter().map(|phase| phase.steps.len()).enumerate() {
                places.push(Place::Phase(run.id.clone(), phase));
                places.extend((0..steps).map(|step| Place::Step(run.id.clone(), phase, step)));
            }
        }
        let mut known = std::mem::take(&mut self.places);
        self.places = places
            .into_iter()
            .map(|place| {
                let focus = known.remove(&place).unwrap_or_else(|| cx.focus_handle());
                (place, focus)
            })
            .collect();
    }

    fn take(&mut self, snapshot: Rc<SessionReply>, cx: &mut Context<SessionWorkflows>) {
        self.snapshot = snapshot;
        self.keep_places(cx);
    }

    /// The innermost place the focus is in.
    fn focused(&self, window: &Window, cx: &App) -> Option<Place> {
        let depth = |place: &Place| match place {
            Place::Run(_) => 0,
            Place::Phase(..) => 1,
            Place::Step(..) => 2,
        };
        self.places.iter().filter(|(_, focus)| focus.contains_focused(window, cx)).map(|(place, _)| place).max_by_key(|place| depth(place)).cloned()
    }

    fn active(&self) -> Option<&SessionWorkflow> {
        let runs = self.runs();
        self.selection.as_ref().and_then(|place| runs.iter().find(|run| run.id == place.run())).or(runs.first())
    }

    fn is_off(&self) -> bool {
        self.working || self.unread.is_some()
    }

    fn focus(&self, place: &Place, window: &mut Window, cx: &mut App) {
        if let Some(focus) = self.places.get(place) {
            focus.focus(window, cx);
        }
    }

    /// Reads the list again after a while, as long as something in it moves and shows.
    fn plan(&mut self, cx: &mut Context<SessionWorkflows>) {
        let live = self.runs().iter().any(|run| matches!(run.status.as_str(), "running" | "paused"));
        self.next = (live && self.details.is_none() && !self.is_off()).then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(EVERY).await;
                let _ = this.update(cx, |panel, cx| panel.fetch(cx));
            })
        });
    }

    fn fetch(&mut self, cx: &mut Context<SessionWorkflows>) {
        let session = self.session.clone();
        let asking = host::call(move |app| ade_host::ipc::session_action(app, session, SessionAction::Command, "/workflows".into()), cx);
        self.fetching = Some(cx.spawn(async move |this, cx| {
            let reply = asking.await;
            let _ = this.update(cx, |panel, cx| {
                panel.fetching = None;
                match reply {
                    Ok(reply) if reply.workflows.is_some() && reply.panel.is_none() => {
                        panel.unread = None;
                        panel.take(Rc::new(reply), cx);
                    }
                    Ok(_) => panel.unread = Some("Error: The workflow list changed. Reopen /workflows.".into()),
                    Err(error) => panel.unread = Some(error.into()),
                }
                panel.plan(cx);
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn perform(&mut self, command: Option<String>, window: &mut Window, cx: &mut Context<SessionWorkflows>) {
        let Some(command) = command.filter(|_| !self.is_off()) else { return };
        // An answer to an older question must not write over this one's.
        (self.fetching, self.next) = (None, None);
        (self.working, self.notice, self.copied, self.failure) = (true, "".into(), false, None);
        cx.notify();
        let (session, asked) = (self.session.clone(), command.clone());
        let asking = host::call(move |app| ade_host::ipc::session_action(app, session, SessionAction::Command, asked), cx);
        cx.spawn_in(window, async move |this, cx| {
            let reply = asking.await;
            let _ = this.update_in(cx, |panel, window, cx| {
                panel.working = false;
                match reply {
                    Ok(reply) if command.starts_with(SHOW) => {
                        panel.details = Some(reply.text.into());
                        panel.reading.focus(window, cx);
                    }
                    Ok(reply) => {
                        if reply.workflows.is_some() && reply.panel.is_none() {
                            panel.take(Rc::new(reply), cx);
                        } else {
                            panel.notice = reply.text.into();
                        }
                        panel.saving = None;
                    }
                    Err(error) => panel.failure = Some(error.into()),
                }
                panel.plan(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks where to save the workflow of a run, or stops asking.
    fn save(&mut self, run: &str, window: &mut Window, cx: &mut Context<SessionWorkflows>) {
        let Some(found) = self.runs().iter().find(|found| found.id == run).filter(|_| !self.is_off()) else { return };
        let (project, personal) = (on_run(&self.snapshot, found, "save"), on_run(&self.snapshot, found, "personal"));
        if project.is_none() && personal.is_none() {
            return;
        }
        if self.saving.as_deref() == Some(run) {
            self.saving = None;
        } else {
            self.saving = Some(run.into());
            self.destinations[usize::from(project.is_none())].focus(window, cx);
        }
        cx.notify();
    }

    /// Tab goes between the two places a workflow is saved to, when both are offered.
    fn other_destination(&self, window: &mut Window, cx: &mut App) -> bool {
        let run = self.saving.as_ref().and_then(|saving| self.runs().iter().find(|run| run.id == *saving));
        let Some(at) = self.destinations.iter().position(|focus| focus.is_focused(window)) else { return false };
        let both = run.is_some_and(|run| ["save", "personal"].iter().all(|operation| on_run(&self.snapshot, run, operation).is_some()));
        if both && !self.is_off() {
            self.destinations[1 - at].focus(window, cx);
        }
        both
    }

    /// Leaves the details or the question where to save.
    fn back(&mut self, window: &mut Window, cx: &mut Context<SessionWorkflows>) {
        (self.details, self.saving, self.copied) = (None, None, false);
        let place = self.selection.clone().filter(|place| self.places.contains_key(place)).or_else(|| self.active().map(|run| Place::Run(run.id.clone())));
        match place {
            // What belongs to an agent is found again; a phase gives way to its run.
            Some(place @ Place::Step(..)) => self.focus(&place, window, cx),
            Some(place) => self.focus(&Place::Run(place.run().into()), window, cx),
            None => self.list.focus(window, cx),
        }
        self.plan(cx);
        cx.notify();
    }

    /// Escape leaves the innermost thing; false when only the panel is left to close.
    fn step_out(&mut self, window: &mut Window, cx: &mut Context<SessionWorkflows>) -> bool {
        if self.saving.is_some() || self.details.is_some() {
            self.back(window, cx);
            return true;
        }
        let parent = self.focused(window, cx).and_then(|place| place.parent());
        if let Some(parent) = &parent {
            self.focus(parent, window, cx);
        }
        parent.is_some()
    }

    fn close(&self, window: &mut Window, cx: &mut App) {
        if let Some(handle) = self.handle.clone() {
            window.defer(cx, move |window, cx| handle.close(window, cx));
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<SessionWorkflows>) {
        let keys = &event.keystroke;
        if keys.modifiers.control || keys.modifiers.alt || keys.modifiers.platform || keys.modifiers.shift || self.working || crate::ui::keys::composing(keys) {
            return;
        }
        if let ("p" | "s" | "x", false) = (keys.key.as_str(), event.is_held) {
            cx.stop_propagation();
            return self.shortcut(&keys.key.clone(), window, cx);
        }
        if self.saving.is_some() {
            return;
        }
        if self.details.is_some() {
            if keys.key == "left" {
                cx.stop_propagation();
                self.back(window, cx);
            }
            return;
        }
        // A button in a place has its own keys.
        let Some(place) = self.places.iter().find(|(_, focus)| focus.is_focused(window)).map(|(place, _)| place.clone()) else { return };
        match keys.key.as_str() {
            "up" | "down" => {
                let siblings = place.siblings(self.runs());
                let at = siblings.iter().position(|sibling| *sibling == place).unwrap_or_default();
                let to = if keys.key == "up" { at.checked_sub(1) } else { Some(at + 1) };
                if let Some(to) = to.and_then(|to| siblings.get(to)) {
                    self.focus(to, window, cx);
                }
            }
            "left" => match place.parent() {
                Some(parent) => self.focus(&parent, window, cx),
                None => self.close(window, cx),
            },
            "right" | "enter" if !event.is_held => {
                if let Some(step) = place.step(self.runs()) {
                    let view = step.agent.as_ref().and_then(|agent| view_agent(&self.snapshot, agent));
                    self.perform(view, window, cx);
                } else if let Some(child) = place.first_child(self.runs()) {
                    self.focus(&child, window, cx);
                }
            }
            "right" | "enter" => {}
            _ => return,
        }
        cx.stop_propagation();
    }

    fn shortcut(&mut self, key: &str, window: &mut Window, cx: &mut Context<SessionWorkflows>) {
        self.selection = self.focused(window, cx).or(self.selection.take());
        let Some(run) = self.active().filter(|_| self.details.is_none() && !self.is_off()) else { return };
        if key == "s" {
            let id = run.id.clone();
            return self.save(&id, window, cx);
        }
        if self.saving.is_some() {
            return;
        }
        let command = match (key, self.selection.as_ref().and_then(|place| place.step(self.runs()))) {
            ("p", _) => toggle(&self.snapshot, run),
            // An agent may finish before the key is pressed: that must never stop the whole workflow instead.
            (_, Some(step)) => step.agent.as_ref().and_then(|agent| stop_agent(&self.snapshot, run, agent)),
            (_, None) => on_run(&self.snapshot, run, "stop"),
        };
        self.perform(command, window, cx);
    }

    /// A button that sends one command.
    fn does(&self, id: impl Into<gpui_kit::ElementId>, label: &'static str, variant: Variant, command: String, cx: &mut Context<SessionWorkflows>) -> Button {
        small_button(id, label, variant).disabled(self.is_off()).on_click(cx.listener(move |panel, _, window, cx| panel.perform(Some(command.clone()), window, cx)))
    }

    fn step(&self, run: &SessionWorkflow, place: Place, step: &SessionWorkflowStep, at: usize, window: &Window, cx: &mut Context<SessionWorkflows>) -> AnyElement {
        let (muted, secondary) = (look(cx).surface_muted, look(cx).text_secondary);
        let agent = step.agent.as_deref().unwrap_or_default();
        let view = view_agent(&self.snapshot, agent).map(|command| self.does("view", "View", Variant::Ghost, command, cx).name(format!("View agent {}", step.label)));
        let stop = stop_agent(&self.snapshot, run, agent)
            .map(|command| self.does("stop", "Stop", Variant::Ghost, command, cx).name(format!("Stop agent {}", step.label)).tooltip("Stop agent").tip_keys(Keys::Pressed("x".into())));
        let line = text(div(), 400, 12., 16.).id(("step", at)).role(Role::Group).data("step", at).flex().flex_wrap().items_center().gap(px(4.)).rounded(radius::MD).bg(muted).px(px(8.)).py(px(4.));
        let words = div().mr_auto().min_w_0().child(step.label.clone()).child(div().text_color(secondary).child(step.summary.clone()));
        self.placed(line, place, step.label.clone(), window, cx).child(words).children(view).children(stop).into_any_element()
    }

    /// What every place of the list has: the focus, its ring, and the way into view.
    fn placed(&self, element: gpui_kit::Stateful<gpui_kit::Div>, place: Place, name: String, window: &Window, cx: &App) -> impl IntoElement + ParentElement + use<> {
        // The focus is seen in a test only when it is given after this.
        let element = element.test_support();
        let Some(focus) = self.places.get(&place) else { return element };
        let corners = if matches!(place, Place::Run(_)) { radius::LG } else { radius::MD };
        let ring = focus_visible(focus, window).then(|| focus_ring(corners, 0., 1., cx));
        let brought = (self.arrived && self.at.as_ref() == Some(&place)).then(|| reveal(&self.scroll));
        element.relative().aria_label(name).track_focus(focus).children(brought).children(ring)
    }

    fn run(&self, at: usize, run: &SessionWorkflow, window: &mut Window, cx: &mut Context<SessionWorkflows>) -> AnyElement {
        let (border, muted, secondary) = (look(cx).border, look(cx).surface_muted, look(cx).text_secondary);
        let id = run.id.clone();
        let paused = if run.status == "paused" { "Resume" } else { "Pause" };
        let toggle = toggle(&self.snapshot, run).map(|command| self.does("toggle", paused, Variant::Secondary, command, cx).tooltip("Pause or resume").tip_keys(Keys::Pressed("p".into())));
        let stop = on_run(&self.snapshot, run, "stop")
            .map(|command| self.does("stop", "Stop", Variant::Secondary, command, cx).name("Stop workflow").tooltip("Stop workflow").tip_keys(Keys::Pressed("x".into())));
        let (project, personal) = (on_run(&self.snapshot, run, "save"), on_run(&self.snapshot, run, "personal"));
        let save = (project.is_some() || personal.is_some()).then(|| {
            small_button("save", "Save", Variant::Secondary)
                .name("Save workflow")
                .tooltip("Save workflow")
                .tip_keys(Keys::Pressed("s".into()))
                .disabled(self.is_off())
                .on_click(cx.listener(move |panel, _, window, cx| panel.save(&id, window, cx)))
        });
        let title = div().flex().items_baseline().gap(px(4.)).child(heading(3, run.name.clone(), text(div(), 500, 14., 20.))).child(mono(note(run.id.clone(), cx), cx));
        let head = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .child(div().min_w_0().child(title).child(note(run.summary.clone(), cx)))
            .child(div().flex().flex_wrap().items_center().gap(px(4.)).children(toggle).children(stop).children(save));
        let asks = (self.saving.as_ref() == Some(&run.id)).then(|| {
            let question = format!("Save workflow as /{}", run.name);
            let [first, second] = &self.destinations;
            let project = project.map(|command| self.does("project", "Project", Variant::Secondary, command, cx).track_focus(first));
            let personal = personal.map(|command| self.does("personal", "Personal", Variant::Secondary, command, cx).track_focus(second));
            let cancel = small_button("cancel", "Cancel", Variant::Ghost).on_click(cx.listener(|panel, _, _, cx| {
                panel.saving = None;
                cx.notify();
            }));
            text(div(), 400, 12., 16.)
                .id("save-as")
                .role(Role::Group)
                .aria_label(question.clone())
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .rounded(radius::MD)
                .bg(muted)
                .p(px(8.))
                .child(div().mr_auto().child(question))
                .children(project)
                .children(personal)
                .child(cancel)
        });
        let phases: Vec<AnyElement> = run
            .phases
            .iter()
            .enumerate()
            .map(|(phase, shown)| {
                let steps: Vec<_> = shown.steps.iter().enumerate().map(|(at, step)| self.step(run, Place::Step(run.id.clone(), phase, at), step, at, window, cx)).collect();
                let head = text(div(), 400, 12., 16.)
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(4.))
                    .pt(px(4.))
                    .child(heading(4, shown.title.clone(), div().font_weight(gpui_kit::FontWeight::MEDIUM)))
                    .child(div().text_color(secondary).child(shown.summary.clone()));
                let place = div().id(("phase", phase)).role(Role::Group).data("phase", phase).flex().flex_col().gap(px(4.));
                self.placed(place, Place::Phase(run.id.clone(), phase), shown.title.clone(), window, cx).child(head).children(steps).into_any_element()
            })
            .collect();
        let logs = (!run.logs.is_empty()).then(|| mono(text(div(), 400, 12., 16.), cx).child(run.logs.join("\n")));
        let relaunch =
            run.resume_from_run_id.as_ref().map(|from| text(div(), 400, 12., 16.).child(crate::ui::projects::raw::sentence("Relaunch with resumeFromRunId ", from, " to reuse finished agents.", cx)));
        let frame = div().id(("run", at)).role(Role::Region).data("run", &run.id).flex().flex_col().gap(px(8.)).rounded(radius::LG).border_1().border_color(border).p(px(12.));
        self.placed(frame, Place::Run(run.id.clone()), format!("{} {}", run.name, run.id), window, cx)
            .child(head)
            .children(asks)
            .children((!run.description.is_empty()).then(|| small(div()).child(run.description.clone())))
            .children(phases)
            .children(logs)
            .children(relaunch)
            .into_any_element()
    }
}

impl Focusable for SessionWorkflows {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.list.clone()
    }
}

impl Render for SessionWorkflows {
    fn render(&mut self, window: &mut Window, cx: &mut Context<SessionWorkflows>) -> impl IntoElement {
        self.selection = self.focused(window, cx).or(self.selection.take());
        let at = self.places.iter().find(|(_, focus)| focus.is_focused(window)).map(|(place, _)| place.clone());
        self.arrived = at != self.at;
        self.at = at;
        let content = match &self.details {
            Some(details) => {
                let words = mono(text(div(), 400, 12., 20.), cx).whitespace_normal().child(details.clone());
                let ring = focus_visible(&self.reading, window).then(|| focus_ring(radius::MD, 0., 1., cx));
                let area = ScrollArea::plain("details", ScrollbarAxis::Vertical).name("Details").min_h_0().child(words);
                div().id("reading").relative().flex().flex_col().min_h_0().track_focus(&self.reading).child(area).children(ring).into_any_element()
            }
            None => {
                let runs: Vec<_> = self.runs().iter().enumerate().map(|(at, run)| self.run(at, run, window, cx)).collect();
                let none = runs.is_empty().then(|| small(div()).child(self.snapshot.text.clone()));
                let list = div().id("runs").role(Role::Group).aria_label("Workflow runs").track_focus(&self.list).flex().flex_col().gap(px(12.)).children(none).children(runs);
                ScrollArea::plain("list", ScrollbarAxis::Vertical).track_scroll(&self.scroll).min_h(px(40.)).child(list).into_any_element()
            }
        };
        let error = self.failure.clone().or(self.unread.clone()).map(|error| alert("error", error, cx));
        let notice = (!self.notice.is_empty()).then(|| text(div(), 400, 12., 16.).id("notice").role(Role::Status).child(self.notice.clone()));
        let left = if self.details.is_some() {
            small_button("back", "Back to workflow", Variant::Secondary).on_click(cx.listener(|panel, _, window, cx| panel.back(window, cx)))
        } else {
            small_button("refresh", "Refresh", Variant::Secondary).disabled(self.working || self.fetching.is_some()).on_click(cx.listener(|panel, _, _, cx| {
                panel.failure = None;
                panel.fetch(cx);
            }))
        };
        let copy = small_button("copy", if self.copied { "Copied" } else { "Copy" }, Variant::Secondary).on_click(cx.listener(|panel, _, _, cx| {
            let words = panel.details.as_ref().map_or(panel.snapshot.text.clone(), |details| details.to_string());
            if !words.is_empty() {
                cx.write_to_clipboard(ClipboardItem::new_string(words));
                panel.copied = true;
                cx.notify();
            }
        }));
        let done = small_button("done", "Done", Variant::default()).on_click(cx.listener(|panel, _, window, cx| panel.close(window, cx)));
        let buttons = div().flex().flex_none().flex_wrap().justify_end().gap(px(8.)).child(div().mr_auto().child(left)).child(copy).child(done);
        small(div())
            .id("session-workflows")
            .on_key_down(cx.listener(|panel, event, window, cx| panel.key(event, window, cx)))
            .flex()
            .flex_col()
            .max_h(window.viewport_size().height * 0.72)
            .gap(px(12.))
            .child(content)
            .children(notice)
            .children(error)
            .child(buttons)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn reply(commands: &[&str]) -> SessionReply {
        let choices: Vec<_> = commands.iter().map(|command| json!({ "label": command, "command": command })).collect();
        let step = |label: &str, agent: &str| json!({ "label": label, "summary": "", "status": "running", "agent": agent });
        serde_json::from_value(json!({
            "text": "1 workflow", "choices": choices, "started": false, "reloading": false,
            "workflows": [{ "id": "wf-1", "name": "audit", "summary": "", "status": "running", "description": "", "logs": [],
                "phases": [{ "title": "Read", "summary": "", "steps": [step("one", "a1"), step("two", "a2")] }] }],
        }))
        .unwrap()
    }

    #[test]
    fn only_what_the_answer_offers_can_be_asked() {
        let reply = reply(&["/workflows pause wf-1", "/workflows stop-agent wf-1 a1", "/tasks show agent a2", "/workflows stop wf-2"]);
        let run = &reply.workflows.as_ref().unwrap()[0];
        assert_eq!(toggle(&reply, run).as_deref(), Some("/workflows pause wf-1"));
        assert_eq!(on_run(&reply, run, "stop"), None);
        assert_eq!(stop_agent(&reply, run, "a1").as_deref(), Some("/workflows stop-agent wf-1 a1"));
        assert_eq!(stop_agent(&reply, run, "a2"), None);
        assert_eq!(view_agent(&reply, "a2").as_deref(), Some("/tasks show agent a2"));
        assert_eq!(view_agent(&reply, "a2; rm"), None);
    }

    #[test]
    fn the_arrows_go_through_runs_phases_and_steps() {
        let reply = reply(&[]);
        let runs = reply.workflows.as_ref().unwrap();
        let run = Place::Run("wf-1".into());
        let phase = run.first_child(runs).unwrap();
        let step = phase.first_child(runs).unwrap();
        assert_eq!(step, Place::Step("wf-1".into(), 0, 0));
        assert_eq!(step.siblings(runs).len(), 2);
        assert_eq!(step.step(runs).unwrap().label, "one");
        assert_eq!((step.first_child(runs), step.parent(), run.parent()), (None, Some(phase), None));
    }
}
