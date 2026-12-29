//! The Workflows page (`automations-workflows.tsx`): the saved scripts, their runs, and the runs that wait for the user.
//! A run is a session that is asked to run the script, so the session shows what it does; this page starts runs, answers
//! the questions they stop on, resumes and cancels them. Workflows are a Labs feature: nothing starts while they are off.

use std::sync::Mutex;
use std::time::Duration;

use ade_core::store::Store;
use ade_host::automations as host_automations;
use ade_host::automations::model::{Definition, Question, Run, RunStatus, Settings, SettingsPatch, View};
use ade_host::ipc::Sessions;
use gpui_kit::TestSupportExt as _;
use gpui_kit::base;
use gpui_kit::component::input::InputEvent;
use gpui_kit::component::scroll::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, FocusHandle, Focusable, KeyDownEvent, Role, ScrollHandle, SharedString, Stateful, Subscription, Task, Window, div};
use serde_json::Value;

use super::dialogs;
use super::model::{cause_label, checkpoint, choice_for_digit, folder_name, format_when, move_selection, needs_you, open_question, run_detail, workflow_status};
use super::parts::{self, Fails, act, clock, confirm, definitions, empty_note, failure_alert, group, head, now, quiet, row, row_main, row_title, section, told};
use super::webhooks::code_block;
use crate::i18n::tr_with;
use crate::look::elements::Asks;
use crate::look::page::{px, text};
use crate::look::{Look, look, page_width, radius};
use crate::query::{self, Held};
use crate::ui::data;
use crate::ui::kit::alert::{Alert, Tone as AlertTone};
use crate::ui::kit::badge::Badge;
use crate::ui::kit::button::Variant;
use crate::ui::kit::input::Input;
use crate::ui::kit::kbd::Kbd;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::tooltip::{Keys, tip};
use crate::ui::kit::{focus_ring, focus_visible};
use crate::ui::nav::{Go, go, shown};
use crate::ui::projects::raw::{Details, Text, heading, mono, note, small, small_button, status};
use crate::ui::tabs::TabContent;

/// From this width the list and the run stand side by side.
const WIDE: f32 = 832.;
/// How much of a linked session shows, and how often a live one is read again.
const LINES: usize = 40;
const LINKED: Duration = Duration::from_millis(2_500);
/// Scripts can be made, changed or removed by another editor while their list shows.
const SCRIPTS: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shown {
    Needs,
    Runs,
    Definitions,
}

pub struct WorkflowsPage {
    focus: FocusHandle,
    pub(super) project: String,
    pub(super) agent: Vec<String>,
    view: Held<View>,
    runs: Held<Vec<Run>>,
    pub(super) definitions: Held<Vec<Definition>>,
    tab: Option<Shown>,
    selected: Option<String>,
    /// The answer picked for the question of a run, before it is sent; what is written beside it is in `reason`.
    pick: Option<(String, String)>,
    reason: Text,
    /// The run `reason` is written for.
    reason_of: Option<String>,
    linked: bool,
    session: Option<Linked>,
    failure: Option<SharedString>,
    scroll: ScrollHandle,
    /// The selection moved by a key and is to be brought into view.
    reveal: bool,
    _reading: Option<Task<()>>,
    _clock: Task<()>,
    _watching: [Subscription; 3],
}

impl Fails for WorkflowsPage {
    fn set_failure(&mut self, failure: Option<SharedString>) {
        self.failure = failure;
    }
}

impl TabContent for WorkflowsPage {}

impl Focusable for WorkflowsPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl WorkflowsPage {
    pub fn new(project: Option<String>, window: &mut Window, cx: &mut Context<WorkflowsPage>) -> WorkflowsPage {
        let (view, runs, definitions) = (parts::view(cx), parts::runs(None, cx), definitions(cx));
        let chat = shown(window, cx).read(cx).session.clone().and_then(|id| data::session(&id, cx));
        let _watching = [query::watch(&view, cx), query::watch(&runs, cx), query::watch(&definitions, cx)];
        let reason = Text::new("", "", window, cx, |page: &mut WorkflowsPage, event, _, window, cx| match event {
            InputEvent::Change => cx.notify(),
            InputEvent::PressEnter { .. } => page.send_picked(window, cx),
            _ => {}
        });
        WorkflowsPage {
            focus: cx.focus_handle(),
            project: project.unwrap_or_default(),
            agent: chat.map(|chat| chat.command).unwrap_or_default(),
            view,
            runs,
            definitions,
            tab: None,
            selected: None,
            pick: None,
            reason,
            reason_of: None,
            linked: false,
            session: None,
            failure: None,
            scroll: ScrollHandle::new(),
            reveal: false,
            _reading: None,
            _clock: clock(cx),
            _watching,
        }
    }

