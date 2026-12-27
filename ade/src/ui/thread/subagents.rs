//! The subagents of a session: the pills over the message field while they work (`subagent-bar.tsx`), and the panel with
//! their steps and answers (`conversation-panel.tsx`).

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, ElementId, Entity, FocusHandle, Focusable, Hsla, Role, ScrollHandle, SharedString, Subscription, WeakEntity, Window, canvas, div, point, px};
use serde_json::Value;

use super::agents::{Agent, agents, done_of, phases_of};
use super::children::ChildSessions;
use super::controls::plain_button;
use super::conversation::{Changed, Conversation, conversation};
use super::rows::{Body, Call, Row, calls_of};
use super::session::Thread;
use crate::i18n::tr;
use crate::look::{look, radius, text};
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::nav::{self, Go};
use crate::ui::tabs::{Ask, TabContent};

/// The subagents at work in the turn that runs, over the message field.
#[derive(Default)]
pub struct Bar {
    /// The calls seen so far, so that only a new one opens the panel by itself.
    seen: HashSet<String>,
    /// The call and title of each that works.
    working: Vec<(String, SharedString)>,
    expanded: bool,
}

/// The footer trails the turn: unfinished calls of an interrupted older one are never picked up.
fn working(rows: &[Rc<Row>]) -> Vec<(String, SharedString)> {
    let Some(footer) = rows.iter().rev().find_map(|row| row.footer()).filter(|footer| footer.ended.is_none()) else { return Vec::new() };
    let of = |row: &Rc<Row>| {
        let Body::Subagent { call, .. } = &row.body else { return None };
        let title = if call.title.is_empty() { &call.id } else { &call.title };
        call.is_running().then(|| (call.id.clone(), title.clone().into()))
    };
    rows[footer.start.min(rows.len())..].iter().filter_map(of).collect()
}

const FIRST: usize = 3;

impl Bar {
    /// Takes in the rows; with `proactive` the panel opens at the latest subagent it has not seen yet.
    pub fn follow(&mut self, session: &str, rows: &[Rc<Row>], proactive: bool, window: &mut Window, cx: &mut App) {
        self.working = working(rows);
        let latest = self.working.iter().filter(|(call, _)| self.seen.insert(call.clone())).last().map(|(call, _)| call.clone());
        if let Some(call) = latest.filter(|_| proactive) {
            let session = session.to_string();
            // The conversation is being changed now, and the window may ask it something in return.
            window.defer(cx, move |window, cx| nav::go(Go::Subagent { session, call: Some(call), automatic: true }, window, cx));
        }
    }

    pub fn draw(&self, session: &str, thread: WeakEntity<Thread>, cx: &App) -> Option<AnyElement> {
        if self.working.is_empty() {
            return None;
        }
        let look = look(cx);
        let (muted, over) = (look.text_secondary, look.surface);
        let count = self.working.len();
        let label = tr("Active subagents", cx);
        let shown = if self.expanded { count } else { FIRST.min(count) };
        let pills: Vec<_> = self.working[..shown]
            .iter()
            .enumerate()
            .map(|(at, (call, title))| {
                let (session, call) = (session.to_string(), call.clone());
                plain_button(("subagent", at), title.clone())
                    .max_w(px(192.))
                    .rounded_full()
                    .border_1()
                    .border_color(look.border_subtle)
                    .px(px(8.))
                    .py(px(4.))
                    .hover(move |pill| pill.bg(over))
                    .child(div().truncate().child(title.clone()))
                    .on_click(move |_, window, cx| nav::go(Go::Subagent { session: session.clone(), call: Some(call.clone()), automatic: false }, window, cx))
            })
            .collect();
        let more = (count > FIRST).then(|| {
            let word = tr(if self.expanded { "Show less" } else { "Show more" }, cx);
            let toggle = move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| {
                let _ = thread.update(cx, |thread, cx| {
                    thread.subagents.expanded = !thread.subagents.expanded;
                    cx.notify();
                });
            };
            plain_button("subagents-more", word.clone()).aria_expanded(self.expanded).text_color(muted).hover(|more| more.underline()).child(word).on_click(toggle)
        });
        let head = div().text_color(muted).child(format!("{label} · {count}"));
        let line = text(div(), 400, 12., 16.).flex().flex_wrap().items_center().gap(px(8.)).px(px(16.)).py(px(4.)).child(head).children(pills).children(more);
        let area = ScrollArea::plain("subagent-bar", gpui_kit::base::ScrollbarAxis::Vertical).name(label).mx_auto().w_full().max_w(px(768.)).max_h(px(128.)).flex_none().child(line);
        Some(area.into_any_element())
    }
}

