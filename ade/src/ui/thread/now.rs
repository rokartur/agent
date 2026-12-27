//! What goes on in a conversation, over the message field (`thread-now.tsx`): the goal its agent pursues, the turn that
//! runs with its last calls, work it waits for. And the offer to compact a long one that lay idle
//! (`idle-compaction.tsx`).

use std::rc::Rc;
use std::sync::LazyLock;
use std::time::Duration;

use ade_core::event::{Event, Record};
use ade_core::sidebar::{Status, View};
use ade_host::ipc::{self, SessionAction};
use ade_host::providers::SessionLimits;
use ade_host::sidebar::Listing;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, Render, Role, SharedString, Subscription, Task, Window, div, px};
use onig::Regex;
use serde_json::Value;

use super::conversation::{Changed, Conversation};
use super::rows::{Call, Row, calls_of};
use super::times;
use super::tools::kind_icon;
use crate::live::LiveEvent;
use crate::look::{look, radius, text};
use crate::query::{self, Held};
use crate::ui::composer::pill::Pill;
use crate::ui::data;
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::{host, storage};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Goal {
    pub status: String,
    pub objective: String,
}

/// The goal an agent names when it is asked `/goal` with no words, None when it has none.
fn goal(reply: &str) -> Option<Goal> {
    static GOAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\AGoal \((active|paused|complete|impossible)\): (.+)").unwrap());
    let found = GOAL.captures(reply)?;
    Some(Goal { status: found.at(1)?.into(), objective: found.at(2)?.into() })
}

const RECENT: usize = 5;

/// The last calls of the turn that `rows` are, the newest at the end.
fn recent(rows: &[Rc<Row>]) -> Vec<Rc<Call>> {
    let mut calls: Vec<_> = rows.iter().rev().flat_map(|row| calls_of(row).rev().cloned().collect::<Vec<_>>()).take(RECENT).collect();
    calls.reverse();
    calls
}

pub struct Now {
    conversation: Entity<Conversation>,
    connected: bool,
    unfolded: bool,
    goal: Option<(Held<Option<Goal>>, Subscription)>,
    sidebar: (Held<Listing>, Subscription),
    tick: Option<Task<()>>,
    _heard: [Subscription; 2],
}

impl Now {
    pub fn new(conversation: Entity<Conversation>, cx: &mut Context<Now>) -> Now {
        let listing = data::sidebar(View::default(), cx);
        let watched = query::watch(&listing, cx);
        let live = conversation.read(cx).live.clone();
        let ends = cx.subscribe(&live, |this, live, event, cx| {
            let LiveEvent::Appended(range) = event else { return };
            if !live.read(cx).records()[range.clone()].iter().any(|record| matches!(record.event, Event::TurnEnd { .. })) {
                return;
            }
            // Also with no goal yet: the agent can set one itself during a turn. No answer at all is an agent without /goal.
            if let Some((held, _)) = this.goal.as_ref().filter(|(held, _)| this.connected && held.data(cx).is_some()) {
                held.update(cx, |goal, cx| goal.refetch(cx));
            }
        });
        let grows = cx.observe(&conversation, |this, _, cx| {
            this.clock(cx);
            cx.notify();
        });
        let mut now = Now { conversation, connected: false, unfolded: false, goal: None, sidebar: (listing, watched), tick: None, _heard: [ends, grows] };
        now.clock(cx);
        now
    }

    /// Whether the session's agent runs and can be asked. An unopened one never is.
    pub fn set_connected(&mut self, connected: bool, cx: &mut Context<Now>) {
        if self.connected == connected {
            return;
        }
        self.connected = connected;
        self.goal = connected.then(|| {
            let id = self.conversation.read(cx).id.clone();
            let ask = move |app| {
                let id = id.clone();
                async move { ipc::session_action(app, id, SessionAction::Command, "/goal".into()).await.map(|reply| goal(&reply.text)) }
            };
            let held = query::query(format!("thread-goal/{}", self.conversation.read(cx).id), ask, cx);
            let watched = query::watch(&held, cx);
            (held, watched)
        });
        cx.notify();
    }

    fn clock(&mut self, cx: &mut Context<Now>) {
        if !self.conversation.read(cx).working() {
            self.tick = None;
        } else if self.tick.is_none() {
            self.tick = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        return;
                    }
                }
            }));
        }
    }

    fn waits(&self, id: &str, cx: &Context<Now>) -> bool {
        self.sidebar.0.data(cx).is_some_and(|listing| listing.groups.iter().flat_map(|group| &group.rows).any(|row| row.id == id && row.status == Status::Waiting))
    }
}

