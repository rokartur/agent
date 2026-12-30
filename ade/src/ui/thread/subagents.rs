//! The subagents of a session: the pills over the message field while they work (`subagent-bar.tsx`), and the panel with
//! their steps and answers (`conversation-panel.tsx`).

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use ade_host::ipc::{self, SessionAction};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, ElementId, Entity, FocusHandle, Focusable, FontWeight, Role, ScrollHandle, SharedString, Subscription, Task, WeakEntity, Window, canvas, div, point, px};
use serde_json::Value;

use super::agent_row::{AgentRow, indent, stop_button, summary};
use super::agents::{Agent, Status, agents, done_of, phases_of};
use super::children::ChildSessions;
use super::controls::plain_button;
use super::conversation::{Changed, Conversation, conversation};
use super::rows::{Body, Call, Row, calls_of};
use super::session::Thread;
use crate::host;
use crate::i18n::tr;
use crate::look::{fade, look, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::button::Variant;
use crate::ui::kit::motion::Turning;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::surface::{accent, footer, nothing, tiny};
use crate::ui::kit::tabular;
use crate::ui::kit::toast_stack::{self, Toast};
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
    provider: String,
    calls: HashMap<String, Rc<Call>>,
    steps: HashMap<String, Vec<Rc<Call>>>,
    /// What someone folded or unfolded, by call or phase; else what runs shows its members.
    turned: HashMap<String, bool>,
    /// The focus of each summary drawn.
    summaries: HashMap<String, FocusHandle>,
    /// The call to bring into view, and whether the keyboard goes to it.
    wanted: Option<(String, bool)>,
    /// The call being stopped.
    stopping: Option<String>,
    shown: bool,
    _tick: Option<Task<()>>,
    _heard: [Subscription; 2],
}

fn phase_key(call: &str, phase: &str) -> String {
    format!("{call}#{phase}")
}

impl Subagents {
    pub fn new(session: String, window: &mut Window, cx: &mut Context<Subagents>) -> Subagents {
        let conversation = conversation(&session, cx);
        let children = cx.new(|cx| ChildSessions::new(conversation.clone(), window, cx));
        let heard = [
            cx.subscribe(&conversation, |this, _, _: &Changed, cx| {
                this.fold(cx);
                cx.notify();
            }),
            cx.observe(&children, |_, _, cx| cx.notify()),
        ];
        let mut this = Subagents {
            conversation,
            children,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            agents: Vec::new(),
            provider: String::new(),
            calls: HashMap::new(),
            steps: HashMap::new(),
            turned: HashMap::new(),
            summaries: HashMap::new(),
            wanted: None,
            stopping: None,
            shown: true,
            _tick: None,
            _heard: heard,
        };
        this.fold(cx);
        this
    }

    fn fold(&mut self, cx: &mut Context<Subagents>) {
        let thread = &self.conversation.read(cx).shown.thread;
        let rows = thread.rows.clone();
        self.provider = super::details::provider_of(&thread.config);
        self.agents = agents(&rows);
        self.calls = rows.iter().flat_map(|row| calls_of(row).cloned().collect::<Vec<_>>()).map(|call| (call.id.clone(), call)).collect();
        self.steps = rows.iter().filter_map(|row| if let Body::Subagent { call, steps } = &row.body { Some((call.id.clone(), steps.clone())) } else { None }).collect();
        self.reveal(cx);
        self.tick(cx);
    }

