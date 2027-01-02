//! The activity feed: each session's latest finished turn, request waiting on the user or new worktree, newest first,
//! with the reply it left. A view over the index, the sessions waiting on the user and the session logs. Its caller
//! keeps what a read took from each log (`Kept`), so the next one reads only what was written since.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

use crate::event::{self, Event, Record};
use crate::sidebar::Status;
use crate::store::{self, SessionMeta, Stamp, Store};

/// Why a session waits on the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attention {
    /// What it asks for, where the session says.
    NeedsYou(Option<Need>),
    /// A turn ended while the session was not shown, and it has not been shown since.
    Finished,
}

/// What a session needs from the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename = "ActivityNeed", rename_all = "snake_case")]
pub enum Need {
    Approval,
    Question,
    /// Its last turn failed at a usage limit.
    Limit,
}

/// Bound the history we scan on refresh. Older sessions waiting on the user must still appear in the bell.
pub const LIMIT: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename = "ActivityKind", rename_all = "snake_case")]
pub enum Kind {
    NeedsYou,
    Finished,
    Failed,
    NewWorktree,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::NeedsYou => "Needs you",
            Kind::Finished => "Finished",
            Kind::Failed => "Failed",
            Kind::NewWorktree => "New worktree",
        }
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename = "ActivityEntry")]
pub struct Entry {
    pub id: String,
    pub title: String,
    pub project: String,
    pub kind: Kind,
    pub needs: Option<Need>,
    pub at: u64,
    pub ago: String,
    pub unread: bool,
    pub reply: String,
}

/// What a session's records give the feed: when its last turn ended, the last reply, and when the session began.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    ended: Option<u64>,
    reply: String,
    /// The next agent text goes on with `reply`.
    replying: bool,
    started: Option<u64>,
    handoff: bool,
    /// Its last turn ended with an error.
    failed: bool,
    /// The agent's usage limit is reached. A handoff leaves the limit of the agent or account before it behind.
    limit_reached: bool,
}

impl Summary {
    /// The reply is the last unbroken run of agent text: a tool call or thought before it ends it, and a prompt after it
    /// leaves none.
    fn add(&mut self, records: &[Record]) {
        // Copied once at the end: the older replies of a long conversation are not.
        let mut run = 0..0;
        for (at, record) in records.iter().enumerate() {
            if matches!(record.event, Event::Replay) {
                *self = Self { handoff: self.handoff, failed: self.failed, limit_reached: self.limit_reached, ..Self::default() };
                run = 0..0;
                continue;
            }
            self.started.get_or_insert(record.at);
            match &record.event {
                Event::AgentText { .. } => {
                    if !self.replying {
                        self.reply = String::new();
                        run.start = at;
                    }
                    run.end = at + 1;
                    self.replying = true;
                    continue;
                }
                // A background agent reports at any moment, also in the middle of the reply.
                Event::Agents { .. } => continue,
                Event::User { .. } | Event::TurnStart => {
                    self.reply = String::new();
                    run = 0..0;
                }
                Event::TurnEnd { stop_reason, .. } => {
                    self.ended = Some(record.at);
                    self.failed = stop_reason == "error";
                }
                Event::Limits { limits } => self.limit_reached = limits.reached,
                Event::Handoff { .. } => {
                    self.handoff = true;
                    self.failed = false;
                    self.limit_reached = false;
                }
                _ => {}
            }
            self.replying = false;
        }
        for record in &records[run] {
            if let Event::AgentText { text } = &record.event {
                self.reply.push_str(text);
            }
        }
    }
}

pub fn summary(records: &[Record]) -> Summary {
    let mut summary = Summary::default();
    summary.add(records);
    summary
}

/// What the last read of the feed took from each log it lists, by path. A log that left the list is forgotten.
pub type Kept = HashMap<PathBuf, KeptLog>;

pub struct KeptLog {
    stamp: Stamp,
    /// Where the last record that `summary` holds ends.
    end: u64,
    summary: Summary,
}