impl Render for Now {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Now>) -> impl IntoElement {
        let conversation = self.conversation.clone();
        let conversation = conversation.read(cx);
        let (thread, working) = (&conversation.shown.thread, conversation.working());
        let pills = div().flex().flex_none().flex_col().w_full();
        if thread.offline {
            return pills;
        }
        let goal = self.goal.as_ref().filter(|_| self.connected).and_then(|(held, _)| held.data(cx)).and_then(|goal| goal.as_ref().clone());
        let pills = pills.children(goal.map(|goal| Pill::new("goal", format!("Goal {}", goal.status)).detail(Some(goal.objective))));
        // An open request has a pill of its own, on the message field.
        if working && thread.open_request().is_some() {
            return pills;
        }
        if let Some(footer) = thread.rows.last().filter(|_| working).and_then(|row| row.open_footer()) {
            let took = times::working_for(times::now().saturating_sub(footer.started));
            let (muted, danger) = (look(cx).text_muted, look(cx).danger);
            let line = || text(div(), 400, 12., 18.).flex().items_center().gap(px(9.)).min_w_0().h(px(28.)).px(px(4.));
            let calls = recent(&thread.rows[footer.start.min(thread.rows.len())..]);
            let none = calls.is_empty().then(|| line().text_color(muted).child("No tool calls yet"));
            let calls = calls.into_iter().map(|call| {
                let title = div().min_w_0().truncate().when(call.failed(), |title| title.text_color(danger)).child(call.title.clone());
                line().child(div().flex_none().text_color(muted).child(icon(kind_icon(&call.kind), 14.))).child(title)
            });
            let unfold = cx.weak_entity();
            let pill = Pill::new("working", "Working").icon("loader").detail(Some(took)).open(self.unfolded).on_toggle(move |_, cx| {
                let _ = unfold.update(cx, |this, cx| {
                    this.unfolded = !this.unfolded;
                    cx.notify();
                });
            });
            return pills.child(pill.children(none).children(calls));
        }
        let waits = !working && !thread.failed && self.waits(&conversation.id, cx);
        pills.when(waits, |pills| pills.child(Pill::new("waiting", "Waiting for background work").icon("clock")))
    }
}

/// How long a thread lies idle, and how much it holds, before its compaction is offered.
const IDLE: u64 = 3_600_000;
const LONG: u64 = 200_000;

/// When the turn ended that a thread opened at `now` was idle since, None when there is nothing to offer.
fn idle_since(records: &[Record], now: u64) -> Option<u64> {
    let latest = records.iter().rfind(|record| matches!(record.event, Event::TurnEnd { .. } | Event::Compacted | Event::User { .. }))?;
    let at = Some(latest.at).filter(|at| *at > 0)?;
    (matches!(latest.event, Event::TurnEnd { .. }) && now.saturating_sub(at) >= IDLE).then_some(at)
}

/// The offer to compact a thread that lay idle.
pub struct Idle {
    conversation: Entity<Conversation>,
    /// The turn's end it is about.
    ended: Option<u64>,
    /// The records' count when the thread was opened: a new one ends the offer.
    opened: u64,
    limits: Option<(Held<SessionLimits>, Subscription)>,
    profile: Option<(Held<Value>, Subscription)>,
    busy: bool,
    error: SharedString,
    _read: Subscription,
}

impl Idle {
    pub fn new(conversation: Entity<Conversation>, cx: &mut Context<Idle>) -> Idle {
        let read = cx.subscribe(&conversation, |this, _, event, cx| match event {
            Changed::Read => this.look_at(cx),
            Changed::Grown => {
                this.ended = None;
                cx.notify();
            }
        });
        let mut idle = Idle { conversation, ended: None, opened: times::now(), limits: None, profile: None, busy: false, error: SharedString::default(), _read: read };
        idle.look_at(cx);
        idle
    }

    fn key(&self, cx: &Context<Idle>) -> String {
        format!("ade:idle-kept:{}", self.conversation.read(cx).id)
    }

    fn look_at(&mut self, cx: &mut Context<Idle>) {
        let conversation = self.conversation.read(cx);
        let (id, thread) = (conversation.id.clone(), &conversation.shown.thread);
        let large = thread.usage.is_some_and(|(used, _)| used >= LONG) && thread.commands.iter().any(|command| command.name == "compact");
        let quiet = !conversation.working() && !thread.failed;
        self.ended = idle_since(conversation.live.read(cx).records(), self.opened).filter(|_| large && quiet);
        let kept = storage::passing(&self.key(cx), cx);
        self.ended = self.ended.filter(|ended| kept.as_deref() != Some(&ended.to_string()));
        if self.ended.is_some() && self.limits.is_none() {
            let of = id.clone();
            let held = query::blocking(format!("session-limits/{id}"), move |app| ade_host::providers::session_limits(app, of.clone()), cx);
            let heard = cx.observe(&*held, |this, _, cx| this.ask_profile(cx));
            self.limits = Some((held, heard));
            self.ask_profile(cx);
        }
        cx.notify();
    }

