//! Scheduled tasks, webhook tasks and workflow runs of the window. What a task is, when it is due and what a run
//! became are the engine's (`automations/engine.rs`), kept in files under `<app data root>/automations` and nowhere
//! else. A run is a turn of an ordinary session, started through `automations/session_host.rs`, so the session's own
//! settings, permission mode and policy govern it.
//!
//! Nothing here reaches outside the app: no task is in launchd, cron or any other scheduler, so tasks run only
//! while Agent runs, with its window or without (`background::stay`), and a time that passed while it did not is caught
//! up or skipped when it starts. The webhook listener is off until the user turns it on, and then listens on 127.0.0.1
//! only (ADR 0002).

mod workflow_cli;
pub(crate) use workflow_cli::{TOOL as WORKFLOW_TOOL, call as workflow_call, tool as workflow_tool, workflow_request};
pub(crate) mod crypto;
mod durable;
pub(crate) mod engine;
mod listener;
pub mod model;
mod schedule;
mod session_host;
mod store;
mod webhook;
mod workflows;

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;

use crate::shell::AppHandle;
use ade_core::event::Event;
use ade_core::store::now_ms;

use engine::{Engine, Host, SessionEvent, ThreadNews};
use listener::Listener;
use model::{Definition, DefinitionText, Delivery, ListenerView, Run, SettingsPatch, TaskDraft, ThreadEvent, Upcoming, View, WebhookAddress};

/// Sent to every window when a task, a run or a setting changed; its payload is the engine's revision.
pub const EVENT: &str = "automations";
/// The longest the timer sleeps, so a clock that was set or a computer that slept is noticed.
const HEARTBEAT: Duration = Duration::from_secs(30);

#[derive(Default)]
struct Listening {
    listener: Option<Listener>,
    error: Option<String>,
}

struct Inner {
    engine: Engine,
    host: OnceLock<Arc<dyn Host>>,
    listening: Mutex<Listening>,
    /// Set when something changed that the timer should look at before its next time.
    poked: Mutex<bool>,
    wake: Condvar,
}

/// The app's managed state for this module.
pub struct Automations {
    inner: Arc<Inner>,
}

impl Inner {
    fn host(&self) -> Result<&dyn Host, String> {
        self.host.get().map(|host| &**host).ok_or_else(|| "Automations have not started yet.".to_string())
    }

    fn poke(&self) {
        *self.poked.lock().unwrap() = true;
        self.wake.notify_all();
    }

    /// Starts or stops the listener to match the setting.
    fn listen(self: &Arc<Inner>) {
        let settings = self.engine.settings();
        let mut listening = self.listening.lock().unwrap();
        if !settings.webhooks {
            *listening = Listening::default();
            return;
        }
        if listening.listener.is_some() {
            return;
        }
        // The listener holds no strong reference, so it never keeps the state alive after the app let go of it.
        let inner = Arc::downgrade(self);
        let handler: listener::Handler = Arc::new(move |token, request| match inner.upgrade() {
            Some(inner) => {
                let response = inner.engine.deliver(token, &request, now_ms());
                inner.poke();
                response
            }
            None => engine::Response { status: 503, body: String::new(), retry_after: None },
        });
        match Listener::start(settings.port, handler) {
            Ok(listener) => {
                let saved = if settings.port == listener.port() { Ok(()) } else { self.engine.set_port(listener.port()) };
                *listening = Listening { listener: Some(listener), error: saved.err() };
            }
            Err(error) => *listening = Listening { listener: None, error: Some(error) },
        }
    }

    fn listener_view(&self) -> ListenerView {
        let listening = self.listening.lock().unwrap();
        ListenerView { running: listening.listener.is_some(), origin: listening.listener.as_ref().map(Listener::origin), error: listening.error.clone() }
    }
}

impl Automations {
    /// Reads the files under `root`. Nothing runs and nothing listens until `start`.
    pub fn open(root: &Path, policy: &ade_core::policy::Policy) -> Automations {
        Automations {
            inner: Arc::new(Inner {
                engine: Engine::open(root, (policy.webhook_tasks == Some(false)).then(|| format!("{} turned webhook tasks off.", policy.owner()))),
                host: OnceLock::new(),
                listening: Mutex::default(),
                poked: Mutex::new(false),
                wake: Condvar::new(),
            }),
        }
    }

