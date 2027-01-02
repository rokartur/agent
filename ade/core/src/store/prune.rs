//! Takes the old steps, tool calls and reasoning, out of the log of an idle thread. Messages, the edges of its turns
//! and every record this build cannot read stay as they were written.

use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::{Stamp, check_destination, create_sibling, frame, framed, payloads, stamp, unreadable, wait_for_writer, writing};
use crate::event::{Event, Record};

const SUFFIX: &str = ".prune";

/// Tools whose result the thread shows as a card of its own.
const CARDS: [&str; 8] = ["Page", "ExitPlanMode", "ImageGenerate", "WidgetSet", "agent_widget_set", "environment_start", "html_render", "send_to_user"];

/// A log without its old steps, in a file beside it until `commit` puts it in place. Dropped, it goes away.
pub struct Pruned {
    path: PathBuf,
    written: PathBuf,
    from: Stamp,
}

impl Drop for Pruned {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.written);
    }
}

/// Writes the log at `path` without its steps, when its last record is older than `before`. The log itself stays as it
/// is. None when there is nothing to take out.
pub fn prepare(path: &Path, before: u64) -> Result<Option<Pruned>, String> {
    wait_for_writer()?;
    let failed = |error| unreadable(path, &error);
    let from = stamp(path).map_err(failed)?;
    let Some(kept) = without_steps(&fs::read(path).map_err(failed)?, before)? else { return Ok(None) };
    let failed = |error| format!("Cannot delete old tool calls of {}: {error}. The log is unchanged.", path.display());
    let (written, mut file) = create_sibling(path, SUFFIX).map_err(failed)?;
    let pruned = Pruned { path: path.into(), written, from };
    file.write_all(&kept).and_then(|_| file.sync_all()).map_err(failed)?;
    Ok(Some(pruned))
}

impl Pruned {
    /// Puts the shorter log in place of the one it was made from. False when that one changed since. The caller makes
    /// sure no thread holds the log open.
    pub fn commit(self) -> Result<bool, String> {
        let path = &self.path;
        let failed = |error| format!("Cannot delete old tool calls of {}: {error}. The log is unchanged.", path.display());
        wait_for_writer()?;
        let file = OpenOptions::new().read(true).write(true).open(path).map_err(failed)?;
        let _guard = writing(&file, path)?;
        if stamp(path).map_err(failed)? != self.from {
            return Ok(false);
        }
        check_destination(path).and_then(|_| fs::rename(&self.written, path)).map_err(failed)?;
        #[cfg(unix)]
        if let Some(folder) = path.parent()
            && let Err(error) = fs::File::open(folder).and_then(|folder| folder.sync_all())
        {
            eprintln!("ade: the shorter log {} is in place, its folder could not be synced: {error}", path.display());
        }
        Ok(true)
    }
}

/// Deletes what a cleanup that was cut off left beside the logs in `folder`.
pub fn clear_unfinished(folder: &Path) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().contains(&format!(".log{SUFFIX}")) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// None for a log with nothing to take out, a damaged or unfamiliar end, an open turn, or a last record not older than
/// `before`.
fn without_steps(bytes: &[u8], before: u64) -> Result<Option<Vec<u8>>, String> {
    let mut frames = Vec::new();
    let mut at = 0;
    while let Some((payload, true)) = frame(&bytes[at..]) {
        let end = at + 8 + payload.len();
        frames.push((&bytes[at..end], serde_json::from_slice::<Record>(payload).ok()));
        at = end;
    }
    let Some((_, Some(newest))) = frames.last() else { return Ok(None) };
    let records = || frames.iter().filter_map(|(_, record)| record.as_ref());
    let edge = records().rfind(|record| matches!(record.event, Event::TurnStart | Event::TurnEnd { .. }));
    if at < bytes.len() || newest.at >= before || edge.is_some_and(|record| matches!(record.event, Event::TurnStart)) {
        return Ok(None);
    }
    let kept = kept_calls(records());
    // The next record's seq follows the last one's.
    let newest = newest.seq;
    let mut out = Vec::with_capacity(bytes.len());
    // Whether the last message kept would run into the next one: they read as one without a step between them.
    let mut in_text = false;
    for (whole, record) in &frames {
        let Some(record) = record else {
            out.extend_from_slice(whole);
            continue;
        };
        let step = match &record.event {
            Event::Thought { .. } => true,
            Event::ToolCall { id, .. } | Event::ToolUpdate { id, .. } => !kept.contains(id.as_str()),
            _ => false,
        };
        if !step || record.seq == newest {
            out.extend_from_slice(whole);
            in_text = match record.event {
                Event::AgentText { .. } => true,
                Event::User { .. } | Event::TurnStart | Event::ToolCall { .. } => false,
                _ => in_text,
            };
        } else if in_text {
            let seam = Record { event: Event::Thought { text: String::new() }, ..*record };
            out.extend(framed(&payloads(&[seam])?));
            in_text = false;
        }
    }
    Ok((out.len() < bytes.len()).then_some(out))
}

