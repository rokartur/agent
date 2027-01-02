//! Background activity (T3 Code's Settings → Background activity, KeepAwake and RestartContinuation at 3f4e5a2): the
//! profile that says how often the window probes and when it holds off, the switch that keeps the computer awake
//! while agents work, and the sessions a start resumes after a quit, a crash or an update cut their turn off.
//!
//! The one thing this installs is the login item, when the user turns it on (`stay`): `agent service` and
//! `agent service protect` are the CLI's and run only when the user types them. The lock and the battery are read,
//! never set, and only when a probe or the settings page asks for the schedule. A private session is kept in memory
//! only, so a start never lists one, and what a start did is kept in memory as well.

mod activity;
pub mod old_tool_calls;
mod power;
mod resume;
mod state;
pub mod stay;
use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::shell::AppHandle;
use ade_core::store::{self, SessionMeta, Settings, Store};
use serde_json::Value;

pub use activity::{Profile, Values};
pub use power::{Pause, Schedule};
pub use resume::{Report, Skip};
pub use state::{Awake, BackgroundState, Resume};

/// Carries the state after every change, so each window's settings page and footer follow the others'.
pub const EVENT: &str = "background-state";

#[derive(Default)]
pub struct Background {
    /// A start plans its resumes once, however often it is called.
    started: AtomicBool,
    /// What that start did. Kept in memory only: a session's title and id go to no new file.
    report: Mutex<resume::Report>,
    monitor: power::Monitor,
}

impl Background {
    /// True for the first caller only.
    fn begin(&self) -> bool {
        !self.started.swap(true, Ordering::SeqCst)
    }
}

/// How the background probes run now: the profile's intervals, or none while a pause it honors holds. A probe asks
/// before each run. The lock and the battery are read at most once per `power_check_seconds`, outside the store's
/// lock, and not at all while the profile pauses for nothing.
pub fn schedule(app: &AppHandle) -> Schedule {
    let values = activity::effective(&stored(&app.state::<Mutex<Store>>().lock().unwrap()));
    let power = app.state::<Background>().monitor.current(&power::Sources::system(), &values);
    power::schedule(&values, &power)
}

/// The profile as the files hold it; `policy.json` wins over `settings.json`, as for every setting.
fn stored(store: &Store) -> activity::Stored {
    let user = store.layers("").user;
    activity::read(store.policy.settings.get(activity::KEY).filter(|value| !value.is_null()).or_else(|| user.get(activity::KEY)))
}

fn state(store: &Store, report: resume::Report) -> BackgroundState {
    let settings = store.settings(None);
    BackgroundState {
        activity: activity::view(&stored(store), store.locked(&[activity::KEY])),
        awake: Awake { enabled: settings.keep_awake, held: store.awake(), running: u32::try_from(store.working()).unwrap_or(u32::MAX), locked: store.locked(&["keep_awake"]) },
        resume: Resume { enabled: settings.resume_on_start, locked: store.locked(&["resume_on_start"]), limit: resume::LIMIT as u32, report },
        stay: stay::state(store),
    }
}

fn current(app: &AppHandle) -> BackgroundState {
    // One lock at a time: the report's is never held with the store's.
    let report = app.state::<Background>().report.lock().unwrap().clone();
    state(&app.state::<Mutex<Store>>().lock().unwrap(), report)
}

/// The state now, sent to every window.
fn publish(app: &AppHandle) -> BackgroundState {
    let state = current(app);
    let _ = app.emit(EVENT, &state);
    state
}

/// A switch of `settings.json` was changed from a linked computer: the hold on the computer's wake and every window
/// follow, as after a change made here.
pub(crate) fn follow_settings(app: &AppHandle) {
    app.state::<Mutex<Store>>().lock().unwrap().keep_awake();
    publish(app);
}

/// Changes the store, then tells every window the state after the change.
fn apply(app: &AppHandle, change: impl FnOnce(&mut Store) -> Result<(), String>) -> Result<BackgroundState, String> {
    change(&mut app.state::<Mutex<Store>>().lock().unwrap())?;
    Ok(publish(app))
}

/// What the store refused, with what was kept.
fn kept(error: String) -> String {
    format!("{error} The setting is unchanged.")
}

fn save_activity(store: &mut Store, change: impl FnOnce(&activity::Stored) -> activity::Stored) -> Result<(), String> {
    let now = stored(store);
    let next = change(&now);
    if next == now {
        return Ok(());
    }
    store.set_key(None, &[activity::KEY], activity::write(&next)).map_err(kept)
}