    /// The sessions of the runs the last launch of the app left open. `start` closes those runs.
    pub(crate) fn left_open(&self) -> &HashSet<String> {
        self.inner.engine.left_open()
    }

    /// Whether the run was handed to a session and has not ended.
    pub(crate) fn run_open(&self, run: &str) -> bool {
        self.inner.engine.run_open(run)
    }

    /// What a session did for a run, from the session layer.
    pub(crate) fn report(&self, app: &AppHandle, event: SessionEvent) {
        let Ok(host) = self.inner.host() else { return };
        if let Err(error) = self.inner.engine.session_event(host, event, now_ms()) {
            eprintln!("ade: automations: {}", ade_core::log::redact(&error));
        }
        self.changed(app);
    }

    /// The run `run` ended, maybe before its start was written: a bot's job, or a prompt that was refused. The id of a
    /// job that is no run changes nothing.
    pub(crate) fn job_ended(&self, app: &AppHandle, run: &str, replied: bool, error: Option<String>) {
        let ended = SessionEvent::TurnEnded { run: run.into(), replied, reply: None, error };
        if self.inner.engine.takes_end(run, &ended) {
            self.report(app, ended);
        }
    }

    /// Whether the run is over, or gone with its task.
    pub(crate) fn run_ended(&self, run: &str) -> bool {
        self.inner.engine.run_ended(run)
    }

    /// The task as it is now.
    pub(crate) fn task(&self, id: &str) -> Option<model::Task> {
        self.inner.engine.task(id)
    }

    /// The task of `bot` that was made from `source`.
    pub(crate) fn task_from(&self, source: &str, bot: &str) -> Option<model::Task> {
        self.inner.engine.task_from(source, bot)
    }

    pub(crate) fn tasks_of(&self, import: &str, bot: &str) -> Vec<model::Task> {
        self.inner.engine.tasks_of(import, bot)
    }

    /// Where the task's webhook listens; empty for a task without one.
    pub(crate) fn address(&self, task: &str) -> String {
        self.inner.engine.webhook_address(task, None).map(|address| address.path).unwrap_or_default()
    }

    /// Makes or changes a task for a bot's routine.
    pub(crate) fn save(&self, app: &AppHandle, draft: TaskDraft) -> Result<model::Task, String> {
        let saved = self.inner.engine.save_task(draft, now_ms());
        self.changed(app);
        saved
    }

    pub(crate) fn delete(&self, app: &AppHandle, task: &str) -> Result<(), String> {
        self.delete_for(app, task, "")
    }

    /// The tasks with what Settings shows beside them.
    pub(crate) fn view(&self) -> Result<View, String> {
        view(&self.inner)
    }

    /// Pauses or resumes a task for an agent.
    pub(crate) fn enable(&self, app: &AppHandle, task: &str, enabled: bool) -> Result<(), String> {
        let set = self.inner.engine.set_enabled(task, enabled, now_ms());
        self.changed(app);
        set
    }

    /// Starts a run of a task for an agent.
    pub(crate) fn run_now(&self, app: &AppHandle, task: &str) -> Result<Run, String> {
        let run = self.inner.engine.run_now(task, now_ms());
        self.changed(app);
        run
    }

    /// Deletes a task for an agent, whose session `asker` may be one of its runs.
    pub(crate) fn delete_for(&self, app: &AppHandle, task: &str, asker: &str) -> Result<(), String> {
        let deleted = self.inner.engine.delete_task(self.inner.host()?, task, asker, now_ms());
        self.changed(app);
        deleted
    }

    /// The runs of a task, newest first.
    pub(crate) fn runs(&self, task: &str) -> Vec<Run> {
        self.inner.engine.runs(Some(task), false)
    }

    /// The whole address of a webhook task, while the listener runs.
    pub(crate) fn webhook_url(&self, task: &str) -> Option<String> {
        self.inner.engine.webhook_address(task, self.inner.listener_view().origin.as_deref()).ok()?.url
    }

    /// After a change: the timer looks again and the windows read again.
    fn changed(&self, app: &AppHandle) {
        self.inner.poke();
        let _ = app.emit(EVENT, self.inner.engine.revision());
    }
}

