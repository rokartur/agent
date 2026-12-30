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