fn read_log(path: &Path, old: Option<KeptLog>) -> io::Result<KeptLog> {
    let stamp = store::stamp(path)?;
    if let Some(mut old) = old {
        if old.stamp == stamp {
            return Ok(old);
        }
        // A replacement may have a valid record at exactly the old end.
        if stamp.grew_from(&old.stamp) {
            let (records, end) = store::read_records(path, old.end, stamp.len)?;
            // A torn tail or a rewind needs a fresh summary.
            if end == stamp.len && !records.iter().any(|record| matches!(record.event, Event::Rewind { .. })) {
                old.summary.add(&event::retire(records));
                return Ok(KeptLog { stamp, end, summary: old.summary });
            }
        }
    }
    let (records, end) = store::read_records(path, 0, stamp.len)?;
    Ok(KeptLog { stamp, end, summary: summary(&event::retire(records)) })
}

/// The feed, newest first: a session waiting on a request, else its last finished turn, else its new worktree. A session
/// with none of these, or archived, has no entry. Unread is what the bell shows.
pub fn entries(metas: &[SessionMeta], waiting: &[(String, Attention)], summaries: &HashMap<String, Summary>, root: &Path) -> Vec<Entry> {
    let mut entries = Vec::new();
    let waiting: HashMap<_, _> = waiting.iter().map(|(id, attention)| (id, *attention)).collect();
    let empty = Summary::default();
    for meta in metas.iter().filter(|meta| !meta.archived) {
        let attention = waiting.get(&meta.id).copied();
        let summary = summaries.get(&meta.id).unwrap_or(&empty);
        let (kind, at) = match (attention, summary.ended) {
            (Some(Attention::NeedsYou(_)), _) => (Kind::NeedsYou, meta.updated),
            (_, Some(ended)) if meta.failed => (Kind::Failed, ended),
            (_, Some(ended)) => (Kind::Finished, ended),
            // An unopened CLI session may have only its index entry. Its transcript stays on the server.
            (Some(Attention::Finished), None) => (if meta.failed { Kind::Failed } else { Kind::Finished }, meta.updated),
            _ if crate::sidebar::in_worktree(meta, root) => (Kind::NewWorktree, summary.started.unwrap_or(meta.updated)),
            _ => continue,
        };
        let needs = match (attention, kind) {
            (Some(Attention::NeedsYou(needs)), _) => needs,
            (_, Kind::Failed) if summary.failed && summary.limit_reached => Some(Need::Limit),
            _ => None,
        };
        entries.push(Entry {
            id: meta.id.clone(),
            title: crate::sidebar::title(meta),
            project: crate::projects::label_of(meta.project(), root),
            kind,
            needs,
            at,
            ago: crate::sidebar::ago(at),
            unread: attention.is_some(),
            reply: summary.reply.trim().to_string(),
        });
    }
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.at));
    entries
}

/// Index and live replies captured together. Log I/O runs after releasing the store and session locks.
pub struct Feed {
    root: PathBuf,
    metas: Vec<SessionMeta>,
    waiting: Vec<(String, Attention)>,
    summaries: HashMap<String, Summary>,
    logs: Vec<(String, PathBuf, bool)>,
}

impl Feed {
    pub fn capture(store: &Store, statuses: &HashMap<String, Status>, needs: &HashMap<String, Need>, mut live: impl FnMut(&str) -> Option<Summary>) -> Self {
        let mut feed = Self { root: store.root.clone(), metas: Vec::new(), waiting: Vec::new(), summaries: HashMap::new(), logs: Vec::new() };
        for meta in store.sessions().into_iter().filter(|meta| !meta.archived) {
            let at_work = statuses.get(&meta.id) == Some(&Status::Working) || store.is_busy(&meta.id);
            if statuses.get(&meta.id) == Some(&Status::NeedsYou) {
                feed.waiting.push((meta.id.clone(), Attention::NeedsYou(needs.get(&meta.id).copied())));
            } else if meta.unread && (!at_work || store.running().contains(&meta.id)) {
                feed.waiting.push((meta.id.clone(), Attention::Finished));
            } else if feed.metas.len() >= LIMIT {
                continue;
            }
            if let Some(reply) = live(&meta.id) {
                feed.summaries.insert(meta.id.clone(), reply);
            } else {
                feed.logs.push((meta.id.clone(), store.session_log(&meta.id), crate::agents::attaches(&meta.command)));
            }
            feed.metas.push(meta);
        }
        feed
    }