/// What a routine may wait for that `event` of a thread means. A turn the user stopped is no news.
pub(crate) fn thread_event(event: &Event) -> Option<ThreadEvent> {
    match event {
        Event::TurnEnd { stop_reason, .. } if stop_reason == "end_turn" => Some(ThreadEvent::Finished),
        Event::TurnEnd { stop_reason, .. } if stop_reason == "error" => Some(ThreadEvent::Failed),
        Event::Question { .. } | Event::Permission { .. } => Some(ThreadEvent::NeedsYou),
        _ => None,
    }
}

/// Starts the bots' routines that wait for what session `id` got to. The caller does not hold the store's lock.
pub(crate) fn thread_news(app: &AppHandle, id: &str, on: ThreadEvent) {
    let Some(automations) = app.try_state::<Automations>().filter(|state| state.inner.engine.awaits_threads()) else { return };
    let (root, meta) = {
        let store = app.state::<Mutex<ade_core::store::Store>>();
        let store = store.lock().unwrap();
        (store.root.clone(), store.session(id))
    };
    // A thread that another one started reports to that one.
    let Some(meta) = meta.filter(|meta| !meta.archived && !meta.private && meta.parent.is_empty() && meta.remote_host().is_none()) else { return };
    let told = ade_core::bots::load(&root).map_err(|error| error.to_string()).and_then(|bots| {
        let request = bots.request_of(id);
        if request.is_some_and(|job| job.look) {
            return Ok(());
        }
        let request = request.map(|job| job.id.clone()).unwrap_or_default();
        let news = ThreadNews { session: id.into(), title: ade_core::sidebar::title(&meta), project: meta.project().into(), bot: meta.bot, request, on };
        automations.inner.engine.thread_news(&news, now_ms())
    });
    match told {
        Ok(()) => automations.changed(app),
        Err(error) => eprintln!("ade: routines of a thread: {error}"),
    }
}

/// Writes the built-in skill to `<app data root>/skills`, which the agent reads after the user's own skills.
fn install_skill(root: &Path) -> std::io::Result<()> {
    const TEXT: &str = include_str!("../skills/durable-workflows/SKILL.md");
    let file = root.join("skills/durable-workflows/SKILL.md");
    if std::fs::read_to_string(&file).is_ok_and(|saved| saved == TEXT) {
        return Ok(());
    }
    std::fs::create_dir_all(file.parent().expect("a file in a folder"))?;
    std::fs::write(file, TEXT)
}

/// Starts the timer, and the listener when the user has turned webhooks on. Called once, from the app's setup.
pub fn start(app: &AppHandle) -> Result<(), String> {
    let inner = app.state::<Automations>().inner.clone();
    let host: Arc<dyn Host> = Arc::new(session_host::SessionHost::new(app.clone()));
    if inner.host.set(host).is_err() {
        return Err("Automations were started twice.".into());
    }
    inner.listen();
    let root = app.state::<Mutex<ade_core::store::Store>>().lock().unwrap().root.clone();
    if let Err(error) = install_skill(&root) {
        eprintln!("ade: the workflow skill was not written: {error}");
    }
    let tracker = Arc::downgrade(&inner);
    std::thread::Builder::new()
        .name("ade-workflow-trackers".into())
        .spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs(3));
                let Some(inner) = tracker.upgrade() else { break };
                if let Ok(host) = inner.host() {
                    match inner.engine.poll_trackers(host, now_ms()) {
                        Ok(true) => inner.poke(),
                        Ok(false) => {}
                        Err(error) => eprintln!("ade: tracker trigger: {}", ade_core::log::redact(&error)),
                    }
                }
            }
        })
        .map_err(|error| format!("The workflow tracker timer did not start: {error}"))?;
    let app = app.clone();
    std::thread::Builder::new()
        .name("ade-automations".into())
        .spawn(move || {
            let mut shown = 0;
            loop {
                let now = now_ms();
                if let Ok(host) = inner.host()
                    && let Err(error) = inner.engine.tick(host, now)
                {
                    eprintln!("ade: automations: {}", ade_core::log::redact(&error));
                }
                let revision = inner.engine.revision();
                if revision != shown {
                    shown = revision;
                    let _ = app.emit(EVENT, revision);
                }
                let sleep = inner.engine.next_wake(now).map_or(HEARTBEAT, |at| Duration::from_millis(at.saturating_sub(now_ms())).min(HEARTBEAT));
                let poked = inner.poked.lock().unwrap();
                let (mut poked, _) = inner.wake.wait_timeout_while(poked, sleep, |poked| !*poked).unwrap();
                *poked = false;
            }
        })
        .map(drop)
        .map_err(|error| format!("The automations timer did not start: {error}"))
}

