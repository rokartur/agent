//! What a session has running, of `/tasks`: terminals, agents, sessions and schedules (`session-tasks.tsx`).

use std::rc::Rc;

use ade_host::ipc::{SessionReply, SessionTask};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Entity, FocusHandle, KeyDownEvent, Render, Role, SharedString, Subscription, Window, div, px};

use super::WIDTH;
use super::parts::{Desk, GROUPS, NextGroup, PreviousGroup, Rows, bind_groups, inner, mono, plain_key, small, status};
use crate::look::{look, radius, text};
use crate::ui::kit::button::Variant;
use crate::ui::kit::search_field::SearchField;
use crate::ui::kit::selectable::selectable;
use crate::ui::kit::tabs::Tabs;
use crate::ui::kit::{focus_ring, focus_visible};
use crate::ui::thread::prose::plain;

/// The groups in the terminal's order.
const GROUP: [&str; 4] = ["shell", "agent", "session", "job"];

fn label(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "job" => "Schedule",
        "agent" => "Agent",
        "shell" => "Terminal",
        "session" => "Session",
        _ => return None,
    })
}

/// A command the agent offers for a task, and how it calls it.
type Action = Option<(String, String)>;

#[derive(Clone, Debug, PartialEq)]
struct Card {
    id: String,
    kind: String,
    label: &'static str,
    summary: String,
    view: Action,
    stop: Action,
}

/// The tasks that match `query`. What can be done with one is found by what the command acts on, never by its title.
fn cards(reply: &SessionReply, query: &str) -> Vec<Card> {
    let wanted = query.trim().to_lowercase();
    let offered = |command: String| reply.choices.iter().find(|choice| choice.command == command).map(|choice| (choice.label.clone(), command.clone()));
    let card = |task: &SessionTask| {
        let label = label(&task.kind)?;
        let (id, kind) = (&task.id, &task.kind);
        [id.as_str(), label, &task.summary].iter().any(|words| words.to_lowercase().contains(&wanted)).then(|| Card {
            view: offered(if kind == "session" { format!("/attach {id}") } else { format!("/tasks show {kind} {id}") }),
            stop: offered(format!("/tasks stop {kind} {id}")),
            id: id.clone(),
            kind: kind.clone(),
            label,
            summary: task.summary.clone(),
        })
    };
    reply.tasks.iter().flatten().filter_map(card).collect()
}

fn groups(cards: &[Card]) -> Vec<&'static str> {
    GROUP.into_iter().filter(|kind| cards.iter().any(|card| card.kind == *kind)).collect()
}

pub struct Tasks {
    desk: Desk,
    reply: Rc<SessionReply>,
    scope: SharedString,
    query: Entity<InputState>,
    groups: Vec<&'static str>,
    shown: Vec<Card>,
    rows: Rows,
    waited: bool,
    _heard: [Subscription; 2],
}

