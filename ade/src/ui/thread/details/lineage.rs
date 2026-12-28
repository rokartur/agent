//! A session's place among others, for its card of thread details: what it was made from, its forks, the subagents that
//! work for it and the ones that finished; and its side chats (`side-chat-list.tsx`). Ported from T3 Code
//! (ThreadLineageControl.tsx at 146d4b69). Copyright (c) 2026 T3 Tools Inc. MIT license in
//! ade/web/public/licenses/t3-code-MIT.txt.

use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use ade_core::sidebar::{Status as Turn, View};
use ade_host::branches::{BranchKind, Related, Relations};
use ade_host::ipc::{self, SessionAction};
use ade_host::sidebar::Listing;
use gpui_kit::base::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClickEvent, Context, ElementId, Entity, Render, Role, SharedString, Subscription, Task, Window, div, px};

use super::parts::{Lists, icon_action, row, section, small, stop_action, tip, tip_lines};
use crate::host;
use crate::look::{fade, look, radius, text};
use crate::query::{self, Held};
use crate::ui::data;
use crate::ui::icons::{brand, icon};
use crate::ui::kit::motion::Turning;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::tabular;
use crate::ui::kit::toast_stack::{self, Toast};
use crate::ui::kit::tooltip::Tooltip;
use crate::ui::nav::{self, Go};
use crate::ui::thread::agents::{Agent, Status, agents, compact_time, done_of, phases_of};
use crate::ui::thread::children::{Child, Children, children};
use crate::ui::thread::conversation::{Changed, Conversation};
use crate::ui::thread::side::{self, Place, SIDE_CHAT};
use crate::ui::thread::{side_head, times};
use crate::ui::usage::parts::brand_of;

/// The dot at the corner of a row's mark.
#[derive(Clone, Copy, PartialEq)]
enum Dot {
    Running,
    Completed,
    Failed,
    Idle,
}

type Open = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type Act = Rc<dyn Fn(&mut Window, &mut App)>;

/// One line of a list: a mark with a state's dot, the title and what it says at its end.
struct Line {
    id: ElementId,
    mark: AnyElement,
    dot: Option<Dot>,
    title: SharedString,
    trailing: Option<SharedString>,
    failed: bool,
    tip: Tooltip,
    /// The button's name when the title alone does not say what it leads to.
    name: Option<SharedString>,
    /// Whether it cannot be stopped now, and how it is.
    stop: Option<(bool, Act)>,
    open: Option<Open>,
    /// The session it opens, for the end to end tests.
    branch: Option<String>,
}

impl Line {
    fn draw(self, cx: &App) -> AnyElement {
        let look = look(cx);
        let color = |dot| match dot {
            Dot::Running => look.info,
            Dot::Completed => look.success,
            Dot::Failed => look.danger,
            Dot::Idle => fade(look.text_muted, 0.4),
        };
        // The ring stands around the dot, as `ring-1` does.
        let dot =
            self.dot.map(|dot| div().absolute().right(px(-5.)).bottom(px(-5.)).size(px(8.)).rounded_full().bg(look.details_surface).p(px(1.)).child(div().size_full().rounded_full().bg(color(dot))));
        let mark = div().relative().flex().flex_none().items_center().justify_center().size(px(16.)).text_color(look.text_muted).child(self.mark).children(dot);
        let title = text(div(), 500, 14., 16.).min_w_0().flex_1().truncate().text_color(fade(look.foreground, 0.85)).child(self.title.clone());
        let (stops, failed) = (self.stop.is_some(), self.failed);
        let trailing = self.trailing.map(|words| {
            let words = small(div(), cx).font_weight(gpui_kit::FontWeight::NORMAL).font_features(tabular()).flex_none().when(failed, |words| words.text_color(look.danger)).child(words);
            words.when(stops, |words| words.group_hover("row", |words| words.opacity(0.)))
        });
        let button = row("open", self.name.unwrap_or_else(|| self.title.clone()), cx)
            .disabled(self.open.is_none())
            .when_some(self.branch, |button, branch| button.data("branch", branch))
            .child(mark)
            .child(title)
            .children(trailing);
        let button = button.when_some(self.open.clone(), |button, open| button.on_click(move |event, window, cx| open(event, window, cx)));
        let line = div().id(self.id).group("row").relative().flex().items_center().h(px(32.)).rounded(radius::LG).role(Role::ListItem).aria_label(self.title.clone());
        // The middle button opens it in the other place, as Cmd or Ctrl with the click does.
        let line = line.when_some(self.open, |line, open| {
            line.on_aux_click(move |event, window, cx| {
                if event.is_middle_click() {
                    open(event, window, cx);
                }
            })
        });
        let stop = self.stop.map(|(disabled, stop)| stop_action(format!("Stop subagent {}", self.title), disabled, cx, move |_, window, cx| stop(window, cx)));
        line.child(self.tip.on(div().id("tip").w_full().child(button))).children(stop).into_any_element()
    }
}

