//! Deletes the tool calls and reasoning of idle threads while the switch under Labs is on (T3 Code's "Delete old tool
//! calls"). `ade_core::store::prune` says what goes and how a log is replaced. The CLI's own journals stay as they
//! are: a resumed agent reads its context from them.

use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use ade_core::store::{self, SessionMeta, Store, prune};
use serde_json::{Value, json};

use crate::ipc::Sessions;
use crate::shell::{AppHandle, State};

const KEY: &str = "deleteOldToolCalls";
/// When the last whole pass ended, so a restart does not read every log again.
const LAST_PASS: &str = "tool-calls-pass.json";
/// Smaller logs are left alone.
const THRESHOLD: u64 = 1 << 30;
const EVERY_MS: u64 = 6 * 60 * 60 * 1000;
const DAY_MS: u64 = 24 * 60 * 60 * 1000;
/// The rest after each log, in times the work on it: a pass takes a tenth of a core.
const REST: u32 = 9;

fn enabled(store: &Store) -> bool {
    if store.locked(&[KEY]) { store.policy.settings[KEY] == true } else { store.layers("").user[KEY] == true }
}

/// The switch's state, after setting it when `enabled` says so.
#[tauri::command]
pub fn delete_old_tool_calls(store: State<Mutex<Store>>, enabled: Option<bool>) -> Result<Value, String> {
    let mut store = store.lock().unwrap();
    let locked = store.locked(&[KEY]);
    if let Some(enabled) = enabled {
        store.set_key(None, &[KEY], Some(json!(enabled)))?;
    }
    Ok(json!({"enabled": self::enabled(&store), "locked": locked}))
}

pub(super) fn start(app: &AppHandle) {
    let app = app.clone();
    let root = app.state::<Mutex<Store>>().lock().unwrap().root.clone();
    let worker = move || {
        prune::clear_unfinished(&root.join("sessions"));
        loop {
            // Also the first pass waits: the app starts first.
            std::thread::sleep(Duration::from_secs(60));
            let store = app.state::<Mutex<Store>>();
            let now = store::now_ms();
            if !enabled(&store.lock().unwrap()) || !due(&root, now) || !pass(&root, &store, &app.state::<Sessions>(), now, THRESHOLD) {
                continue;
            }
            if let Err(error) = store::write_json(&root.join(LAST_PASS), &json!(store::now_ms())) {
                eprintln!("ade: {error}");
            }
        }
    };
    if let Err(error) = std::thread::Builder::new().name("ade-old-tool-calls".into()).spawn(worker) {
        eprintln!("ade: old tool calls are not deleted, their timer could not start: {error}");
    }
}

fn due(root: &Path, now: u64) -> bool {
    // A time ahead of now is from a clock that was set back since.
    store::read_json::<u64>(&root.join(LAST_PASS)).ok().flatten().is_none_or(|last| last > now || now - last >= EVERY_MS)
}

/// False when the switch went off before the pass was through.
fn pass(root: &Path, store: &Mutex<Store>, sessions: &Sessions, now: u64, threshold: u64) -> bool {
    if size(&root.join("sessions")) < threshold {
        return true;
    }
    let metas = store.lock().unwrap().sessions();
    for meta in metas {
        if !enabled(&store.lock().unwrap()) {
            return false;
        }
        let began = Instant::now();
        if let Err(error) = clean(store, sessions, &meta.id, now) {
            eprintln!("ade: {}", ade_core::log::redact(&error));
        }
        std::thread::sleep(began.elapsed() * REST);
    }
    true
}

fn size(folder: &Path) -> u64 {
    let logs = std::fs::read_dir(folder).into_iter().flatten().flatten();
    logs.filter(|entry| entry.path().extension().is_some_and(|kind| kind == "log")).filter_map(|entry| entry.metadata().ok()).map(|meta| meta.len()).sum()
}

/// The time a thread's last record has to be older than: 2 days for a subagent, 30 for any other. None for a thread
/// that is not idle for so long, works, or is a side chat.
fn cutoff(store: &Store, meta: &SessionMeta, now: u64) -> Option<u64> {
    let days = if meta.parent.is_empty() { 30 } else { 2 };
    let before = now.saturating_sub(days * DAY_MS);
    let busy = meta.private || meta.side || meta.working || store.running().contains(&meta.id);
    (!busy && meta.updated < before).then_some(before)
}