    fn all(&self, cx: &App) -> Vec<Run> {
        self.runs.data(cx).map(|runs| runs.to_vec()).unwrap_or_default()
    }

    /// The page opens on what needs the user, when anything does.
    fn tab(&self, cx: &App) -> Shown {
        self.tab.unwrap_or_else(|| if needs_you(&self.all(cx)).is_empty() { Shown::Runs } else { Shown::Needs })
    }

    fn listed(&self, cx: &App) -> Vec<Run> {
        match self.tab(cx) {
            Shown::Needs => needs_you(&self.all(cx)),
            Shown::Runs => self.all(cx),
            Shown::Definitions => Vec::new(),
        }
    }

    fn current<'a>(&self, listed: &'a [Run]) -> Option<&'a Run> {
        listed.iter().find(|run| Some(&run.id) == self.selected.as_ref()).or(listed.first())
    }

    pub(super) fn show_run(&mut self, run: String, cx: &mut Context<WorkflowsPage>) {
        (self.tab, self.selected) = (Some(Shown::Runs), Some(run));
        cx.notify();
    }

    fn open_tab(&mut self, tab: Shown, cx: &mut Context<WorkflowsPage>) {
        self.tab = Some(tab);
        self._reading = (tab == Shown::Definitions).then(|| {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(SCRIPTS).await;
                    if this.update(cx, |page, cx| page.definitions.update(cx, |query, cx| query.refetch(cx))).is_err() {
                        return;
                    }
                }
            })
        });
        cx.notify();
    }

    fn picked(&self, run: &Run) -> Option<&str> {
        self.pick.as_ref().filter(|(of, _)| *of == run.id).map(|(_, choice)| choice.as_str())
    }

    fn pick(&mut self, run: &str, choice: &str, cx: &mut Context<WorkflowsPage>) {
        self.pick = Some((run.into(), choice.into()));
        cx.notify();
    }

    /// The picked answer, when nothing is missing from it.
    fn ready(&self, run: &Run, question: &Question, cx: &App) -> Option<String> {
        let picked = self.picked(run)?;
        let needs_reason = question.choices.iter().any(|choice| choice.value == picked && choice.require_reason);
        (!needs_reason || !self.reason.value(cx).trim().is_empty()).then(|| picked.into())
    }

    fn send_picked(&mut self, _: &mut Window, cx: &mut Context<WorkflowsPage>) {
        let listed = self.listed(cx);
        let Some(run) = self.current(&listed) else { return };
        if let Some(choice) = open_question(run).and_then(|question| self.ready(run, question, cx)) {
            self.answer(run.id.clone(), Some(choice), cx);
        }
    }

    /// Answers the question of a run, or takes it back with no choice.
    fn answer(&mut self, run: String, choice: Option<String>, cx: &mut Context<WorkflowsPage>) {
        let reason = choice.as_ref().map(|_| self.reason.value(cx).trim().to_string()).filter(|reason| !reason.is_empty());
        let what = if choice.is_none() { "Withdrawing the question" } else { "Answering" };
        self.change(
            what,
            move |app| host_automations::workflow_run_answer(app, run, choice, reason),
            |page, cx| {
                page.pick = None;
                page.reason_of = None;
                cx.notify();
            },
            cx,
        );
    }

    fn change<T: Send + 'static, F: Future<Output = Result<T, String>> + Send + 'static>(
        &self,
        what: &'static str,
        call: impl FnOnce(ade_host::shell::AppHandle) -> F + Send + 'static,
        done: impl FnOnce(&mut WorkflowsPage, &mut Context<WorkflowsPage>) + 'static,
        cx: &mut Context<WorkflowsPage>,
    ) {
        let page = cx.entity();
        // The page hears of what went wrong itself, so it starts once this listener is over.
        cx.defer(move |cx| {
            let doing = act(&page, what, call, cx);
            cx.spawn(async move |cx| {
                if doing.await.is_ok() {
                    page.update(cx, done);
                }
            })
            .detach();
        });
    }

    fn ask_cancel(&self, run: &Run, window: &mut Window, cx: &mut Context<WorkflowsPage>) {
        let (page, id) = (cx.entity(), run.id.clone());
        let stop = move |_: &mut Window, cx: &mut App| {
            let id = id.clone();
            let stopping = act(&page, "Stopping the run", move |app| host_automations::workflow_run_cancel(app, id, Some("Stopped from the Workflows page.".into())), cx);
            cx.spawn(async move |_| stopping.await.is_ok())
        };
        confirm(format!("Stop {}?", run.title), "Its session's turn is stopped and the run ends as cancelled. The session keeps what was done.", "Stop run", stop, window, cx);
    }

    fn ask_delete(&self, definition: &Definition, window: &mut Window, cx: &mut Context<WorkflowsPage>) {
        let (page, file) = (cx.entity(), definition.file.clone());
        let delete = move |_: &mut Window, cx: &mut App| {
            let file = file.clone();
            let deleting = act(&page, "Deleting the workflow", move |app| host_automations::workflow_definition_delete(app, file), cx);
            cx.spawn(async move |_| deleting.await.is_ok())
        };
        let about = "The script is removed from Agent's data folder. Runs it already made stay in the list.";
        confirm(format!("Delete {}?", definition.file), about, "Delete workflow", delete, window, cx);
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<WorkflowsPage>) {
        let keys = &event.keystroke;
        if keys.modifiers.control || keys.modifiers.alt || keys.modifiers.platform {
            return;
        }
        let typing = self.reason.state.focus_handle(cx).is_focused(window);
        if keys.key == "escape" {
            cx.stop_propagation();
            if typing {
                window.focus(&self.focus.clone(), cx)
            } else {
                go(Go::Panes, window, cx)
            }
            return;
        }
        if typing || self.tab(cx) == Shown::Definitions {
            return;
        }
        let listed = self.listed(cx);
        let Some(current) = self.current(&listed) else { return };
        let at = listed.iter().position(|run| run.id == current.id);
        let moved = move_selection(at, &keys.key, listed.len());
        if moved != at
            && let Some(run) = moved.and_then(|moved| listed.get(moved))
        {
            (self.selected, self.reveal) = (Some(run.id.clone()), true);
            cx.stop_propagation();
            return cx.notify();
        }
        if keys.key == "l" && current.session.is_some() {
            self.linked = !self.linked;
            cx.stop_propagation();
            return cx.notify();
        }
        let question = open_question(current);
        if let Some(choice) = question.and_then(|question| choice_for_digit(question, &keys.key)) {
            cx.stop_propagation();
            return self.pick(&current.id, choice, cx);
        }
        // Enter on a button is the button's.
        if keys.key == "enter" && !event.is_held && self.focus.is_focused(window) {
            cx.stop_propagation();
            if question.is_some() && self.picked(current).is_some() {
                self.send_picked(window, cx);
            } else if let Some(session) = current.session.clone() {
                go(Go::Session(session), window, cx);
            }
        }
    }

    fn tabs(&self, waiting: usize, tab: Shown, window: &mut Window, cx: &mut Context<WorkflowsPage>) -> impl IntoElement + use<> {
        let look = look(cx);
        let (border, foreground, secondary) = (look.border, look.foreground, look.text_secondary);
        let needs = if waiting > 0 { format!("Needs you ({waiting})") } else { "Needs you".into() };
        let tabs = [(Shown::Needs, needs), (Shown::Runs, "All runs".to_string()), (Shown::Definitions, "Definitions".to_string())];
        let buttons = tabs.into_iter().enumerate().map(|(at, (id, label))| {
            let on = tab == id;
            let focus = window.use_keyed_state(("workflow-tab-focus", at), cx, |_, cx| cx.focus_handle()).read(cx).clone();
            let ring = focus_visible(&focus, window).then(|| focus_ring(px(0.), 1., 1., cx));
            text(base::Button::new(("workflow-tab", at)), 400, 13., 18.)
                .role(Role::Tab)
                .track_focus(&focus)
                .accessibility_label(label.clone())
                .aria_selected(on)
                .relative()
                .mb(px(-1.))
                .px(px(10.))
                .pt(px(6.))
                .pb(px(6.))
                .border_b_2()
                .border_color(if on { foreground } else { gpui_kit::transparent_black() })
                .text_color(if on { foreground } else { secondary })
                .hover(move |style| style.text_color(foreground))
                .on_click(cx.listener(move |page, _, _, cx| page.open_tab(id, cx)))
                .child(label)
                .children(ring)
        });
        let buttons: Vec<_> = buttons.collect();
        // The line of the chosen tab covers the list's, which as a border would be drawn over it.
        let line = div().absolute().left_0().right_0().bottom_0().h(px(1.)).bg(border);
        div().id("workflow-tabs").role(Role::TabList).aria_label("Workflows").relative().flex().gap(px(4.)).pb(px(1.)).child(line).children(buttons)
    }

    /// A run of the list; the selected one comes into view when a key moved to it.
    fn run(&self, at: usize, run: &Run, selected: bool, cx: &mut Context<WorkflowsPage>) -> AnyElement {
        let look = look(cx);
        let (muted, accent) = (look.surface_muted, look.accent);
        let (label, tone) = workflow_status(run);
        let id = run.id.clone();
        let reveal = (selected && self.reveal).then(|| parts::reveal(&self.scroll));
        let words = div().flex_1().min_w_0().child(text(div(), 500, 13., 18.).truncate().child(run.title.clone())).child(quiet(run_detail(run, now()), cx).truncate());
        text(div(), 400, 13., 18.)
            .id(("workflow-run", at))
            .role(Role::ListBoxOption)
            .aria_label(run.title.clone())
            .aria_selected(selected)
            .relative()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(16.))
            .py(px(8.))
            .hover(move |style| style.bg(muted))
            .when(selected, |line| line.bg(muted).child(div().absolute().left_0().top_0().bottom_0().w(px(2.)).bg(accent)))
            .on_click(cx.listener(move |page, _, _, cx| {
                page.selected = Some(id.clone());
                cx.notify();
            }))
            .child(words)
            .child(Badge::new(("run-status", at), label).tone(tone).small())
            .children(reveal)
            .test_support()
            .into_any_element()
    }

    fn question(&self, run: &Run, question: &Question, cx: &mut Context<WorkflowsPage>) -> Stateful<Div> {
        let look = look(cx);
        let (background, border, foreground, secondary, muted) = (look.background, look.border, look.foreground, look.text_secondary, look.surface_muted);
        let picked = self.picked(run).map(String::from);
        let ready = self.ready(run, question, cx);
        let kind = question.kind_label.clone().filter(|label| !label.is_empty()).map(|label| note(label, cx));
        let until = question.expires_at.filter(|at| *at > 0).map(|at| note(tr_with("Without an answer by {time}, the run goes on.", &[("time", &format_when(at))], cx), cx));
        let mut asked = div()
            .id("question")
            .role(Role::Group)
            .aria_label("Question")
            .child(Asks)
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(12.))
            .rounded(px(10.))
            .bg(muted)
            .children(kind)
            .child(text(div(), 500, 14., 20.).child(question.title.clone()))
            .children(until);
        if question.field.is_none() {
            return asked.child(small(div()).text_color(secondary).child("This question is a form with more than one field. Answer it in the run's session."));
        }
        let choices: Vec<_> = question
            .choices
            .iter()
            .enumerate()
            .map(|(at, choice)| {
                let on = picked.as_ref() == Some(&choice.value);
                let (id, value) = (run.id.clone(), choice.value.clone());
                let about = Some(choice.description.clone()).filter(|about| !about.is_empty()).map(|about| quiet(about, cx));
                text(base::Button::new(("choice", at)), 400, 13., 18.)
                    .accessibility_label(choice.value.clone())
                    .selected(on)
                    .flex()
                    .items_start()
                    .gap(px(8.))
                    .px(px(8.))
                    .py(px(6.))
                    .border_1()
                    .border_color(if on { foreground } else { border })
                    .rounded(radius::LG)
                    .bg(background)
                    .when(!on, |button| button.hover(move |style| style.border_color(secondary)))
                    .on_click(cx.listener(move |page, _, _, cx| page.pick(&id, &value, cx)))
                    .children((at < 9).then(|| Kbd::new(&(at + 1).to_string())))
                    .child(div().flex_1().min_w_0().child(choice.value.clone()).children(about))
            })
            .collect();
        asked = asked.child(div().flex().flex_col().gap(px(6.)).children(choices));
        if question.reason_field.is_some() {
            let needs_reason = question.choices.iter().any(|choice| Some(&choice.value) == picked.as_ref() && choice.require_reason);
            asked = asked.child(Input::new(&self.reason.state, if needs_reason { "Reason" } else { "Add a note, if you like" }).labelled());
        }
        let (of, answered) = (run.id.clone(), run.id.clone());
        let decline = small_button("decline", "Decline to answer", Variant::Ghost).on_click(cx.listener(move |page, _, _, cx| page.answer(of.clone(), None, cx)));
        let send = small_button("send", "Send answer", Variant::Primary).disabled(ready.is_none()).on_click(cx.listener(move |page, _, _, cx| page.answer(answered.clone(), ready.clone(), cx)));
        asked.child(div().flex().flex_wrap().justify_end().gap(px(8.)).child(decline).child(send))
    }

    fn detail(&self, run: &Run, cx: &mut Context<WorkflowsPage>) -> Stateful<Div> {
        let (label, tone) = workflow_status(run);
        let border = look(cx).border;
        let question = open_question(run).cloned();
        let title = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child(heading(2, run.title.clone(), text(div(), 600, 15., 22.).flex_1().min_w_0().truncate()))
            .child(Badge::new("detail-status", label).tone(tone).small());
        let linked = run.session.as_ref().map(|_| {
            let toggle = small_button("linked", if self.linked { "Hide linked session" } else { "Show linked session" }, Variant::Ghost).on_click(cx.listener(|page, _, _, cx| {
                page.linked = !page.linked;
                cx.notify();
            }));
            div().flex().flex_col().gap(px(12.)).child(div().flex().child(toggle)).children(self.session.as_ref().filter(|_| self.linked).map(|linked| linked.draw(cx)))
        });
        let input = Some(run.prompt.clone()).filter(|prompt| !prompt.is_empty()).map(|prompt| {
            text(div(), 400, 12., 16.).text_color(look(cx).text_secondary).child(Details::new("run-input", "Input", move |_, cx| code_block("run-prompt", &prompt, cx).into_any_element()).fine())
        });
        let asked = question.as_ref().map(|question| self.question(run, question, cx));
        let open = run.session.clone().map(|session| small_button("open-session", "Open session", Variant::Secondary).on_click(move |_, window, cx| go(Go::Session(session.clone()), window, cx)));
        let resumes = run.status == RunStatus::Paused || (run.status == RunStatus::Queued && run.retry_at.is_some());
        let (resumed, stopped) = (run.id.clone(), run.clone());
        let resume = resumes.then(|| {
            small_button("resume", "Resume", Variant::Primary).on_click(cx.listener(move |page, _, _, cx| {
                let id = resumed.clone();
                page.change("Resuming the run", move |app| host_automations::workflow_run_resume(app, id), |_, _| {}, cx);
            }))
        });
        let stop = (!run.status.ended()).then(|| {
            let label = if matches!(run.status, RunStatus::Running | RunStatus::Waiting) { "Stop run" } else { "Cancel run" };
            small_button("stop-run", label, Variant::Ghost).on_click(cx.listener(move |page, _, window, cx| page.ask_cancel(&stopped, window, cx)))
        });
        div()
            .id("run-detail")
            .data("run-detail", &run.id)
            .role(Role::Region)
            .aria_label(run.title.clone())
            .flex()
            .flex_col()
            .gap(px(12.))
            .min_w_0()
            .px(px(16.))
            .py(px(14.))
            .border_1()
            .border_color(border)
            .rounded(radius::XL)
            .child(title)
            .child(facts(run, cx))
            .children(linked)
            .children(question.is_none().then(|| small(div()).child(run_detail(run, now()))))
            .children(input)
            .children(asked)
            .child(div().flex().flex_wrap().gap(px(8.)).children(open).children(resume).children(stop))
    }

    fn scripts(&self, settings: &Settings, known: &[Definition], cx: &mut Context<WorkflowsPage>) -> Stateful<Div> {
        let page = cx.entity();
        let import = small_button("import", "Import from T3 Code", Variant::Ghost).on_click({
            let page = page.clone();
            move |_, window, cx| dialogs::import(page.clone(), window, cx)
        });
        let new = small_button("new-workflow", "New workflow", Variant::Secondary).on_click({
            let page = page.clone();
            move |_, window, cx| dialogs::edit(None, page.clone(), window, cx)
        });
        let rows: Vec<AnyElement> = known
            .iter()
            .enumerate()
            .map(|(at, definition)| {
                let mut about = if definition.description.is_empty() { "No description".to_string() } else { definition.description.clone() };
                if !definition.phases.is_empty() {
                    about.push_str(&format!(" · {}", definition.phases.join(" → ")));
                }
                let problem = definition.problem.as_ref().map(|problem| told(format!("It cannot run. {problem}"), Some(|look: &Look| look.danger), cx).id(("problem", at)).role(Role::Alert));
                let name = if definition.name.is_empty() { &definition.file } else { &definition.name };
                let words = div().child(row_title(name.clone())).child(quiet(about, cx)).child(mono(quiet(definition.file.clone(), cx), cx)).children(problem);
                let (started, edited, deleted) = (definition.clone(), definition.file.clone(), definition.clone());
                let mut run = small_button(("start", at), "Run", Variant::Primary).disabled(!settings.workflows || definition.problem.is_some()).on_click({
                    let page = page.clone();
                    move |_, window, cx| dialogs::start(&started, page.clone(), window, cx)
                });
                if !settings.workflows {
                    run = run.tooltip("Workflows are off");
                }
                let edit = small_button(("edit", at), "Edit", Variant::Ghost).on_click({
                    let page = page.clone();
                    move |_, window, cx| dialogs::edit(Some(edited.clone()), page.clone(), window, cx)
                });
                let delete = small_button(("delete", at), "Delete", Variant::Ghost).on_click(cx.listener(move |page, _, window, cx| page.ask_delete(&deleted, window, cx)));
                let controls = div().flex().gap(px(4.)).child(run).child(edit).child(delete);
                row().id(("script", at)).role(Role::Group).aria_label(definition.file.clone()).child(row_main(words, Some(controls.into_any_element()))).into_any_element()
            })
            .collect();
        let rows = if rows.is_empty() { vec![empty_note("No workflow is saved yet.", cx)] } else { rows };
        let about = "Agent keeps JavaScript and TypeScript workflows in its data folder. Agent steps use your settings and permission mode.";
        section("definitions", "Definitions").child(head(None, about, vec![import, new], cx)).child(group(rows, cx))
    }

    /// The page under its header, once everything is read.
    fn face(&self, settings: &Settings, known: &[Definition], wide: bool, window: &mut Window, cx: &mut Context<WorkflowsPage>) -> Vec<AnyElement> {
        let (tab, listed, waiting) = (self.tab(cx), self.listed(cx), needs_you(&self.all(cx)).len());
        let mut parts = Vec::new();
        if !settings.workflows {
            let on = small_button("turn-on", "Turn on", Variant::Secondary).on_click(cx.listener(|page, _, _, cx| {
                let patch = SettingsPatch { workflows: Some(true), ..SettingsPatch::default() };
                page.change("Turning workflows on", move |app| host_automations::automation_settings(app, patch), |_, _| {}, cx);
            }));
            let about = "They are a Labs feature. While they are off no run starts; runs that were waiting are held, not lost.";
            parts.push(Alert::new("workflows-off", AlertTone::Warning).title("Workflows are off").description(about).child(on).into_any_element());
        }
        parts.push(self.tabs(waiting, tab, window, cx).into_any_element());
        if tab == Shown::Definitions {
            parts.push(self.scripts(settings, known, cx).into_any_element());
            return parts;
        }
        let current = self.current(&listed);
        let list = if listed.is_empty() {
            empty_note(
                match (tab, known.is_empty()) {
                    (Shown::Needs, _) => "Nothing waits for you.",
                    (_, false) => "No run yet. Start one from Definitions.",
                    (_, true) => "No run yet. Save a workflow under Definitions, then start it.",
                },
                cx,
            )
        } else {
            let border = look(cx).border;
            let rows: Vec<_> = listed
                .iter()
                .enumerate()
                .map(|(at, run)| div().when(at > 0, |line| line.border_t_1().border_color(border)).child(self.run(at, run, current.is_some_and(|current| current.id == run.id), cx)))
                .collect();
            div().id("workflow-runs").role(Role::ListBox).aria_label(if tab == Shown::Needs { "Runs that need you" } else { "Runs" }).children(rows).into_any_element()
        };
        let detail = current.map(|run| self.detail(run, cx));
        let cell = |grow: f32| div().min_w_0().when(wide, |cell| cell.flex_grow(grow).flex_shrink_1().flex_basis(px(0.)));
        // The place of the run stays empty beside an empty list, as in the web's grid.
        let right = if wide { Some(cell(1.1).children(detail)) } else { detail.map(|detail| cell(0.).child(detail)) };
        parts.push(div().flex().gap(px(16.)).map(|split| if wide { split.items_start() } else { split.flex_col() }).child(cell(1.).child(group([list], cx))).children(right).into_any_element());
        if !listed.is_empty() {
            let linked = current.is_some_and(|run| run.session.is_some());
            let said = |words: &'static str| div().child(words);
            let mut keys = quiet("", cx).line_height(px(20.)).flex().flex_wrap().items_center().gap(px(4.));
            if linked {
                keys = keys.child(Kbd::new("l")).child(said("linked session ·"));
            }
            keys = keys.child(Kbd::new("j")).child(Kbd::new("k")).child(said("move ·"));
            keys = keys
                .child(div().flex().items_center().child(Kbd::new("1")).child("–").child(Kbd::new("9")))
                .child(said("pick an answer ·"))
                .child(Kbd::new("enter"))
                .child(said("send it, or open the session"));
            parts.push(keys.into_any_element());
        }
        parts
    }

    /// The session of the run in view is read while it shows.
    fn follow_linked(&mut self, cx: &mut Context<WorkflowsPage>) {
        let listed = self.listed(cx);
        let wanted = self.current(&listed).filter(|_| self.linked).and_then(|run| Some((run.session.clone()?, !run.status.ended())));
        if self.session.as_ref().map(|linked| (&linked.id, linked.live)) != wanted.as_ref().map(|(id, live)| (id, *live)) {
            self.session = wanted.map(|(id, live)| Linked::new(id, live, cx));
        }
    }
}

