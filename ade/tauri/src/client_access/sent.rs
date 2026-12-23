//! The messages the app took, by the name their sender gave them, so one sent again under the same name is not sent
//! twice, also after Agent restarted. A session's own records do not say which message a client meant, and those of a
//! session `agent serve` runs are not here before the app is attached to it.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

const FILE: &str = "sent-messages.json";
/// The oldest is forgotten past this.
const KEPT: usize = 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Taken {
    pub client: String,
    pub key: String,
    pub session: String,
}

pub struct Sent {
    path: PathBuf,
    taken: Mutex<VecDeque<Taken>>,
}

impl Sent {
    pub fn open(root: &Path) -> Sent {
        let path = root.join(FILE);
        let taken = ade_core::store::read_json::<VecDeque<Taken>>(&path).ok().flatten().unwrap_or_default();
        Sent { path, taken: Mutex::new(taken) }
    }

    /// Takes the message for its caller to send. False when it was taken before.
    pub fn claim(&self, client: &str, key: &str, session: &str) -> bool {
        let mut taken = self.taken.lock().unwrap();
        if taken.iter().any(|known| known.client == client && known.key == key) {
            return false;
        }
        if taken.len() >= KEPT {
            taken.pop_front();
        }
        taken.push_back(Taken { client: client.into(), key: key.into(), session: session.into() });
        self.write(&taken);
        true
    }

    /// The session a message went to.
    pub fn find(&self, client: &str, key: &str) -> Option<String> {
        self.taken.lock().unwrap().iter().find(|known| known.client == client && known.key == key).map(|known| known.session.clone())
    }

    pub fn retain(&self, keep: impl Fn(&Taken) -> bool) {
        let mut taken = self.taken.lock().unwrap();
        let before = taken.len();
        taken.retain(|known| keep(known));
        if taken.len() != before {
            self.write(&taken);
        }
    }

    /// A list that cannot be written still holds until Agent quits.
    fn write(&self, taken: &VecDeque<Taken>) {
        if let Err(error) = ade_core::store::write_json(&self.path, &serde_json::json!(taken)) {
            eprintln!("ade: {}", ade_core::log::redact(&error));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_is_taken_once_also_after_a_restart() {
        let root = tempfile::tempdir().unwrap();
        let sent = Sent::open(root.path());
        assert!(sent.claim("c1", "message-1", "s1") && !sent.claim("c1", "message-1", "s1"));
        assert!(sent.claim("c2", "message-1", "s2"), "another client's name is its own");
        let sent = Sent::open(root.path());
        assert!(!sent.claim("c1", "message-1", "s1"));
        assert_eq!((sent.find("c1", "message-1").as_deref(), sent.find("c1", "message-2")), (Some("s1"), None));
        // Negative: one the session did not take is free again, and so is that of a client that was removed.
        sent.retain(|known| known.client != "c1");
        assert!(Sent::open(root.path()).claim("c1", "message-1", "s1"));
        for number in 0..KEPT {
            sent.claim("c3", &number.to_string(), "s3");
        }
        assert_eq!(sent.find("c2", "message-1"), None, "the oldest make room");
        assert_eq!(sent.taken.lock().unwrap().len(), KEPT);
    }
}
