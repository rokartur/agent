//! The activity feed: each session's latest finished turn, request waiting on the user or new worktree, newest first,
//! with the reply it left. A view over the index, the sessions waiting on the user and the session logs; it keeps no
//! data of its own.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::event::{self, Event, Record};
use crate::sidebar::Status;
use crate::store::{SessionMeta, Store, read_records};

/// Why a session waits on the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attention {
    NeedsYou,
    /// A turn ended while the session was not shown, and it has not been shown since.
    Finished,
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
    started: Option<u64>,
}

/// The reply is the last unbroken run of agent text: a tool call or thought before it ends it, and a prompt after it
/// leaves none.
pub fn summary(records: &[Record]) -> Summary {
    let records = records.rsplit(|record| matches!(record.event, Event::Replay)).next().unwrap_or_default();
    let ended = records.iter().rev().find(|record| matches!(record.event, Event::TurnEnd { .. })).map(|record| record.at);
    let mut chunks = Vec::new();
    for record in records.iter().rev() {
        match &record.event {
            Event::AgentText { text } => chunks.push(text.as_str()),
            // A background agent reports at any moment, also in the middle of the reply.
            Event::Agents { .. } => {}
            Event::User { .. } | Event::TurnStart => break,
            _ if !chunks.is_empty() => break,
            _ => {}
        }
    }
    chunks.reverse();
    Summary { ended, reply: chunks.concat().trim().to_string(), started: records.first().map(|record| record.at) }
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
            (Some(Attention::NeedsYou), _) => (Kind::NeedsYou, meta.updated),
            (_, Some(ended)) if meta.failed => (Kind::Failed, ended),
            (_, Some(ended)) => (Kind::Finished, ended),
            // An unopened CLI session may have only its index entry. Its transcript stays on the server.
            (Some(Attention::Finished), None) => (if meta.failed { Kind::Failed } else { Kind::Finished }, meta.updated),
            _ if crate::sidebar::in_worktree(meta, root) => (Kind::NewWorktree, summary.started.unwrap_or(meta.updated)),
            _ => continue,
        };
        entries.push(Entry {
            id: meta.id.clone(),
            title: crate::sidebar::title(meta),
            project: crate::projects::label_of(meta.project(), root),
            kind,
            at,
            ago: crate::sidebar::ago(at),
            unread: attention.is_some(),
            reply: summary.reply.clone(),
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
    pub fn capture(store: &Store, statuses: &HashMap<String, Status>, mut live: impl FnMut(&str) -> Option<Summary>) -> Self {
        let mut feed = Self { root: store.root.clone(), metas: Vec::new(), waiting: Vec::new(), summaries: HashMap::new(), logs: Vec::new() };
        for meta in store.sessions().into_iter().filter(|meta| !meta.archived) {
            if statuses.get(&meta.id) == Some(&Status::NeedsYou) {
                feed.waiting.push((meta.id.clone(), Attention::NeedsYou));
            } else if meta.unread {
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

    pub fn read(mut self) -> Vec<Entry> {
        for (id, path, served) in self.logs {
            let records = event::retire(read_records(&path));
            // A serve session has no local transcript, except a previous adapter's handoff.
            if !served || records.iter().any(|record| matches!(record.event, Event::Handoff { .. })) {
                self.summaries.insert(id, summary(&records));
            }
        }
        entries(&self.metas, &self.waiting, &self.summaries, &self.root)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::Path;

    use super::{Attention, Entry, Feed, Kind, LIMIT, entries, summary};
    use crate::event::{Event, Record};
    use crate::sidebar::Status;
    use crate::store::{SessionMeta, Store};

    fn record(at: u64, event: Event) -> Record {
        Record { seq: at, at, event }
    }

    #[test]
    fn the_reply_is_the_last_run_of_agent_text_and_a_prompt_without_one_has_none() {
        let text = |at, text: &str| record(at, Event::AgentText { text: text.into() });
        let thought = record(3, Event::Thought { text: "between".into() });
        let end = record(6, Event::TurnEnd { stop_reason: "end_turn".into(), tokens: None });
        let turn = vec![record(1, Event::User { text: "go".into(), attachments: Vec::new() }), text(2, "Looking"), thought, text(4, "All "), text(5, "done."), end];
        assert_eq!(summary(&turn).reply, "All done.");
        assert_eq!(summary(&turn).ended, Some(6));
        let mut asked_again = turn.clone();
        asked_again.push(record(7, Event::User { text: "more".into(), attachments: Vec::new() }));
        assert_eq!(summary(&asked_again).reply, "");
    }

    #[test]
    fn a_replay_and_an_empty_new_turn_cannot_show_a_previous_reply() {
        let mut history = vec![record(1, Event::AgentText { text: "previous".into() }), record(2, Event::TurnEnd { stop_reason: "end_turn".into(), tokens: None })];
        history.push(record(3, Event::TurnStart));
        assert_eq!(summary(&history).reply, "");
        history.push(record(4, Event::Replay));
        let replayed = summary(&history);
        assert_eq!((replayed.ended, replayed.reply.as_str()), (None, ""));
    }

    #[test]
    fn the_bell_keeps_older_requests_and_the_feed_drops_retired_replies() {
        let root = std::env::temp_dir().join(format!("ade-t3-activity-{}-{}", std::process::id(), crate::store::now_ms()));
        let mut store = Store::open(&root).unwrap();
        for updated in 0..(LIMIT as u64 + 2) {
            store.save_session(SessionMeta { id: updated.to_string(), updated, unread: updated == 1, ..SessionMeta::default() }).unwrap();
        }
        let newest = (LIMIT + 1).to_string();
        let (mut log, _) = store.open_session(&newest).unwrap();
        let end = || Event::TurnEnd { stop_reason: "end_turn".into(), tokens: None };
        log.append(&[
            record(0, Event::AgentText { text: "kept".into() }),
            record(1, end()),
            record(2, Event::AgentText { text: "discarded".into() }),
            record(3, end()),
            record(4, Event::Rewind { from: 2 }),
        ])
        .unwrap();
        let rows = Feed::capture(&store, &HashMap::from([("0".into(), Status::NeedsYou)]), |_| None).read();
        drop((log, store));
        std::fs::remove_dir_all(&root).unwrap();
        assert!(rows.iter().any(|entry| entry.id == "0" && entry.kind == Kind::NeedsYou && entry.unread));
        assert!(rows.iter().any(|entry| entry.id == "1" && entry.unread));
        let kept = rows.iter().find(|entry| entry.id == newest).unwrap();
        assert_eq!((kept.at, kept.reply.as_str()), (1, "kept"));
    }

    #[test]
    fn a_cli_reply_comes_from_the_mirror_or_an_explicit_handoff() {
        let root = std::env::temp_dir().join(format!("ade-t3-activity-cli-{}-{}", std::process::id(), crate::store::now_ms()));
        let mut store = Store::open(&root).unwrap();
        let end = || Event::TurnEnd { stop_reason: "end_turn".into(), tokens: None };
        for id in ["live", "closed", "handoff"] {
            store.save_session(SessionMeta { id: id.into(), command: vec!["agent".into(), "serve".into()], unread: true, failed: id == "closed", updated: 5, ..SessionMeta::default() }).unwrap();
            let (mut log, _) = store.open_session(id).unwrap();
            log.append(&[record(0, Event::AgentText { text: "local".into() }), record(1, end())]).unwrap();
            if id == "handoff" {
                log.append(&[record(2, Event::Handoff { from: "acp".into(), to: "serve".into(), fresh: false })]).unwrap();
            }
        }
        let feed = Feed::capture(&store, &HashMap::new(), |id| (id == "live").then(|| summary(&[record(3, Event::AgentText { text: "from the server".into() }), record(4, end())])));
        drop(store);
        let rows = feed.read();
        std::fs::remove_dir_all(&root).unwrap();
        let row = |id| rows.iter().find(|row| row.id == id).unwrap();
        assert_eq!((row("live").at, row("live").reply.as_str()), (4, "from the server"));
        assert_eq!((row("closed").kind, row("closed").reply.as_str()), (Kind::Failed, ""));
        assert_eq!((row("handoff").at, row("handoff").reply.as_str()), (1, "local"));
    }

    #[test]
    fn the_feed_is_newest_first_with_waiting_requests_finished_turns_and_new_worktrees() {
        let root = Path::new("/home/me/.agents/app");
        let meta = |id: &str, cwd: &str, updated| SessionMeta { id: id.into(), cwd: cwd.into(), project: "/repo".into(), updated, ..SessionMeta::default() };
        let metas = vec![
            meta("asks", "/repo", 50),
            meta("done", "/repo", 40),
            SessionMeta { failed: true, ..meta("broke", "/repo", 30) },
            meta("tree", "/home/me/.agents/app/worktrees/tree", 20),
            meta("idle", "/repo", 10),
            meta("marked", "/repo", 5),
            SessionMeta { archived: true, ..meta("old", "/repo", 60) },
        ];
        let ended = |at| super::Summary { ended: Some(at), reply: format!("reply {at}"), started: Some(1) };
        let summaries = HashMap::from([("asks".to_string(), ended(5)), ("done".to_string(), ended(45)), ("broke".to_string(), ended(35)), ("old".to_string(), ended(70))]);
        let waiting = vec![("asks".to_string(), Attention::NeedsYou), ("done".to_string(), Attention::Finished), ("marked".to_string(), Attention::Finished)];
        let feed: Vec<(String, Kind, u64, bool)> = entries(&metas, &waiting, &summaries, root).into_iter().map(|Entry { id, kind, at, unread, .. }| (id, kind, at, unread)).collect();
        assert_eq!(
            feed,
            [
                ("asks".into(), Kind::NeedsYou, 50, true),
                ("done".into(), Kind::Finished, 45, true),
                ("broke".into(), Kind::Failed, 35, false),
                ("tree".into(), Kind::NewWorktree, 20, false),
                ("marked".into(), Kind::Finished, 5, true)
            ]
        );
    }
}
