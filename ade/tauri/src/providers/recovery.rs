//! A retry ticket outlives a restart in `limit-retries.json`. It contains neither a prompt nor
//! credentials. A fresh check under the same store lock as send_prompt claims
//! the original user message only if no intervening work makes replay unsafe.
use super::{FailoverMode, Probes, Resend, Suggestion, failover};
use crate::{
    diagnostics::time::iso,
    ipc::{self, Sessions},
};
use ade_core::{
    agents,
    event::{Event, Record},
    store::{self, Section, SessionMeta, Store},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    sync::{Mutex, OnceLock, mpsc},
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager, State};

const DELAYS: [u64; 3] = [2, 5, 15];

#[derive(Default)]
pub(crate) struct Queue {
    jobs: Mutex<HashMap<String, Job>>,
    /// Holds the jobs that still wait; set by `restore`.
    file: OnceLock<PathBuf>,
}

#[derive(Serialize, Deserialize)]
struct Job {
    seq: u64,
    ticket: String,
    due: u64,
    attempt: usize,
    /// Dropping this sender wakes and retires the timer.
    #[serde(skip)]
    timer: Option<mpsc::Sender<()>>,
    automatic: bool,
}

impl Queue {
    pub(crate) fn cancel(&self, id: &str) {
        self.change(|jobs| jobs.remove(id));
    }
    fn clear_if(&self, id: &str, ticket: &str) {
        self.change(|jobs| jobs.retain(|key, job| key != id || job.ticket != ticket));
    }
    /// A claimed job leaves the file before its message goes, so a crash cannot send it twice.
    fn change<T>(&self, change: impl FnOnce(&mut HashMap<String, Job>) -> T) -> T {
        let mut jobs = self.jobs.lock().unwrap();
        let waiting = |jobs: &HashMap<String, Job>| json!(jobs.iter().filter(|(_, job)| job.due > 0).collect::<BTreeMap<_, _>>());
        let before = waiting(&jobs);
        let result = change(&mut jobs);
        let after = waiting(&jobs);
        if before != after
            && let Some(file) = self.file.get()
            && let Err(error) = store::write_json(file, &after)
        {
            eprintln!("ade: the retries after a usage limit: {error}");
        }
        result
    }
}

/// Takes up the retries that waited when the app closed. One whose session has moved on since is left out.
pub(crate) fn restore(app: &AppHandle) {
    let store = app.state::<Mutex<Store>>();
    let store = store.lock().unwrap();
    let sessions = app.state::<Sessions>();
    let file = store.root.join("limit-retries.json");
    let kept = store::read_json::<HashMap<String, Job>>(&file).unwrap_or_else(|error| {
        eprintln!("ade: the retries after a usage limit: {error}");
        None
    });
    let _ = sessions.recovery.file.set(file);
    let automatic = preferences(&store)["autoResumeLimitedThreads"] == true;
    for (id, job) in kept.unwrap_or_default() {
        let Some(meta) = store.session(&id).filter(|_| automatic || !job.automatic) else { continue };
        if sessions.records(&store, &meta).is_ok_and(|records| eligible(&meta, &records, job.seq).is_ok()) {
            let _ = schedule(app, &sessions, &id, job);
        }
    }
}

fn preferences(store: &Store) -> Value {
    let policy = &store.policy.settings["providers"];
    let config = if policy.is_null() { store.layers("").user["providers"].clone() } else { policy.clone() };
    json!({"autoResumeLimitedThreads":config["autoResumeLimitedThreads"]==true,"snoozeLimitedThreads":config["snoozeLimitedThreads"]==true,"locked":store.locked(&["providers"])})
}

#[tauri::command]
pub fn limit_recovery_preferences(store: State<Mutex<Store>>, sessions: State<Sessions>, key: Option<String>, value: Option<bool>) -> Result<Value, String> {
    let mut store = store.lock().unwrap();
    if let Some(key) = key {
        if !matches!(key.as_str(), "autoResumeLimitedThreads" | "snoozeLimitedThreads") {
            return Err("Choose a usage limit preference.".into());
        }
        let value = value.ok_or("Choose whether the setting is enabled.")?;
        store.set_key(None, &["providers", &key], Some(json!(value)))?;
        if key == "autoResumeLimitedThreads" && !value {
            sessions.recovery.change(|jobs| jobs.retain(|_, job| !job.automatic));
        }
    }
    Ok(preferences(&store))
}

