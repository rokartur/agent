//! The end of a long transcript on its own, for a device on a slow link that shows it before the rest arrives.

use std::mem::discriminant;

use ade_core::event::{Event, Record, floor_char_boundary};
use serde_json::Value;

/// What 1 Mbit brings in 0.8 s.
const BUDGET: usize = 100 << 10;
/// Under three times the last turns the whole takes one answer: two would show little sooner and take longer.
const SPLIT: usize = 3;
/// The thread shows a call closed, so of a longer output the last turns hold only the start.
const OUTPUT: usize = 2 << 10;

/// The last turns of `records` after the records that say how the thread stands, and how many of those there are. None
/// when what follows the first `same` records, which the device has, is too little to split.
pub(super) fn of(records: &[Record], same: usize) -> Option<(Vec<Record>, usize)> {
    let mut turns: Vec<Vec<Record>> = Vec::new();
    let (mut from, mut size) = (records.len(), 0);
    for start in turn_starts(records).into_iter().rev() {
        let turn: Vec<Record> = records[start..from].iter().map(shortened).collect();
        let length: usize = turn.iter().map(length).sum();
        if !turns.is_empty() && size + length > BUDGET {
            break;
        }
        (from, size) = (start, size + length);
        turns.push(turn);
    }
    let mut rest = 0;
    let long = records[same..].iter().rev().any(|record| {
        rest += length(record);
        rest > SPLIT * size.max(BUDGET)
    });
    if turns.is_empty() || !long {
        return None;
    }
    let mut end = state_of(&records[..from]);
    let turns_from = end.len();
    end.extend(turns.into_iter().rev().flatten());
    Some((end, turns_from))
}

fn length(record: &Record) -> usize {
    serde_json::to_vec(record).map_or(0, |json| json.len())
}

/// Where each turn starts: at its prompt or what woke the session, else where the agent starts by itself. A prompt sent
/// into a running turn is part of it. The history an agent loads has prompts and no bounds of turns.
fn turn_starts(records: &[Record]) -> Vec<usize> {
    let asks = |record: &Record| matches!(record.event, Event::User { .. } | Event::Woke { .. });
    let mut starts = Vec::new();
    let (mut asked, mut running) = (false, false);
    for (index, record) in records.iter().enumerate() {
        match record.event {
            Event::User { .. } | Event::Woke { .. } if !running => {
                if index == 0 || !asks(&records[index - 1]) {
                    starts.push(index);
                }
                asked = true;
            }
            Event::TurnStart => {
                if !asked {
                    starts.push(index);
                }
                (asked, running) = (false, true);
            }
            Event::TurnEnd { .. } => (asked, running) = (false, false),
            Event::Replay => {
                starts.clear();
                (asked, running) = (false, false);
            }
            _ => {}
        }
    }
    starts
}

/// Of the records left out, those the page needs for what it shows beside the turns, as `applyOne` and `crewAfter` in
/// ade/web read them: the last of each kind, and all that a crew's tasks stand on or that calls the session private.
fn state_of(records: &[Record]) -> Vec<Record> {
    let stays = |event: &Event| matches!(event, Event::Task { .. } | Event::Report { .. } | Event::Dispatched { .. } | Event::Gate { .. } | Event::Decided | Event::Started { private: true, .. });
    let mut kept: Vec<Record> = Vec::new();
    let mut spent = None;
    for record in records {
        if matches!(record.event, Event::Link { up: true } | Event::Started { resumed: true, .. }) {
            kept.retain(|old| !matches!(old.event, Event::Replay));
        }
        let mut record = record.clone();
        match &mut record.event {
            // The agent's own history takes the place of what came before it, but not of the crew.
            Event::Replay => {
                kept.retain(|old| stays(&old.event));
                spent = None;
            }
            Event::Task { prompt: text, .. } | Event::Report { text, .. } => text.clear(),
            event if stays(event) => {}
            Event::Usage { cost, .. } => {
                *cost = cost.or(spent);
                spent = *cost;
                kept.retain(|old| !matches!(old.event, Event::Usage { .. }));
            }
            Event::Started { .. } | Event::Link { .. } | Event::Config { .. } | Event::Mode { .. } | Event::Commands { .. } | Event::Plan { .. } => {
                kept.retain(|old| stays(&old.event) || discriminant(&old.event) != discriminant(&record.event));
            }
            _ => continue,
        }
        kept.push(record);
    }
    kept
}

fn shortened(record: &Record) -> Record {
    let mut record = record.clone();
    let (content, output) = match &mut record.event {
        Event::ToolCall { content, .. } => (Some(content), None),
        Event::ToolUpdate { content, output, .. } => (content.as_mut(), output.as_mut()),
        _ => return record,
    };
    content.into_iter().flatten().filter_map(|item| item.pointer_mut("/content/text")).chain(output).for_each(cut);
    record
}

