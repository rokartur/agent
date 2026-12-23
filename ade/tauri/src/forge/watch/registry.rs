//! The watches that run in this process, one thread each. Start, stop and the end of a watch are ordered by one lock:
//! the registry's. A start holds it while it saves the record and puts the watch in, a stop while it takes the watch
//! out and forgets the record, so a Stop followed by a Watch is two whole steps in that order and the old thread, which
//! only removes what is its own (the same `live` flag, the same `started`), cannot undo the new one.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use serde_json::Map;

use super::disk::{self, Record};
use super::life::{Backend, Key, Life, Next, Shown, Signal, Spec, Wiring};
use super::{ForgeWatchState, now_ms};

/// The most pull requests one store watches at once.
pub const LIMIT: usize = 32;

struct Entry {
    live: Arc<AtomicBool>,
    poke: Sender<Signal>,
    shown: Arc<Mutex<Shown>>,
    repo: String,
}

impl Entry {
    /// Ends the watch: its flag goes down at once, so no wake that is yet to start does, and its thread is woken to
    /// see it.
    fn end(&self) {
        self.live.store(false, Ordering::SeqCst);
        _ = self.poke.send(Signal::Stop);
    }
}

fn registry() -> MutexGuard<'static, BTreeMap<Key, Entry>> {
    static REGISTRY: Mutex<BTreeMap<Key, Entry>> = Mutex::new(BTreeMap::new());
    REGISTRY.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Watches the user stopped whose record could not be forgotten (the file could not be written): this run does not bring
/// them back, and the next pass of `resume` forgets them again.
fn stopped() -> MutexGuard<'static, BTreeSet<Key>> {
    static STOPPED: Mutex<BTreeSet<Key>> = Mutex::new(BTreeSet::new());
    STOPPED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether the user stopped this watch in this run, and the file still holds it.
pub fn was_stopped(key: &Key) -> bool {
    stopped().contains(key)
}

/// The file no longer holds it: it can be watched again.
pub fn forgotten(key: &Key) {
    stopped().remove(key);
}

/// Whether the watch runs now.
pub fn runs(key: &Key) -> bool {
    registry().contains_key(key)
}

fn state(key: &Key, shown: &Shown) -> ForgeWatchState {
    ForgeWatchState { session: key.session.clone(), number: key.number, watching: true, status: shown.status.clone() }
}

/// Starts a watch: saves its record unless it is private, then runs its thread. A watch that runs already is the same
/// watch and is returned as it is. Nothing starts when the record cannot be saved, the thread cannot run or the
/// store already watches `LIMIT` pull requests.
pub fn start(spec: Spec, backend: Arc<dyn Backend>) -> Result<ForgeWatchState, String> {
    start_unless(spec, backend, &|| None)
}

/// `start`, unless `refused` says why not. It is asked inside the lock every stop takes, so a Stop that comes first
/// refuses the watch and one that comes later finds it.
pub fn start_unless(spec: Spec, backend: Arc<dyn Backend>, refused: &dyn Fn() -> Option<String>) -> Result<ForgeWatchState, String> {
    let key = spec.key.clone();
    let mut watching = registry();
    if let Some(why) = refused() {
        return Err(why);
    }
    if let Some(entry) = watching.get(&key) {
        let shown = entry.shown.lock().unwrap_or_else(PoisonError::into_inner);
        if !shown.ending {
            return Ok(state(&key, &shown));
        }
    }
    if !watching.contains_key(&key) && watching.keys().filter(|other| other.root == key.root).count() >= LIMIT {
        return Err(format!("Agent already watches {LIMIT} pull requests. Stop one, then watch this one. Nothing was started."));
    }
    if spec.keep {
        let record = Record { session: key.session.clone(), number: key.number, dir: spec.dir.clone(), repo: spec.repo.clone(), started: spec.started, seen: spec.seen.clone(), extra: Map::new() };
        disk::add(&key.root, &record)?;
    }
    stopped().remove(&key);
    let (poke, inbox) = mpsc::channel();
    let live = Arc::new(AtomicBool::new(true));
    let shown = Arc::new(Mutex::new(Shown { status: "Watching.".to_string(), ending: false }));
    let life = Life::new(&spec, Instant::now(), Wiring { live: live.clone(), shown: shown.clone(), inbox: poke.clone() });
    let drive = Drive { key: key.clone(), live: live.clone(), backend, life, inbox };
    if let Err(error) = std::thread::Builder::new().name("forge-watch".to_string()).spawn(move || drive.run()) {
        if spec.keep
            && let Err(failed) = disk::remove(&key.root, &key.session, key.number, Some(spec.started))
        {
            eprintln!("ade: {failed}");
        }
        return Err(format!("Agent could not start the watch: {error}. Nothing was started."));
    }
    // An earlier watch of the same pull request that only had its last word left is replaced by this one.
    if let Some(old) = watching.insert(key.clone(), Entry { live, poke, shown, repo: spec.repo.clone() }) {
        old.end();
    }
    Ok(ForgeWatchState { session: key.session, number: key.number, watching: true, status: "Watching.".to_string() })
}

