//! A plan the agent wrote, of `/plan`, and what to do with it: carry it out, export it or go on planning
//! (`session-plan.tsx`).

use std::rc::Rc;

use ade_host::ipc::{SessionChoice, SessionReply};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, FocusHandle, KeyDownEvent, Render, ScrollHandle, SharedString, Window, div, px};

use super::parts::{Desk, alert, mono, pane, plain_key, status};
use super::{Page, Panel};
use crate::clipboard;
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::overlay::Reason;
use crate::ui::kit::selectable::selectable;
use crate::ui::thread::prose::plain;

const ACTIONS: [&str; 3] = ["/plan implement", "/plan export", "/plan continue"];

pub fn ready(command: &str, reply: &SessionReply) -> bool {
    reply.panel.is_none() && command.trim() == "/plan" && ACTIONS.iter().all(|action| reply.choices.iter().any(|choice| choice.command == *action))
}

/// The choice that is on.
fn current(choices: &[SessionChoice]) -> usize {
    choices.iter().position(|choice| choice.label.starts_with("✓ ")).unwrap_or(0)
}

fn label(choices: &[SessionChoice]) -> &str {
    choices.get(current(choices)).map_or("", |choice| choice.label.strip_prefix("✓ ").unwrap_or(&choice.label))
}

/// The models and the levels a fresh session can start with.
fn offered(models: SessionReply, levels: SessionReply) -> Result<(Vec<SessionChoice>, Vec<SessionChoice>), String> {
    let level = |command: &str| command.strip_prefix("/effort ").is_some_and(|level| !level.is_empty() && level.bytes().all(|byte| byte.is_ascii_lowercase()));
    let models: Vec<_> = models.choices.into_iter().filter(|choice| choice.command.starts_with("/model set ")).collect();
    let levels: Vec<_> = levels.choices.into_iter().filter(|choice| level(&choice.command)).collect();
    if models.is_empty() || levels.is_empty() { Err("The agent did not offer any models or effort levels.".into()) } else { Ok((models, levels)) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Plan,
    Fresh,
    Model,
}

pub struct Plan {
    desk: Desk,
    reply: Rc<SessionReply>,
    step: Step,
    models: Vec<SessionChoice>,
    levels: Vec<SessionChoice>,
    loading: bool,
    failure: SharedString,
    rows: Vec<FocusHandle>,
    /// The row a step starts on.
    row: usize,
    words: (FocusHandle, ScrollHandle),
}

impl Plan {
    pub fn new(desk: Desk, reply: Rc<SessionReply>, cx: &mut Context<Plan>) -> Plan {
        let rows = ACTIONS.iter().map(|_| cx.focus_handle()).collect();
        Plan { desk, reply, step: Step::Plan, models: Vec::new(), levels: Vec::new(), loading: false, failure: SharedString::default(), rows, row: 0, words: (cx.focus_handle(), ScrollHandle::new()) }
    }

    fn busy(&self, cx: &App) -> bool {
        self.loading || self.desk.pending(cx)
    }

    fn go(&mut self, step: Step, row: usize, window: &mut Window, cx: &mut Context<Plan>) {
        (self.step, self.row) = (step, row);
        let count = if step == Step::Model { self.models.len() } else { 3 };
        self.rows = (0..count).map(|_| cx.focus_handle()).collect();
        if let Some(focus) = self.rows.get(row) {
            focus.focus(window, cx);
        }
        cx.notify();
    }

    fn back(&mut self, window: &mut Window, cx: &mut Context<Plan>) {
        if self.busy(cx) {
            return;
        }
        self.failure = SharedString::default();
        match self.step {
            Step::Model => self.go(Step::Fresh, 0, window, cx),
            Step::Fresh => self.go(Step::Plan, 0, window, cx),
            Step::Plan => self.desk.run(ACTIONS[2], window, cx),
        }
    }

    /// Reads what a fresh session would run with, after `command` has changed it.
    fn refresh(&mut self, row: usize, command: Option<String>, window: &mut Window, cx: &mut Context<Plan>) {
        if self.busy(cx) {
            return;
        }
        (self.loading, self.failure) = (true, SharedString::default());
        cx.notify();
        let desk = self.desk.clone();
        cx.spawn_in(window, async move |this, cx| {
            let answer = async {
                if let Some(command) = command {
                    cx.update(|_, cx| desk.ask(command, cx)).map_err(|error| error.to_string())?.await?;
                }
                let models = cx.update(|_, cx| desk.ask("/model", cx)).map_err(|error| error.to_string())?.await?;
                let levels = cx.update(|_, cx| desk.ask("/effort", cx)).map_err(|error| error.to_string())?.await?;
                offered(models, levels)
            }
            .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.loading = false;
                match answer {
                    Ok((models, levels)) => {
                        (this.models, this.levels) = (models, levels);
                        this.go(Step::Fresh, row, window, cx);
                    }
                    Err(error) => {
                        this.failure = error.into();
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn cycle(&mut self, back: bool, window: &mut Window, cx: &mut Context<Plan>) {
        let count = self.levels.len();
        if let Some(level) = self.levels.get((current(&self.levels) + if back { count.saturating_sub(1) } else { 1 }) % count.max(1)) {
            self.refresh(1, Some(level.command.clone()), window, cx);
        }
    }

    fn choose(&mut self, action: &str, window: &mut Window, cx: &mut Context<Plan>) {
        if action == ACTIONS[0] { self.refresh(2, None, window, cx) } else { self.desk.run(action, window, cx) }
    }

    fn take_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Plan>) -> bool {
        if self.busy(cx) || !plain_key(event) {
            return false;
        }
        let at = self.rows.iter().position(|focus| focus.is_focused(window));
        match event.keystroke.key.as_str() {
            key @ ("1" | "2" | "3") if self.step == Step::Plan => {
                if !event.is_held {
                    self.choose(ACTIONS[usize::from(key.as_bytes()[0] - b'1')], window, cx);
                }
            }
            key @ ("up" | "down") => {
                // From outside the rows Down goes to the first.
                let to = if key == "down" { at.map_or(0, |at| (at + 1).min(self.rows.len() - 1)) } else { at.unwrap_or(0).saturating_sub(1) };
                if let Some(focus) = self.rows.get(to) {
                    focus.focus(window, cx);
                }
            }
            key @ ("left" | "right") if self.step == Step::Fresh && at == Some(1) => {
                if !event.is_held {
                    self.cycle(key == "left", window, cx);
                }
            }
            "enter" if event.is_held => {}
            _ => return false,
        }
        true
    }

    fn row(&self, at: usize, label: impl Into<SharedString>, variant: Variant, busy: bool) -> Button {
        Button::new(("plan-row", at)).data("plan-row", "").variant(variant).label(label).disabled(busy).when_some(self.rows.get(at).cloned(), |button, focus| button.track_focus(&focus))
    }
}

impl Page for Plan {
    fn title(&self) -> SharedString {
        "/plan".into()
    }

    fn description(&self) -> Option<SharedString> {
        Some(match self.step {
            Step::Plan => "Plan ready".into(),
            Step::Model => "Choose model".into(),
            Step::Fresh => "Start fresh and implement".into(),
        })
    }

    fn first(&self, _: &App) -> Option<FocusHandle> {
        self.rows.get(self.row).cloned()
    }

    fn renew(&mut self, panel: Panel, _: &mut Window, cx: &mut Context<Plan>) {
        self.reply = panel.reply;
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Plan>) -> bool {
        self.take_key(event, window, cx)
    }

    fn ask(&mut self, _: Reason, window: &mut Window, cx: &mut Context<Plan>) -> bool {
        self.back(window, cx);
        false
    }
}

impl Render for Plan {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Plan>) -> impl IntoElement {
        let (busy, ready, high) = (self.busy(cx), self.step == Step::Plan, window.viewport_size().height);
        let words =
            ready.then(|| pane("plan", false, &self.words.0, &self.words.1, window, cx, mono(cx).line_height(px(16.)).child(selectable("plan-text", plain(self.reply.text.clone())))).min_h(px(32.)));
        let rows: Vec<Button> = match self.step {
            Step::Plan => ACTIONS
                .iter()
                .enumerate()
                .filter_map(|(at, action)| {
                    let label = self.reply.choices.iter().find(|choice| choice.command == *action)?.label.clone();
                    Some(self.row(at, label, Variant::Secondary, busy).on_click(cx.listener(move |this, _, window, cx| this.choose(action, window, cx))))
                })
                .collect(),
            Step::Model => self
                .models
                .iter()
                .enumerate()
                .map(|(at, choice)| {
                    let command = choice.command.clone();
                    self.row(at, choice.label.clone(), Variant::Secondary, busy).on_click(cx.listener(move |this, _, window, cx| this.refresh(0, Some(command.clone()), window, cx)))
                })
                .collect(),
            Step::Fresh => vec![
                self.row(0, format!("Model: {}", label(&self.models)), Variant::Secondary, busy).on_click(cx.listener(|this, _, window, cx| this.go(Step::Model, current(&this.models), window, cx))),
                self.row(1, format!("Effort: {}", label(&self.levels)), Variant::Secondary, busy).on_click(cx.listener(|this, _, window, cx| this.cycle(false, window, cx))),
                self.row(2, "Start", Variant::Primary, busy).on_click(cx.listener(|this, _, window, cx| this.desk.run(ACTIONS[0], window, cx))),
            ],
        };
        let others: Vec<_> = self
            .reply
            .choices
            .iter()
            .enumerate()
            .filter(|(_, choice)| ready && !ACTIONS.contains(&choice.command.as_str()))
            .map(|(at, choice)| {
                let command = choice.command.clone();
                Button::new(("other", at))
                    .variant(Variant::Secondary)
                    .label(choice.label.clone())
                    .disabled(busy)
                    .on_click(cx.listener(move |this, _, window, cx| this.desk.run(command.clone(), window, cx)))
            })
            .collect();
        let copies = ready.then(|| {
            Button::new("copy").variant(Variant::Secondary).label("Copy").on_click(cx.listener(|this, _, _, cx| {
                if !clipboard::copy(this.reply.text.clone(), cx) {
                    this.failure = "Could not copy the plan.".into();
                    cx.notify();
                }
            }))
        });
        let done = Button::new("done")
            .label(if ready { "Done" } else { "Back" })
            .disabled(busy)
            .on_click(cx.listener(|this, _, window, cx| if this.step == Step::Plan { this.desk.close(window, cx) } else { this.back(window, cx) }));
        let error = Some(self.desk.error(cx)).filter(|error| !error.is_empty()).unwrap_or_else(|| self.failure.clone());
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .max_h(high * 0.72)
            .children(words)
            .child(div().id(("plan-rows", self.step as usize)).flex_none().flex().flex_col().gap(px(4.)).max_h(high * 0.42).overflow_y_scroll().children(rows))
            .when(busy, |plan| plan.child(status("waiting", "Waiting for Agent…")))
            .children(alert(error, cx))
            .child(div().flex().flex_wrap().justify_end().gap(px(8.)).children(others).children(copies).child(done))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn reply(rows: &[(&str, &str)]) -> SessionReply {
        let choices: Vec<_> = rows.iter().map(|(label, command)| json!({"label": label, "command": command})).collect();
        serde_json::from_value(json!({"text": "1. Do it", "choices": choices})).unwrap()
    }

    #[test]
    fn a_plan_is_ready_once_all_that_can_be_done_with_it_is_offered() {
        let all = [("Implement", ACTIONS[0]), ("Export", ACTIONS[1]), ("Continue", ACTIONS[2])];
        assert!(ready("/plan ", &reply(&all)));
        assert!(!ready("/plan", &reply(&all[..2])));
        assert!(!ready("/plan implement", &reply(&all)));
    }

    #[test]
    fn a_fresh_start_needs_a_model_and_a_level() {
        let (models, levels) = ([("a", "/model set a"), ("✓ b", "/model set b"), ("Reset", "/model reset")], [("low", "/effort low"), ("Off", "/effort low now")]);
        let (found, efforts) = offered(reply(&models), reply(&levels)).unwrap();
        assert_eq!((found.len(), efforts.len(), current(&found), label(&found)), (2, 1, 1, "b"));
        assert!(offered(reply(&models), reply(&[])).is_err());
    }
}