fn cut(value: &mut Value) {
    match value {
        Value::String(text) if text.len() > OUTPUT => {
            text.truncate(floor_char_boundary(text, OUTPUT));
            text.push_str("…\n[The rest is still loading]");
        }
        Value::Array(items) => items.iter_mut().for_each(cut),
        Value::Object(fields) => fields.values_mut().for_each(cut),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn records(events: &[Value]) -> Vec<Record> {
        events.iter().zip(0..).map(|(event, seq)| Record { seq, at: 1_000 + seq, event: serde_json::from_value(event.clone()).unwrap() }).collect()
    }

    fn turn(prompt: &str, size: usize) -> [Value; 4] {
        [json!({"type": "user", "text": prompt}), json!({"type": "turn_start"}), json!({"type": "agent_text", "text": "x".repeat(size)}), json!({"type": "turn_end", "stop_reason": "end_turn"})]
    }

    fn seqs(records: &[Record]) -> Vec<u64> {
        records.iter().map(|record| record.seq).collect()
    }

    #[test]
    fn whole_turns_that_fit_come_after_how_the_thread_stands() {
        let mut events = vec![
            json!({"type": "started", "agent_session": "a", "private": true}),
            json!({"type": "started", "agent_session": "a"}),
            json!({"type": "config", "options": []}),
            json!({"type": "usage", "used": 1, "size": 2, "cost": 0.5}),
            json!({"type": "task", "name": "one", "prompt": "long"}),
            json!({"type": "plan", "entries": []}),
        ];
        events.extend(turn("first", 900 << 10));
        events.extend([json!({"type": "plan", "entries": []}), json!({"type": "usage", "used": 3, "size": 4})]);
        events.extend(turn("second", 40 << 10));
        let last = events.len() as u64;
        // A prompt sent into the running turn does not start another.
        events.extend([json!({"type": "user", "text": "third"}), json!({"type": "turn_start"}), json!({"type": "user", "text": "and"}), json!({"type": "permission", "request": 7})]);
        let (end, from) = of(&records(&events), 0).unwrap();
        assert_eq!(seqs(&end[..from]), [0, 1, 2, 4, 10, 11]);
        assert_eq!(serde_json::to_value(&end[5].event).unwrap()["cost"], json!(0.5), "a report without a cost leaves the last one");
        assert_eq!(seqs(&end[from..]), (last - 4..last + 4).collect::<Vec<_>>());
    }

    #[test]
    fn one_answer_when_little_follows_what_the_device_has() {
        let events: Vec<Value> = (0..20).flat_map(|_| turn("go", 40 << 10)).collect();
        let long = records(&events);
        assert!(of(&long, 0).is_some());
        assert!(of(&long, long.len() - 20).is_none(), "five turns after its copy");
        assert!(of(&long[..24], 0).is_none());
        // One turn is never cut, however long.
        assert!(of(&records(&turn("go", 5 << 20)), 0).is_none());
        assert!(of(&[], 0).is_none());
    }

    #[test]
    fn the_last_turn_comes_whole_with_the_prompt_sent_into_it() {
        let mut events: Vec<Value> = (0..20).flat_map(|_| turn("go", 40 << 10)).collect();
        let last = events.len() as u64;
        let text = json!({"type": "agent_text", "text": "x".repeat(90 << 10)});
        events.extend([json!({"type": "user", "text": "last"}), json!({"type": "turn_start"}), text.clone(), json!({"type": "user", "text": "and"}), text]);
        assert_eq!(seqs(&of(&records(&events), 0).unwrap().0), (last..last + 5).collect::<Vec<_>>());
    }

    #[test]
    fn a_long_output_of_the_last_turn_comes_cut() {
        let long = "ż".repeat(1 << 20);
        let events = [
            json!({"type": "user", "text": "go"}),
            json!({"type": "turn_start"}),
            json!({"type": "tool_call", "id": "1", "content": [{"type": "content", "content": {"type": "text", "text": long}}]}),
            json!({"type": "tool_update", "id": "1", "output": {"exit_code": 1, "stdout": [long]}}),
        ];
        let (end, from) = of(&records(&events), 0).unwrap();
        assert_eq!((from, end.len()), (0, 4));
        let output = serde_json::to_value(&end[3].event).unwrap()["output"].clone();
        assert_eq!(output["exit_code"], json!(1));
        assert!(output["stdout"][0].as_str().unwrap().ends_with("[The rest is still loading]"));
        assert!(end.iter().map(length).sum::<usize>() < 3 * OUTPUT);
    }

    #[test]
    fn a_replay_takes_the_place_of_all_but_the_crew() {
        let mut events = vec![json!({"type": "task", "name": "one"}), json!({"type": "config", "options": []})];
        events.extend(turn("gone", 10));
        // The history has no bounds of turns.
        events.push(json!({"type": "replay"}));
        events.extend((0..20).flat_map(|_| [json!({"type": "user", "text": "old"}), json!({"type": "agent_text", "text": "x".repeat(40 << 10)})]));
        let replaying = of(&records(&events), 0).unwrap();
        assert_eq!(seqs(&replaying.0), [0, 6, 43, 44, 45, 46]);
        assert_eq!(replaying.1, 2);
        events.push(json!({"type": "link", "up": true}));
        events.extend(turn("new", 90 << 10));
        assert_eq!(seqs(&of(&records(&events), 0).unwrap().0), [0, 47, 48, 49, 50, 51], "the replay is over");
    }
}