    pub fn read(mut self, kept: &mut Kept) -> Vec<Entry> {
        store::settle();
        let mut read = Kept::new();
        for (id, path, served) in self.logs {
            let Ok(log) = read_log(&path, kept.remove(&path)) else { continue };
            // A serve session has no local transcript, except a previous adapter's handoff.
            if !served || log.summary.handoff {
                self.summaries.insert(id, log.summary.clone());
            }
            read.insert(path, log);
        }
        *kept = read;
        entries(&self.metas, &self.waiting, &self.summaries, &self.root)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::Limits;
    use crate::store::Log;

    fn text(text: &str) -> Event {
        Event::AgentText { text: text.into() }
    }

    fn end() -> Event {
        ended("end_turn")
    }

    fn ended(reason: &str) -> Event {
        Event::TurnEnd { stop_reason: reason.into(), tokens: None }
    }

    fn prompt() -> Event {
        Event::User { text: "Go".into(), attachments: Vec::new() }
    }

    fn records(events: Vec<Event>) -> Vec<Record> {
        (0..).zip(events).map(|(seq, event)| Record { seq, at: seq, event }).collect()
    }

    fn store_with(command: &str) -> (tempfile::TempDir, Store, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(dir.path()).unwrap();
        store.save_session(SessionMeta { id: "s".into(), cwd: "/code/app".into(), command: command.split(' ').map(Into::into).collect(), ..Default::default() }).unwrap();
        let path = store.session_log("s");
        (dir, store, path)
    }

    fn read(store: &Store, kept: &mut Kept) -> Vec<(u64, String)> {
        Feed::capture(store, &HashMap::new(), &HashMap::new(), |_| None).read(kept).into_iter().map(|entry| (entry.at, entry.reply)).collect()
    }

    #[test]
    fn a_thread_that_waits_on_background_work_is_not_finished_yet() {
        let (_dir, mut store, _) = store_with("codex-acp");
        store.save_session(SessionMeta { unread: true, ..store.session("s").unwrap() }).unwrap();
        let waiting = |store: &Store, status| Feed::capture(store, &HashMap::from([("s".to_string(), status)]), &HashMap::new(), |_| None).waiting;
        assert_eq!(waiting(&store, Status::Working), []);
        assert_eq!(waiting(&store, Status::NeedsYou), [("s".to_string(), Attention::NeedsYou(None))]);
        assert_eq!(waiting(&store, Status::Done), [("s".to_string(), Attention::Finished)]);
        assert_eq!(waiting(&store, Status::Waiting), [("s".to_string(), Attention::Finished)], "a dev server the agent did not name");
        store.set_awaiting(["s".to_string()].into());
        assert_eq!(waiting(&store, Status::Waiting), []);
        store.set_running("s", true);
        assert_eq!(waiting(&store, Status::Working), [("s".to_string(), Attention::Finished)], "the turn before this one is still unread");
    }

    #[test]
    fn the_reply_is_the_last_run_of_agent_text() {
        let reply = |events| summary(&records(events)).reply;
        let agents = Event::Agents { id: String::new(), name: String::new(), task: String::new(), status: String::new(), phases: Vec::new(), agents: Vec::new() };
        assert_eq!(reply(vec![prompt(), text("Look"), Event::Thought { text: "Hm".into() }, text("Do"), agents, text("ne"), end()]), "Done");
        assert_eq!(reply(vec![text("Done"), end(), prompt()]), "", "a new prompt leaves none");
        let replayed = summary(&records(vec![prompt(), text("Old"), end(), Event::Replay, prompt()]));
        assert_eq!((replayed.reply.as_str(), replayed.ended, replayed.started), ("", None, Some(4)));
    }

    #[test]
    fn a_read_takes_only_what_was_written_since_the_last_one() {
        let (_dir, mut store, path) = store_with("codex-acp");
        let mut kept = Kept::new();
        let (mut log, _) = Log::open::<Record>(&path).unwrap();
        log.append(&records(vec![prompt(), text("Do"), end()])).unwrap();
        assert_eq!(read(&store, &mut kept), [(2, "Do".into())]);

        kept.get_mut(&path).unwrap().summary.reply = "Kept".into();
        assert_eq!(read(&store, &mut kept), [(2, "Kept".into())], "an unchanged log is not read");

        log.append(&[Record { seq: 3, at: 3, event: end() }]).unwrap();
        assert_eq!(read(&store, &mut kept), [(3, "Kept".into())], "of a log that grew only the new records are");

        log.append(&[Record { seq: 4, at: 4, event: Event::Rewind { from: 2 } }, Record { seq: 5, at: 5, event: end() }]).unwrap();
        assert_eq!(read(&store, &mut kept), [(5, "Do".into())], "a rewind takes back older records");

        store.delete_session("s").unwrap();
        assert!(read(&store, &mut kept).is_empty());
        assert!(kept.is_empty(), "nothing of a deleted thread stays");
    }

    #[test]
    fn a_rewritten_log_is_read_whole() {
        let (_dir, store, path) = store_with("codex-acp");
        let mut kept = Kept::new();
        let mut written = std::time::UNIX_EPOCH;
        let mut write = |reply: &str| {
            // Kept aside: Linux gives a deleted file's inode to the next one.
            let _ = std::fs::rename(&path, path.with_extension(reply));
            Log::open::<Record>(&path).unwrap().0.append(&records(vec![text(reply), end()])).unwrap();
            // Windows gives the new file the old one's creation time, and both writes can fall in one 15 ms clock tick.
            written += std::time::Duration::from_secs(1);
            std::fs::File::options().write(true).open(&path).unwrap().set_modified(written).unwrap();
            read(&store, &mut kept)
        };
        assert_eq!(write("One"), [(1, "One".into())]);
        assert_eq!(write("Two"), [(1, "Two".into())], "as long as before");
        assert_eq!(write("Three"), [(1, "Three".into())], "longer");
        assert_eq!(write("4"), [(1, "4".into())], "shorter");
    }

    #[test]
    #[cfg(unix)]
    fn a_longer_replacement_is_not_an_append_even_at_a_record_boundary() {
        let (_dir, store, path) = store_with("codex-acp");
        let mut kept = Kept::new();
        Log::open::<Record>(&path).unwrap().0.append(&records(vec![text("Old"), end()])).unwrap();
        assert_eq!(read(&store, &mut kept), [(1, "Old".into())]);
        std::fs::rename(&path, path.with_extension("old")).unwrap();
        Log::open::<Record>(&path).unwrap().0.append(&records(vec![text("New"), end(), end()])).unwrap();
        assert_eq!(read(&store, &mut kept), [(2, "New".into())]);
    }

    #[test]
    fn a_served_session_has_a_reply_only_after_a_handoff() {
        let (_dir, store, path) = store_with("agent serve");
        let mut kept = Kept::new();
        let (mut log, _) = Log::open::<Record>(&path).unwrap();
        log.append(&records(vec![text("Done"), end()])).unwrap();
        assert!(read(&store, &mut kept).is_empty());
        log.append(&[Record { seq: 2, at: 2, event: Event::Handoff { from: String::new(), to: String::new(), fresh: false } }]).unwrap();
        assert_eq!(read(&store, &mut kept), [(1, "Done".into())]);
    }

    fn limits(reached: bool) -> Event {
        Event::Limits { limits: Limits { reached, ..Limits::default() } }
    }

    fn entry(meta: &SessionMeta, attention: Attention, events: Vec<Event>) -> Entry {
        let summaries = HashMap::from([(meta.id.clone(), summary(&records(events)))]);
        entries(std::slice::from_ref(meta), &[(meta.id.clone(), attention)], &summaries, Path::new("/ade")).remove(0)
    }

    #[test]
    fn an_entry_says_what_the_session_needs() {
        let meta = SessionMeta { id: "s".into(), cwd: "/code/app".into(), ..SessionMeta::default() };
        let failed = SessionMeta { failed: true, ..meta.clone() };
        let handoff = Event::Handoff { from: "a".into(), to: "b".into(), fresh: false };
        let says = |entry: Entry| (entry.kind, entry.needs);
        for need in [Some(Need::Approval), Some(Need::Question), None] {
            assert_eq!(says(entry(&meta, Attention::NeedsYou(need), vec![Event::TurnStart])), (Kind::NeedsYou, need));
        }
        assert_eq!(says(entry(&failed, Attention::Finished, vec![limits(true), Event::TurnStart, ended("error")])), (Kind::Failed, Some(Need::Limit)));
        assert_eq!(says(entry(&failed, Attention::Finished, vec![limits(true), limits(false), ended("error")])), (Kind::Failed, None), "the limit was reset");
        assert_eq!(says(entry(&failed, Attention::Finished, vec![limits(true), handoff, ended("error")])), (Kind::Failed, None), "the account before had the limit");
        assert_eq!(says(entry(&meta, Attention::Finished, vec![limits(true), end()])), (Kind::Finished, None));
        assert_eq!(serde_json::to_value(entry(&meta, Attention::NeedsYou(Some(Need::Approval)), Vec::new())).unwrap()["needs"], "approval");
    }
}
