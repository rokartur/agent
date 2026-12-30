//! The records a fork or a side chat starts from: the source's conversation up to a reply, as a log of its own. No store
//! and no window here, so each rule is a plain call.

use ade_core::event::{self, ConfigOption, Event, Record};
use ade_core::turn::Turn;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// A side chat's title until its agent names it, as T3 Code's.
pub const SIDE_TITLE: &str = "Side chat";
/// The history a summary reads, in bytes.
pub const SUMMARY_BUDGET: usize = 64_000;
/// A quote larger than this is not a draft a person would send.
pub const QUOTE_LIMIT: usize = 100_000;
pub const CHANGED: &str = "The conversation changed. Select the reply again.";

/// The start of a fork or a side chat.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Copied {
    pub records: Vec<Record>,
    /// The prompts among them.
    pub turns: u32,
}

/// The source's `records` before its prompt number `turns`, counted from zero: its first `turns` prompts with their
/// replies, numbered from zero again. `u32::MAX` keeps the whole conversation.
///
/// Left out: what a later `Rewind` retired and the marker itself, whose `from` names a seq of the source; `Started`,
/// which names the agent session the copy must not resume; `Replay`; the source's `Title`; and what is never stored,
/// `OpenPage`, `PluginStatus` and `Link`. A Turn the cut leaves open ends here, so the copy neither works nor waits on a request no
/// agent asked it. A `/clear` after the last kept prompt is left out too: the cut names a reply above it, and the copy
/// continues that conversation. The whole conversation keeps it, so its copy starts anew where the source did.
pub fn copy(records: Vec<Record>, turns: u32) -> Copied {
    let records = event::retire(records);
    let prompt = |record: &&Record| matches!(record.event, Event::User { .. });
    let end = records.iter().enumerate().filter(|(_, record)| prompt(record)).nth(turns as usize).map_or(records.len(), |(at, _)| at);
    let mut kept = &records[..end];
    if kept.iter().filter(prompt).count() >= turns as usize {
        let last = kept.iter().rposition(|record| prompt(&record)).unwrap_or(0);
        if let Some(clear) = kept[last..].iter().position(|record| matches!(record.event, Event::Handoff { fresh: true, .. })) {
            kept = &kept[..last + clear];
        }
    }
    let carried = |record: &&Record| {
        !matches!(
            record.event,
            Event::Started { .. }
                | Event::Replay
                | Event::Title { .. }
                | Event::Rewind { .. }
                | Event::OpenPage { .. }
                | Event::MoveProposal { .. }
                | Event::Push { .. }
                | Event::PluginStatus { .. }
                | Event::Link { .. }
        )
    };
    let mut events: Vec<(u64, Event)> = kept.iter().filter(carried).map(|record| (record.at, record.event.clone())).collect();
    if Turn::of(kept).open {
        events.push((kept.last().map_or(0, |record| record.at), Event::TurnEnd { stop_reason: "end_turn".into(), tokens: None }));
    }
    let turns = kept.iter().filter(prompt).count() as u32;
    Copied { records: events.into_iter().enumerate().map(|(seq, (at, event))| Record { seq: seq as u64, at, event }).collect(), turns }
}

/// The window chose a reply in rows that may be older than the log. `expected` is the last prompt it means to keep.
pub fn check_position(copied: &Copied, turns: u32, expected: Option<&str>) -> Result<(), String> {
    let Some(expected) = expected else { return Ok(()) };
    let last = copied.records.iter().rev().find_map(|record| match &record.event {
        Event::User { text, .. } => Some(text.as_str()),
        _ => None,
    });
    if copied.turns != turns || last != Some(expected) {
        return Err(CHANGED.into());
    }
    Ok(())
}

/// What a fork or a side chat was made with, kept in its index record as `branch`: a side chat nobody wrote in is
/// told from one in use by it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Origin {
    /// The records copied: its own start at this seq. Zero for a session server's copy, which has no log here.
    #[serde(default)]
    pub records: u64,
    /// The prompts copied.
    #[serde(default)]
    pub turns: u32,
    /// The draft it opened with.
    #[serde(default)]
    pub draft: String,
}

pub const ORIGIN: &str = "branch";

pub fn origin(extra: &Map<String, Value>) -> Option<Origin> {
    extra.get(ORIGIN).cloned().and_then(|value| serde_json::from_value(value).ok())
}

