//! What a screen reader hears of a conversation (`turn-announcements.ts`, `announcement` and `nextSaid` of
//! `tab-content.tsx`): the turn's status when it changes, and by the person's choice the answers and the tools.

use ade_core::event::{Event, Record};

use super::rows::{Body, LiveThread, Row};
use crate::prefs::Announcements;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Permission,
    Question,
    Working,
    Failed,
    Idle,
}

impl Status {
    pub fn of(shown: &LiveThread) -> Status {
        match shown.thread.open_request().filter(|_| shown.working).map(|row| &row.body) {
            Some(Body::Permission(_)) => Status::Permission,
            Some(_) => Status::Question,
            None if shown.working => Status::Working,
            None if shown.thread.failed => Status::Failed,
            None => Status::Idle,
        }
    }

    /// The words in the window's title, for who reads it there.
    pub fn title(self) -> &'static str {
        match self {
            Status::Permission => "Needs approval",
            Status::Question => "Needs your input",
            Status::Working => "Working",
            Status::Failed => "Failed",
            Status::Idle => "Idle",
        }
    }
}

/// What is said when the status turns from `before` to `after`.
fn announcement(before: Status, after: Status) -> Option<&'static str> {
    match after {
        _ if after == before => None,
        Status::Permission => Some("Needs approval"),
        Status::Question => Some("Needs your input"),
        Status::Failed => Some("Agent failed"),
        Status::Working => Some("Agent working"),
        Status::Idle => (before == Status::Working).then_some("Agent done"),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Said {
    pub status: Status,
    pub ended: usize,
    pub text: &'static str,
}

impl Said {
    /// What is said after this, once `ended` turns have ended. A turn whose work nobody saw, from its start or from the
    /// answer to a request, says "working" first and its end next.
    pub fn next(self, status: Status, ended: usize) -> Said {
        let missed = ended > self.ended && self.status != Status::Working;
        let next = if missed { Status::Working } else { status };
        if next == self.status && ended == self.ended {
            return self;
        }
        Said { status: next, ended, text: announcement(self.status, next).unwrap_or(self.text) }
    }
}

/// Reads new events before the transcript folds its calls: never thoughts, tool arguments or raw results. `pending` is the
/// answer still coming.
pub fn detail(records: &[Record], level: Announcements, pending: &mut String) -> String {
    let mut spoken = Vec::new();
    for Record { event, .. } in records {
        if level == Announcements::Status || matches!(event, Event::TurnStart | Event::Replay) {
            pending.clear();
            continue;
        }
        if let Event::AgentText { text, .. } = event {
            pending.push_str(text);
        }
        if matches!(event, Event::TurnEnd { .. } | Event::Permission { .. } | Event::Question { .. } | Event::ToolCall { .. }) {
            let text = std::mem::take(pending);
            if !text.trim().is_empty() {
                spoken.push(text.trim().to_string());
            }
        }
        if let Event::ToolCall { title, .. } = event
            && level == Announcements::Everything
        {
            spoken.push(title.clone());
        }
    }
    spoken.join(". ")
}

/// Whether the row waits for the person: it says so in its place while its form is over the composer.
pub fn is_request(row: &Row) -> bool {
    matches!(row.body, Body::Permission(_) | Body::Question(_))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::rows::tests::records;
    use super::*;

    #[test]
    fn reading_never_includes_thoughts_or_input_and_waits_for_the_whole_answer() {
        let chunks = records(&[json!({"type": "agent_text", "text": "Public "}), json!({"type": "thought", "text": "Private"}), json!({"type": "agent_text", "text": "answer"})]);
        let call = json!({"type": "tool_call", "title": "Read", "kind": "read", "id": "a", "input": "secret", "content": [], "locations": [], "status": "pending"});
        let mut pending = String::new();
        for (level, spoken) in [(Announcements::Status, ""), (Announcements::Messages, "Public answer"), (Announcements::Everything, "Public answer. Read")] {
            assert_eq!(detail(&chunks, level, &mut pending), "");
            assert_eq!(detail(&records(std::slice::from_ref(&call)), level, &mut pending), spoken);
        }
        detail(&chunks, Announcements::Messages, &mut pending);
        assert_eq!(detail(&records(&[json!({"type": "replay"}), call]), Announcements::Messages, &mut pending), "");
    }

    #[test]
    fn a_change_of_status_is_said_once_and_a_turn_nobody_saw_says_both_its_ends() {
        let idle = Said { status: Status::Idle, ended: 0, text: "" };
        let working = idle.next(Status::Working, 0);
        assert_eq!(working.text, "Agent working");
        assert_eq!(working.next(Status::Working, 0), working);
        assert_eq!(working.next(Status::Permission, 0).text, "Needs approval");
        assert_eq!(working.next(Status::Idle, 1).text, "Agent done");
        let missed = idle.next(Status::Idle, 1);
        assert_eq!((missed.status, missed.text), (Status::Working, "Agent working"));
        assert_eq!(missed.next(Status::Idle, 1).text, "Agent done");
        // After a question its work is said before how it ended.
        assert_eq!(working.next(Status::Question, 0).next(Status::Failed, 1).text, "Agent working");
    }
}
