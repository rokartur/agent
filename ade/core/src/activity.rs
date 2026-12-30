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