/// Whether the copy has a prompt of its own in `records`: past the copied ones in its log, or more of them than were
/// copied in what a session server holds.
pub fn prompted(records: &[Record], origin: &Origin, served: bool) -> bool {
    let prompt = |record: &&Record| matches!(record.event, Event::User { .. });
    if served {
        return records.iter().filter(prompt).count() as u32 > origin.turns;
    }
    records.iter().filter(prompt).any(|record| record.seq >= origin.records)
}

/// `<title> fork`, as T3 Code names one.
pub fn fork_title(source: &str) -> String {
    let source = source.trim();
    if source.is_empty() {
        return "Fork".into();
    }
    let kept = event::floor_char_boundary(source, source.len().min(200));
    format!("{} fork", &source[..kept])
}

/// The draft a quote opens with. A missing quote is an empty draft.
pub fn draft_of(quote: Option<String>) -> Result<String, String> {
    let quote = quote.unwrap_or_default();
    if quote.len() > QUOTE_LIMIT {
        return Err("The selection is too long to quote. Select a shorter passage.".into());
    }
    Ok(quote)
}

/// What a summary asks the source's agent. Empty when the conversation holds nothing to summarize.
pub fn summary_ask(records: &[Record]) -> String {
    let history = event::history(event::since_fresh(records).iter().map(|record| &record.event), SUMMARY_BUDGET);
    if history.is_empty() {
        return String::new();
    }
    format!("Summarize this conversation for another agent that continues it: the task, what was decided and done, and what is left. Reply with the summary only.\n\n{history}")
}

/// A fork's whole log when it starts from a summary: the source's report.
pub fn summary_records(source: &str, title: &str, text: String, at: u64) -> Vec<Record> {
    vec![Record { seq: 0, at, event: Event::Report { session: source.into(), title: format!("summary of {title}"), text } }]
}

/// The agent's pickers after `records`: its last `Config`, on the mode it switched to since.
pub fn options_of(records: &[Record]) -> Vec<ConfigOption> {
    let mut options = Vec::new();
    for record in records {
        match &record.event {
            Event::Config { options: shown } => options.clone_from(shown),
            Event::Mode { id } => options = event::with_mode(&options, id),
            _ => {}
        }
    }
    options
}

/// The picker values a side chat takes over from its source: each of the new agent's `mine` pickers that the source
/// has under the same id and category, on another value the new agent offers. The model first: an agent may offer
/// other modes and efforts for another model. The second list names what could not be carried.
pub fn inherited(source: &[ConfigOption], mine: &[ConfigOption], max_mode: &str) -> (Vec<(ConfigOption, String)>, Vec<String>) {
    let (mut set, mut left) = (Vec::new(), Vec::new());
    for category in ["model", "thought_level", "mode"] {
        for option in mine.iter().filter(|option| option.category == category) {
            let Some(from) = source.iter().find(|from| from.id == option.id && from.category == category) else { continue };
            if from.current == option.current || from.current.is_empty() {
                continue;
            }
            let offered = option.choices.iter().any(|choice| choice.value == from.current);
            let allowed = category != "mode" || max_mode.is_empty() || event::mode_within(&from.current, max_mode);
            if offered && allowed {
                set.push((option.clone(), from.current.clone()));
            } else {
                left.push(if option.name.is_empty() { category.to_string() } else { option.name.clone() });
            }
        }
    }
    (set, left)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    pub(crate) fn records(events: Vec<Event>) -> Vec<Record> {
        events.into_iter().enumerate().map(|(seq, event)| Record { seq: seq as u64, at: 1_000 + seq as u64, event }).collect()
    }

    pub(crate) fn user(text: &str) -> Event {
        Event::User { text: text.into(), attachments: Vec::new() }
    }

    pub(crate) fn agent(text: &str) -> Event {
        Event::AgentText { text: text.into() }
    }

    pub(crate) fn end() -> Event {
        Event::TurnEnd { stop_reason: "end_turn".into(), tokens: None }
    }

    /// Two whole Turns and their bookkeeping.
    pub(crate) fn two_turns() -> Vec<Record> {
        records(vec![
            Event::Started { agent_session: "agent-1".into(), private: false, resumed: false, version: String::new() },
            user("first"),
            Event::TurnStart,
            agent("one"),
            end(),
            Event::Title { title: "Source".into() },
            user("second"),
            Event::TurnStart,
            agent("two"),
            end(),
        ])
    }
}