fn deadline(now: u64, reset: u64, attempt: usize) -> Option<u64> {
    let minutes = DELAYS.get(attempt)?;
    let timestamp = reset.saturating_mul(1000);
    Some(if timestamp > now && timestamp <= 253_402_300_799_000 { timestamp } else { now.saturating_add(minutes * 60_000) })
}

fn eligible(meta: &SessionMeta, records: &[Record], seq: u64) -> Result<Resend, String> {
    if meta.private || meta.archived || meta.coordinator || meta.side || meta.handoff || agents::attaches(&ipc::command_of(meta)) {
        return Err("Resume this conversation in its original session.".into());
    }
    let Some((latest, _, limit)) = failover::current_limits(meta, records) else { return Err("No current limit.".into()) };
    if latest != seq || !limit.reached {
        return Err("The usage limit changed.".into());
    }
    let last_user = records.iter().rev().find(|r| matches!(r.event, Event::User { .. })).ok_or("No message to resume.")?;
    if last_user.seq >= seq || !records.iter().any(|r| r.seq > seq && matches!(&r.event, Event::TurnEnd{stop_reason,..} if stop_reason=="error")) {
        return Err("No failed message at this limit.".into());
    }
    let prompt = failover::unanswered(records).ok_or("The last turn has ended or was stopped.")?;
    if !prompt.actions.is_empty()
        || prompt.text.trim().is_empty()
        || !meta.draft.trim().is_empty() && meta.draft.trim() != prompt.text.trim()
        || !meta.draft_attachments.is_empty() && meta.draft_attachments != prompt.attachments
    {
        return Err("Review the draft and any changes before sending this message again.".into());
    }
    Ok(prompt)
}

/// Caller holds Store, with no other turn running.
pub(crate) fn claim(store: &Store, sessions: &Sessions, meta: &SessionMeta, ticket: &str) -> Result<Resend, String> {
    let records = sessions.records(store, meta)?;
    sessions.recovery.change(|jobs| {
        let job = jobs.get_mut(&meta.id).filter(|job| job.ticket == ticket && job.due > 0).ok_or("Auto-resume cancelled.")?;
        let prompt = eligible(meta, &records, job.seq)?;
        job.due = 0;
        job.timer = None;
        Ok(prompt)
    })
}

// Sidebar rows use millisecond precision to decide whether a fresh failure
// wakes a snoozed thread. Whole seconds would count this same failure twice.
fn sidebar_time(ms: u64) -> String {
    format!("{}.{:03}Z", iso(ms).trim_end_matches('Z'), ms % 1000)
}

fn snooze(store: &mut Store, id: &str, due: u64) -> Result<(), String> {
    let patch = json!({"snoozedUntil":sidebar_time(due),"snoozedAt":sidebar_time(store::now_ms()),"wokeAt":null,"settledAt":null,"settledRunning":null});
    crate::sidebar::views::update(store, &[id.to_string()], patch.as_object().unwrap(), Some(Section::Snoozed), None, None)?;
    Ok(())
}

fn schedule(app: &AppHandle, sessions: &Sessions, id: &str, mut job: Job) -> Result<(), String> {
    let (tx, rx) = mpsc::channel();
    let ticket = job.ticket.clone();
    let due = job.due;
    job.timer = Some(tx);
    let handle = app.clone();
    let name = id.to_owned();
    std::thread::Builder::new()
        .name("limit-recovery".into())
        .spawn(move || {
            // In steps: the clock of one long wait stands still while a Mac sleeps.
            while let left @ 1.. = due.saturating_sub(store::now_ms()) {
                if rx.recv_timeout(Duration::from_millis(left.min(30_000))) != Err(mpsc::RecvTimeoutError::Timeout) {
                    return;
                }
            }
            let result = tauri::async_runtime::block_on(ipc::retry_limit(handle.clone(), name.clone(), ticket.clone()));
            if result.is_err() {
                handle.state::<Sessions>().recovery.clear_if(&name, &ticket);
                let _ = handle.emit("session-progress", name);
            }
        })
        .map_err(|_| "Could not schedule auto-resume.")?;
    sessions.recovery.change(|jobs| jobs.insert(id.to_owned(), job));
    Ok(())
}

