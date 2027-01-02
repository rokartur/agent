//! Scheduled tasks for an agent or an outside app (`api::OUTSIDE`): the tasks Settings lists, changed through the
//! functions its window uses. `api::outside_params` writes who asks, so a task never runs above the level of the agent
//! that made it, and an agent changes or starts only a task that stays within its own level.

use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use ade_core::event::{Event, Record};
use ade_core::policy::tighter;
use ade_core::store::{SessionMeta, Store};
use serde::Deserialize;
use serde_json::{Value, json};

use super::backend::{App, Backend, Failure, is_private, known_agents, known_command, known_folder};
use crate::automations::Automations;
use crate::automations::model::{Run, SendMode, TaskDraft, TaskView, ThreadMode, Trigger, View};
use crate::linked_hosts::access::is_command;

/// How long a started run may take to say which session it runs in.
const START_WAIT: Duration = Duration::from_secs(10);
const TITLE_CHARS: usize = 80;
const MISSING: &str = "That scheduled task is not on this computer. agent_list_scheduled_tasks names the ones that are.";
const ABOVE: &str = "That task runs above the permissions this agent has. The user can change it in Settings → Scheduled tasks.";

/// Who asks, as `api::outside_params` writes it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Asker {
    /// The session of an agent of this computer; empty for an outside app or the command line.
    thread: String,
    /// The loosest mode it may have work run in; empty for no limit.
    max_mode: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Listed {
    asker: Asker,
    /// Only the tasks of this project. Without it those of the asker's own project, or all when it has none.
    project: Option<String>,
    task: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Of {
    asker: Asker,
    task: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Save {
    asker: Asker,
    /// None makes a task.
    task: Option<String>,
    /// The name of the request that makes a task: the same one again finds the task it made.
    key: Option<String>,
    title: Option<String>,
    prompt: Option<String>,
    trigger: Option<Trigger>,
    time_zone: Option<String>,
    /// A file of `request_secret` with the webhook signature's secret.
    secret_file: Option<String>,
    /// Empty for tasks outside every project.
    project: Option<String>,
    /// Runs go to the asker's own thread.
    bind: Option<bool>,
    fresh: Option<bool>,
    send_mode: Option<SendMode>,
    enabled: Option<bool>,
}

/// The session that asks, as a task needs it.
struct Own {
    id: String,
    project: String,
    command: Vec<String>,
    starting: crate::ipc::Starting,
}

/// Whether work limited to each of `limits` stays within `ceiling`. An empty limit is none, which only an asker
/// without a ceiling may touch.
fn within(ceiling: &str, limits: &[String]) -> bool {
    ceiling.is_empty() || limits.iter().all(|limit| !limit.is_empty() && ade_core::event::mode_within(limit, ceiling))
}

/// Whether an agent is told of `task`: a bot's routines are the bot's, a script's triggers are changed with the
/// script, and a private session is not there.
fn listed(view: &TaskView, private: impl Fn(&str) -> bool) -> bool {
    view.task.bot.is_empty() && !matches!(view.task.trigger, Trigger::Opened { .. }) && !view.task.id.starts_with("wf-") && !view.task.thread.as_deref().is_some_and(private)
}

/// The thread and the mode of a task after an edit. None of both fields keeps what it had.
fn placed(had: (Option<String>, ThreadMode), bind: Option<bool>, fresh: Option<bool>, own: Option<String>) -> Result<(Option<String>, ThreadMode), String> {
    let (thread, mode) = had;
    if bind == Some(false) && fresh == Some(true) && thread.is_some() {
        return Err("To move this task to a new thread with fresh sessions, first unbind it with bindToCurrentThread: false, then set freshSession: true in a second call.".into());
    }
    let thread = match bind {
        None => thread,
        Some(true) => own,
        Some(false) => None,
    };
    let mode = if bind.is_none() && fresh.is_none() {
        mode
    } else if fresh.unwrap_or(bind != Some(false) && mode == ThreadMode::FreshSession) {
        ThreadMode::FreshSession
    } else if thread.is_none() && (bind == Some(false) || mode == ThreadMode::NewThread) {
        ThreadMode::NewThread
    } else {
        ThreadMode::Continue
    };
    Ok((thread, mode))
}

/// The managed policy keeps webhook tasks off here as in the window; a paused one may still be edited.
fn webhooks_allowed(denial: Option<String>, trigger: &Trigger, enabled: bool) -> Result<(), Failure> {
    match denial {
        Some(denial) if enabled && trigger.is_webhook() => Err(Failure::Forbidden(denial)),
        _ => Ok(()),
    }
}

/// Refuses to bind a task to the asker's thread when there is none, or when it belongs to another project.
fn bindable(bind: bool, own: Option<&Own>, project: &str) -> Result<(), Failure> {
    match own {
        None if bind => Err(Failure::Params("bindToCurrentThread needs an agent running inside a thread.".into())),
        Some(own) if bind && own.project != project => Err(Failure::Params("bindToCurrentThread binds to this thread, which belongs to a different project.".into())),
        _ => Ok(()),
    }
}

fn current(records: &[Record]) -> crate::ipc::Starting {
    let of = |category: &str| {
        let chosen = |record: &Record| match &record.event {
            Event::Config { options } => options.iter().find(|option| option.category == category && !option.via_mode).map(|option| option.current.clone()),
            _ => None,
        };
        records.iter().rev().find_map(chosen).unwrap_or_default()
    };
    crate::ipc::Starting { model: of("model"), effort: of("thought_level") }
}

fn project_of(store: &Store, meta: &SessionMeta) -> String {
    if Path::new(meta.project()) == ade_core::workspace::scratch_root(&store.root) { String::new() } else { meta.project().to_string() }
}

impl App {
    fn automations(&self) -> crate::shell::State<'_, Automations> {
        self.app.state::<Automations>()
    }

    fn own(&self, asker: &Asker) -> Option<Own> {
        let store = self.app.state::<Mutex<Store>>();
        let store = store.lock().unwrap();
        let meta = store.session(&asker.thread).filter(|meta| !is_private(&store, &meta.id))?;
        let command = crate::ipc::command_of(&meta);
        // A command line that is no installed agent's could start anything: such a thread's tasks take the default agent.
        let known = known_command(&known_agents(), &command).is_ok();
        let starting = if known { self.app.state::<crate::ipc::Sessions>().records(&store, &meta).map(|records| current(&records)).unwrap_or_default() } else { Default::default() };
        Some(Own { project: project_of(&store, &meta), command: if known { command } else { Vec::new() }, starting, id: meta.id })
    }

    fn shown(&self) -> Result<View, Failure> {
        let mut view = self.automations().view().map_err(Failure::Refused)?;
        let store = self.app.state::<Mutex<Store>>();
        let store = store.lock().unwrap();
        view.tasks.retain(|task| listed(task, |thread| is_private(&store, thread)));
        Ok(view)
    }

    fn one(&self, id: &str) -> Result<TaskView, Failure> {
        self.shown()?.tasks.into_iter().find(|view| view.task.id == id).ok_or_else(|| Failure::Missing(MISSING.into()))
    }

    /// Refuses a task whose runs could do more than the asker may: one the user made has no limit of its own.
    fn reaches(&self, asker: &Asker, view: &TaskView) -> Result<(), Failure> {
        if asker.max_mode.is_empty() {
            return Ok(());
        }
        let mut limits = vec![tighter(&view.task.max_mode, &self.modes("").0)];
        if let Some(thread) = view.task.thread.as_deref().filter(|thread| *thread != asker.thread) {
            let (limit, mode) = self.modes(thread);
            limits.push(if within(&asker.max_mode, std::slice::from_ref(&limit)) { limit } else { mode.map(|mode| mode.current).unwrap_or_default() });
        }
        if within(&asker.max_mode, &limits) { Ok(()) } else { Err(Failure::Forbidden(ABOVE.into())) }
    }

    pub(super) fn tasks(&self, asked: Listed) -> Result<Value, Failure> {
        let own = self.own(&asked.asker);
        let project = match (asked.project, &own) {
            (None, Some(own)) if asked.task.is_none() => Some(own.project.clone()),
            (project, _) => project,
        };
        let mine = |view: &TaskView| own.as_ref().is_some_and(|own| view.task.thread.as_ref() == Some(&own.id));
        let wanted = |view: &TaskView| asked.task.as_ref().is_none_or(|task| view.task.id == *task) && project.as_ref().is_none_or(|project| view.task.project == *project || mine(view));
        let mut view = self.shown()?;
        view.tasks.retain(wanted);
        if asked.task.is_some() && view.tasks.is_empty() {
            return Err(Failure::Missing(MISSING.into()));
        }
        Ok(json!(view.tasks))
    }

    pub(super) fn delete_task(&self, asked: &Of) -> Result<Value, Failure> {
        let view = self.one(&asked.task)?;
        self.reaches(&asked.asker, &view)?;
        self.automations().delete_for(&self.app, &asked.task, &asked.asker.thread).map_err(Failure::Refused)?;
        Ok(json!({"task": asked.task}))
    }

    /// Starts a run and waits a moment for its session. One that waits for its turn has none to name yet.
    pub(super) fn run_task(&self, asked: &Of) -> Result<Value, Failure> {
        let view = self.one(&asked.task)?;
        self.reaches(&asked.asker, &view)?;
        let automations = self.automations();
        let started = automations.run_now(&self.app, &asked.task).map_err(Failure::Refused)?;
        let now = || -> Option<Run> { automations.runs(&asked.task).into_iter().find(|run| run.id == started.id) };
        let until = Instant::now() + START_WAIT;
        // A run in the asker's own thread waits for the turn that asks.
        let waits = view.task.thread.as_ref() == Some(&asked.asker.thread);
        let mut run = now();
        while !waits && Instant::now() < until && run.as_ref().is_some_and(|run| run.session.is_none() && !run.status.ended()) {
            std::thread::sleep(Duration::from_millis(100));
            run = now();
        }
        let run = run.unwrap_or(started);
        Ok(json!({"task": self.one(&asked.task)?, "run": {"session": run.session, "status": run.status, "error": run.error}}))
    }

    pub(super) fn save_task(&self, asked: Save) -> Result<Value, Failure> {
        if !asked.asker.max_mode.is_empty() && asked.prompt.as_deref().is_some_and(is_command) {
            return Err(Failure::Forbidden("Below full access a task sends the agent text, not a command (a message that starts with /name or !).".into()));
        }
        let replayed = match (&asked.task, &asked.key) {
            (None, Some(key)) => self.shown()?.tasks.into_iter().find(|view| view.task.source == *key),
            _ => None,
        };
        let (id, made) = match (asked.task.clone(), replayed) {
            (None, Some(view)) => {
                self.reaches(&asked.asker, &view)?;
                (view.task.id, true)
            }
            (None, None) => (self.make(asked)?, true),
            (Some(id), _) => {
                let view = self.one(&id)?;
                self.reaches(&asked.asker, &view)?;
                self.change(asked, view)?;
                (id, false)
            }
        };
        let view = self.one(&id)?;
        // Whoever has the address can start the task, so it is told only as the task is made.
        let url = if made && view.task.trigger.is_webhook() { self.automations().webhook_url(&id) } else { None };
        Ok(json!({"task": view, "url": url}))
    }

    fn make(&self, asked: Save) -> Result<String, Failure> {
        let needed = || Failure::Params("A new scheduled task needs `prompt` and `schedule`.".into());
        let (prompt, trigger) = (asked.prompt.clone().ok_or_else(needed)?, asked.trigger.clone().ok_or_else(needed)?);
        let own = self.own(&asked.asker);
        let project = match (&asked.project, &own) {
            (Some(project), _) => project.clone(),
            (None, Some(own)) => own.project.clone(),
            (None, None) => return Err(Failure::Params("Say where the task runs: `projectId`, or `scratch` for no project.".into())),
        };
        let here = own.as_ref().is_some_and(|own| own.project == project);
        if !here {
            known_folder(&self.app.state::<Mutex<Store>>().lock().unwrap(), &project).map_err(Failure::Refused)?;
        }
        let enabled = asked.enabled.unwrap_or(true);
        webhooks_allowed(self.shown()?.webhook_denial, &trigger, enabled)?;
        let bind = asked.bind.unwrap_or(here);
        bindable(bind, own.as_ref(), &project)?;
        let (thread, thread_mode) = placed((None, ThreadMode::NewThread), Some(bind), asked.fresh, own.as_ref().map(|own| own.id.clone())).map_err(Failure::Refused)?;
        let first = prompt.trim().lines().next().unwrap_or_default().trim().chars().take(TITLE_CHARS).collect::<String>();
        let command = own.as_ref().map(|own| own.command.clone()).unwrap_or_default();
        let starting = own.map(|own| own.starting).unwrap_or_default();
        let draft = TaskDraft {
            id: None,
            title: asked.title.clone().unwrap_or(if first.is_empty() { "Scheduled task".into() } else { first }),
            prompt,
            trigger,
            project,
            command,
            workspace: None,
            model: starting.model,
            effort: starting.effort,
            thread,
            thread_mode,
            send_mode: asked.send_mode.unwrap_or_default(),
            workflow: None,
            concurrency: None,
            time_zone: asked.time_zone.clone().unwrap_or_default(),
            bot: String::new(),
            source: asked.key.clone().unwrap_or_default(),
            skip_missed: false,
            enabled: Some(enabled),
            secret: self.secret(&asked)?,
            max_mode: asked.asker.max_mode.clone(),
        };
        let task = self.automations().save(&self.app, draft).map_err(Failure::Refused)?;
        self.spend(&asked);
        Ok(task.id)
    }

    fn change(&self, asked: Save, view: TaskView) -> Result<(), Failure> {
        let task = view.task;
        let enabled = asked.enabled.unwrap_or(task.enabled);
        let trigger = asked.trigger.clone().unwrap_or_else(|| task.trigger.clone());
        webhooks_allowed(self.shown()?.webhook_denial, &trigger, enabled)?;
        let edits = asked.title.is_some()
            || asked.prompt.is_some()
            || asked.trigger.is_some()
            || asked.time_zone.is_some()
            || asked.secret_file.is_some()
            || asked.bind.is_some()
            || asked.fresh.is_some()
            || asked.send_mode.is_some();
        let automations = self.automations();
        if edits {
            let own = if asked.bind == Some(true) { self.own(&asked.asker) } else { None };
            bindable(asked.bind == Some(true), own.as_ref(), &task.project)?;
            let was = task.thread.is_some();
            let (thread, thread_mode) = placed((task.thread, task.thread_mode), asked.bind, asked.fresh, own.map(|own| own.id)).map_err(Failure::Refused)?;
            let draft = TaskDraft {
                id: Some(task.id.clone()),
                title: asked.title.clone().unwrap_or(task.title),
                prompt: asked.prompt.clone().unwrap_or(task.prompt),
                trigger,
                project: task.project,
                command: task.command,
                workspace: if was == thread.is_some() { task.workspace } else { None },
                model: task.model,
                effort: task.effort,
                thread,
                thread_mode,
                send_mode: asked.send_mode.unwrap_or(task.send_mode),
                workflow: task.workflow,
                concurrency: task.concurrency,
                time_zone: asked.time_zone.clone().unwrap_or(task.time_zone),
                bot: task.bot,
                source: task.source,
                skip_missed: task.skip_missed,
                enabled: asked.enabled,
                secret: self.secret(&asked)?,
                max_mode: String::new(),
            };
            automations.save(&self.app, draft).map_err(Failure::Refused)?;
            self.spend(&asked);
            return Ok(());
        }
        if let Trigger::Once { run_at } = trigger
            && enabled
            && run_at <= ade_core::store::now_ms()
        {
            return Err(Failure::Refused("Pick a time in the future for a one-time task.".into()));
        }
        if task.enabled != enabled {
            automations.enable(&self.app, &task.id, enabled).map_err(Failure::Refused)?;
        }
        Ok(())
    }

    fn secret(&self, asked: &Save) -> Result<Option<String>, Failure> {
        let Some(path) = &asked.secret_file else { return Ok(None) };
        if asked.asker.thread.is_empty() {
            return Err(Failure::Params("Only an agent in a thread of this computer has a `secretFile`.".into()));
        }
        let root = self.app.state::<Mutex<Store>>().lock().unwrap().root.clone();
        crate::pasted_keys::read(&root, path).map(Some).map_err(|_| Failure::Params("`secretFile` is the file request_secret answered with.".into()))
    }

    /// Deletes the file of a secret the task now keeps.
    fn spend(&self, asked: &Save) {
        if let Some(path) = &asked.secret_file {
            let root = self.app.state::<Mutex<Store>>().lock().unwrap().root.clone();
            let _ = crate::pasted_keys::forget(&root, path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limits(of: &[&str]) -> Vec<String> {
        of.iter().map(|limit| limit.to_string()).collect()
    }

    #[test]
    fn a_task_above_the_askers_mode_and_one_without_a_limit_are_out_of_its_reach() {
        assert!(within("", &limits(&["", "full-access"])), "full access reaches every task");
        assert!(within("accept-edits", &limits(&["accept-edits", "ask"])));
        for above in [["full-access", "ask"], ["ask", "full-access"], ["", "ask"], ["ask", ""], ["something", "ask"]] {
            assert!(!within("accept-edits", &limits(&above)), "{above:?}");
        }
    }

    #[test]
    fn the_policy_keeps_an_agent_from_making_or_resuming_a_webhook_task() {
        let root = tempfile::tempdir().unwrap();
        let policy = ade_core::policy::Policy { webhook_tasks: Some(false), ..Default::default() };
        let denial = || Automations::open(root.path(), &policy).view().unwrap().webhook_denial;
        let hook = Trigger::Webhook { signature: None, replay_key: None, coalesce_key: None, coalesce_window_seconds: None, filters: Vec::new() };
        assert!(matches!(webhooks_allowed(denial(), &hook, true), Err(Failure::Forbidden(said)) if said.contains("turned webhook tasks off")));
        assert_eq!(webhooks_allowed(denial(), &hook, false), Ok(()));
        assert_eq!(webhooks_allowed(denial(), &Trigger::Interval { every_ms: 60_000 }, true), Ok(()));
        assert_eq!(webhooks_allowed(None, &hook, true), Ok(()));
    }

    #[test]
    fn a_task_is_switched_off_only_with_the_edit_it_came_with() {
        let root = tempfile::tempdir().unwrap();
        let (app, _requests) = crate::shell::app();
        app.manage(Mutex::new(Store::open(root.path()).unwrap()));
        app.manage(crate::ipc::Sessions::default());
        app.manage(Automations::open(root.path(), &Default::default()));
        let access = App::new(&app);
        let save = |asked: Value| {
            let mut full = json!({"asker": {"thread": "", "max_mode": ""}});
            full.as_object_mut().unwrap().extend(asked.as_object().unwrap().clone());
            access.save_task(serde_json::from_value(full).unwrap())
        };
        let hourly = json!({"type": "interval", "every_ms": 3_600_000});
        let made = save(json!({"prompt": "Check", "trigger": hourly, "project": ""})).unwrap();
        let task = made["task"]["id"].as_str().unwrap();
        let enabled = || access.one(task).unwrap().task.enabled;
        assert!(save(json!({"task": task, "enabled": false, "trigger": {"type": "interval", "every_ms": 0}})).is_err());
        assert!(enabled(), "the edit was refused as a whole");
        let saved = save(json!({"task": task, "enabled": false, "title": "Renamed"})).unwrap();
        assert_eq!((enabled(), &saved["task"]["title"]), (false, &json!("Renamed")));
        save(json!({"task": task, "enabled": true})).unwrap();
        assert!(enabled());
    }

    #[test]
    fn an_edit_keeps_binds_or_frees_the_thread_of_a_task() {
        use ThreadMode::{Continue, FreshSession, NewThread};
        let (had, own) = (|mode| (Some("old".to_string()), mode), || Some("own".to_string()));
        assert_eq!(placed(had(Continue), None, None, None), Ok((Some("old".into()), Continue)));
        assert_eq!(placed((None, NewThread), Some(true), None, own()), Ok((Some("own".into()), Continue)));
        assert_eq!(placed((None, NewThread), Some(true), Some(true), own()), Ok((Some("own".into()), FreshSession)));
        assert_eq!(placed((None, NewThread), Some(false), Some(true), None), Ok((None, FreshSession)));
        assert_eq!(placed(had(FreshSession), Some(false), None, None), Ok((None, NewThread)));
        assert_eq!(placed(had(FreshSession), None, Some(false), None), Ok((Some("old".into()), Continue)));
        assert_eq!(placed((None, NewThread), None, Some(false), None), Ok((None, NewThread)));
        assert!(placed(had(Continue), Some(false), Some(true), None).is_err());
    }

    #[test]
    fn a_bots_routine_a_scripts_trigger_and_a_private_threads_task_are_not_listed() {
        let view = |change: Value| {
            let mut task = json!({"id": "task-1", "title": "t", "prompt": "p", "enabled": true, "trigger": {"type": "interval", "every_ms": 60_000}, "created_at": 1, "updated_at": 1});
            task.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
            TaskView { task: serde_json::from_value(task).unwrap(), next_run_at: None, blocked: None, has_secret: false, active_runs: 0 }
        };
        let shown = |change: Value| listed(&view(change), |thread| thread == "secret");
        assert!(shown(json!({})) && shown(json!({"thread": "open"})));
        assert!(!shown(json!({"bot": "b1"})) && !shown(json!({"id": "wf-1"})) && !shown(json!({"thread": "secret"})));
    }
}
