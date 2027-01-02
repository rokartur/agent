//! A Session's Turn state, folded from its events: whether a Turn is open, the request the agent waits on, the tool it
//! runs, the open decision gate, how the Turns ended. No window and no store, so a fold is a plain call; a replay rebuilds
//! it from the events.

use serde_json::Value;

use crate::activity::Need;
use crate::event::{Event, Record, Tokens};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Turn {
    /// The last Turn started and has not ended.
    pub open: bool,
    /// The open Turn's permission requests and questions not answered yet, oldest first.
    requests: Vec<Event>,
    /// The title of the open Turn's last tool call.
    tool: Option<String>,
    /// The coordinator's decision gate the user has not answered yet; it outlives Turns.
    gate: Option<String>,
    /// How many Turns ended, and whether any ended in an error.
    pub ends: usize,
    pub errored: bool,
    /// When the last Turn ended, in milliseconds since the Unix epoch.
    pub ended_at: Option<u64>,
    /// The last Turn's tokens, when the agent reported them.
    pub tokens: Option<Tokens>,
    /// Prompts that go one at a time as Turns end. ACP cannot steer a running Turn, so steering queues too.
    pub queued: Vec<Queued>,
    /// What the agent says since its last tool call, as far as `SAID` reaches.
    said: String,
    /// Not all of it fitted, so nothing said later may follow it.
    said_cut: bool,
    /// The Stop button ended the Turn, so the queue waits instead of sending its next prompt.
    stopping: bool,
}

/// How much of a reply's start a list shows, in bytes.
const SAID: usize = 400;

#[derive(Clone, Debug, PartialEq)]
pub struct Queued {
    pub text: String,
    pub attachments: Vec<String>,
}

/// What the Session does to its index record and the store when a batch moves a Turn.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// The Turn started or ended: the record's `working` and the store's running set.
    Running(bool),
    Failed(bool),
    /// A Turn ended while the Session was not shown.
    Unread,
    /// A Turn ended while shown: the user saw up to this record.
    Seen(u64),
    /// How the ended Turn's answer starts, what went wrong, or what the agent asks.
    Said(String),
}

impl Turn {
    /// The state after `records`, from nothing.
    pub fn of(records: &[Record]) -> Turn {
        let mut turn = Turn::default();
        turn.apply(records, false);
        turn
    }

    /// Folds a batch in; `visible` says whether the Session shows, which decides what an end marks.
    pub fn apply(&mut self, records: &[Record], visible: bool) -> Vec<Effect> {
        let mut effects = Vec::new();
        for record in records {
            match &record.event {
                Event::Replay => {
                    // A replay replaces server state, including requests and approvals from a disconnected turn.
                    let queued = std::mem::take(&mut self.queued);
                    *self = Self { queued, ..Default::default() };
                    effects.clear();
                    effects.extend([Effect::Running(false), Effect::Failed(false)]);
                }
                Event::TurnStart => {
                    (self.open, self.tool) = (true, None);
                    self.hear("", true);
                    self.requests.clear();
                    effects.extend([Effect::Running(true), Effect::Failed(false)]);
                }
                Event::TurnEnd { stop_reason, tokens } => {
                    let failed = stop_reason == "error";
                    self.open = false;
                    self.ends += 1;
                    self.errored |= failed;
                    self.ended_at = Some(record.at);
                    self.tokens = (*tokens).or(self.tokens);
                    effects.extend([Effect::Running(false), Effect::Failed(failed), if visible { Effect::Seen(record.seq) } else { Effect::Unread }]);
                    if !self.said.trim().is_empty() {
                        effects.push(Effect::Said(self.said.trim().into()));
                    }
                    self.hear("", true);
                }
                Event::Permission { title: asked, .. } | Event::Question { message: asked, .. } => {
                    self.requests.push(record.event.clone());
                    if !asked.trim().is_empty() {
                        effects.push(Effect::Said(asked.trim()[..asked.trim().floor_char_boundary(SAID)].into()));
                    }
                }
                Event::Answered { request, .. } => self.requests.retain(|asked| request_of(asked) != Some(request)),
                Event::ToolCall { title, .. } => {
                    self.tool = Some(title.clone());
                    self.hear("", true);
                }
                Event::AgentText { text } => self.hear(text, false),
                Event::Error { text } => self.hear(text, true),
                Event::Gate { question, .. } => self.gate = Some(question.clone()),
                Event::Decided => self.gate = None,
                _ => {}
            }
        }
        effects
    }

