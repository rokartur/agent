//! A Session's Turn state, folded from its events: whether a Turn is open, the request the agent waits on, the tool it
//! runs, how the Turns ended. No GPUI and no store, so a fold is a plain call; a replay rebuilds it from the events.

use serde_json::Value;

use crate::event::{Event, Record, Tokens};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Turn {
    /// The last Turn started and has not ended.
    pub open: bool,
    /// The open Turn's permission requests and questions not answered yet, oldest first.
    requests: Vec<Event>,
    /// The title of the open Turn's last tool call.
    tool: Option<String>,
    /// How many Turns ended, and whether any ended in an error.
    pub ends: usize,
    pub errored: bool,
    /// When the last Turn ended, in milliseconds since the Unix epoch.
    pub ended_at: Option<u64>,
    /// The last Turn's tokens, when the agent reported them.
    pub tokens: Option<Tokens>,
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
                Event::TurnStart => {
                    (self.open, self.tool) = (true, None);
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
                }
                Event::Permission { .. } | Event::Question { .. } => self.requests.push(record.event.clone()),
                Event::Answered { request, .. } => self.requests.retain(|asked| request_of(asked) != Some(request)),
                Event::ToolCall { title, .. } => self.tool = Some(title.clone()),
                _ => {}
            }
        }
        effects
    }

    /// The permission request or question the agent waits on, if any.
    pub fn request(&self) -> Option<&Event> {
        self.requests.first().filter(|_| self.open)
    }

    /// The tool call the open Turn runs last.
    pub fn tool(&self) -> Option<&str> {
        self.tool.as_deref().filter(|_| self.open)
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
    use serde_json::json;

    use super::*;

    fn records(events: Vec<Event>) -> Vec<Record> {
        events.into_iter().zip(0..).map(|(event, seq)| Record { seq, at: seq * 10, event }).collect()
    }

    fn end(reason: &str) -> Event {
        Event::TurnEnd { stop_reason: reason.into(), tokens: None }
    }

    fn ask(id: u64) -> Event {
        Event::Permission { request: json!(id), title: format!("ask {id}"), options: Vec::new(), tool: Value::Null }
    }

    fn tool(title: &str) -> Event {
        Event::ToolCall { id: title.into(), title: title.into(), kind: String::new(), status: String::new(), input: Value::Null, content: Vec::new(), locations: Vec::new() }
    }

    #[test]
    fn the_state_after_each_list_of_events() {
        let answered = Event::Answered { request: json!(1), answer: Value::Null };
        // Name, events, then the Turn is open, the request it waits on, the tool it runs.
        type Case = (&'static str, Vec<Event>, bool, Option<&'static str>, Option<&'static str>);
        let cases: Vec<Case> = vec![
            ("nothing", vec![], false, None, None),
            ("a running Turn", vec![Event::TurnStart, tool("ls")], true, None, Some("ls")),
            ("an ended Turn shows no tool", vec![Event::TurnStart, tool("ls"), end("end_turn")], false, None, None),
            ("an open request", vec![Event::TurnStart, ask(1), ask(2)], true, Some("ask 1"), None),
            ("an answered request gives way to the next", vec![Event::TurnStart, ask(1), ask(2), answered.clone()], true, Some("ask 2"), None),
            ("a request of an ended Turn waits on nothing", vec![Event::TurnStart, ask(1), end("cancelled")], false, None, None),
            ("a new Turn drops the last one's requests", vec![Event::TurnStart, ask(1), end("cancelled"), Event::TurnStart], true, None, None),
        ];
        for (name, events, open, request, tool) in cases {
            let turn = Turn::of(&records(events));
            let asked = turn.request().map(|event| match event {
                Event::Permission { title, .. } => title.as_str(),
                _ => "",
            });
            assert_eq!((turn.open, asked, turn.tool()), (open, request, tool), "{name}");
        }
    }

    #[test]
    fn an_end_marks_unread_when_hidden_and_seen_when_shown() {
        let batch = records(vec![Event::TurnStart, end("error")]);
        assert_eq!(Turn::default().apply(&batch, false), [Effect::Running(true), Effect::Failed(false), Effect::Running(false), Effect::Failed(true), Effect::Unread]);
        assert_eq!(Turn::default().apply(&batch[1..], true), [Effect::Running(false), Effect::Failed(true), Effect::Seen(1)]);
    }

    #[test]
    fn only_a_single_turn_that_ended_well_is_the_first_turn_ended() {
        assert!(Turn::of(&records(vec![Event::TurnStart, end("end_turn")])).first_ended());
        assert!(!Turn::of(&records(vec![Event::TurnStart, end("error")])).first_ended());
        assert!(!Turn::of(&records(vec![Event::TurnStart, end("end_turn"), Event::TurnStart, end("end_turn")])).first_ended());
    }

    #[test]
    fn folding_the_fixture_in_batches_gives_the_state_of_one_fold() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/store");
        for version in std::fs::read_dir(dir).unwrap() {
            let records = crate::store::read_records(&version.unwrap().path().join("sessions/fixture.log"));
            assert!(records.iter().any(|record| matches!(record.event, Event::TurnEnd { .. })), "the fixture holds a Turn end");
            let mut batched = Turn::default();
            for record in &records {
                batched.apply(std::slice::from_ref(record), true);
            }
            assert_eq!(batched, Turn::of(&records));
        }
    }
}