/// Flips a switch of `settings.json`. The hold on the computer's wake follows at once: taken when a turn runs and
/// `keep_awake` went on, let go of when it went off.
fn switch(store: &mut Store, change: impl FnOnce(&mut Settings)) -> Result<(), String> {
    store.change_settings(None, change).map_err(kept)?;
    store.keep_awake();
    Ok(())
}

/// The profile, the switches and what this start resumed. Runs no system tool.
#[tauri::command]
pub fn background_state(app: AppHandle) -> BackgroundState {
    current(&app)
}

#[tauri::command]
pub fn background_set_profile(app: AppHandle, profile: Profile) -> Result<BackgroundState, String> {
    apply(&app, |store| save_activity(store, |stored| activity::choose(stored, profile)))
}

/// Saves the user's own values and picks Custom.
#[tauri::command]
pub fn background_set_custom(app: AppHandle, values: Values) -> Result<BackgroundState, String> {
    apply(&app, |store| save_activity(store, |_| activity::customize(values)))
}

/// Back to Balanced, without the user's own values.
#[tauri::command]
pub fn background_reset_activity(app: AppHandle) -> Result<BackgroundState, String> {
    apply(&app, |store| save_activity(store, |_| activity::Stored::default()))
}

#[tauri::command]
pub fn background_set_keep_awake(app: AppHandle, enabled: bool) -> Result<BackgroundState, String> {
    apply(&app, |store| switch(store, |settings| settings.keep_awake = enabled))
}

#[tauri::command]
pub fn background_set_resume(app: AppHandle, enabled: bool) -> Result<BackgroundState, String> {
    apply(&app, |store| switch(store, |settings| settings.resume_on_start = enabled))
}

#[tauri::command]
pub fn background_set_stay(app: AppHandle, enabled: bool) -> Result<BackgroundState, String> {
    apply(&app, |store| switch(store, |settings| settings.run_in_background = enabled))
}

/// Starts Agent at login, without its window, or no longer. The setting is the login item itself.
#[tauri::command]
pub async fn background_set_login(app: AppHandle, enabled: bool) -> Result<BackgroundState, String> {
    crate::shell::task::spawn_blocking(move || stay::set_at_login(enabled)).await.map_err(|error| error.to_string())??;
    Ok(publish(&app))
}

/// Whether the main window only hides when it closes.
pub fn stays(app: &AppHandle) -> bool {
    app.state::<Mutex<Store>>().lock().unwrap().settings(None).run_in_background
}

/// The schedule in effect, for the page's own probes and for the settings page, which shows a pause. This is the one
/// command that may run `pmset` and `ioreg`, so it works off the main thread.
#[tauri::command]
pub async fn background_schedule(app: AppHandle) -> Result<Schedule, String> {
    crate::shell::task::spawn_blocking(move || schedule(&app)).await.map_err(|error| format!("Agent could not read the power state ({error}). Background probes keep their last schedule. Try again."))
}

/// At the window's start: the sessions whose turn the last quit cut off resume, each at most once, and the others
/// stop reading as working. A second call does nothing.
pub fn start(app: &AppHandle) {
    let background = app.state::<Background>();
    if !background.begin() {
        return;
    }
    crate::ipc::hibernate::start(app);
    old_tool_calls::start(app);
    let _ = std::thread::Builder::new().name("ade-login-item".into()).spawn(stay::refresh);
    let (resumed, served, report) = plan(&mut app.state::<Mutex<Store>>().lock().unwrap(), app.state::<crate::automations::Automations>().left_open());
    *background.report.lock().unwrap() = report;
    // A turn of a session server went on while the app was closed. Attached to it, the lists say how it stands, the
    // question it may have open can be answered, and a message left for it goes when it ends.
    for id in served {
        let app = app.clone();
        crate::shell::task::spawn(async move {
            match crate::ipc::join(app.clone(), id.clone(), false).await {
                Ok(true) => {}
                // Its server is gone, and the turn with it.
                Ok(false) => settle_idle(&app, &id),
                Err(error) => eprintln!("ade: a running thread was not attached: {}", ade_core::log::redact(&error)),
            }
        });
    }
    for id in resumed {
        let app = app.clone();
        crate::shell::task::spawn(async move {
            // A turn that started is the session's own from here on. Only a prompt that never went is this start's.
            if let Err(error) = crate::ipc::send_prompt(app.clone(), id.clone(), resume::PROMPT.to_string(), Vec::new()).await {
                eprintln!("ade: a thread was not resumed: {}", ade_core::log::redact(&error));
                failed(&app, &id);
            }
        });
    }
}