/// The messages Grok sent a task, which can only be read here.
fn messages(output: &Value) -> Vec<String> {
    let list = output.get("grokTaskMessages").and_then(Value::as_array);
    list.into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect()
}

/// The subagents of a session, each folded over its steps. It neither marks the conversation as read nor starts its
/// agent.
pub struct Subagents {
    conversation: Entity<Conversation>,
    children: Entity<ChildSessions>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    agents: Vec<Agent>,
    calls: HashMap<String, Rc<Call>>,
    steps: HashMap<String, Vec<Rc<Call>>>,
    open: HashSet<String>,
    /// The focus of each summary drawn.
    summaries: HashMap<String, FocusHandle>,
    /// The call to bring into view, and whether the keyboard goes to it.
    wanted: Option<(String, bool)>,
    shown: bool,
    _heard: Subscription,
}

impl Subagents {
    pub fn new(session: String, window: &mut Window, cx: &mut Context<Subagents>) -> Subagents {
        let conversation = conversation(&session, cx);
        let children = cx.new(|cx| ChildSessions::new(conversation.clone(), window, cx));
        let heard = cx.subscribe(&conversation, |this, _, _: &Changed, cx| {
            this.fold(cx);
            cx.notify();
        });
        let mut this = Subagents {
            conversation,
            children,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            agents: Vec::new(),
            calls: HashMap::new(),
            steps: HashMap::new(),
            open: HashSet::new(),
            summaries: HashMap::new(),
            wanted: None,
            shown: true,
            _heard: heard,
        };
        this.fold(cx);
        this
    }

    fn fold(&mut self, cx: &mut Context<Subagents>) {
        let rows = self.conversation.read(cx).shown.thread.rows.clone();
        self.agents = agents(&rows);
        self.calls = rows.iter().flat_map(|row| calls_of(row).cloned().collect::<Vec<_>>()).map(|call| (call.id.clone(), call)).collect();
        self.steps = rows.iter().filter_map(|row| if let Body::Subagent { call, steps } = &row.body { Some((call.id.clone(), steps.clone())) } else { None }).collect();
        self.reveal(cx);
    }

    /// Opens what the wanted call lies in, once the transcript has it.
    fn reveal(&mut self, cx: &mut Context<Subagents>) {
        let Some((call, _)) = &self.wanted else { return };
        if let Some(path) = self.agents.iter().find_map(|agent| agent.path_to(call)) {
            self.open.extend(path);
            cx.notify();
        }
    }