/// Where a row opens: a side chat by the device's choice, a fork in the main view; the other place when asked.
fn place_of(kind: BranchKind, event: &ClickEvent, panel: bool, cx: &App) -> Place {
    let preference = if kind == BranchKind::Side { side::preference(cx) } else { Place::Main };
    side::place(preference, side::elsewhere(event, cx), panel)
}

fn opens(id: String, kind: BranchKind, panel: bool) -> Open {
    Rc::new(move |event, window, cx| side::open(id.clone(), place_of(kind, event, panel, cx), window, cx))
}

/// The session a conversation was made from, as a line.
fn context_line(context: &Related, panel: bool, cx: &App) -> AnyElement {
    let title = side::title_of(context, true);
    let lead: SharedString = format!("{} {title}", if context.kind == BranchKind::Side { "Context from" } else { "Forked from" }).into();
    let line = Line {
        id: ElementId::Name(format!("context {}", context.id).into()),
        mark: icon("corner-left-up", 16.).into_any_element(),
        dot: None,
        title,
        trailing: None,
        failed: false,
        tip: tip(lead.clone(), cx),
        name: Some(lead),
        stop: None,
        open: (!context.missing).then(|| opens(context.id.clone(), BranchKind::Fork, panel)),
        branch: Some(context.id.clone()),
    };
    line.draw(cx)
}

fn related_line(related: &Related, status: Option<Turn>, panel: bool, cx: &App) -> AnyElement {
    let title = side::title_of(related, false);
    let side = related.kind == BranchKind::Side;
    let line = Line {
        id: ElementId::Name(related.id.clone().into()),
        mark: icon(if side { "messages-square" } else { "git-fork" }, 16.).into_any_element(),
        dot: status.map(|status| match status {
            Turn::Working | Turn::Starting => Dot::Running,
            Turn::Failed => Dot::Failed,
            _ => Dot::Idle,
        }),
        tip: tip_lines(title.clone(), vec![if side { SIDE_CHAT } else { "Fork of this thread" }.into()], cx),
        title,
        trailing: if related.archived { Some("Archived".into()) } else { status.map(|status| status.label().into()) },
        failed: status == Some(Turn::Failed),
        name: None,
        stop: None,
        open: Some(opens(related.id.clone(), related.kind, panel)),
        branch: Some(related.id.clone()),
    };
    line.draw(cx)
}

/// The side chats of a session.
pub struct SideChats {
    relations: Held<Relations>,
    lists: Lists,
    _watched: Subscription,
}

impl SideChats {
    pub fn new(session: &str, lists: Lists, cx: &mut Context<SideChats>) -> SideChats {
        let relations = side_head::relations(session, cx);
        let watched = query::watch(&relations, cx);
        SideChats { relations, lists, _watched: watched }
    }
}

impl Render for SideChats {
    fn render(&mut self, window: &mut Window, cx: &mut Context<SideChats>) -> impl IntoElement {
        let panel = !nav::shown(window, cx).read(cx).compact;
        let rows = self.relations.data(cx).map(|relations| relations.side_chats.clone()).unwrap_or_default();
        if rows.is_empty() {
            return div();
        }
        let list = div().id("list").role(Role::List).flex().flex_col().children(rows.iter().map(|related| related_line(related, None, panel, cx)));
        self.lists.count(section("Side chats", Some("Side chats".into()), Vec::new(), cx).child(list))
    }
}