    /// The times of what runs go on while they are seen.
    fn tick(&mut self, cx: &mut Context<Subagents>) {
        let runs = self.shown && self.agents.iter().any(Agent::active);
        if runs == self._tick.is_some() {
            return;
        }
        self._tick = runs.then(|| {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        return;
                    }
                }
            })
        });
    }

    /// Opens what the wanted call lies in, once the transcript has it.
    fn reveal(&mut self, cx: &mut Context<Subagents>) {
        let Some((call, _)) = &self.wanted else { return };
        if let Some(path) = self.agents.iter().find_map(|agent| agent.path_to(call)) {
            for pair in path.windows(2) {
                let member = self.agents.iter().flat_map(Agent::flat).find(|agent| agent.call == pair[0]).and_then(|agent| agent.members.iter().find(|member| member.call == pair[1]));
                if let Some(member) = member {
                    self.turned.insert(phase_key(&pair[0], member.phase.as_deref().unwrap_or_default()), true);
                }
            }
            self.turned.extend(path.into_iter().map(|call| (call, true)));
            cx.notify();
        }
    }

    fn turn(&mut self, key: String, open: bool, cx: &mut Context<Subagents>) {
        self.turned.insert(key, open);
        cx.notify();
    }

    fn stop(&mut self, call: String, command: String, window: &mut Window, cx: &mut Context<Subagents>) {
        self.stopping = Some(call);
        let session = self.conversation.read(cx).id.clone();
        let ending = host::call(move |app| async move { ipc::session_action(app, session, SessionAction::Command, command).await }, cx);
        cx.spawn_in(window, async move |this, cx| {
            let ended = ending.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if let Err(error) = ended {
                    toast_stack::show(Toast::error("Could not stop subagent").description(error), window, cx);
                }
                this.stopping = None;
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// An agent, what it unfolds to and the ones it started, one step further in.
    fn agent(&mut self, agent: &Agent, depth: usize, railed: bool, cx: &mut Context<Subagents>) -> AnyElement {
        let running = agent.status == Status::Running;
        let open = self.turned.get(&agent.call).copied().unwrap_or(running && !agent.members.is_empty());
        let focus = self.summaries.entry(agent.call.clone()).or_insert_with(|| cx.focus_handle()).clone();
        let count = match agent.steps {
            _ if !agent.members.is_empty() => format!("{} agents", done_of(&agent.members)),
            1 => "1 step".into(),
            steps => format!("{steps} steps"),
        };
        let call = agent.call.clone();
        let summary = plain_button("summary", format!("{} {} · {count}", agent.title, agent.status.word()))
            .data("tag", "summary")
            .track_focus(&focus)
            .aria_expanded(open)
            .on_click(cx.listener(move |this, _, _, cx| this.turn(call.clone(), !open, cx)));
        let stop = agent.stop.clone().filter(|_| running).map(|command| {
            let call = agent.call.clone();
            let click = cx.listener(move |this: &mut Subagents, _: &gpui_kit::ClickEvent, window, cx| this.stop(call.clone(), command.clone(), window, cx));
            stop_button(format!("Stop subagent {}", agent.title).into(), self.stopping.is_some(), cx, click)
        });
        let row = AgentRow { railed, ..AgentRow::of(agent, &self.provider, depth, open) }.draw("row", summary, stop, cx);
        let row = div().relative().children(self.lands(&agent.call, &focus, cx)).child(row);
        let children: Vec<_> = agent.children.iter().map(|child| self.agent(child, depth + 1, false, cx)).collect();
        div()
            .id(ElementId::Name(agent.call.clone().into()))
            .data("tag", "details")
            .role(Role::ListItem)
            .flex()
            .flex_none()
            .flex_col()
            .child(row)
            .when(open, |frame| frame.children(self.said(agent, depth, cx)).children(self.phases(agent, depth, cx)))
            .children(children)
            .into_any_element()
    }

    /// What an open agent was told, answered and did.
    fn said(&self, agent: &Agent, depth: usize, cx: &App) -> Option<AnyElement> {
        let messages = self.calls.get(&agent.call).map(|call| messages(&call.output)).unwrap_or_default();
        let steps = self.steps.get(&agent.call).filter(|steps| !steps.is_empty());
        if messages.is_empty() && steps.is_none() && agent.result.is_none() {
            return None;
        }
        let messages = (!messages.is_empty()).then(|| {
            let note = tiny(div(), cx).child("Read-only. Reply in the parent conversation.");
            div().id("messages").role(Role::Region).aria_label("Task messages").flex().flex_col().gap(px(8.)).children(messages.into_iter().map(|text| div().child(text))).child(note)
        });
        let result = agent.result.clone().map(|result| div().child(result));
        let steps = steps.map(|steps| div().flex().flex_col().gap(px(4.)).children(steps.iter().map(|step| div().child(format!("{} · {}", step.title, step.status)))));
        let said = text(div(), 400, 12., 16.).flex().flex_col().gap(px(8.)).pl(px(indent(depth) + 34.)).pr(px(8.)).pb(px(8.)).text_color(look(cx).text_muted);
        Some(said.children(messages).children(result).children(steps).into_any_element())
    }

    /// The members of a workflow by phase, each phase folded unless one of it runs.
    fn phases(&mut self, agent: &Agent, depth: usize, cx: &mut Context<Subagents>) -> Vec<AnyElement> {
        let mut drawn = Vec::new();
        for (at, (phase, members)) in phases_of(&agent.members).into_iter().enumerate() {
            let key = phase_key(&agent.call, phase);
            let runs = members.iter().any(|member| member.status == Status::Running);
            let open = phase.is_empty() || self.turned.get(&key).copied().unwrap_or(runs);
            let done = done_of(members.iter().copied());
            let head = (!phase.is_empty()).then(|| {
                let (over, strong) = (fade(accent(look(cx)), 0.5), look(cx).foreground);
                let words = SharedString::from(format!("{phase} · {done}"));
                let chevron = Turning::new(SharedString::from(format!("turn {key}")), icon("chevron-down", 12.), if open { 0. } else { -0.25 });
                let line = div().flex_none().ml(px(-8.)).h(px(20.)).w(px(1.)).bg(fade(look(cx).border, 0.7));
                let button = tiny(plain_button("phase-title", words), cx)
                    .font_weight(FontWeight::MEDIUM)
                    .aria_expanded(open)
                    .flex()
                    .h(px(28.))
                    .w_full()
                    .items_center()
                    .gap(px(6.))
                    .rounded(radius::MD)
                    .pl(px(indent(depth + 1)))
                    .pr(px(8.))
                    .cursor_pointer()
                    .hover(move |head| head.bg(over).text_color(strong))
                    .child(line)
                    .child(chevron)
                    .child(div().min_w_0().flex_1().truncate().child(phase.to_string()))
                    .child(div().flex_none().font_features(tabular()).child(done));
                button.on_click(cx.listener(move |this, _, _, cx| this.turn(key.clone(), !open, cx)))
            });
            let name = if phase.is_empty() { agent.title.clone() } else { phase.to_string() };
            let members: Vec<_> = members.into_iter().filter(|_| open).map(|member| self.agent(member, depth + 1, true, cx)).collect();
            drawn.push(div().id(("phase", at)).role(Role::Region).aria_label(name).flex().flex_col().children(head).children(members).into_any_element());
        }
        drawn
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
        self.tick(cx);
        cx.notify();
    }
}

impl Render for Subagents {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Subagents>) -> impl IntoElement {
        let ground = text(div(), 400, 14., 20.).id("subagents").track_focus(&self.focus).size_full().flex().flex_col().text_color(look(cx).foreground);
        if !self.shown {
            return ground;
        }
        let conversation = self.conversation.read(cx);
        if let Some(error) = conversation.error(cx) {
            return ground.child(nothing("bot", "Could not load subagents".into(), Some(error.clone()), cx).id("error").role(Role::Alert).aria_label(error));
        }
        if !conversation.loaded(cx) {
            let words = tiny(div(), cx).child("Loading subagents…");
            return ground.items_center().justify_center().child(words.id("loading").role(Role::Status).aria_label("Loading subagents…"));
        }
        let sessions = self.children.read(cx).listed(cx);
        let bare = self.agents.is_empty() && sessions.is_empty() && !self.children.read(cx).speaks(cx);
        let starter = |variant, cx: &mut Context<Subagents>| self.children.update(cx, |children, cx| children.starter(variant, cx));
        if bare {
            let start = starter(Variant::Secondary, cx);
            return ground.child(nothing("bot", "No subagents yet".into(), None, cx).children(start));
        }
        let start = starter(Variant::Ghost, cx);
        let list = std::mem::take(&mut self.agents);
        let mut statuses: Vec<Status> = list.iter().flat_map(Agent::flat).flat_map(|agent| std::iter::once(agent).chain(&agent.members)).map(|agent| agent.status).collect();
        statuses.extend(sessions.iter().map(|(.., working)| if *working { Status::Running } else { Status::Completed }));
        let drawn: Vec<_> = list.iter().map(|agent| self.agent(agent, 0, false, cx)).collect();
        self.agents = list;
        let agents = div().id("agents").role(Role::List).aria_label("Subagents").flex().flex_col().children(drawn);
        let body = div().flex().flex_col().p(px(6.)).child(self.children.clone()).child(agents);
        let area = ScrollArea::plain("subagents-list", gpui_kit::base::ScrollbarAxis::Vertical).name("Subagents").track_scroll(&self.scroll).flex_1().min_h_0().child(body);
        let sums = div().min_w_0().truncate().font_features(tabular()).child(summary(&statuses));
        ground.child(area).child(footer(cx).child(sums).children(start))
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
