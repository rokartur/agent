//! The watches kept across a restart, in `forge-watches.json` of the store: `{ "version": 1, "watches": [...] }`.
//!
//! The file is written the way the store's own files are: `read_json` (an error is never "no file"), the edit guard on a
//! lock beside it plus a mutex for this process (the guard does not wait), and `write_json` (a temporary file, fsync
//! and a rename). Nothing is written back that was not read whole: a file that cannot be read, that a newer Agent
//! wrote, or that cannot be replaced is left as it is and the error says so. What this build does not know, a field or
//! a whole entry, stays where it was.

use std::path::Path;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use ade_core::store;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::Seen;

const FILE: &str = "forge-watches.json";
const VERSION: u64 = 1;

/// One watch as the file keeps it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub session: String,
    pub number: u64,
    /// The session's folder when the watch began.
    pub dir: String,
    /// `host/owner/name`, in lower case; empty in a file of an older build.
    #[serde(default)]
    pub repo: String,
    /// When the watch began, in milliseconds since the epoch: it ends thirty days after.
    #[serde(default)]
    pub started: u64,
    /// What it already passed on; none before its first read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen: Option<Seen>,
    /// Fields a newer Agent added.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The file as read: its watches as written, so one this build cannot read is written back as it was, and the rest of
/// the top level untouched.
struct Document {
    watches: Vec<Value>,
    rest: Map<String, Value>,
}

impl Document {
    fn value(&self) -> Value {
        let mut top = self.rest.clone();
        top.insert("version".to_string(), Value::from(VERSION));
        top.insert("watches".to_string(), Value::Array(self.watches.clone()));
        Value::Object(top)
    }
}

fn untouched(path: &Path, why: &str) -> String {
    format!("{why} Agent left {} as it is: no watch was saved or removed. Fix or delete the file, then try again.", path.display())
}

/// When a file of an older build was first read: it kept no start, so its watches count their thirty days from here,
/// and from the same moment in every read of this run.
fn legacy_start() -> u64 {
    static START: OnceLock<u64> = OnceLock::new();
    *START.get_or_init(super::now_ms)
}

fn read(path: &Path) -> Result<Document, String> {
    let Some(value) = store::read_json::<Value>(path).map_err(|error| untouched(path, &error))? else { return Ok(Document { watches: Vec::new(), rest: Map::new() }) };
    match value {
        // An older build kept `[session, number, folder]` triples.
        Value::Array(rows) => {
            let started = legacy_start();
            let mut watches = Vec::new();
            for row in &rows {
                let triple = row.as_array().and_then(|row| Some((row.first()?.as_str()?, row.get(1)?.as_u64()?, row.get(2)?.as_str()?)));
                let Some((session, number, dir)) = triple else { return Err(untouched(path, "It holds a watch this build cannot read.")) };
                watches.push(json!({"session": session, "number": number, "dir": dir, "started": started}));
            }
            Ok(Document { watches, rest: Map::new() })
        }
        Value::Object(mut top) => {
            match top.remove("version").and_then(|version| version.as_u64()) {
                Some(VERSION) => {}
                Some(newer) => return Err(untouched(path, &format!("It was written by a newer Agent (version {newer})."))),
                None => return Err(untouched(path, "It has no version.")),
            }
            match top.remove("watches") {
                Some(Value::Array(watches)) => Ok(Document { watches, rest: top }),
                _ => Err(untouched(path, "It has no list of watches.")),
            }
        }
        _ => Err(untouched(path, "It is not a list of watches.")),
    }
}

/// This process's edits, one at a time. The file's lock keeps another process out, but does not queue.
fn lock() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The edit guard of the file, tried again for half a second: it fails at once when another process holds it.
fn guard(path: &Path) -> Result<store::EditGuard, String> {
    let mut last = String::new();
    for attempt in 0..20 {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(25));
        }
        match store::edit_guard(path) {
            Ok(guard) => return Ok(guard),
            Err(error) => last = error,
        }
    }
    Err(last)
}

/// Reads the file under both locks, lets `change` edit it, and writes it only when `change` says it changed something.
fn modify<T>(root: &Path, change: impl FnOnce(&mut Document) -> (T, bool)) -> Result<T, String> {
    let path = root.join(FILE);
    let _process = lock();
    let _file = guard(&path)?;
    let mut document = read(&path)?;
    let (result, changed) = change(&mut document);
    if changed {
        store::write_json(&path, &document.value())?;
    }
    Ok(result)
}

fn same(watch: &Value, session: &str, number: u64) -> bool {
    watch["session"] == session && watch["number"] == number
}

/// The watches in the file that this build can read. An entry it cannot is reported and left alone.
pub fn load(root: &Path) -> Result<Vec<Record>, String> {
    let document = read(&root.join(FILE))?;
    let mut records = Vec::new();
    for watch in document.watches {
        match serde_json::from_value::<Record>(watch) {
            Ok(record) => records.push(record),
            Err(error) => eprintln!("ade: a watch in {FILE} cannot be read and is left as it is: {error}"),
        }
    }
    Ok(records)
}

/// Saves `record`, in place of the one of the same session and pull request. A file that cannot be kept whole is not
/// touched.
pub fn add(root: &Path, record: &Record) -> Result<(), String> {
    let fresh = serde_json::to_value(record).map_err(|error| error.to_string())?;
    modify(root, |document| {
        match document.watches.iter().position(|watch| same(watch, &record.session, record.number)) {
            Some(at) => {
                let saved = &mut document.watches[at];
                // What an earlier watch of the same pull request passed on is not this one's.
                if let Some(fields) = saved.as_object_mut() {
                    fields.remove("seen");
                }
                match (&mut *saved, fresh) {
                    (Value::Object(saved), Value::Object(fresh)) => saved.extend(fresh),
                    (saved, fresh) => *saved = fresh,
                }
            }
            None => document.watches.push(fresh),
        }
        ((), true)
    })
}

/// Forgets a watch. With `started`, only that watch: a newer one of the same pull request stays. Whether it was there.
pub fn remove(root: &Path, session: &str, number: u64, started: Option<u64>) -> Result<bool, String> {
    modify(root, |document| {
        let before = document.watches.len();
        document.watches.retain(|watch| !(same(watch, session, number) && started.is_none_or(|started| watch["started"] == started)));
        let removed = document.watches.len() != before;
        (removed, removed)
    })
}

/// Moves a watch's baseline on. Only the watch that began at `started`: one that was replaced or forgotten meanwhile is
/// not written back. Whether it was written.
pub fn keep(root: &Path, session: &str, number: u64, started: u64, seen: &Seen) -> Result<bool, String> {
    let seen = serde_json::to_value(seen).map_err(|error| error.to_string())?;
    modify(root, |document| match document.watches.iter_mut().find(|watch| same(watch, session, number) && watch["started"] == started).and_then(|watch| watch.as_object_mut()) {
        Some(watch) => {
            watch.insert("seen".to_string(), seen);
            (true, true)
        }
        None => (false, false),
    })
}

/// Forgets every watch of `session`, those that were never brought back after a restart too. Their pull requests.
pub fn remove_session(root: &Path, session: &str) -> Result<Vec<u64>, String> {
    modify(root, |document| {
        let numbers: Vec<u64> = document.watches.iter().filter(|watch| watch["session"] == session).filter_map(|watch| watch["number"].as_u64()).collect();
        let before = document.watches.len();
        document.watches.retain(|watch| watch["session"] != session);
        let removed = document.watches.len() != before;
        (numbers, removed)
    })
}