    fn agent(&mut self, agent: &Agent, cx: &mut Context<Subagents>) -> AnyElement {
        let open = self.open.contains(&agent.call);
        let focus = self.summaries.entry(agent.call.clone()).or_insert_with(|| cx.focus_handle()).clone();
        let (foreground, muted, line) = (look(cx).foreground, look(cx).text_secondary, look(cx).border_subtle);
        let count = match agent.steps {
            _ if !agent.members.is_empty() => format!("{} agents", done_of(&agent.members)),
            1 => "1 step".into(),
            steps => format!("{steps} steps"),
        };
        let said: SharedString = format!("{} · {count}", agent.status.word()).into();
        let call = agent.call.clone();
        let summary = plain_button("summary", format!("{} {said}", agent.title))
            .data("tag", "summary")
            .track_focus(&focus)
            .aria_expanded(open)
            .flex()
            .w_full()
            .min_w_0()
            .cursor_pointer()
            .child(triangle(open, foreground))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .flex_wrap()
                    .items_baseline()
                    .gap(px(8.))
                    .child(div().min_w_0().child(agent.title.clone()))
                    .child(text(div(), 400, 12., 16.).text_color(muted).child(said)),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.open.remove(&call) {
                    this.open.insert(call.clone());
                }
                cx.notify();
            }));
        let summary = div().relative().children(self.lands(&agent.call, &focus, cx)).child(summary);
        let frame = div().id(ElementId::Name(agent.call.clone().into())).data("tag", "details").flex_none().rounded(radius::LG).border_1().border_color(line).p(px(12.)).child(summary);
        if !open {
            return frame.into_any_element();
        }
        let messages = self.calls.get(&agent.call).map(|call| messages(&call.output)).unwrap_or_default();
        let messages = (!messages.is_empty()).then(|| {
            let note = text(div(), 400, 12., 16.).text_color(muted).child("Read-only. Reply in the parent conversation.");
            div().id("messages").role(Role::Region).aria_label("Task messages").mt(px(12.)).flex().flex_col().gap(px(8.)).children(messages.into_iter().map(|text| div().child(text))).child(note)
        });
        let result = agent.result.clone().map(|result| div().mt(px(8.)).text_color(muted).child(result));
        let steps = self.steps.get(&agent.call).into_iter().flatten().map(|step| div().child(format!("{} · {}", step.title, step.status)));
        let steps = div().mt(px(8.)).flex().flex_col().gap(px(4.)).pl(px(16.)).text_color(muted).children(steps);
        let phases: Vec<_> = phases_of(&agent.members)
            .into_iter()
            .enumerate()
            .map(|(at, (phase, members))| {
                let name = if phase.is_empty() { agent.title.clone() } else { phase.to_string() };
                let head = (!phase.is_empty()).then(|| {
                    let words = SharedString::from(format!("{phase} · {}", done_of(members.iter().copied())));
                    text(div(), 400, 12., 16.).id("phase-title").role(Role::Heading).aria_level(3).aria_label(words.clone()).text_color(muted).child(words)
                });
                let members: Vec<_> = members.into_iter().map(|member| self.agent(member, cx)).collect();
                div().id(("phase", at)).role(Role::Region).aria_label(name).mt(px(8.)).flex().flex_col().gap(px(8.)).children(head).children(members)
            })
            .collect();
        let children: Vec<_> = agent.children.iter().map(|child| self.agent(child, cx)).collect();
        frame.children(messages).children(result).child(steps).children(phases).children(children).into_any_element()
    }

    /// Scrolls the wanted summary into view the first time it is drawn, and gives it the keyboard when a person asked.
    fn lands(&mut self, call: &str, focus: &FocusHandle, cx: &mut Context<Subagents>) -> Option<AnyElement> {
        let (_, takes) = self.wanted.take_if(|(wanted, _)| wanted == call)?;
        let (scroll, focus, me) = (self.scroll.clone(), focus.clone(), cx.weak_entity());
        let place = canvas(
            move |bounds, window, cx| {
                let view = scroll.bounds();
                let by = if bounds.top() < view.top() { view.top() - bounds.top() } else { (view.bottom() - bounds.bottom()).min(px(0.)) };
                window.defer(cx, move |window, cx| {
                    scroll.set_offset(scroll.offset() + point(px(0.), by));
                    if takes {
                        focus.focus(window, cx);
                    }
                    let _ = me.update(cx, |_, cx| cx.notify());
                });
            },
            |_, _, _, _| {},
        );
        Some(place.absolute().inset_0().into_any_element())
    }
}