pub(crate) fn finished(app: &AppHandle, store: &mut Store, sessions: &Sessions, id: &str, reason: &str) {
    let previous = sessions.recovery.change(|jobs| jobs.remove(id));
    if reason != "error" {
        return;
    }
    let prefs = preferences(store);
    let attempt = previous.as_ref().map_or(0, |job| job.attempt);
    let automatic = previous.as_ref().is_none_or(|job| job.automatic);
    let resume = (!automatic && attempt > 0) || prefs["autoResumeLimitedThreads"] == true;
    let hide = prefs["snoozeLimitedThreads"] == true;
    if !resume && !hide {
        return;
    }
    let Some(meta) = store.session(id) else { return };
    let Ok(records) = sessions.records(store, &meta) else { return };
    let now = store::now_ms();
    let limits = failover::read(store, &app.state::<Probes>(), &meta, &records, now);
    if (limits.policy.mode == FailoverMode::Auto && matches!(limits.suggestion, Suggestion::SwitchAccount { .. } | Suggestion::SwitchAgent { .. })) || eligible(&meta, &records, limits.seq).is_err() {
        return;
    }
    let Some(due) = deadline(now, limits.resets_at, attempt) else { return };
    if hide && limits.resets_at.saturating_mul(1000) > now {
        let _ = snooze(store, id, due);
    }
    if resume {
        let _ = schedule(app, sessions, id, Job { seq: limits.seq, ticket: ipc::new_id(), due, attempt: attempt + 1, timer: None, automatic });
    }
}