/// The sessions to resume, those whose turn a session server on this computer has, and what became of every session
/// whose index record says a turn ran. One that does not resume stops reading as working, since nothing runs after a
/// start; a session server's session is the server's. `ended`: the sessions whose automation run ended with the last
/// launch. Prompted here, such a session would work on for a run that says it failed.
fn plan(store: &mut Store, ended: &HashSet<String>) -> (Vec<String>, Vec<String>, resume::Report) {
    let (mut resumed, mut running, mut report) = (Vec::new(), Vec::new(), resume::Report::default());
    // A private session is kept in memory only, so a start finds none; the filter says so to whoever reads this.
    // The bots' engine carries its jobs on itself; prompted here too, a session would do its work twice.
    let bots = crate::bots::sessions_at_work(&store.root);
    for meta in store.sessions().into_iter().filter(|meta| meta.working && !meta.private && !bots.contains(&meta.id)) {
        let command = crate::ipc::launch_of(store, &meta).0;
        let served = ade_core::agents::attaches(&command);
        let records = if served { Vec::new() } else { records(store, &meta.id) };
        let candidate = resume::Candidate {
            enabled: store.settings(Some(meta.project())).resume_on_start,
            archived: meta.archived,
            stopped: crate::ipc::was_stopped(&meta) || ended.contains(&meta.id),
            served,
            agent_session: !meta.agent_session.is_empty(),
            records: &records,
        };
        match resume::decide(&candidate) {
            Ok(()) => {
                report.resumed.push(resume::Entry { session: meta.id.clone(), title: meta.title.clone() });
                resumed.push(meta.id);
            }
            Err(resume::Skip::Served) if ade_core::agents::attach::host(&command).is_none() => running.push(meta.id),
            Err(resume::Skip::Served) => {}
            Err(reason) => {
                report.skipped.push(resume::Skipped { session: meta.id.clone(), title: meta.title.clone(), reason });
                settle(store, meta);
            }
        }
    }
    (resumed, running, report)
}

/// The session's log as JSON. A log that cannot be read gives no records, so its session reads as finished.
fn records(store: &Store, id: &str) -> Vec<Value> {
    let records = store::try_read_records(&store.session_log(id)).unwrap_or_default();
    match serde_json::to_value(records) {
        Ok(Value::Array(records)) => records,
        _ => Vec::new(),
    }
}

/// The session's index record no longer says a turn runs.
fn settle(store: &mut Store, meta: SessionMeta) {
    if let Err(error) = store.save_session(SessionMeta { working: false, ..meta }) {
        eprintln!("ade: {}", ade_core::log::redact(&error));
    }
}

/// A resume whose prompt never went: the report says so, and the session stops reading as working unless a turn of
/// the user's own runs in it by now.
fn failed(app: &AppHandle, id: &str) {
    {
        let background = app.state::<Background>();
        let mut report = background.report.lock().unwrap();
        let Some(at) = report.resumed.iter().position(|entry| entry.session == id) else { return };
        let entry = report.resumed.remove(at);
        report.skipped.push(resume::Skipped { session: entry.session, title: entry.title, reason: resume::Skip::Failed });
    }
    settle_idle(app, id);
    publish(app);
}

/// The session stops reading as working unless a turn runs in it by now.
fn settle_idle(app: &AppHandle, id: &str) {
    let store = app.state::<Mutex<Store>>();
    let mut store = store.lock().unwrap();
    if !store.running().contains(id)
        && let Some(meta) = store.session(id).filter(|meta| meta.working)
    {
        settle(&mut store, meta);
    }
}

#[cfg(test)]
mod tests {
    use ade_core::event::{Event, Record};

    use super::*;

    #[test]
    fn a_session_of_a_run_the_last_launch_left_open_is_not_resumed() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("app")).unwrap();
        for id in ["mine", "task"] {
            store.save_session(SessionMeta { id: id.into(), command: vec!["claude".into()], agent_session: "a1".into(), working: true, ..SessionMeta::default() }).unwrap();
            store.open_session(id).unwrap().0.append(&[Record { seq: 0, at: 0, event: Event::TurnStart }]).unwrap();
        }
        let (resumed, _, report) = plan(&mut store, &HashSet::from(["task".to_string()]));
        assert_eq!(resumed, ["mine"]);
        assert_eq!((report.skipped[0].session.as_str(), report.skipped[0].reason), ("task", Skip::Finished));
        assert!(!store.session("task").unwrap().working, "nothing runs in it");
    }
}