/// Blink's disclosure triangle before a summary of 14 px.
fn triangle(open: bool, color: Hsla) -> impl IntoElement {
    let draw = move |bounds: gpui_kit::Bounds<gpui_kit::Pixels>, _: (), window: &mut Window, _: &mut App| {
        let mut path = gpui_kit::PathBuilder::fill();
        let at = |x: f32, y: f32| bounds.origin + point(bounds.size.width * x, bounds.size.height * y);
        let corners = if open { [at(0., 0.0667), at(1., 0.0667), at(0.5, 0.9333)] } else { [at(0.0667, 0.), at(0.9333, 0.5), at(0.0667, 1.)] };
        path.add_polygon(&corners, true);
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    };
    canvas(|_, _, _| (), draw).flex_none().mt(px(6.)).mr(px(5.6)).size(px(9.24))
}

impl Focusable for Subagents {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TabContent for Subagents {
    fn ask(&mut self, ask: Ask, _: &mut Window, cx: &mut Context<Subagents>) -> bool {
        let Ask::Subagent { call, automatic } = ask else { return false };
        self.wanted = Some((call, !automatic));
        self.reveal(cx);
        true
    }

    fn show(&mut self, shown: bool, _: &mut Window, cx: &mut Context<Subagents>) {
        self.shown = shown;
        cx.notify();
    }
}

impl Render for Subagents {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Subagents>) -> impl IntoElement {
        let ground = text(div(), 400, 14., 20.).id("subagents").track_focus(&self.focus).size_full().text_color(look(cx).foreground);
        if !self.shown {
            return ground;
        }
        let conversation = self.conversation.read(cx);
        if let Some(error) = conversation.error(cx) {
            return ground.child(div().id("error").role(Role::Alert).aria_label(error.clone()).child(error));
        }
        if !conversation.loaded(cx) {
            return ground.child(div().id("loading").role(Role::Status).aria_label("Loading subagents…").child("Loading subagents…"));
        }
        let none = self.agents.is_empty().then(|| div().text_color(look(cx).text_secondary).child("No provider subagents in this conversation."));
        let list = std::mem::take(&mut self.agents);
        let drawn: Vec<_> = list.iter().map(|agent| self.agent(agent, cx)).collect();
        self.agents = list;
        let body = div().flex().flex_col().gap(px(12.)).p(px(16.)).child(self.children.clone()).children(none).children(drawn);
        ground.child(ScrollArea::plain("subagents-list", gpui_kit::base::ScrollbarAxis::Vertical).name("Subagents").track_scroll(&self.scroll).size_full().child(body))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::rows::Thread as Folded;
    use super::*;

    fn rows(events: Vec<Value>) -> Vec<Rc<Row>> {
        let records: Vec<_> = events.into_iter().enumerate().map(|(seq, event)| serde_json::from_value(json!({"seq": seq, "at": seq, "event": event})).unwrap()).collect();
        let mut thread = Folded::default();
        thread.apply(&records);
        thread.rows
    }

    fn subagent(id: &str, title: &str) -> Value {
        json!({"type": "tool_call", "id": id, "title": title, "kind": "subagent", "status": "in_progress", "input": {}, "content": []})
    }

    #[test]
    fn the_bar_names_the_subagents_of_the_turn_that_runs_alone() {
        let mut events = vec![json!({"type": "turn_start"}), subagent("old", "Old"), json!({"type": "turn_end", "stop_reason": "cancelled"})];
        assert_eq!(working(&rows(events.clone())), []);
        events.extend([json!({"type": "turn_start"}), subagent("a", "Find it"), subagent("b", ""), json!({"type": "tool_update", "id": "a", "status": "completed"})]);
        assert_eq!(working(&rows(events)), [("b".to_string(), SharedString::from("b"))]);
    }

    #[test]
    fn a_tasks_messages_are_the_texts_among_them() {
        assert_eq!(messages(&json!({"grokTaskMessages": ["one", 2, "three"]})), ["one", "three"]);
        assert_eq!(messages(&json!("grokTaskMessages")), Vec::<String>::new());
    }
}
