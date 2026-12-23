//! What was said in a conversation the Agent CLI keeps, read from its own journal (`~/.agents/sessions/<id>.jsonl`,
//! written by `cli/src/agent/session.rs`). A thread `agent serve` runs keeps no messages in ADE's log, so while the
//! app is not attached to it, this file is the only place they are. Read only, and nothing is started for it.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::agents;
use crate::event::{Event, Record};
use crate::store::SessionMeta;

/// Where the CLI of this user keeps its conversations.
pub fn dir() -> Option<PathBuf> {
    std::env::home_dir().map(|home| home.join(".agents/sessions"))
}

/// The journals of `sessions` that have one here, each with its session.
pub fn all(sessions: &[SessionMeta]) -> Vec<(String, PathBuf)> {
    let Some(dir) = dir() else { return Vec::new() };
    sessions.iter().filter_map(|meta| path_of(&dir, meta).map(|path| (meta.id.clone(), path))).collect()
}

/// The journal of `meta`'s conversation under `sessions`; none when another computer has it, it is not saved, or the
/// session is not the CLI's server's.
pub fn path_of(sessions: &Path, meta: &SessionMeta) -> Option<PathBuf> {
    let id = &meta.agent_session;
    let plain = !id.is_empty() && !id.starts_with('-') && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    (plain && !meta.private && agents::attaches(&meta.command) && agents::attach::host(&meta.command).is_none()).then(|| sessions.join(format!("{id}.jsonl")))
}

/// The prompts and replies in the journal at `path`, in order and without the ones a rewind took back. A line still
/// being written, or one that is not the CLI's, is left out.
pub fn said(path: &Path) -> std::io::Result<Vec<Record>> {
    let bytes = std::fs::read(path)?;
    // By the CLI's own message index: a rewind names the first message it takes back, and tool results count.
    let mut messages: Vec<Vec<Event>> = Vec::new();
    let mut times: Vec<u64> = Vec::new();
    let mut now = 0;
    for line in bytes.split_inclusive(|byte| *byte == b'\n').filter(|line| line.ends_with(b"\n")) {
        let Ok(mut entry) = serde_json::from_slice::<Value>(line) else { continue };
        now = entry["timestamp"].as_u64().unwrap_or(now);
        match entry["type"].as_str() {
            Some("message") => {
                messages.push(spoken(&mut entry));
                times.push(now);
            }
            Some("rewind") => {
                if let Some(index) = entry["index"].as_u64().and_then(|index| usize::try_from(index).ok()) {
                    messages.truncate(index);
                    times.truncate(index);
                }
            }
            _ => {}
        }
    }
    let mut records: Vec<Record> = Vec::new();
    for (mut event, at) in messages.into_iter().zip(times).flat_map(|(events, at)| events.into_iter().map(move |event| (event, at))) {
        // Pieces of one reply are joined by who reads them, and these are whole: the tools between them are not here.
        if let (Event::AgentText { text }, Some(Event::AgentText { .. })) = (&mut event, records.last().map(|last| &last.event)) {
            text.insert_str(0, "\n\n");
        }
        records.push(Record { seq: records.len() as u64, at, event });
    }
    Ok(records)
}

/// What a person or the agent said in one message. The rest of a user's message is what the CLI added for the model.
fn spoken(entry: &mut Value) -> Vec<Event> {
    let display = entry["display"]["text"].as_str().map(str::to_string);
    let steered: Option<Vec<u64>> = entry["steered"].as_array().map(|indices| indices.iter().filter_map(Value::as_u64).collect());
    let message = entry["message"].take();
    let texts = |keep: &dyn Fn(u64) -> bool| -> Vec<String> {
        if let Some(text) = message["content"].as_str() {
            return vec![text.to_string()];
        }
        let blocks = message["content"].as_array().into_iter().flatten();
        (0..).zip(blocks).filter(|(at, block)| keep(*at) && block["type"] == "text").filter_map(|(_, block)| block["text"].as_str().map(str::to_string)).collect()
    };
    let said = match message["role"].as_str() {
        Some("assistant") => return texts(&|_| true).into_iter().map(|text| Event::AgentText { text }).collect(),
        Some("user") => match (display, steered) {
            (Some(text), _) => vec![text],
            (None, Some(steered)) => texts(&|at| steered.contains(&at)),
            (None, None) => texts(&|_| true),
        },
        _ => return Vec::new(),
    };
    said.into_iter().filter(|text| !text.trim().is_empty()).map(|text| Event::User { text, attachments: Vec::new() }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn user(text: &str) -> Value {
        json!({"type": "message", "message": {"role": "user", "content": [{"type": "text", "text": "context for the model"}, {"type": "text", "text": text}]}, "display": {"text": text, "attachments": []}})
    }

    fn reply(text: &str) -> Value {
        json!({"type": "message", "message": {"role": "assistant", "content": [{"type": "thinking", "thinking": "hm"}, {"type": "text", "text": text}]}})
    }

    fn texts(records: &[Record]) -> Vec<String> {
        records
            .iter()
            .map(|record| match &record.event {
                Event::User { text, .. } => format!("user: {text}"),
                Event::AgentText { text } => format!("agent: {text}"),
                other => format!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn a_journal_gives_what_was_said_and_leaves_out_what_was_taken_back_or_added() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("abc.jsonl");
        let results = json!({"type": "message", "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t", "content": "secret output"}]}, "steered": []});
        let queued = json!({"type": "message", "message": {"role": "user", "content": [{"type": "text", "text": "a note"}, {"type": "text", "text": "and lint"}]}, "steered": [1]});
        let lines = [
            json!({"type": "session", "id": "abc", "timestamp": 7}),
            user("build it"),
            reply("on it"),
            results,
            reply("done"),
            json!({"type": "usage", "timestamp": 9}),
            user("wrong turn"),
            reply("oh"),
            json!({"type": "compaction", "summary": "s", "cut": 2}),
            json!({"type": "rewind", "index": 4}),
            queued,
        ];
        let mut text: String = lines.iter().map(|line| format!("{line}\n")).collect();
        text.push_str("not json\n{\"type\":\"message\",\"message\":{\"role\":\"assistant\",\"content\":\"torn");
        std::fs::write(&path, text).unwrap();
        let records = said(&path).unwrap();
        assert_eq!(texts(&records), ["user: build it", "agent: on it", "agent: \n\ndone", "user: and lint"]);
        assert_eq!(records.iter().map(|record| (record.seq, record.at)).collect::<Vec<_>>(), [(0, 7), (1, 7), (2, 7), (3, 9)]);
        assert!(said(&root.path().join("none.jsonl")).is_err());
    }

    #[test]
    fn only_a_saved_conversation_of_this_computer_has_a_journal_here() {
        let meta =
            |command: &[&str], agent_session: &str| SessionMeta { command: command.iter().map(|word| word.to_string()).collect(), agent_session: agent_session.into(), ..SessionMeta::default() };
        let at = |meta: &SessionMeta| path_of(Path::new("/s"), meta);
        assert_eq!(at(&meta(&["agent", "serve"], "ab-1")), Some(Path::new("/s").join("ab-1.jsonl")));
        for other in [meta(&["agent", "acp"], "ab-1"), meta(&["agent", "serve"], ""), meta(&["agent", "serve"], "../x"), SessionMeta { private: true, ..meta(&["agent", "serve"], "ab-1") }] {
            assert_eq!(at(&other), None, "{other:?}");
        }
        let remote = agents::attach::on_host(&["agent".into(), "serve".into()], Some("box"));
        assert_eq!(at(&SessionMeta { command: remote, ..meta(&[], "ab-1") }), None);
    }
}