pub struct Lineage {
    session: String,
    relations: Held<Relations>,
    children: Entity<Children>,
    conversation: Entity<Conversation>,
    agents: Vec<Agent>,
    provider: String,
    /// What the sidebar says of the forks, asked for once there is one.
    statuses: Option<(Held<Listing>, Subscription)>,
    previous: bool,
    /// The members someone folded or unfolded, by their call; else those of a running one are open.
    unfolded: HashMap<String, bool>,
    /// The call or session being stopped.
    stopping: Option<String>,
    lists: Lists,
    _tick: Option<Task<()>>,
    _heard: [Subscription; 3],
}

impl Lineage {
    pub fn new(conversation: Entity<Conversation>, lists: Lists, cx: &mut Context<Lineage>) -> Lineage {
        let session = conversation.read(cx).id.clone();
        let relations = side_head::relations(&session, cx);
        let children = children(&session, cx);
        let heard = [
            cx.observe(&*relations, |this: &mut Lineage, _, cx| {
                this.ask_statuses(cx);
                cx.notify();
            }),
            cx.observe(&children, |_, _, cx| cx.notify()),
            cx.subscribe(&conversation, |this, _, _: &Changed, cx| this.fold(cx)),
        ];
        let mut this = Lineage {
            session,
            relations,
            children,
            conversation,
            agents: Vec::new(),
            provider: String::new(),
            statuses: None,
            previous: false,
            unfolded: HashMap::new(),
            stopping: None,
            lists,
            _tick: None,
            _heard: heard,
        };
        this.ask_statuses(cx);
        this.fold(cx);
        this
    }

    fn ask_statuses(&mut self, cx: &mut Context<Lineage>) {
        let forks = self.relations.data(cx).is_some_and(|relations| !relations.forks.is_empty());
        if forks && self.statuses.is_none() {
            let held = data::sidebar(View::default(), cx);
            let watched = query::watch(&held, cx);
            self.statuses = Some((held, watched));
        }
    }