impl Tasks {
    pub fn new(desk: Desk, reply: Rc<SessionReply>, scope: Option<SharedString>, window: &mut Window, cx: &mut Context<Tasks>) -> Tasks {
        bind_groups(cx);
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Filter tasks"));
        let heard = [
            cx.subscribe(&query, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.find(cx);
                }
            }),
            cx.observe_in(&desk.wait, window, |this, _, window, cx| {
                let pending = this.desk.pending(cx);
                if std::mem::replace(&mut this.waited, pending) && !pending {
                    this.rows.go(0, window, cx);
                }
            }),
        ];
        let mut this = Tasks { waited: desk.pending(cx), desk, reply, scope: scope.unwrap_or_else(|| "all".into()), query, groups: Vec::new(), shown: Vec::new(), rows: Rows::new(0, cx), _heard: heard };
        this.find(cx);
        this
    }

    pub fn first(&self) -> Option<FocusHandle> {
        self.rows.handle(0)
    }

    pub fn renew(&mut self, reply: Rc<SessionReply>, window: &mut Window, cx: &mut Context<Tasks>) {
        self.reply = reply;
        self.find(cx);
        if !self.desk.pending(cx) {
            self.rows.go(0, window, cx);
        }
    }

    /// The group that shows; all of them when the chosen one has none left.
    fn active(&self) -> &str {
        if self.groups.len() > 1 && self.groups.contains(&self.scope.as_ref()) { &self.scope } else { "all" }
    }

    fn find(&mut self, cx: &mut Context<Tasks>) {
        let mut found = cards(&self.reply, &self.query.read(cx).value());
        self.groups = groups(&found);
        let active = self.active().to_string();
        if active != "all" {
            found.retain(|card| card.kind == active);
        }
        self.shown = found;
        self.rows.reset(self.shown.len(), cx);
        cx.notify();
    }

    fn show(&mut self, scope: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Tasks>) {
        self.scope = scope.into();
        self.find(cx);
        self.rows.go(0, window, cx);
    }

    /// Goes to the next group from the task that has the focus; false when there is no other.
    fn turn(&mut self, back: bool, window: &mut Window, cx: &mut Context<Tasks>) -> bool {
        let Some(card) = self.rows.at(window).and_then(|at| self.shown.get(at)).filter(|_| self.groups.len() > 1 && !self.desk.pending(cx)) else { return false };
        let (at, count) = (self.groups.iter().position(|kind| *kind == card.kind).unwrap_or(0), self.groups.len());
        let next = self.groups[(at + if back { count - 1 } else { 1 }) % count];
        self.show(next, window, cx);
        true
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Tasks>) {
        let Some(at) = self.rows.at(window).filter(|_| plain_key(event) && !self.desk.pending(cx)) else { return };
        let card = &self.shown[at];
        match event.keystroke.key.as_str() {
            "left" | "right" => {
                if !self.turn(event.keystroke.key == "left", window, cx) {
                    return;
                }
            }
            // The arrows stay in the group.
            "up" | "down" => {
                let to = if event.keystroke.key == "down" { Some(at + 1) } else { at.checked_sub(1) };
                if let Some(to) = to.filter(|to| self.shown.get(*to).is_some_and(|next| next.kind == card.kind)) {
                    self.rows.go(to, window, cx);
                }
            }
            "enter" | "x" => {
                let action = if event.keystroke.key == "x" { &card.stop } else { &card.view };
                if let Some((_, command)) = action.as_ref().filter(|_| !event.is_held) {
                    self.desk.run(command.clone(), window, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn draw(&self, at: usize, pending: bool, window: &Window, cx: &mut Context<Tasks>) -> AnyElement {
        let (Some(card), Some(focus)) = (self.shown.get(at), self.rows.handle(at)) else { return div().into_any_element() };
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::LG, 0., 1., cx));
        let button = |id: &'static str, variant: Variant, action: &Action, cx: &mut Context<Tasks>| {
            let (label, command) = action.clone()?;
            Some(small((id, at), variant, label, pending, cx.listener(move |this, _, window, cx| this.desk.run(command.clone(), window, cx))))
        };
        let (view, stop) = (button("view", Variant::Secondary, &card.view, cx), button("stop", Variant::Ghost, &card.stop, cx));
        let look = look(cx);
        let content = div()
            .id(("task", at))
            .role(Role::Group)
            .aria_label(format!("{} {}", card.label, card.id))
            .track_focus(&focus.tab_stop(false))
            .relative()
            .rounded(radius::LG)
            .border_1()
            .border_color(look.border)
            .p(px(12.))
            .child(text(div(), 500, 12., 16.).text_color(look.text_secondary).child(card.label))
            .child(mono(cx).data("tag", "pre").mt(px(4.)).child(selectable(("summary", at), plain(card.summary.clone()))))
            .child(div().mt(px(8.)).flex().flex_wrap().gap(px(8.)).children(view).children(stop))
            .children(ring);
        div().id(("item", at)).data("index", at).role(Role::ListItem).pb(px(8.)).child(content).into_any_element()
    }
}

impl Render for Tasks {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Tasks>) -> impl IntoElement {
        let pending = self.desk.pending(cx);
        let search = self.reply.tasks.as_ref().is_some_and(|tasks| tasks.len() > 5).then(|| SearchField::new(&self.query, "Filter tasks"));
        let draw = cx.processor(move |this: &mut Tasks, at: usize, window, cx| this.draw(at, pending, window, cx));
        let list = self.rows.draw("tasks", "Tasks", 40., window.viewport_size().height * 0.54, inner(WIDTH, window), draw).when(self.shown.is_empty(), |list| list.child(status("no-tasks", "No matching tasks.")));
        let active = self.active();
        let content = if self.groups.len() > 1 {
            let groups = self.groups.clone();
            let chosen = groups.iter().position(|kind| *kind == active).map_or(0, |at| at + 1);
            let tabs = groups.iter().filter_map(|kind| label(kind)).fold(Tabs::new("groups", "Task groups", chosen).tab("All", pending), |tabs, label| tabs.tab(label, pending));
            tabs.content(list).on_choose(cx.processor(move |this: &mut Tasks, at: usize, window, cx| this.show(if at == 0 { "all" } else { groups[at - 1] }, window, cx))).into_any_element()
        } else {
            list.into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .key_context(GROUPS)
            .on_action(cx.listener(|this, _: &NextGroup, window, cx| {
                if !this.turn(false, window, cx) {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &PreviousGroup, window, cx| {
                if !this.turn(true, window, cx) {
                    cx.propagate();
                }
            }))
            .capture_key_down(cx.listener(Self::key))
            .children(search)
            .child(content)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn reply() -> SessionReply {
        serde_json::from_value(json!({
            "text": "",
            "tasks": [
                {"kind": "job", "id": "j1", "summary": "every day"},
                {"kind": "shell", "id": "s1", "summary": "npm run dev"},
                {"kind": "session", "id": "host:x", "summary": "elsewhere"},
                {"kind": "other", "id": "o", "summary": ""}
            ],
            "choices": [
                {"label": "Open", "command": "/tasks show shell s1"},
                {"label": "Stop", "command": "/tasks stop shell s1"},
                {"label": "Attach", "command": "/attach host:x"},
                {"label": "Stop s1", "command": "/tasks stop job j2"}
            ]
        }))
        .unwrap()
    }

    #[test]
    fn a_task_has_only_what_the_agent_offers_for_it() {
        let cards = cards(&reply(), "");
        assert_eq!(cards.iter().map(|card| card.id.as_str()).collect::<Vec<_>>(), ["j1", "s1", "host:x"]);
        assert_eq!((cards[0].view.clone(), cards[0].stop.clone()), (None, None));
        assert_eq!(cards[1].stop, Some(("Stop".into(), "/tasks stop shell s1".into())));
        assert_eq!(cards[2].view, Some(("Attach".into(), "/attach host:x".into())));
        assert_eq!(groups(&cards), ["shell", "session", "job"]);
    }

    #[test]
    fn a_task_is_found_by_its_kind_its_name_and_its_words() {
        let found = |query: &str| cards(&reply(), query).into_iter().map(|card| card.id).collect::<Vec<_>>();
        assert_eq!((found(" TERMINAL "), found("host:"), found("every")), (vec!["s1".to_string()], vec!["host:x".to_string()], vec!["j1".to_string()]));
    }
}