    fn ask_profile(&mut self, cx: &mut Context<Idle>) {
        let Some(account) = self.limits.as_ref().and_then(|(held, _)| held.data(cx)).map(|limits| limits.account.clone()).filter(|_| self.profile.is_none()) else { return };
        let key = format!("provider-profile/claudeAgent/{account}");
        let held = query::blocking(key, move |app| ade_host::providers::profile::provider_profile(app.state(), "claudeAgent".into(), account.clone()), cx);
        let watched = query::watch(&held, cx);
        self.profile = Some((held, watched));
        cx.notify();
    }

    /// The account leaves the choice to the person.
    fn offers(&self, cx: &Context<Idle>) -> bool {
        let Some((profile, _)) = &self.profile else { return false };
        let failed = profile.error(cx).is_some() || self.limits.as_ref().is_some_and(|(limits, _)| limits.error(cx).is_some());
        let choice = profile.data(cx).and_then(|profile| profile["profile"]["idleCompaction"].as_str().map(str::to_string));
        !failed && matches!(choice.as_deref(), Some("" | "onReturn"))
    }

    fn compact(&mut self, cx: &mut Context<Idle>) {
        self.busy = true;
        let id = self.conversation.read(cx).id.clone();
        let sent = host::call(move |app| async move { ipc::send_prompt(app, id, "/compact".into(), Vec::new()).await }, cx);
        cx.spawn(async move |this, cx| {
            let sent = sent.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match sent {
                    Ok(_) => this.ended = None,
                    Err(error) => this.error = error.into(),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn keep(&mut self, cx: &mut Context<Idle>) {
        if let Some(ended) = self.ended.take() {
            storage::set_passing(&self.key(cx), Some(ended.to_string()), cx);
        }
        cx.notify();
    }
}

impl Render for Idle {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Idle>) -> impl IntoElement {
        if self.ended.is_none() || !self.offers(cx) {
            return div();
        }
        let look = look(cx);
        let offer = text(div(), 400, 14., 20.)
            .id("idle")
            .role(Role::Group)
            .aria_label("Compact idle thread")
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .rounded(radius::LG)
            .border_1()
            .border_color(look.border)
            .px(px(12.))
            .py(px(4.))
            .child("This long thread was idle for over an hour. Compact its context?")
            .child(Button::new("compact").variant(Variant::Primary).size_of(Size::Sm).disabled(self.busy).label("Compact").on_click(cx.listener(|this, _, _, cx| this.compact(cx))))
            .child(Button::new("keep").variant(Variant::Ghost).size_of(Size::Sm).disabled(self.busy).label("Keep").on_click(cx.listener(|this, _, _, cx| this.keep(cx))))
            .when(!self.error.is_empty(), |offer| offer.child(div().id("error").role(Role::Alert).child(self.error.clone())));
        div().flex().flex_none().justify_center().child(offer)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::rows::Thread;
    use super::super::rows::tests::records;
    use super::*;

    #[test]
    fn a_goal_is_read_from_the_first_line_of_the_answer() {
        let read = goal("Goal (active): ship the port\nTurns: 3").unwrap();
        assert_eq!((read.status.as_str(), read.objective.as_str()), ("active", "ship the port"));
        assert_eq!(["No goal is set.", "The Goal (active): x", "Goal (done): x"].map(goal), [None, None, None]);
    }

    #[test]
    fn a_thread_is_idle_from_the_end_of_its_last_turn() {
        let at = |events: &[Value], at: u64| {
            let mut records = records(events);
            records.iter_mut().for_each(|record| record.at = at);
            records
        };
        let ended = at(&[json!({"type": "user", "text": "a"}), json!({"type": "turn_end", "stop_reason": "end_turn"})], 1_000);
        assert_eq!(idle_since(&ended, 1_000 + IDLE), Some(1_000));
        assert_eq!(idle_since(&ended, 999 + IDLE), None);
        assert_eq!(idle_since(&at(&[json!({"type": "turn_end", "stop_reason": "end_turn"}), json!({"type": "user", "text": "a"})], 1_000), 2 * IDLE), None);
        assert_eq!(idle_since(&[], IDLE), None);
    }

    #[test]
    fn the_last_five_calls_are_shown_the_newest_at_the_end() {
        let calls: Vec<Value> =
            (0..7).map(|at| json!({"type": "tool_call", "title": format!("Call {at}"), "kind": "read", "id": at.to_string(), "content": [], "locations": [], "status": "completed"})).collect();
        let mut thread = Thread::default();
        thread.apply(&records(&calls));
        assert_eq!(recent(&thread.rows).iter().map(|call| call.title.as_str()).collect::<Vec<_>>(), ["Call 2", "Call 3", "Call 4", "Call 5", "Call 6"]);
    }
}