/// The calls that are more than a step of the work: one that failed, a subagent's card, and one whose result the
/// thread shows.
fn kept_calls<'a>(records: impl Iterator<Item = &'a Record>) -> HashSet<&'a str> {
    let mut kept = HashSet::new();
    for record in records {
        let (id, keep) = match &record.event {
            Event::Agents { id, .. } | Event::AppContext { call: id, .. } => (id, true),
            Event::ToolCall { id, title, kind, status, content, .. } => {
                (id, status == "failed" || matches!(kind.as_str(), "subagent" | "switch_mode") || id.starts_with("user-bash-") || has_card(title) || content.iter().any(is_document))
            }
            Event::ToolUpdate { id, status, title, content, output, .. } => {
                let answered = output.as_ref().and_then(|output| output["content"].as_array());
                let documents = content.iter().chain(answered).flatten().any(is_document);
                (id, status.as_deref() == Some("failed") || title.as_deref().is_some_and(has_card) || documents)
            }
            _ => continue,
        };
        if keep {
            kept.insert(id.as_str());
        }
    }
    kept
}

/// A title is the tool's name, maybe with its server before it and its subject after it.
fn has_card(title: &str) -> bool {
    let name = title.split_whitespace().next().unwrap_or_default();
    CARDS.iter().any(|card| name.strip_suffix(card).is_some_and(|server| !server.ends_with(|end: char| end.is_ascii_alphanumeric())))
}

/// A page, an app, a sound or another resource in a call's result, which the thread draws in place.
fn is_document(block: &Value) -> bool {
    block["app"].is_object() || [&block["type"], &block["content"]["type"]].into_iter().any(|kind| matches!(kind.as_str(), Some("resource" | "resource_link" | "attachment")))
}

#[cfg(test)]
mod tests {
    use std::io;

    use serde_json::json;

    use super::*;
    use crate::store::{Log, try_read_records};

    const IDLE: u64 = 1_000;

    fn call(id: &str, title: &str, kind: &str) -> Event {
        Event::ToolCall {
            id: id.into(),
            title: title.into(),
            kind: kind.into(),
            status: "pending".into(),
            input: json!({"command": "x".repeat(200)}),
            content: vec![],
            locations: vec![],
            parent: String::new(),
        }
    }

    fn done(id: &str, status: &str, content: Vec<Value>) -> Event {
        Event::ToolUpdate { id: id.into(), status: Some(status.into()), title: None, content: Some(content), output: None, input: None }
    }

    fn said(text: &str) -> Event {
        Event::AgentText { text: text.into() }
    }

    fn thought(text: &str) -> Event {
        Event::Thought { text: text.into() }
    }

    fn prompt(text: &str) -> Event {
        Event::User { text: text.into(), attachments: vec![] }
    }

    fn ended() -> Event {
        Event::TurnEnd { stop_reason: "end_turn".into(), tokens: None }
    }

    fn log_of(events: Vec<Event>) -> (tempfile::TempDir, PathBuf) {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("s.log");
        let records: Vec<Record> = events.into_iter().zip(0..).map(|(event, seq)| Record { seq, at: 100 + seq, event }).collect();
        Log::open::<Record>(&path).unwrap().0.append(&records).unwrap();
        (folder, path)
    }

    fn pruned(path: &Path) -> Vec<(u64, Event)> {
        assert!(prepare(path, IDLE).unwrap().unwrap().commit().unwrap());
        try_read_records(path).unwrap().into_iter().map(|record| (record.seq, record.event)).collect()
    }

    #[test]
    fn messages_stay_apart_and_the_thread_goes_on() {
        let work = [thought("Hm"), call("a", "Bash", "execute"), done("a", "completed", vec![])];
        let turn = [vec![prompt("Go"), Event::TurnStart, thought("First"), said("Look"), said("ing.")], work.to_vec(), vec![said("Done."), ended()]].concat();
        let (folder, path) = log_of(turn);
        let kept = vec![(0, prompt("Go")), (1, Event::TurnStart), (3, said("Look")), (4, said("ing.")), (5, thought("")), (8, said("Done.")), (9, ended())];
        assert_eq!(pruned(&path), kept);
        assert!(prepare(&path, IDLE).unwrap().is_none(), "nothing is left to take out");
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
        let (mut log, records) = Log::open::<Record>(&path).unwrap();
        log.append(&[Record { seq: records.last().unwrap().seq + 1, at: 2_000, event: prompt("And now?") }]).unwrap();
        assert_eq!(try_read_records(&path).unwrap().len(), kept.len() + 1);
    }