/// Runs `work` off the window's thread: it reads and writes files, and may wait for a session.
async fn work<T: Send + 'static>(app: AppHandle, work: impl FnOnce(&Automations, &AppHandle) -> Result<T, String> + Send + 'static) -> Result<T, String> {
    crate::shell::task::spawn_blocking(move || {
        let automations = app.state::<Automations>();
        work(&automations, &app)
    })
    .await
    .map_err(|error| error.to_string())?
}

/// As `work`, for what changes a task, a run or a setting.
async fn change<T: Send + 'static>(app: AppHandle, change: impl FnOnce(&Inner) -> Result<T, String> + Send + 'static) -> Result<T, String> {
    work(app, move |automations, app| {
        let result = change(&automations.inner);
        automations.changed(app);
        result
    })
    .await
}

fn view(inner: &Inner) -> Result<View, String> {
    inner.engine.view(inner.listener_view(), now_ms())
}

#[tauri::command]
pub async fn automations_view(app: AppHandle) -> Result<View, String> {
    work(app, |automations, _| view(&automations.inner)).await
}

/// The runs ahead of now until `until`, in epoch milliseconds.
#[tauri::command]
pub async fn automations_upcoming(app: AppHandle, until: u64) -> Result<Vec<Upcoming>, String> {
    work(app, move |automations, _| Ok(automations.inner.engine.upcoming(until))).await
}

/// Makes a task, or changes the one `draft.id` names. A webhook task gets its address here.
#[tauri::command]
pub async fn automation_task_save(app: AppHandle, mut draft: TaskDraft) -> Result<View, String> {
    // The form holds the switch as it was when it opened.
    if draft.id.is_some() {
        draft.enabled = None;
    }
    change(app, move |inner| inner.engine.save_task(draft, now_ms()).and_then(|_| view(inner))).await
}

#[tauri::command]
pub async fn automation_task_enable(app: AppHandle, task: String, enabled: bool) -> Result<View, String> {
    change(app, move |inner| inner.engine.set_enabled(&task, enabled, now_ms()).and_then(|()| view(inner))).await
}

/// Moves the task's next run to `at`, in epoch milliseconds, once.
#[tauri::command]
pub async fn automation_task_postpone(app: AppHandle, task: String, at: u64) -> Result<View, String> {
    change(app, move |inner| inner.engine.postpone(&task, at, now_ms()).and_then(|()| view(inner))).await
}

/// Leaves out the task's next run.
#[tauri::command]
pub async fn automation_task_skip(app: AppHandle, task: String) -> Result<View, String> {
    change(app, move |inner| inner.engine.skip_next(&task, now_ms()).and_then(|()| view(inner))).await
}

/// Removes the task, its webhook address and its deliveries, and stops its runs. Their sessions stay.
#[tauri::command]
pub async fn automation_task_delete(app: AppHandle, task: String) -> Result<View, String> {
    change(app, move |inner| inner.engine.delete_task(inner.host()?, &task, "", now_ms()).and_then(|()| view(inner))).await
}

#[tauri::command]
pub async fn automation_task_run(app: AppHandle, task: String) -> Result<Run, String> {
    change(app, move |inner| inner.engine.run_now(&task, now_ms())).await
}

/// The runs, newest first: of one task, or of workflows only.
#[tauri::command]
pub async fn automation_runs(app: AppHandle, task: Option<String>, workflows: bool) -> Result<Vec<Run>, String> {
    work(app, move |automations, _| Ok(automations.inner.engine.runs(task.as_deref(), workflows))).await
}

/// The task's address. Whoever has it can start the task, so the page asks only when the user wants to see it.
#[tauri::command]
pub async fn automation_webhook_address(app: AppHandle, task: String) -> Result<WebhookAddress, String> {
    work(app, move |automations, _| automations.inner.engine.webhook_address(&task, automations.inner.listener_view().origin.as_deref())).await
}

#[tauri::command]
pub async fn automation_webhook_rotate(app: AppHandle, task: String) -> Result<WebhookAddress, String> {
    change(app, move |inner| {
        inner.engine.rotate(&task)?;
        inner.engine.webhook_address(&task, inner.listener_view().origin.as_deref())
    })
    .await
}