#[tauri::command]
pub async fn session_limit_recovery(app: AppHandle, id: String, seq: u64, action: String) -> Result<Value, String> {
    let sessions = app.state::<Sessions>();
    let ticket = {
        let mut store = app.state::<Mutex<Store>>().inner().lock().unwrap();
        let meta = store.session(&id).ok_or("Session not found.")?;
        let records = sessions.records(&store, &meta)?;
        let now = store::now_ms();
        let reset = failover::current_limits(&meta, &records)
            .filter(|(latest, _, limits)| *latest == seq && limits.reached)
            .map(|(_, _, limits)| failover::reset_of(&limits))
            .ok_or("The usage limit changed.")?;
        let queue = &sessions.recovery;
        if action == "status" {
            let jobs = queue.jobs.lock().unwrap();
            let pending = jobs.get(&id).filter(|job| job.seq == seq && job.due > 0);
            return Ok(
                json!({"due":pending.map_or(0,|job|job.due),"attempt":pending.map_or(0,|job|job.attempt),"reason":eligible(&meta,&records,seq).err(),"canSnooze":reset.saturating_mul(1000)>now}),
            );
        }
        if action == "cancel" {
            queue.change(|jobs| jobs.retain(|name, job| name != &id || job.seq != seq));
            return Ok(Value::Null);
        }
        if action == "snooze" {
            if reset.saturating_mul(1000) <= now {
                return Err("The agent has not provided a future reset time.".into());
            }
            snooze(&mut store, &id, reset.saturating_mul(1000))?;
            return Ok(Value::Null);
        }
        if store.running().contains(&id) {
            return Err("Wait for the current turn to finish.".into());
        }
        eligible(&meta, &records, seq)?;
        let ticket = ipc::new_id();
        let mut job = Job { seq, ticket: ticket.clone(), due: now, attempt: 0, timer: None, automatic: false };
        match action.as_str() {
            "schedule" => {
                job.due = deadline(now, reset, 0).unwrap();
                job.attempt = 1;
                schedule(&app, &sessions, &id, job)?;
                return Ok(Value::Null);
            }
            "resume" => {
                queue.change(|jobs| jobs.insert(id.clone(), job));
            }
            _ => return Err("Choose a recovery action.".into()),
        }
        ticket
    };
    let result = ipc::retry_limit(app.clone(), id.clone(), ticket.clone()).await;
    if result.is_err() {
        sessions.recovery.clear_if(&id, &ticket);
    }
    result.map(Value::String)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ade_core::event::Limits;
    fn log() -> Vec<Record> {
        [
            Event::User { text: "Read the changelog".into(), attachments: vec![] },
            Event::Limits { limits: Limits { reached: true, ..Default::default() } },
            Event::TurnEnd { stop_reason: "error".into(), tokens: None },
        ]
        .into_iter()
        .enumerate()
        .map(|(i, event)| Record { seq: i as u64 + 1, at: 1, event })
        .collect()
    }
    #[test]
    fn a_failure_in_the_same_second_as_snooze_cannot_look_newer() {
        assert_eq!(sidebar_time(1_797_901_170_417), "2026-12-22T00:59:30.417Z");
    }

    #[test]
    fn unknown_resets_wait_two_five_and_fifteen_minutes_and_never_schedule_a_fourth() {
        let mut now = 1_000;
        for (i, delay) in [120_000, 300_000, 900_000].into_iter().enumerate() {
            let next = deadline(now, 0, i).unwrap();
            assert_eq!(next - now, delay);
            now = next;
        }
        assert_eq!(deadline(now, 0, 3), None);
        assert_eq!(deadline(1_000, 7, 0), Some(7_000));
        assert_eq!(deadline(7_001, 7, 0), Some(127_001));
    }
    #[test]
    fn safe_recovery_requires_an_unchanged_failed_prompt_at_this_limit() {
        let mut meta = SessionMeta { command: vec!["codex".into(), "app-server".into()], ..Default::default() };
        let mut history = log();
        assert_eq!(eligible(&meta, &history, 2).unwrap().text, "Read the changelog");
        assert!(eligible(&meta, &history, 4).is_err());
        meta.draft = "A different task".into();
        assert!(eligible(&meta, &history, 2).is_err());
        meta.draft.clear();
        history[2].event = Event::TurnEnd { stop_reason: "cancelled".into(), tokens: None };
        assert!(eligible(&meta, &history, 2).is_err());
        history = log();
        history.insert(1, Record { at: 1, seq: 1, event: Event::Wrote { path: "notes.md".into(), first: 0, removed: 1, added: 2, hashes: vec![] } });
        assert!(eligible(&meta, &history, 2).is_err());
    }
    #[test]
    fn cancelling_a_retry_retires_its_timer_and_does_not_clear_a_replacement() {
        let queue = Queue::default();
        let (tx, rx) = mpsc::channel();
        queue.change(|jobs| jobs.insert("thread".into(), Job { seq: 2, ticket: "new".into(), due: 12, attempt: 1, timer: Some(tx), automatic: false }));
        queue.clear_if("thread", "old");
        assert_eq!(rx.try_recv(), Err(mpsc::TryRecvError::Empty));
        queue.cancel("thread");
        assert_eq!(rx.try_recv(), Err(mpsc::TryRecvError::Disconnected));
    }
    #[test]
    fn the_file_holds_a_retry_only_while_it_waits() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("limit-retries.json");
        let queue = Queue::default();
        queue.file.set(file.clone()).unwrap();
        let kept = || serde_json::from_slice::<HashMap<String, Job>>(&std::fs::read(&file).unwrap()).unwrap();
        let job = || Job { seq: 2, ticket: "one".into(), due: 12, attempt: 1, timer: None, automatic: true };
        queue.change(|jobs| jobs.insert("thread".into(), job()));
        let saved = &kept()["thread"];
        assert_eq!((saved.seq, saved.ticket.as_str(), saved.due, saved.attempt, saved.automatic), (2, "one", 12, 1, true));
        queue.change(|jobs| jobs.get_mut("thread").unwrap().due = 0);
        assert!(kept().is_empty(), "claimed");
        queue.change(|jobs| jobs.insert("thread".into(), job()));
        queue.cancel("thread");
        assert!(kept().is_empty(), "cancelled");
    }
}
