//! The records a fork or a side chat starts from: the source's conversation up to a reply, as a log of its own. No store
//! and no window here, so each rule is a plain call.

use ade_core::event::{self, ConfigOption, Event, Record};
use ade_core::turn::Turn;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// A side chat's title until its agent names it, as T3 Code's.
pub const SIDE_TITLE: &str = "Side chat";
/// The history a summary reads, in bytes: GPUI's `fork_with_summary`.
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

/// The page chose a reply in rows that may be older than the log. `expected` is the last prompt it means to keep.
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

/// Whether anyone wrote in the copy: a prompt of its own, or a draft that is not the one it opened with. A session
/// without `origin` was not made here and always counts as used.
#[cfg(test)]
pub fn used(records: &[Record], draft: &str, origin: Option<&Origin>, served: bool) -> bool {
    origin.is_none_or(|origin| draft != origin.draft || prompted(records, origin, served))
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

/// What a summary asks the source's agent, in GPUI's words. Empty when the conversation holds nothing to summarize.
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
    use ade_core::event::Choice;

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

    fn texts(copied: &Copied) -> Vec<String> {
        copied
            .records
            .iter()
            .filter_map(|record| match &record.event {
                Event::User { text, .. } | Event::AgentText { text } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn copy_holds_the_events_up_to_the_reply_and_none_after() {
        let copied = copy(two_turns(), 1);
        assert_eq!(texts(&copied), ["first", "one"]);
        assert_eq!(copied.turns, 1);
        // Numbered from zero, in order, with the time each was written.
        assert_eq!(copied.records.iter().map(|record| record.seq).collect::<Vec<_>>(), [0, 1, 2, 3]);
        assert_eq!(copied.records[0].at, 1_001);
        // Neither the agent session to resume nor the source's title comes along.
        assert!(!copied.records.iter().any(|record| matches!(record.event, Event::Started { .. } | Event::Title { .. })));
    }

    #[test]
    fn copy_of_more_turns_than_there_are_is_the_whole_conversation_and_of_none_is_empty() {
        for turns in [2, 3, u32::MAX] {
            let copied = copy(two_turns(), turns);
            assert_eq!((texts(&copied), copied.turns), (vec!["first".to_string(), "one".into(), "second".into(), "two".into()], 2));
        }
        assert_eq!(copy(two_turns(), 0), Copied::default());
        assert_eq!(copy(Vec::new(), 1), Copied::default());
    }

    #[test]
    fn copy_skips_rewound_records_and_the_marker_that_retired_them() {
        let mut source = two_turns();
        let at = source.len() as u64;
        source.push(Record { seq: at, at: 0, event: Event::Rewind { from: 6 } });
        source.extend(records(vec![user("again"), Event::TurnStart, agent("three"), end()]).into_iter().map(|record| Record { seq: record.seq + at + 1, ..record }));
        let copied = copy(source.clone(), u32::MAX);
        assert_eq!(texts(&copied), ["first", "one", "again", "three"]);
        assert_eq!(copied.turns, 2);
        assert!(!copied.records.iter().any(|record| matches!(record.event, Event::Rewind { .. })));
        // The copy reads back whole: nothing in it retires anything.
        assert_eq!(event::retire(copied.records.clone()), copied.records);
        // The reply to the retired prompt is not the second Turn's.
        assert_eq!(texts(&copy(source, 1)), ["first", "one"]);
    }

    #[test]
    fn a_cut_above_a_clear_continues_the_conversation_and_one_below_keeps_the_clear() {
        let clear = || Event::Handoff { from: "Codex".into(), to: "Codex".into(), fresh: true };
        let is_clear = |record: &Record| matches!(record.event, Event::Handoff { fresh: true, .. });
        let before = vec![user("first"), Event::TurnStart, agent("one"), end(), clear(), clear()];
        let after = [before.clone(), vec![user("second"), Event::TurnStart, agent("two"), end()]].concat();
        // With or without a prompt under it, the reply above is cut before the line.
        for source in [before.clone(), after.clone()] {
            let above = copy(records(source), 1);
            assert_eq!((texts(&above), above.turns), (vec!["first".to_string(), "one".into()], 1));
            assert!(!above.records.iter().any(is_clear));
            assert_eq!(event::since_fresh(&above.records), above.records);
            assert!(summary_ask(&above.records).contains("User: first"));
        }
        let below = copy(records(after), 2);
        assert_eq!(texts(&Copied { records: event::since_fresh(&below.records).to_vec(), turns: 0 }), ["second", "two"]);
        // A side chat takes the thread as it stands: the agent started anew.
        assert!(event::since_fresh(&copy(records(before), u32::MAX).records).is_empty());
    }

    #[test]
    fn copy_closes_a_turn_the_cut_leaves_open_and_only_that_one() {
        let running =
            records(vec![user("first"), Event::TurnStart, Event::Permission { request: serde_json::json!(7), title: "Run it?".into(), options: Vec::new(), tool: Value::Null }, agent("thinking")]);
        let copied = copy(running, u32::MAX);
        assert_eq!(copied.records.last().unwrap().event, end());
        let turn = Turn::of(&copied.records);
        assert!(!turn.open && turn.request().is_none());
        // A whole Turn keeps its own end.
        let whole = copy(two_turns(), u32::MAX);
        assert_eq!(whole.records.iter().filter(|record| matches!(record.event, Event::TurnEnd { .. })).count(), 2);
    }

    #[test]
    fn copy_leaves_out_what_is_never_stored() {
        let mut source = two_turns();
        source.insert(3, Record { seq: 0, at: 0, event: Event::OpenPage { url: "https://private.example/token".into() } });
        source.insert(4, Record { seq: 0, at: 0, event: Event::Link { up: false } });
        source.insert(5, Record { seq: 0, at: 0, event: Event::Replay });
        source.insert(6, Record { seq: 0, at: 0, event: Event::PluginStatus { plugins: Vec::new() } });
        let source: Vec<Record> = source.into_iter().enumerate().map(|(seq, record)| Record { seq: seq as u64, ..record }).collect();
        let copied = copy(source, u32::MAX);
        assert!(
            !copied
                .records
                .iter()
                .any(|record| matches!(record.event, Event::OpenPage { .. } | Event::MoveProposal { .. } | Event::Push { .. } | Event::PluginStatus { .. } | Event::Link { .. } | Event::Replay))
        );
        assert_eq!(texts(&copied), ["first", "one", "second", "two"]);
    }

    #[test]
    fn position_is_the_last_kept_prompt_the_page_saw() {
        let copied = copy(two_turns(), 1);
        assert_eq!(check_position(&copied, 1, Some("first")), Ok(()));
        assert_eq!(check_position(&copied, 1, None), Ok(()));
        assert_eq!(check_position(&copied, 1, Some("second")), Err(CHANGED.into()));
        // The page counted a prompt the log no longer has.
        assert_eq!(check_position(&copy(two_turns(), 3), 3, Some("second")), Err(CHANGED.into()));
        assert_eq!(check_position(&copy(Vec::new(), 1), 1, Some("first")), Err(CHANGED.into()));
    }

    #[test]
    fn used_is_a_prompt_of_its_own_or_a_draft_someone_changed() {
        let origin = Origin { records: 4, turns: 1, draft: "> quote\n\n".into() };
        let mut log = copy(two_turns(), 1).records;
        assert!(!used(&log, "> quote\n\n", Some(&origin), false));
        assert!(used(&log, "> quote\n\nand a question", Some(&origin), false));
        log.push(Record { seq: 4, at: 0, event: Event::Notice { text: "Worktree ready".into() } });
        assert!(!used(&log, "> quote\n\n", Some(&origin), false));
        log.push(Record { seq: 5, at: 0, event: user("why?") });
        assert!(used(&log, "> quote\n\n", Some(&origin), false));
        // A session server's copy has no log here: its prompts are counted.
        let served = Origin { records: 0, turns: 2, draft: String::new() };
        assert!(!used(&two_turns(), "", Some(&served), true));
        assert!(used(&records(vec![user("a"), user("b"), user("c")]), "", Some(&served), true));
        // A session made before this, or by anything else, is never taken for unused.
        assert!(used(&[], "", None, false));
    }

    #[test]
    fn origin_reads_back_from_the_index_record() {
        let mut extra = Map::new();
        assert_eq!(origin(&extra), None);
        let made = Origin { records: 9, turns: 3, draft: "d".into() };
        extra.insert(ORIGIN.into(), serde_json::to_value(&made).unwrap());
        assert_eq!(origin(&extra), Some(made));
        extra.insert(ORIGIN.into(), serde_json::json!("newer"));
        assert_eq!(origin(&extra), None);
    }

    #[test]
    fn titles_and_drafts() {
        assert_eq!(fork_title("  Fix the build "), "Fix the build fork");
        assert_eq!(fork_title(""), "Fork");
        assert_eq!(fork_title(&"ż".repeat(300)).chars().count(), 100 + " fork".len());
        assert_eq!(draft_of(None), Ok(String::new()));
        assert_eq!(draft_of(Some("> a\n\n".into())), Ok("> a\n\n".into()));
        assert!(draft_of(Some("x".repeat(QUOTE_LIMIT + 1))).is_err());
    }

    #[test]
    fn summary_asks_with_the_conversation_and_becomes_the_forks_only_record() {
        let ask = summary_ask(&copy(two_turns(), 1).records);
        assert!(ask.starts_with("Summarize this conversation for another agent that continues it"));
        assert!(ask.contains("User: first") && ask.contains("Agent: one") && !ask.contains("second"));
        assert_eq!(summary_ask(&[]), "");
        let log = summary_records("source", "Fix", "Done: a. Left: b.".into(), 5);
        assert_eq!(log, [Record { seq: 0, at: 5, event: Event::Report { session: "source".into(), title: "summary of Fix".into(), text: "Done: a. Left: b.".into() } }]);
    }

    fn option(id: &str, category: &str, current: &str, choices: &[&str]) -> ConfigOption {
        ConfigOption {
            id: id.into(),
            name: id.to_uppercase(),
            category: category.into(),
            current: current.into(),
            choices: choices.iter().map(|value| Choice { value: (*value).into(), name: (*value).into(), description: String::new(), audio_input: None }).collect(),
            ..ConfigOption::default()
        }
    }

    #[test]
    fn inherit_takes_the_sources_model_effort_and_mode_when_the_new_agent_offers_them() {
        let source =
            [option("mode", "mode", "acceptEdits", &["default", "acceptEdits"]), option("model", "model", "opus", &["sonnet", "opus"]), option("effort", "thought_level", "high", &["low", "high"])];
        let mine =
            [option("mode", "mode", "default", &["default", "acceptEdits"]), option("model", "model", "sonnet", &["sonnet", "opus"]), option("effort", "thought_level", "high", &["low", "high"])];
        let (set, left) = inherited(&source, &mine, "");
        // The model goes first, and a picker already on the source's value is left alone.
        assert_eq!(set.iter().map(|(option, value)| (option.id.as_str(), value.as_str())).collect::<Vec<_>>(), [("model", "opus"), ("mode", "acceptEdits")]);
        assert!(left.is_empty());
        // What the new agent does not offer stays on its default and is named.
        let fewer = [option("model", "model", "sonnet", &["sonnet"]), option("mode", "mode", "default", &["default", "acceptEdits"])];
        let (set, left) = inherited(&source, &fewer, "");
        assert_eq!((set.len(), left), (1, vec!["MODEL".to_string()]));
        // A mode past the session's limit is never carried.
        let (set, left) = inherited(&source, &mine, "default");
        assert_eq!(set.iter().map(|(option, _)| option.id.as_str()).collect::<Vec<_>>(), ["model"]);
        assert_eq!(left, ["MODE"]);
        assert_eq!(inherited(&[], &mine, ""), (Vec::new(), Vec::new()));
    }

    #[test]
    fn options_are_the_last_config_on_the_mode_the_agent_switched_to() {
        let log =
            records(vec![Event::Config { options: vec![option("mode", "mode", "default", &["default", "plan"]), option("model", "model", "sonnet", &["sonnet"])] }, Event::Mode { id: "plan".into() }]);
        let options = options_of(&log);
        assert_eq!(options.iter().map(|option| option.current.as_str()).collect::<Vec<_>>(), ["plan", "sonnet"]);
        assert!(options_of(&[]).is_empty());
    }
}