#[tauri::command]
pub async fn automation_deliveries(app: AppHandle, task: String) -> Result<Vec<Delivery>, String> {
    work(app, move |automations, _| automations.inner.engine.deliveries(&task)).await
}

/// Changes the settings that are given. Turning webhooks on starts the loopback listener; off stops it.
#[tauri::command]
pub async fn automation_settings(app: AppHandle, patch: SettingsPatch) -> Result<View, String> {
    work(app, move |automations, app| {
        let inner = &automations.inner;
        let saved = inner.engine.set_settings(patch);
        inner.listen();
        automations.changed(app);
        saved.and_then(|_| view(inner))
    })
    .await
}

/// Only an explicit local request inspects T3 Code's scripts. The source path is never supplied by a caller.
#[tauri::command]
pub async fn workflow_import(app: AppHandle, file: Option<String>, expected: Option<String>) -> Result<serde_json::Value, String> {
    work(app, move |automations, app| {
        let home = std::env::home_dir().ok_or("Cannot find the home directory.")?;
        let source = workflows::t3_directory(&home)?;
        let Some(file) = file else { return workflows::t3_names(&source).map(|files| serde_json::json!(files)) };
        if !file.ends_with(".ts") {
            return Err("Only TypeScript workflows can be imported.".into());
        }
        let script = workflows::read(&source, &file)?;
        let Some(hash) = expected else { return serde_json::to_value(script).map_err(|error| error.to_string()) };
        if script.definition.hash != hash {
            return Err("The source changed. Preview the latest version before importing.".into());
        }
        let target = automations.inner.engine.workflows_dir();
        if view(&automations.inner)?.tasks.iter().any(|entry| entry.task.workflow.as_deref() == Some(&file)) {
            return Err("An existing task already refers to this script. Choose another script.".into());
        }
        let (definition, _) = workflows::save_checked(&target, &file, &script.text, None, false)?;
        automations.changed(app);
        serde_json::to_value(definition).map_err(|error| error.to_string())
    })
    .await
}

#[tauri::command]
pub async fn workflow_definitions(app: AppHandle) -> Result<Vec<Definition>, String> {
    work(app, |automations, _| workflows::list(&automations.inner.engine.workflows_dir())).await
}

#[tauri::command]
pub async fn workflow_definition(app: AppHandle, file: String) -> Result<DefinitionText, String> {
    work(app, move |automations, _| workflows::read(&automations.inner.engine.workflows_dir(), &file)).await
}

/// Writes the script. `expected` is the hash of the text the page read, or None for a new file: a file that changed
/// since, or one that already exists, is not overwritten.
#[tauri::command]
pub async fn workflow_definition_save(app: AppHandle, file: String, text: String, expected: Option<String>, enable_triggers: Option<bool>) -> Result<Definition, String> {
    change(app, move |inner| {
        let enable = enable_triggers.unwrap_or(false);
        if enable && !inner.engine.settings().workflows {
            return Err("Turn on Workflows in Labs before enabling triggers.".into());
        }
        let (definition, triggers) = workflows::save_checked(&inner.engine.workflows_dir(), &file, &text, expected.as_deref(), enable)?;
        inner.engine.replace_triggers(&file, &definition.hash, triggers, now_ms()).map_err(|e| format!("The script was saved but the triggers could not be updated: {e}"))?;
        Ok(definition)
    })
    .await
}

#[tauri::command]
pub async fn workflow_definition_delete(app: AppHandle, file: String) -> Result<(), String> {
    change(app, move |inner| {
        workflows::delete(&inner.engine.workflows_dir(), &file)?;
        inner.engine.replace_triggers(&file, "", vec![], now_ms())
    })
    .await
}

/// Starts a saved workflow in a new session of `project`. A `key` that a run already has returns that run.
#[tauri::command]
pub async fn workflow_start(app: AppHandle, file: String, input: String, key: Option<String>, project: String, command: Vec<String>) -> Result<Run, String> {
    change(app, move |inner| inner.engine.start_workflow(&file, &input, key, &project, command, now_ms())).await
}

/// Answers the question a run waits on with one of its choices; no choice withdraws the question.
#[tauri::command]
pub async fn workflow_run_answer(app: AppHandle, run: String, choice: Option<String>, reason: Option<String>) -> Result<(), String> {
    change(app, move |inner| inner.engine.answer(inner.host()?, &run, choice.as_deref(), reason.as_deref(), now_ms())).await
}