    /// Adds to what was said, or starts it `anew`, up to where `SAID` cuts it off.
    fn hear(&mut self, text: &str, anew: bool) {
        if anew {
            self.said.clear();
            self.said_cut = false;
        }
        if !self.said_cut {
            let fits = text.floor_char_boundary(SAID - self.said.len());
            self.said.push_str(&text[..fits]);
            self.said_cut = fits < text.len();
        }
    }

    /// The permission request or question the agent waits on, if any.
    pub fn request(&self) -> Option<&Event> {
        self.requests.first().filter(|_| self.open)
    }

    /// Every permission request and question the open Turn waits on.
    pub fn requests(&self) -> &[Event] {
        if self.open { &self.requests } else { &[] }
    }

    /// What the Session waits on the user for: an approval before a question, as T3 Code's notices tell them.
    pub fn need(&self) -> Option<Need> {
        if self.requests().iter().any(|asked| matches!(asked, Event::Permission { .. })) {
            return Some(Need::Approval);
        }
        (!self.requests().is_empty() || self.gate.is_some()).then_some(Need::Question)
    }

    /// The tool call the open Turn runs last.
    pub fn tool(&self) -> Option<&str> {
        self.tool.as_deref().filter(|_| self.open)
    }

    pub fn gate(&self) -> Option<&str> {
        self.gate.as_deref()
    }

    /// The Stop button: the Turn ends and the queue holds, when it has prompts.
    pub fn stop(&mut self) {
        self.stopping = !self.queued.is_empty();
    }

    /// The prompt to send now that a Turn ended: the queue's first, unless a stop holds the queue once.
    pub fn next_prompt(&mut self) -> Option<Queued> {
        if std::mem::take(&mut self.stopping) || self.queued.is_empty() {
            return None;
        }
        Some(self.queued.remove(0))
    }

    /// The first Turn just ended, without an error.
    pub fn first_ended(&self) -> bool {
        self.ends == 1 && !self.errored
    }
}

/// Whether a batch starts a Turn and whether it ends one.
pub fn bounds(records: &[Record]) -> (bool, bool) {
    let started = records.iter().any(|record| record.event == Event::TurnStart);
    let ended = records.iter().any(|record| matches!(record.event, Event::TurnEnd { .. }));
    (started, ended)
}

fn request_of(event: &Event) -> Option<&Value> {
    match event {
        Event::Permission { request, .. } | Event::Question { request, .. } => Some(request),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_needs_an_approval_before_an_answer() {
        let question = Event::Question { request: Value::from(1), message: "Which one?".into(), schema: Value::Null };
        let permission = Event::Permission { request: Value::from(2), title: "ls".into(), options: Vec::new(), tool: Value::Null };
        let gate = Event::Gate { question: "Go on?".into(), options: Vec::new() };
        let need = |events: Vec<Event>| Turn::of(&(0..).zip(events).map(|(seq, event)| Record { seq, at: 0, event }).collect::<Vec<_>>()).need();
        assert_eq!(need(vec![Event::TurnStart]), None);
        assert_eq!(need(vec![Event::TurnStart, question.clone()]), Some(Need::Question));
        assert_eq!(need(vec![Event::TurnStart, question, permission.clone()]), Some(Need::Approval));
        assert_eq!(need(vec![Event::TurnStart, permission, Event::Answered { request: Value::from(2), answer: Value::Null }]), None);
        assert_eq!(need(vec![gate]), Some(Need::Question));
    }
}