/// Stops a watch and forgets its record, whether or not the watch runs in this process (a record that was never
/// brought back is forgotten too). Whether a watch ran. When the file cannot be written the watch is stopped all the
/// same, held down for this run, and the error says the record may bring it back after a restart.
pub fn stop(root: &Path, session: &str, number: u64) -> Result<bool, String> {
    let key = Key { root: root.to_path_buf(), session: session.to_string(), number };
    let mut watching = registry();
    let ran = match watching.remove(&key) {
        Some(entry) => {
            entry.end();
            true
        }
        None => false,
    };
    match disk::remove(root, session, number, None) {
        Ok(_) => {
            stopped().remove(&key);
            Ok(ran)
        }
        Err(error) => {
            stopped().insert(key);
            Err(format!("Agent stopped the watch, but could not forget it: {error} It does not start again in this run, but a restart may bring it back."))
        }
    }
}

/// Stops every watch of `session`: it was stopped, settled, archived or deleted. The ones a restart never brought back
/// go too. The pull requests it was watching: each number with its `host/owner/name`.
pub fn stop_session(root: &Path, session: &str) -> Vec<(u64, String)> {
    let mut watching = registry();
    let keys: Vec<Key> = watching.keys().filter(|key| key.root == root && key.session == session).cloned().collect();
    let mut ended = BTreeMap::new();
    for key in &keys {
        if let Some(entry) = watching.remove(key) {
            entry.end();
            // One that only had its last word left was over already.
            if !entry.shown.lock().unwrap_or_else(PoisonError::into_inner).ending {
                ended.insert(key.number, entry.repo);
            }
        }
    }
    match disk::remove_session(root, session) {
        Ok(numbers) => {
            let mut held = stopped();
            for number in numbers {
                held.remove(&Key { root: root.to_path_buf(), session: session.to_string(), number });
            }
            for key in &keys {
                held.remove(key);
            }
        }
        Err(error) => {
            eprintln!("ade: {error}");
            let mut numbers: Vec<u64> = keys.iter().map(|key| key.number).collect();
            numbers.extend(disk::load(root).unwrap_or_default().into_iter().filter(|record| record.session == session).map(|record| record.number));
            let mut held = stopped();
            for number in numbers {
                held.insert(Key { root: root.to_path_buf(), session: session.to_string(), number });
            }
        }
    }
    ended.into_iter().collect()
}

/// The watches of the store at `root` that run, for the page.
pub fn states(root: &Path) -> Vec<ForgeWatchState> {
    registry()
        .iter()
        .filter(|(key, _)| key.root == root)
        .filter_map(|(key, entry)| {
            let shown = entry.shown.lock().unwrap_or_else(PoisonError::into_inner);
            (!shown.ending).then(|| state(key, &shown))
        })
        .collect()
}

/// Whether a watch of `session` is saved and may still wake it: its record goes once the watch ended and the session heard
/// of it. The record of a stopped watch that could not be forgotten wakes nothing in this run.
pub fn kept(root: &Path, session: &str) -> bool {
    let held = stopped();
    disk::load(root).unwrap_or_default().iter().any(|record| record.session == session && !held.contains(&Key { root: root.to_path_buf(), session: session.to_string(), number: record.number }))
}

/// A watch's thread: ticks the state machine with the real clock and waits for its answers.
struct Drive {
    key: Key,
    live: Arc<AtomicBool>,
    backend: Arc<dyn Backend>,
    life: Life,
    inbox: Receiver<Signal>,
}

impl Drive {
    fn run(mut self) {
        // However the thread ends, even in a panic, the registry does not keep a watch that no thread runs. The record
        // stays unless the watch ended on its own terms: the next start brings it back.
        let _exit = Exit { key: self.key.clone(), live: self.live.clone() };
        while self.live.load(Ordering::SeqCst) {
            let wait = match self.life.tick(Instant::now(), now_ms(), &*self.backend) {
                Next::Done => return,
                Next::Wait(wait) => wait,
            };
            match self.inbox.recv_timeout(wait) {
                Ok(Signal::Told(result)) => self.life.told(result, Instant::now(), &*self.backend),
                Ok(Signal::Stop) | Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }
}

struct Exit {
    key: Key,
    live: Arc<AtomicBool>,
}

impl Drop for Exit {
    fn drop(&mut self) {
        self.live.store(false, Ordering::SeqCst);
        let mut watching = registry();
        // Only this thread's own entry: a newer watch of the same pull request is not touched.
        if watching.get(&self.key).is_some_and(|entry| Arc::ptr_eq(&entry.live, &self.live)) {
            watching.remove(&self.key);
        }
    }
}
