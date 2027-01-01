//! The live side of client access: the event streams clients hold open, and what reaches each. A stream follows every
//! session, as the app's own window does, or the sessions it named when it opened, and hears when the session list
//! changes. Revoking a client ends its streams with
//! the call that revokes it, and a stream too slow for its sessions is ended rather than fed stale records: the
//! client opens another and reads the transcript again.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::task::{Wake, Waker};

/// Records a stream may have waiting; past it the stream is too slow.
const QUEUE: usize = 4096;
pub const MAX_STREAMS: usize = 32;
pub const MAX_STREAMS_PER_CLIENT: usize = 4;
pub const MAX_SESSIONS_PER_STREAM: usize = 32;

/// Which sessions' records a stream gets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Follow {
    /// Every session a client may see, as the app's own window gets them.
    All,
    /// The sessions named when the stream opened.
    Sessions(HashSet<String>),
}

impl Follow {
    fn takes(&self, session: &str) -> bool {
        match self {
            Follow::All => true,
            Follow::Sessions(sessions) => sessions.contains(session),
        }
    }
}

/// What a stream is sent.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// A record of a session the stream follows, as the JSON of `{"session": …, "record": …}`.
    Record(Arc<str>),
    /// One or more notifications without payloads. Take their names with `Stream::changes`.
    Sessions,
    /// A prompt this client sent ended, as JSON.
    Prompt(Arc<str>),
}

/// Why a stream ended, as its last event says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// The client was revoked or signed out.
    Revoked,
    /// The client sat unused for 30 days.
    Expired,
    /// Client access was turned off or the app is quitting.
    Stopped,
    /// The stream fell too far behind.
    Lagged,
}

impl End {
    pub fn name(self) -> &'static str {
        match self {
            End::Revoked => "revoked",
            End::Expired => "expired",
            End::Stopped => "stopped",
            End::Lagged => "lagged",
        }
    }
}

/// What a stream and the hub share.
#[derive(Default)]
struct Shared {
    end: Mutex<Option<End>>,
    /// One wake-up per batch of notifications. Only names, never widget content.
    pending: Mutex<BTreeSet<&'static str>>,
}

struct Entry {
    id: u64,
    client: String,
    follow: Follow,
    /// Also gets the records that change the list, of every session.
    milestones: bool,
    /// The thread the client read last and has not left. Empty for none.
    viewing: String,
    items: SyncSender<Item>,
    shared: Arc<Shared>,
}

#[derive(Default)]
pub struct Hub {
    streams: Mutex<Vec<Entry>>,
    next: AtomicU64,
}

/// One open event stream. Dropping it leaves the hub.
pub struct Stream {
    pub items: Receiver<Item>,
    id: u64,
    shared: Arc<Shared>,
    hub: Arc<Hub>,
}

impl Stream {
    /// Wake just this writer for a ping. Keeping a sender here would keep the writer waiting after revocation.
    pub(super) fn ping_waker(&self) -> Waker {
        struct Ping {
            hub: Arc<Hub>,
            id: u64,
        }
        impl Wake for Ping {
            fn wake(self: Arc<Self>) {
                if let Some(entry) = self.hub.streams.lock().unwrap().iter().find(|entry| entry.id == self.id) {
                    notify(entry, "ping");
                }
            }
        }
        Waker::from(Arc::new(Ping { hub: self.hub.clone(), id: self.id }))
    }

    /// Why the hub ended the stream, once it has.
    pub fn ended(&self) -> Option<End> {
        *self.shared.end.lock().unwrap()
    }

    /// The writer took the `Sessions` item: the next change sends another.
    pub fn listed(&self) {
        self.changes();
    }

    pub(super) fn changes(&self) -> BTreeSet<&'static str> {
        std::mem::take(&mut *self.shared.pending.lock().unwrap())
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.hub.streams.lock().unwrap().retain(|entry| entry.id != self.id);
    }
}