fn clean(store: &Mutex<Store>, sessions: &Sessions, id: &str, now: u64) -> Result<(), String> {
    let idle = |store: &Store| store.session(id).and_then(|meta| cutoff(store, &meta, now));
    let (path, before) = {
        let store = store.lock().unwrap();
        let Some(before) = idle(&store).filter(|_| sessions.at_rest(id, || ()).is_some()) else { return Ok(()) };
        (store.session_log(id), before)
    };
    if !path.exists() {
        return Ok(());
    }
    let Some(pruned) = prune::prepare(&path, before)? else { return Ok(()) };
    // A turn starts and opens the log under the store's lock, so none can between this check and the rename.
    let store = store.lock().unwrap();
    if idle(&store).is_some() {
        sessions.at_rest(id, || pruned.commit()).transpose()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use ade_core::event::{Event, Record};

    use super::*;

    const NOW: u64 = 100 * DAY_MS;

    struct Home {
        _folder: tempfile::TempDir,
        store: Mutex<Store>,
        sessions: Sessions,
    }

    impl Home {
        /// With the agent of thread `live` still running.
        fn new() -> Self {
            let folder = tempfile::tempdir().unwrap();
            let store = Mutex::new(Store::open(&folder.path().join("app")).unwrap());
            let live = SessionMeta { id: "live".into(), ..SessionMeta::default() };
            let (sessions, _) = Sessions::with_a_turn_in_the_recorders_hand(folder.path(), &live);
            Self { _folder: folder, store, sessions }
        }

        /// A thread whose prompt was answered after some thinking, `days` ago.
        fn thread(&self, id: &str, days: u64, change: impl FnOnce(&mut SessionMeta)) {
            let at = NOW - days * DAY_MS;
            let mut meta = SessionMeta { id: id.into(), updated: at, worked: at, ..SessionMeta::default() };
            change(&mut meta);
            let mut store = self.store.lock().unwrap();
            store.save_session(meta).unwrap();
            let events = [
                Event::User { text: "Go".into(), attachments: vec![] },
                Event::TurnStart,
                Event::Thought { text: "Hm".into() },
                Event::AgentText { text: "Done.".into() },
                Event::TurnEnd { stop_reason: "end_turn".into(), tokens: None },
            ];
            let records: Vec<Record> = events.into_iter().zip(0..).map(|(event, seq)| Record { seq, at, event }).collect();
            store.open_session(id).unwrap().0.append(&records).unwrap();
        }

        fn records(&self, id: &str) -> usize {
            store::try_read_records(&self.store.lock().unwrap().session_log(id)).unwrap().len()
        }

        fn turn_on(&self) {
            self.store.lock().unwrap().set_key(None, &[KEY], Some(json!(true))).unwrap();
        }

        fn pass(&self, threshold: u64) -> bool {
            let root = self.store.lock().unwrap().root.clone();
            pass(&root, &self.store, &self.sessions, NOW, threshold)
        }
    }

    #[test]
    fn a_pass_cleans_idle_threads_only_when_the_switch_is_on_and_the_logs_are_large() {
        let home = Home::new();
        home.thread("old", 31, |_| ());
        home.thread("recent", 29, |_| ());
        home.thread("subagent", 3, |meta| meta.parent = "recent".into());
        home.thread("new-subagent", 1, |meta| meta.parent = "recent".into());
        home.thread("side", 31, |meta| meta.side = true);
        home.thread("working", 31, |meta| meta.working = true);
        home.thread("running", 31, |_| ());
        home.thread("live", 31, |_| ());
        home.thread("shown", 31, |_| ());
        home.store.lock().unwrap().set_running("running", true);
        home.sessions.show("shown");

        assert!(!home.pass(0), "off: the pass ends before the first log");
        assert_eq!(home.records("old"), 5);
        home.turn_on();
        assert!(home.pass(1 << 30));
        assert_eq!(home.records("old"), 5, "the logs are small");

        assert!(home.pass(0));
        let left = ["old", "recent", "subagent", "new-subagent", "side", "working", "running", "live", "shown"].map(|id| home.records(id));
        assert_eq!(left, [4, 5, 4, 5, 5, 5, 5, 5, 5]);
    }

    #[test]
    fn the_next_pass_waits_for_its_time_over_a_restart() {
        let folder = tempfile::tempdir().unwrap();
        assert!(due(folder.path(), NOW));
        store::write_json(&folder.path().join(LAST_PASS), &json!(NOW)).unwrap();
        assert!(!due(folder.path(), NOW + EVERY_MS - 1));
        assert!(due(folder.path(), NOW + EVERY_MS));
        assert!(due(folder.path(), NOW - 1));
    }
}