    /// Streamed words change no subagent, and then nothing is drawn.
    fn fold(&mut self, cx: &mut Context<Lineage>) {
        let thread = &self.conversation.read(cx).shown.thread;
        let (agents, provider) = (agents(&thread.rows), super::provider_of(&thread.config));
        if agents == self.agents && provider == self.provider {
            return;
        }
        (self.agents, self.provider) = (agents, provider);
        self._tick = self.agents.iter().any(Agent::active).then(|| {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        return;
                    }
                }
            })
        });
        cx.notify();
    }

    fn stop(&mut self, id: String, ending: Task<Result<(), String>>, window: &mut Window, cx: &mut Context<Lineage>) {
        self.stopping = Some(id);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let ended = ending.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if let Err(error) = ended {
                    toast_stack::show(Toast::error("Could not stop subagent").description(error), window, cx);
                }
                this.stopping = None;
                this.children.update(cx, |children, cx| children.ask(cx));
                cx.notify();
            });
        })
        .detach();
    }

    fn agent_line(&self, agent: &Agent, stops: bool, cx: &mut Context<Lineage>) -> AnyElement {
        let running = agent.status == Status::Running;
        let end = if running { Some(times::now()) } else { agent.ended };
        let time = agent.started.zip(end).map(|(started, end)| end.saturating_sub(started));
        let status = agent.status.label();
        let said = [
            agent.model.clone(),
            Some(time.map_or_else(|| status.into(), |time| format!("{status} · {}", times::working_for(time)))),
            (agent.steps > 0).then(|| format!("{} step{}", agent.steps, if agent.steps == 1 { "" } else { "s" })),
            agent.step.clone().or_else(|| agent.result.as_ref().map(|result| result.chars().take(200).collect())),
        ];
        let stop = agent.stop.clone().filter(|_| stops && running).map(|command| {
            let (me, call) = (cx.weak_entity(), agent.call.clone());
            let stop: Act = Rc::new(move |window, cx| {
                let (command, call) = (command.clone(), call.clone());
                let _ = me.update(cx, |this, cx| {
                    let session = this.session.clone();
                    let ending = host::call(move |app| async move { ipc::session_action(app, session, SessionAction::Command, command).await.map(|_| ()) }, cx);
                    this.stop(call, ending, window, cx);
                });
            });
            (self.stopping.is_some(), stop)
        });
        let (session, call) = (self.session.clone(), agent.call.clone());
        let line = Line {
            id: ElementId::Name(agent.call.clone().into()),
            mark: brand_of(&self.provider).map_or_else(|| icon("bot", 16.).into_any_element(), |name| brand(name, 16.).into_any_element()),
            dot: Some(match agent.status {
                Status::Running => Dot::Running,
                Status::Completed => Dot::Completed,
                Status::Failed => Dot::Failed,
                Status::Queued | Status::Stopped => Dot::Idle,
            }),
            title: agent.title.clone().into(),
            trailing: Some(time.filter(|_| agent.status != Status::Failed).map_or_else(|| status.into(), |time| compact_time(time).into())),
            failed: agent.status == Status::Failed,
            tip: tip_lines(agent.title.clone(), said.into_iter().flatten().collect(), cx),
            name: None,
            stop,
            open: Some(Rc::new(move |_, window, cx| nav::go(Go::Subagent { session: session.clone(), call: Some(call.clone()), automatic: false }, window, cx))),
            branch: None,
        };
        line.draw(cx)
    }

    /// An agent with the ones under it: a workflow's by phase, folded once it ended.
    fn tree(&self, agent: &Agent, cx: &mut Context<Lineage>) -> Vec<AnyElement> {
        let mut lines = vec![self.agent_line(agent, true, cx)];
        if !agent.members.is_empty() {
            let shown = self.unfolded.get(&agent.call).copied().unwrap_or(agent.status == Status::Running);
            let words: SharedString = format!("{} agents", done_of(&agent.members)).into();
            let call = agent.call.clone();
            let turning = Turning::new(SharedString::from(format!("turn {}", agent.call)), icon("chevron-down", 14.), if shown { 0. } else { -0.25 });
            let fold = row("members", words.clone(), cx).h(px(28.)).aria_expanded(shown).child(turning).child(words);
            let fold = small(fold, cx).font_features(tabular()).on_click(cx.listener(move |this, _, _, cx| {
                this.unfolded.insert(call.clone(), !shown);
                cx.notify();
            }));
            let phases = shown.then(|| {
                let phases: Vec<_> = phases_of(&agent.members)
                    .into_iter()
                    .enumerate()
                    .map(|(at, (phase, members))| {
                        let name = if phase.is_empty() { agent.title.clone() } else { phase.to_string() };
                        let head = (!phase.is_empty()).then(|| {
                            let count = div().font_features(tabular()).child(done_of(members.iter().copied()));
                            small(div(), cx).flex().justify_between().px(px(8.)).pt(px(4.)).child(div().min_w_0().truncate().child(phase.to_string())).child(count)
                        });
                        let members: Vec<_> = members.into_iter().map(|member| self.agent_line(member, false, cx)).collect();
                        div().id(("phase", at)).role(Role::Region).aria_label(name).flex().flex_col().children(head).children(members)
                    })
                    .collect();
                ScrollArea::plain("phases", ScrollbarAxis::Vertical).max_h(px(320.)).child(div().flex().flex_col().children(phases))
            });
            lines.push(div().id(ElementId::Name(format!("members {}", agent.call).into())).pl(px(16.)).flex().flex_col().child(fold).children(phases).into_any_element());
        }
        if !agent.children.is_empty() {
            let children: Vec<_> = agent.children.iter().flat_map(|child| self.tree(child, cx)).collect();
            let id = ElementId::Name(format!("under {}", agent.call).into());
            lines.push(div().id(id).role(Role::List).aria_label(format!("Subagents of {}", agent.title)).pl(px(16.)).flex().flex_col().children(children).into_any_element());
        }
        lines
    }

    fn child_line(&self, (id, title, working): &Child, panel: bool, cx: &mut Context<Lineage>) -> AnyElement {
        let title: SharedString = if title.is_empty() { "Subagent".into() } else { title.clone().into() };
        let mut said = vec!["Subagent in a session of its own".to_string()];
        said.extend(working.then(|| "Running".to_string()));
        let stop = working.then(|| {
            let (me, id) = (cx.weak_entity(), id.clone());
            let stop: Act = Rc::new(move |window, cx| {
                let id = id.clone();
                let _ = me.update(cx, |this, cx| {
                    let child = id.clone();
                    let ending = host::blocking(move |app| ipc::cancel_turn(app, child, None), cx);
                    this.stop(id, ending, window, cx);
                });
            });
            (self.stopping.is_some(), stop)
        });
        let line = Line {
            id: ElementId::Name(id.clone().into()),
            mark: icon("bot", 16.).into_any_element(),
            dot: Some(if *working { Dot::Running } else { Dot::Completed }),
            tip: tip_lines(title.clone(), said, cx),
            title,
            trailing: Some(if *working { "Running" } else { "Done" }.into()),
            failed: false,
            name: None,
            stop,
            // As the web did, by the choice made for side chats.
            open: Some(opens(id.clone(), BranchKind::Side, panel)),
            branch: Some(id.clone()),
        };
        line.draw(cx)
    }
}

