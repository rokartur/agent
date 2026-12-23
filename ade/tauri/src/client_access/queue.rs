//! Messages that wait for a session's turn to end, as T3 Code's queued runs do: an outside app and the host's own
//! command line leave them here, and the app sends them one at a time, in order, whether or not a window shows the
//! session. The queue of the window's composer is its own and goes first.
//!
//! A message leaves the queue when its session takes it. It stays, held, when the turn before it was stopped or
//! failed, when the session refuses it, and when Agent restarts: nothing is then sent until the next message to that
//! session, or until someone sends it on. While client access is off an outside app's messages are left out of all
//! that: only the owner sends one on, by hand.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use super::api::OWNER;

const FILE: &str = "queued-messages.json";
pub const MAX_PER_SESSION: usize = 50;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// The name its sender gave the message, and the key its prompt is sent under.
    pub id: String,
    pub session: String,
    /// Whose it is, by the client's id. A revoked client's messages go with it.
    pub client: String,
    pub text: String,
    pub at: u64,
    /// It waits for someone to send it on, not for a turn.
    #[serde(default)]
    pub held: bool,
    /// Why the session refused it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub error: String,
}

impl Entry {
    /// Whether it goes on its own: an outside app's does only while `apps` may reach this computer.
    fn goes(&self, session: &str, apps: bool) -> bool {
        self.session == session && (apps || self.client == OWNER)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Gone {
    /// The message was sent, cancelled, or never there.
    Entry,
    Failed(String),
}

#[derive(Default)]
struct State {
    entries: Vec<Entry>,
    /// The sessions whose next message is being sent now.
    sending: HashSet<String>,
}

pub struct Queue {
    path: PathBuf,
    state: Mutex<State>,
}

impl Queue {
    /// Reads what waited when Agent last ran. It waits on, held.
    pub fn open(root: &Path) -> Queue {
        let path = root.join(FILE);
        let mut entries = ade_core::store::read_json::<Vec<Entry>>(&path).ok().flatten().unwrap_or_default();
        entries.iter_mut().for_each(|entry| entry.held = true);
        Queue { path, state: Mutex::new(State { entries, sending: HashSet::new() }) }
    }

    /// Changes the list and writes it down; a change that cannot be written is not made.
    fn change<T>(&self, change: impl FnOnce(&mut Vec<Entry>) -> Result<T, Gone>) -> Result<T, Gone> {
        let mut state = self.state.lock().unwrap();
        let mut next = state.entries.clone();
        let result = change(&mut next)?;
        if next != state.entries {
            ade_core::store::write_json(&self.path, &serde_json::json!(next)).map_err(Gone::Failed)?;
            state.entries = next;
        }
        Ok(result)
    }

    pub fn of(&self, session: &str) -> Vec<Entry> {
        self.state.lock().unwrap().entries.iter().filter(|entry| entry.session == session).cloned().collect()
    }

    pub fn find(&self, client: &str, id: &str) -> Option<Entry> {
        self.state.lock().unwrap().entries.iter().find(|entry| entry.client == client && entry.id == id).cloned()
    }

    /// Puts a message last. One that is there already stays as it is. A held queue goes on, in its order.
    pub fn add(&self, entry: Entry, apps: bool) -> Result<(), Gone> {
        self.change(|entries| {
            if entries.iter().any(|known| known.client == entry.client && known.id == entry.id) {
                return Ok(());
            }
            if entries.iter().filter(|known| known.session == entry.session).count() >= MAX_PER_SESSION {
                return Err(Gone::Failed(format!("{MAX_PER_SESSION} messages already wait in this thread. Cancel one, or wait for its turn to end.")));
            }
            entries.iter_mut().filter(|known| known.goes(&entry.session, apps)).for_each(|known| known.held = false);
            entries.push(entry);
            Ok(())
        })
    }

    pub fn edit(&self, session: &str, id: &str, text: &str) -> Result<(), Gone> {
        self.change(|entries| {
            let entry = entries.iter_mut().find(|entry| entry.session == session && entry.id == id).ok_or(Gone::Entry)?;
            entry.text = text.to_string();
            entry.error.clear();
            Ok(())
        })
    }

    /// Takes a message out of the queue.
    pub fn take(&self, session: &str, id: &str) -> Result<Entry, Gone> {
        self.change(|entries| {
            let at = entries.iter().position(|entry| entry.session == session && entry.id == id).ok_or(Gone::Entry)?;
            Ok(entries.remove(at))
        })
    }

    /// Takes the next message a session is due: its first, unless the queue is held.
    pub fn next(&self, session: &str, apps: bool) -> Option<Entry> {
        self.change(|entries| {
            let at = entries.iter().position(|entry| entry.goes(session, apps)).filter(|at| !entries[*at].held).ok_or(Gone::Entry)?;
            Ok(entries.remove(at))
        })
        .ok()
    }

    /// Puts a message that was not taken back where it was: first.
    pub fn back(&self, entry: Entry) {
        let _ = self.change(|entries| {
            let at = entries.iter().position(|known| known.session == entry.session).unwrap_or(entries.len());
            entries.insert(at, entry);
            Ok(())
        });
    }

    /// Puts message `id` before message `before`, or last.
    pub fn reorder(&self, session: &str, id: &str, before: Option<&str>) -> Result<(), Gone> {
        self.change(|entries| {
            let place = |entries: &[Entry], id: &str| entries.iter().position(|entry| entry.session == session && entry.id == id).ok_or(Gone::Entry);
            if before == Some(id) {
                return place(entries, id).map(drop);
            }
            let entry = entries.remove(place(entries, id)?);
            let at = before.map_or(Ok(entries.len()), |before| place(entries, before))?;
            entries.insert(at, entry);
            Ok(())
        })
    }

    /// Stops a session's messages from going on their own.
    pub fn hold(&self, session: &str) {
        self.hold_where(|entry| entry.session == session);
    }

    /// Lets a session's messages go on their own again.
    pub fn release(&self, session: &str, apps: bool) {
        let _ = self.change(|entries| {
            entries.iter_mut().filter(|entry| entry.goes(session, apps)).for_each(|entry| entry.held = false);
            Ok(())
        });
    }

    /// Stops what outside apps left from going on its own. The sessions it waits in.
    pub fn hold_apps(&self) -> HashSet<String> {
        self.hold_where(|entry| entry.client != OWNER);
        self.state.lock().unwrap().entries.iter().filter(|entry| entry.client != OWNER).map(|entry| entry.session.clone()).collect()
    }

    fn hold_where(&self, which: impl Fn(&Entry) -> bool) {
        let _ = self.change(|entries| {
            entries.iter_mut().filter(|entry| which(entry)).for_each(|entry| entry.held = true);
            Ok(())
        });
    }

    pub fn retain(&self, keep: impl Fn(&Entry) -> bool) {
        let _ = self.change(|entries| {
            entries.retain(|entry| keep(entry));
            Ok(())
        });
    }

    /// Whether the caller is the one that sends this session's messages now. `sent` ends it.
    pub fn begin(&self, session: &str) -> bool {
        self.state.lock().unwrap().sending.insert(session.to_string())
    }

    pub fn sent(&self, session: &str) {
        self.state.lock().unwrap().sending.remove(session);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, session: &str) -> Entry {
        Entry { id: id.into(), session: session.into(), client: "c1".into(), text: format!("text of {id}"), at: 1, ..Entry::default() }
    }

    fn ids(queue: &Queue, session: &str) -> Vec<String> {
        queue.of(session).into_iter().map(|entry| entry.id).collect()
    }

    #[test]
    fn messages_go_in_order_and_move_within_their_own_session() {
        let root = tempfile::tempdir().unwrap();
        let queue = Queue::open(root.path());
        for (id, session) in [("a", "s1"), ("x", "s2"), ("b", "s1"), ("c", "s1")] {
            queue.add(entry(id, session), true).unwrap();
        }
        queue.add(entry("a", "s1"), true).unwrap();
        assert_eq!(ids(&queue, "s1"), ["a", "b", "c"], "the same message sent twice waits once");
        queue.reorder("s1", "c", Some("a")).unwrap();
        assert_eq!(ids(&queue, "s1"), ["c", "a", "b"]);
        queue.reorder("s1", "c", None).unwrap();
        assert_eq!(ids(&queue, "s1"), ["a", "b", "c"]);
        // Negative: a message of another session, and one that is gone, are no place to move to, and nothing moves.
        assert_eq!(queue.reorder("s1", "a", Some("x")), Err(Gone::Entry));
        assert_eq!(queue.reorder("s1", "x", None), Err(Gone::Entry));
        assert_eq!(queue.edit("s2", "a", "hi"), Err(Gone::Entry));
        assert_eq!((ids(&queue, "s1"), ids(&queue, "s2")), (vec!["a".to_string(), "b".into(), "c".into()], vec!["x".to_string()]));
        queue.edit("s1", "a", "new text").unwrap();
        let first = queue.next("s1", true).unwrap();
        assert_eq!((first.id.as_str(), first.text.as_str()), ("a", "new text"));
        assert_eq!(queue.take("s1", "a"), Err(Gone::Entry), "one that left cannot be cancelled");
        queue.back(first);
        assert_eq!(ids(&queue, "s1"), ["a", "b", "c"]);
        assert_eq!(queue.next("s3", true), None);
    }

    #[test]
    fn a_restart_and_a_stop_hold_the_queue_until_a_new_message() {
        let root = tempfile::tempdir().unwrap();
        let queue = Queue::open(root.path());
        queue.add(entry("a", "s1"), true).unwrap();
        let queue = Queue::open(root.path());
        assert_eq!(ids(&queue, "s1"), ["a"], "what waited is still there");
        assert_eq!(queue.next("s1", true), None, "and is not sent by itself");
        queue.add(entry("b", "s1"), true).unwrap();
        assert_eq!(queue.next("s1", true).unwrap().id, "a", "a new message lets the older ones go first");
        queue.hold("s1");
        assert_eq!(queue.next("s1", true), None);
        queue.release("s1", true);
        assert_eq!(queue.next("s1", true).unwrap().id, "b");
        assert_eq!(std::fs::read_to_string(root.path().join(FILE)).unwrap().trim(), "[]");
    }

    #[test]
    fn a_session_holds_a_bounded_number_and_one_sender_at_a_time() {
        let root = tempfile::tempdir().unwrap();
        let queue = Queue::open(root.path());
        for number in 0..MAX_PER_SESSION {
            queue.add(entry(&number.to_string(), "s1"), true).unwrap();
        }
        assert!(matches!(queue.add(entry("more", "s1"), true), Err(Gone::Failed(_))));
        queue.add(entry("more", "s2"), true).unwrap();
        assert!(queue.begin("s1") && !queue.begin("s1") && queue.begin("s2"));
        queue.sent("s1");
        assert!(queue.begin("s1"));
        queue.retain(|entry| entry.session != "s1");
        assert!(queue.of("s1").is_empty() && queue.of("s2").len() == 1);
    }

    #[test]
    fn what_an_app_left_waits_for_the_owner_while_client_access_is_off() {
        let root = tempfile::tempdir().unwrap();
        let queue = Queue::open(root.path());
        let own = |id: &str| Entry { client: OWNER.into(), ..entry(id, "s1") };
        queue.add(entry("app", "s1"), true).unwrap();
        assert_eq!(queue.hold_apps(), HashSet::from(["s1".to_string()]));
        // Neither a new message of the owner's nor a release lets the app's go, and it does not hold up the owner's.
        queue.add(own("mine"), false).unwrap();
        queue.release("s1", false);
        assert_eq!(queue.next("s1", false).unwrap().id, "mine");
        assert_eq!((queue.next("s1", false), ids(&queue, "s1")), (None, vec!["app".to_string()]));
        assert!(queue.of("s1")[0].held, "it reads as paused");
        // Access back on sends nothing by itself either; the next message does, in order.
        assert_eq!(queue.next("s1", true), None);
        queue.add(own("later"), true).unwrap();
        assert_eq!(queue.next("s1", true).unwrap().id, "app");
    }
}