impl Hub {
    /// Opens a stream of `client` that gets the records `follow` names, and with `milestones` the turns, questions
    /// and titles of every session; None when too many are open.
    pub fn open(self: &Arc<Self>, client: &str, follow: Follow, milestones: bool) -> Option<Stream> {
        let mut streams = self.streams.lock().unwrap();
        if streams.len() >= MAX_STREAMS || streams.iter().filter(|entry| entry.client == client).count() >= MAX_STREAMS_PER_CLIENT {
            return None;
        }
        let (items, received) = sync_channel(QUEUE);
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let shared = Arc::new(Shared::default());
        streams.push(Entry { id, client: client.to_string(), follow, milestones, viewing: String::new(), items, shared: shared.clone() });
        Some(Stream { items: received, id, shared, hub: self.clone() })
    }

    /// Sends a record of `session` to the streams that follow it, and to every stream that the list changed when
    /// `listed`. A stream with no room left is ended.
    pub fn publish(&self, session: &str, record: &Arc<str>, listed: bool) {
        self.streams.lock().unwrap().retain(|entry| {
            if (entry.follow.takes(session) || (listed && entry.milestones)) && entry.items.try_send(Item::Record(record.clone())).is_err() {
                entry.shared.end.lock().unwrap().get_or_insert(End::Lagged);
                return false;
            }
            if listed {
                hint(entry);
            }
            true
        });
    }

    /// `client` opened `session` on its screen, or left it. A page reads its open thread again on each new stream.
    /// shortcut: two pages of one client count as the one that read last; have the page name itself if that matters.
    pub fn view(&self, client: &str, session: &str, open: bool) {
        for entry in self.streams.lock().unwrap().iter_mut().filter(|entry| entry.client == client) {
            if open {
                entry.viewing = session.to_string();
            } else if entry.viewing == session {
                entry.viewing.clear();
            }
        }
    }

    /// Whether a connected client has `session` on its screen, or asked for its records by name.
    pub fn is_viewed(&self, session: &str) -> bool {
        self.streams.lock().unwrap().iter().any(|entry| entry.viewing == session || matches!(&entry.follow, Follow::Sessions(named) if named.contains(session)))
    }

    /// Tells every stream that the session list changed.
    pub fn sessions_changed(&self) {
        self.streams.lock().unwrap().iter().for_each(hint);
    }

    pub(super) fn changed(&self, clients: &HashSet<&str>, name: &'static str) {
        for entry in self.streams.lock().unwrap().iter().filter(|entry| clients.contains(entry.client.as_str())) {
            notify(entry, name);
        }
    }

    /// Tells `client`'s streams how a prompt it sent ended.
    pub fn prompt(&self, client: &str, outcome: &Arc<str>) {
        for entry in self.streams.lock().unwrap().iter().filter(|entry| entry.client == client) {
            let _ = entry.items.try_send(Item::Prompt(outcome.clone()));
        }
    }

    /// Ends the streams of `client`. Nothing more is written to them: the writer sees the end before its next item.
    pub fn kick(&self, client: &str, end: End) {
        self.streams.lock().unwrap().retain(|entry| {
            if entry.client != client {
                return true;
            }
            entry.shared.end.lock().unwrap().get_or_insert(end);
            false
        });
    }

    pub fn kick_all(&self, end: End) {
        for entry in self.streams.lock().unwrap().drain(..) {
            entry.shared.end.lock().unwrap().get_or_insert(end);
        }
    }

    /// The open streams per client, for the settings' "Connected".
    pub fn connected(&self) -> HashMap<String, u32> {
        let mut counts = HashMap::new();
        for entry in self.streams.lock().unwrap().iter() {
            *counts.entry(entry.client.clone()).or_default() += 1;
        }
        counts
    }

    /// Whether no stream is open: then a record need not be written out as JSON at all.
    pub fn is_empty(&self) -> bool {
        self.streams.lock().unwrap().is_empty()
    }
}

/// Queues one `Sessions` item unless one waits already.
fn hint(entry: &Entry) {
    notify(entry, "sessions");
}

fn notify(entry: &Entry, name: &'static str) {
    let mut pending = entry.shared.pending.lock().unwrap();
    if pending.is_empty() && entry.items.try_send(Item::Sessions).is_err() {
        return;
    }
    pending.insert(name);
}