impl Render for Lineage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Lineage>) -> impl IntoElement {
        let panel = !nav::shown(window, cx).read(cx).compact;
        let relations = self.relations.data(cx).cloned();
        let (context, forks) = relations.map(|relations| (relations.context.clone(), relations.forks.clone())).unwrap_or_default();
        let children: Vec<Child> = self.children.read(cx).held.data(cx).and_then(|list| list.as_ref().clone()).unwrap_or_default();
        let all = std::mem::take(&mut self.agents);
        // An agent stays with the ones it started while any of them runs.
        let (active, mut ended): (Vec<&Agent>, Vec<&Agent>) = all.iter().partition(|agent| agent.active());
        // The last to finish comes first.
        ended.reverse();
        let flat = |agents: &[&Agent], status: Option<Status>| agents.iter().flat_map(|agent| agent.flat()).filter(|agent| status.is_none_or(|status| agent.status == status)).count();
        let working = children.iter().filter(|child| child.2).count();
        let running = flat(&active, Some(Status::Running)) + working;
        let previous = flat(&ended, None) + children.len() - working;
        let failed = flat(&ended, Some(Status::Failed));
        if context.is_none() && forks.is_empty() && running == 0 && previous == 0 {
            self.agents = all;
            return div();
        }
        let status_of = |id: &str, cx: &App| {
            let listing = self.statuses.as_ref()?.0.data(cx)?.clone();
            listing.groups.iter().flat_map(|group| &group.rows).find(|row| row.id == id).map(|row| row.status)
        };
        let mut lines: Vec<AnyElement> = context.iter().map(|context| context_line(context, panel, cx)).collect();
        for fork in &forks {
            lines.push(related_line(fork, status_of(&fork.id, cx), panel, cx));
        }
        for agent in &active {
            lines.extend(self.tree(agent, cx));
        }
        for child in children.iter().filter(|child| child.2) {
            lines.push(self.child_line(child, panel, cx));
        }
        let title: SharedString = if running > 0 { format!("Lineage · {running} running").into() } else { "Lineage".into() };
        let headed = running > 0 || context.is_some() || !forks.is_empty();
        let session = self.session.clone();
        let list = (running + previous > 0).then(|| {
            icon_action("open-panel", "Open subagents in panel", false, icon("panel-right", 14.), cx)
                .on_click(move |_, window, cx| nav::go(Go::Subagent { session: session.clone(), call: None, automatic: false }, window, cx))
                .into_any_element()
        });
        let before = (previous > 0).then(|| {
            let muted = look(cx).text_muted;
            let failed = (failed > 0).then(|| small(div(), cx).flex_none().text_color(look(cx).danger).child(format!("{failed} failed")));
            row("previous", "Previous agents", cx)
                .aria_expanded(self.previous)
                .child(icon("bot", 16.).text_color(muted))
                .child(div().min_w_0().flex_1().truncate().child("Previous agents"))
                .children(failed)
                .child(small(div(), cx).flex_none().font_features(tabular()).child(previous.to_string()))
                .child(Turning::new("previous turn", icon("chevron-down", 14.).text_color(muted), if self.previous { 0. } else { -0.25 }))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.previous = !this.previous;
                    cx.notify();
                }))
        });
        let mut older = Vec::new();
        if self.previous && previous > 0 {
            for agent in &ended {
                older.extend(self.tree(agent, cx));
            }
            for child in children.iter().filter(|child| !child.2) {
                older.push(self.child_line(child, panel, cx));
            }
        }
        let older = (!older.is_empty()).then(|| div().id("previous-list").role(Role::List).aria_label("Previous agents").flex().flex_col().children(older));
        self.agents = all;
        let list_ = div().id("lineage-list").role(Role::List).flex().flex_col().children(lines);
        let block = section("Lineage", headed.then_some(title), list.into_iter().collect(), cx).child(list_).children(before).children(older);
        self.lists.count(block)
    }
}