#[tauri::command]
pub async fn workflow_run_resume(app: AppHandle, run: String) -> Result<(), String> {
    change(app, move |inner| inner.engine.resume(&run)).await
}

#[tauri::command]
pub async fn workflow_run_cancel(app: AppHandle, run: String, reason: Option<String>) -> Result<(), String> {
    change(app, move |inner| inner.engine.cancel(inner.host()?, &run, reason.as_deref(), now_ms())).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_skill_is_listed_and_can_be_turned_off() {
        use crate::tool_settings::skills::{Rules, load};
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join(".agents/app");
        std::fs::create_dir_all(root.join("skills/durable-workflows")).unwrap();
        std::fs::write(root.join("skills/durable-workflows/SKILL.md"), "an older version").unwrap();
        super::install_skill(&root).unwrap();
        let rules = |settings| Rules::of(&settings);
        let on = rules(serde_json::json!({}));
        let skills = load(home.path(), None, false, &on);
        assert_eq!(skills.iter().map(|skill| skill.name.as_str()).collect::<Vec<_>>(), ["durable-workflows"]);
        assert!(on.enabled(&skills[0]) && skills[0].model_invocable);
        assert!(!rules(serde_json::json!({"disabled_skills": ["durable-workflows"]})).enabled(&skills[0]));
    }

    #[test]
    fn a_threads_end_starts_a_waiting_routine_unless_another_thread_or_the_bot_began_it() {
        use ade_core::bots::{Bot, change};
        use ade_core::store::{SessionMeta, Store};
        let root = tempfile::tempdir().unwrap();
        let mut store = Store::open(root.path()).unwrap();
        for (id, parent, bot, private) in [("own", "", "", false), ("child", "own", "", false), ("bots", "", "a", false), ("private", "", "", true)] {
            store.save_session(SessionMeta { id: id.into(), parent: parent.into(), bot: bot.into(), private, ..Default::default() }).unwrap();
        }
        change(root.path(), |bots| bots.save(Bot { id: "a".into(), name: "Ada".into(), ..Default::default() }, 1)).unwrap();
        let (app, _requests) = crate::shell::app();
        app.manage(Mutex::new(store));
        app.manage(Automations::open(root.path(), &Default::default()));
        let draft = serde_json::json!({ "title": "Review", "prompt": "Review it", "trigger": { "type": "thread", "project": "", "on": "finished" }, "bot": "a" });
        app.state::<Automations>().save(&app, serde_json::from_value(draft).unwrap()).unwrap();
        for id in ["own", "child", "bots", "private", "gone"] {
            thread_news(&app, id, ThreadEvent::Finished);
        }
        let about: Vec<_> = app.state::<Automations>().inner.engine.runs(None, false).into_iter().map(|run| run.about).collect();
        assert_eq!(about, ["own"]);
    }

    const BINDINGS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../web/src/automations-bindings.ts");

    /// The web's types for this module follow the Rust ones: `UPDATE_BINDINGS=1 cargo test -p ade-host` rewrites them.
    #[test]
    fn automation_bindings_match_the_rust_types() {
        let types = specta_util::Remapper::new().dangerous_bigints_as_number().remap_types(
            specta::Types::default()
                .register::<View>()
                .register::<TaskDraft>()
                .register::<Run>()
                .register::<Upcoming>()
                .register::<Delivery>()
                .register::<SettingsPatch>()
                .register::<WebhookAddress>()
                .register::<DefinitionText>(),
        );
        let header = "// `UPDATE_BINDINGS=1 cargo test -p ade-host` regenerates this file from the Rust types of `ade/host/src/automations/model.rs`.";
        let bindings = specta_typescript::Typescript::default().header(header).export(&types, specta_serde::PhasesFormat).unwrap();
        if std::env::var_os("UPDATE_BINDINGS").is_some() {
            std::fs::write(BINDINGS, &bindings).unwrap();
        }
        // The web's formatter rewrites the file: layout and separators are not compared.
        let plain = |text: &str| text.chars().filter(|c| !c.is_whitespace() && !matches!(c, ',' | ';' | '|' | '*' | '/')).collect::<String>();
        assert!(
            plain(&std::fs::read_to_string(BINDINGS).unwrap_or_default()) == plain(&bindings),
            "ade/web/src/automations-bindings.ts is stale: run UPDATE_BINDINGS=1 cargo test -p ade-host, then oxfmt on it"
        );
    }
}