/// What is known of a run: its workflow, where it stands, who started it and where.
fn facts(run: &Run, cx: &App) -> Div {
    let words = |value: &Value| value.as_str().map(String::from).filter(|text| !text.is_empty());
    let mut facts: Vec<(&'static str, String)> = Vec::new();
    facts.extend(run.workflow.clone().filter(|workflow| !workflow.is_empty()).map(|workflow| ("Workflow", workflow)));
    let subject = checkpoint(run, "/subject").and_then(|subject| words(subject).or_else(|| ["/url", "/threadId", "/id"].into_iter().find_map(|path| words(subject.pointer(path)?))));
    facts.extend(subject.map(|subject| ("Subject", subject)));
    let tags: Vec<&str> = checkpoint(run, "/tags").and_then(Value::as_array).map(|tags| tags.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    if !tags.is_empty() {
        facts.push(("Tags", tags.join(", ")));
    }
    let steps: Vec<&str> = checkpoint(run, "/history").and_then(Value::as_object).map(|steps| steps.keys().map(String::as_str).collect()).unwrap_or_default();
    if !steps.is_empty() {
        facts.push(("Completed steps", steps.join(" → ")));
    }
    if !run.status.ended() {
        facts.extend(checkpoint(run, "/name").and_then(Value::as_str).map(|name| ("Current step", name.to_string())));
    }
    facts.push(("Started by", format!("{}, {}", cause_label(run.cause), format_when(run.created_at))));
    if !run.project.is_empty() {
        facts.push(("Project", folder_name(&run.project).into()));
    }
    facts.extend(run.key.clone().filter(|key| !key.is_empty()).map(|key| ("Key", key)));
    if run.attempts > 1 {
        facts.push(("Attempt", run.attempts.to_string()));
    }
    let secondary = look(cx).text_secondary;
    let names: Vec<&'static str> = facts.iter().map(|(name, _)| *name).collect();
    let lines = facts.into_iter().enumerate().map(|(at, (name, value))| {
        // Every name is as wide as the widest: the others stand under it without a height.
        let widest = names.iter().map(|name| div().h_0().overflow_hidden().child(*name));
        let value = div().id(("fact", at)).child(value);
        let value = if name == "Project" { tip(value, run.project.clone().into()) } else { value };
        div().flex().gap(px(12.)).child(div().flex_none().text_color(secondary).child(name).children(widest)).child(div().data("tag", "dd").flex_1().min_w_0().child(value))
    });
    text(div(), 400, 12., 18.).flex().flex_col().gap(px(2.)).children(lines)
}

/// The end of the conversation of a run's session.
struct Linked {
    id: String,
    live: bool,
    lines: Held<Vec<(&'static str, String)>>,
    _watching: Subscription,
    _reading: Option<Task<()>>,
}

/// What a record of a session says, in one line of it; none for one that says nothing.
fn line_of(record: &Value) -> Option<(&'static str, String)> {
    const MOST: usize = 20_000;
    let event = record.get("event")?;
    let text = |name: &str| event.get(name).and_then(Value::as_str).unwrap_or_default().to_string();
    let cut = |said: String| if said.chars().count() > MOST { said.chars().take(MOST).chain(['…']).collect() } else { said };
    let first = |names: [&str; 3]| names.into_iter().map(text).find(|said| !said.is_empty()).unwrap_or_else(|| "Tool call".into());
    Some(match event.get("type")?.as_str()? {
        "user" => ("user", cut(text("text"))),
        "agent_text" => ("agent", cut(text("text"))),
        "tool_call" => ("tool", cut(first(["title", "name", "kind"]))),
        "turn_end" => ("turn", text("stop_reason")),
        "error" => ("error", cut(text("message"))),
        "title" => ("title", cut(text("title"))),
        "permission" | "question" => ("waits", "Waits for an answer from that computer's owner.".into()),
        _ => return None,
    })
}

impl Linked {
    fn new(id: String, live: bool, cx: &mut Context<WorkflowsPage>) -> Linked {
        let of = id.clone();
        let lines = query::blocking(
            format!("workflow-session-preview/{id}"),
            move |app| {
                let transcript = ade_host::thread::session_records(app.state::<Mutex<Store>>(), app.state::<Sessions>(), of.clone())?;
                let mut lines: Vec<_> = transcript.records.iter().rev().filter_map(|record| line_of(&serde_json::to_value(record).ok()?)).take(LINES).collect();
                lines.reverse();
                Ok(lines)
            },
            cx,
        );
        let _reading = live.then(|| {
            let lines = lines.clone();
            cx.spawn(async move |_, cx| {
                loop {
                    cx.background_executor().timer(LINKED).await;
                    lines.update(cx, |query, cx| query.refetch(cx));
                }
            })
        });
        Linked { id, live, _watching: query::watch(&lines, cx), lines, _reading }
    }

    fn draw(&self, cx: &App) -> AnyElement {
        let list = div().id("linked-session").role(Role::Region).aria_label("Linked session").flex().flex_col().gap(px(8.));
        let list = match (self.lines.data(cx), self.lines.error(cx)) {
            (_, Some(_)) => list.child(small(div()).id("linked-unread").role(Role::Alert).child("Could not load this session.")),
            (None, None) => list.child(status("linked-loading", "Loading session…")),
            (Some(lines), None) if lines.is_empty() => list.child(small(div()).child("No messages yet.")),
            (Some(lines), None) => {
                let lines: Vec<_> = lines.iter().enumerate().map(|(at, (kind, said))| div().child(note(*kind, cx)).child(code_block(("linked-line", at), said, cx))).collect();
                list.children(lines)
            }
        };
        list.into_any_element()
    }
}

impl Render for WorkflowsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<WorkflowsPage>) -> impl IntoElement {
        self.follow_linked(cx);
        // What was written for the question of another run is not this one's.
        let current = self.current(&self.listed(cx)).map(|run| run.id.clone());
        if self.reason_of != current {
            self.reason_of = current;
            self.reason.set("", window, cx);
        }
        let error = self.view.error(cx).or(self.runs.error(cx)).or(self.definitions.error(cx)).cloned();
        let read = self.view.data(cx).cloned().zip(self.definitions.data(cx).cloned()).filter(|_| self.runs.data(cx).is_some());
        let wide = page_width(window, cx) >= WIDE;
        let face = read.map(|(view, known)| self.face(&view.settings, &known, wide, window, cx)).unwrap_or_default();
        self.reveal = false;
        let done = small_button("done", "Done", Variant::Secondary).tooltip("Done").tip_keys(Keys::Pressed("escape".into())).on_click(|_, window, cx| go(Go::Panes, window, cx));
        let words = div()
            .flex_1()
            .min_w_0()
            .child(heading(1, "Workflows", crate::look::text(div(), 500, 16., 24.).truncate()))
            .child(note("Saved scripts that run several agents in order, each run in a session of its own", cx).truncate());
        let column = div()
            .flex()
            .flex_col()
            .gap(px(20.))
            .w_full()
            .max_w(gpui_kit::px(1024.))
            .mx_auto()
            .px(px(20.))
            .pt(px(24.))
            .pb(px(48.))
            .child(div().flex().flex_wrap().items_center().gap_x(px(12.)).gap_y(px(8.)).child(words).child(done))
            .children(failure_alert(self.failure.clone(), &cx.entity()))
            .children(error.map(|error| Alert::new("unread", AlertTone::Danger).title("The workflows could not be read").description(div().child(error))))
            .children(face);
        div()
            .id("workflows")
            .role(Role::Region)
            .aria_label("Workflows")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|page, event, window, cx| page.key(event, window, cx)))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(look(cx).background)
            .child(ScrollArea::plain("page", ScrollbarAxis::Vertical).track_scroll(&self.scroll).flex_1().child(column))
            .children(focus_visible(&self.focus, window).then(|| focus_ring(radius::MD, 0., 1., cx)))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_record_reads_as_one_line() {
        let line = |event: Value| line_of(&json!({ "seq": 1, "event": event }));
        assert_eq!(line(json!({ "type": "user", "text": "Hi" })), Some(("user", "Hi".into())));
        assert_eq!(line(json!({ "type": "tool_call", "title": "", "name": "Bash" })), Some(("tool", "Bash".into())));
        assert_eq!(line(json!({ "type": "tool_call" })), Some(("tool", "Tool call".into())));
        assert_eq!(line(json!({ "type": "usage" })), None);
        assert_eq!(line(json!({ "type": "agent_text", "text": "x".repeat(20_001) })).unwrap().1.chars().count(), 20_001);
    }
}
