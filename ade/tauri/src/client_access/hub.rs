//! The live side of client access: the event streams clients hold open, and what reaches each. A stream follows every
//! session, as the app's own window does, or the sessions it named when it opened, and hears when the session list
//! changes. Revoking a client ends its streams with
//! the call that revokes it, and a stream too slow for its sessions is ended rather than fed stale records: the
//! client opens another and reads the transcript again.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};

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
    /// One or more lists changed. Take their names with `Stream::changes`.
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
    /// One wake-up per batch of list invalidations. Only names, never widget content.
    pending: Mutex<BTreeSet<&'static str>>,
}

struct Entry {
    id: u64,
    client: String,
    follow: Follow,
    /// Also gets the records that change the list, of every session.
    milestones: bool,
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
        streams.push(Entry { id, client: client.to_string(), follow, milestones, items, shared: shared.clone() });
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

#[cfg(test)]
mod tests {
    use super::*;

    fn following(ids: &[&str]) -> Follow {
        Follow::Sessions(ids.iter().map(|id| id.to_string()).collect())
    }

    fn record(text: &str) -> Arc<str> {
        Arc::from(text)
    }

    #[test]
    fn a_stream_gets_the_records_of_the_sessions_it_follows_and_no_others() {
        let hub = Arc::new(Hub::default());
        let first = hub.open("phone", following(&["a", "b"]), false).unwrap();
        let second = hub.open("tablet", following(&["b"]), false).unwrap();
        hub.publish("a", &record("a1"), false);
        hub.publish("b", &record("b1"), false);
        hub.publish("c", &record("c1"), false);
        assert_eq!(first.items.try_iter().collect::<Vec<_>>(), [Item::Record(record("a1")), Item::Record(record("b1"))]);
        assert_eq!(second.items.try_iter().collect::<Vec<_>>(), [Item::Record(record("b1"))]);
    }

    #[test]
    fn a_stream_that_follows_all_gets_each_record_of_every_session_once() {
        let hub = Arc::new(Hub::default());
        let all = hub.open("phone", Follow::All, true).unwrap();
        hub.publish("a", &record("a1"), false);
        hub.publish("b", &record("b ended"), true);
        assert_eq!(all.items.try_iter().collect::<Vec<_>>(), [Item::Record(record("a1")), Item::Record(record("b ended")), Item::Sessions]);
    }

    #[test]
    fn a_milestone_stream_gets_what_changes_the_list_from_every_session() {
        let hub = Arc::new(Hub::default());
        let watcher = hub.open("agent", following(&["a"]), true).unwrap();
        let device = hub.open("phone", following(&["a"]), false).unwrap();
        hub.publish("a", &record("a text"), false);
        hub.publish("b", &record("b text"), false);
        hub.publish("b", &record("b turn ended"), true);
        hub.publish("a", &record("a turn ended"), true);
        let records = |stream: &Stream| stream.items.try_iter().filter(|item| matches!(item, Item::Record(_))).collect::<Vec<_>>();
        assert_eq!(records(&watcher), [Item::Record(record("a text")), Item::Record(record("b turn ended")), Item::Record(record("a turn ended"))], "each record once");
        assert_eq!(records(&device), [Item::Record(record("a text")), Item::Record(record("a turn ended"))]);
    }

    #[test]
    fn a_change_of_the_list_reaches_every_stream_once_until_it_is_read() {
        let hub = Arc::new(Hub::default());
        let stream = hub.open("phone", following(&[]), false).unwrap();
        hub.publish("elsewhere", &record("x"), true);
        hub.publish("elsewhere", &record("y"), true);
        hub.sessions_changed();
        assert_eq!(stream.items.try_iter().collect::<Vec<_>>(), [Item::Sessions], "three changes, one notice");
        stream.listed();
        hub.sessions_changed();
        assert_eq!(stream.items.try_iter().collect::<Vec<_>>(), [Item::Sessions]);
    }

    #[test]
    fn revoking_a_client_ends_its_streams_and_only_its() {
        let hub = Arc::new(Hub::default());
        let phone = hub.open("phone", following(&["a"]), false).unwrap();
        let again = hub.open("phone", following(&["a"]), false).unwrap();
        let tablet = hub.open("tablet", following(&["a"]), false).unwrap();
        hub.publish("a", &record("before"), false);
        hub.kick("phone", End::Revoked);
        hub.publish("a", &record("after"), false);
        assert_eq!((phone.ended(), again.ended(), tablet.ended()), (Some(End::Revoked), Some(End::Revoked), None));
        assert_eq!(hub.connected(), HashMap::from([("tablet".to_string(), 1)]));
        // What was queued before is still in the channel, which is why a writer looks at `ended` before it writes.
        assert_eq!(phone.items.try_iter().collect::<Vec<_>>(), [Item::Record(record("before"))]);
        assert!(phone.items.recv().is_err(), "the channel is closed, so a waiting writer wakes at once");
        assert_eq!(tablet.items.try_iter().collect::<Vec<_>>(), [Item::Record(record("before")), Item::Record(record("after"))]);
        hub.kick_all(End::Stopped);
        assert_eq!((phone.ended(), tablet.ended()), (Some(End::Revoked), Some(End::Stopped)), "the first reason stays");
        assert!(hub.is_empty());
    }

    #[test]
    fn a_stream_that_falls_behind_is_ended_not_fed_late() {
        let hub = Arc::new(Hub::default());
        let slow = hub.open("phone", following(&["a"]), false).unwrap();
        let other = hub.open("tablet", following(&["b"]), false).unwrap();
        for at in 0..QUEUE {
            hub.publish("a", &record(&at.to_string()), false);
        }
        assert_eq!(slow.ended(), None);
        hub.publish("a", &record("one too many"), false);
        assert_eq!(slow.ended(), Some(End::Lagged));
        assert_eq!(other.ended(), None);
        assert_eq!(hub.connected(), HashMap::from([("tablet".to_string(), 1)]));
    }

    #[test]
    fn streams_are_limited_per_client_and_in_all_and_leave_when_dropped() {
        let hub = Arc::new(Hub::default());
        let held: Vec<Stream> = (0..MAX_STREAMS_PER_CLIENT).map(|_| hub.open("phone", following(&[]), false).unwrap()).collect();
        assert!(hub.open("phone", following(&[]), false).is_none());
        assert!(hub.open("tablet", following(&[]), false).is_some(), "another client still gets one, and it left again");
        drop(held);
        assert!(hub.is_empty());
        let many: Vec<Stream> = (0..MAX_STREAMS).map(|at| hub.open(&format!("client-{at}"), following(&[]), false).unwrap()).collect();
        assert!(hub.open("one-more", following(&[]), false).is_none());
        assert_eq!(hub.connected().len(), MAX_STREAMS);
        drop(many);
    }

    #[test]
    fn a_prompts_outcome_reaches_the_client_that_sent_it() {
        let hub = Arc::new(Hub::default());
        let phone = hub.open("phone", following(&[]), false).unwrap();
        let tablet = hub.open("tablet", following(&[]), false).unwrap();
        hub.prompt("phone", &record("{\"state\":\"done\"}"));
        assert_eq!(phone.items.try_iter().collect::<Vec<_>>(), [Item::Prompt(record("{\"state\":\"done\"}"))]);
        assert_eq!(tablet.items.try_iter().count(), 0);
    }
}