    #[test]
    fn a_failure_a_subagent_and_a_result_the_thread_shows_stay() {
        let page = json!({"type": "content", "content": {"type": "resource", "resource": {"uri": "ui://x", "mimeType": "text/html", "text": "<p>"}}});
        let calls = vec![
            call("failed", "Bash", "execute"),
            done("failed", "failed", vec![]),
            call("agent", "Task", "subagent"),
            call("flow", "Workflow", "other"),
            Event::Agents { id: "flow".into(), name: String::new(), task: String::new(), status: "completed".into(), phases: vec![], agents: vec![] },
            call("sent", "mcp__agent__send_to_user", "other"),
            call("page", "Page Report", "other"),
            call("app", "mcp__demo__show", "other"),
            done("app", "completed", vec![page]),
            call("sound", "sound.generate_audio", "other"),
            done("sound", "completed", vec![json!({"type": "attachment", "path": "/blobs/sound-1/a.wav", "name": "a.wav", "mimeType": "audio/wav", "size": 45})]),
            call("user-bash-1", "Bash", "execute"),
        ];
        let gone = vec![
            call("homepage", "HomePage", "other"),
            call("read", "Read a.png", "read"),
            done("read", "completed", vec![json!({"type": "content", "content": {"type": "image", "data": "aGk=", "mimeType": "image/png"}})]),
        ];
        let (_folder, path) = log_of([vec![prompt("Go")], calls.clone(), gone, vec![said("Done.")]].concat());
        let left: Vec<Event> = pruned(&path).into_iter().map(|(_, event)| event).collect();
        assert_eq!(left, [vec![prompt("Go")], calls, vec![said("Done.")]].concat());
    }

    #[test]
    fn a_working_a_recent_and_a_damaged_log_are_left_alone() {
        let open = vec![prompt("Go"), Event::TurnStart, thought("Hm"), said("Look")];
        let (_folder, path) = log_of(open);
        assert!(prepare(&path, IDLE).unwrap().is_none(), "its turn is open");

        let (_folder, path) = log_of(vec![prompt("Go"), thought("Hm"), said("Done.")]);
        assert!(prepare(&path, 102).unwrap().is_none(), "its last record is not older");
        let mut torn = fs::read(&path).unwrap();
        torn.extend([9, 0, 0, 0, 1]);
        fs::write(&path, &torn).unwrap();
        assert!(prepare(&path, IDLE).unwrap().is_none());
        assert_eq!(fs::read(&path).unwrap(), torn);
    }

    #[test]
    fn a_record_of_a_newer_agent_stays_as_it_is() {
        let (_folder, path) = log_of(vec![prompt("Go"), thought("Hm")]);
        let future = br#"{"seq":2,"at":2,"event":{"type":"from_the_future","text":"new"}}"#.to_vec();
        let last = serde_json::to_vec(&Record { seq: 3, at: 103, event: said("Done.") }).unwrap();
        let bytes = [fs::read(&path).unwrap(), framed(&[future.clone(), last])].concat();
        fs::write(&path, bytes).unwrap();
        assert_eq!(pruned(&path).len(), 2);
        let left = fs::read(&path).unwrap();
        assert!(left.windows(future.len()).any(|window| window == future));
    }

    #[test]
    fn a_cleanup_cut_off_halfway_leaves_the_log_whole() -> io::Result<()> {
        let (folder, path) = log_of(vec![prompt("Go"), thought("Hm"), said("Done.")]);
        let before = fs::read(&path)?;
        // The app ended after the shorter log was written, or while it was: its file stays beside the log.
        std::mem::forget(prepare(&path, IDLE).unwrap().unwrap());
        fs::write(folder.path().join("s.log.prune.1"), &before[..20])?;
        assert_eq!(fs::read(&path)?, before);
        assert_eq!(try_read_records(&path).unwrap().len(), 3);
        clear_unfinished(folder.path());
        assert_eq!(fs::read_dir(folder.path())?.count(), 1);

        // A message that came meanwhile is not lost: the shorter log is given up.
        let pruned = prepare(&path, IDLE).unwrap().unwrap();
        let (mut log, _) = Log::open::<Record>(&path).unwrap();
        log.append(&[Record { seq: 3, at: 2_000, event: prompt("Wait") }]).unwrap();
        assert!(!pruned.commit().unwrap());
        assert_eq!(try_read_records(&path).unwrap().len(), 4);
        assert_eq!(fs::read_dir(folder.path())?.count(), 1);
        Ok(())
    }
}
