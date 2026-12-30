//! The engine against a host that only records what it is asked, with the clock moved by hand and the files in a
//! scratch folder. No listener, no timer and no agent runs here.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Mutex;

use super::*;
use crate::automations::store::scratch;

const T0: u64 = 1_780_272_000_000;
const MINUTE: u64 = 60_000;

type RecordedAnswer = (String, String, Option<String>, Option<String>);

#[derive(Default)]
struct FakeHost {
    tracker: Mutex<Vec<serde_json::Value>>,
    offline: Mutex<bool>,
    polls: Mutex<Vec<(String, bool, String)>>,
    sessions: Mutex<HashMap<String, SessionState>>,
    launches: Mutex<Vec<Launch>>,
    fail: Mutex<Option<String>>,
    stopped: Mutex<Vec<String>>,
    settled: Mutex<Vec<String>>,
    full: Mutex<HashSet<String>>,
    queues: Mutex<HashSet<String>>,
    answers: Mutex<Vec<RecordedAnswer>>,
    /// What the CLI answers for each workflow's input, and how often it was asked.
    script: Mutex<HashMap<String, serde_json::Value>>,
    advanced: Mutex<usize>,
}

impl FakeHost {
    fn set(&self, session: &str, state: SessionState) {
        self.sessions.lock().unwrap().insert(session.into(), state);
    }

    fn launches(&self) -> Vec<Launch> {
        self.launches.lock().unwrap().clone()
    }
}

impl Host for FakeHost {
    fn opened(&self, project: &str, pr: bool, query: &str) -> Result<Vec<serde_json::Value>, String> {
        self.polls.lock().unwrap().push((project.into(), pr, query.into()));
        if *self.offline.lock().unwrap() {
            return Err("offline".into());
        }
        Ok(self.tracker.lock().unwrap().clone())
    }

    fn session(&self, id: &str) -> SessionState {
        self.sessions.lock().unwrap().get(id).copied().unwrap_or(SessionState::Missing)
    }

    fn launch(&self, launch: &Launch) -> Result<Launched, String> {
        if let Some(error) = self.fail.lock().unwrap().clone() {
            return Err(error);
        }
        let mut launches = self.launches.lock().unwrap();
        let (session, queued) = match &launch.target {
            Target::New { .. } => (format!("s{}", launches.len() + 1), false),
            Target::Session { id, via, .. } => (id.clone(), *via == Via::Queue),
        };
        launches.push(launch.clone());
        self.sessions.lock().unwrap().entry(session.clone()).or_insert(SessionState::Idle);
        Ok(Launched { session, queued })
    }

    fn stop(&self, _run: &str, session: &str, queued: bool) -> Result<(), String> {
        self.stopped.lock().unwrap().push(if queued { format!("{session}, queued") } else { session.into() });
        Ok(())
    }

    fn queues(&self, session: &str) -> bool {
        self.queues.lock().unwrap().contains(session)
    }

    fn full(&self, bot: &str) -> bool {
        self.full.lock().unwrap().contains(bot)
    }

    fn settle(&self, session: &str) -> Result<(), String> {
        self.settled.lock().unwrap().push(session.into());
        Ok(())
    }

    fn answer(&self, session: &str, question: &Question, choice: Option<&str>, reason: Option<&str>) -> Result<(), String> {
        self.answers.lock().unwrap().push((session.into(), question.id.clone(), choice.map(String::from), reason.map(String::from)));
        Ok(())
    }

    fn advance(&self, dir: &Path, run: &Run, file: &str, store: &BTreeMap<String, serde_json::Value>) -> Result<serde_json::Value, String> {
        *self.advanced.lock().unwrap() += 1;
        match self.script.lock().unwrap().get(&run.prompt) {
            Some(state) => Ok(state.clone()),
            None => durable::advance(dir, run, file, store),
        }
    }
}

struct Lab {
    root: PathBuf,
    engine: Engine,
    host: FakeHost,
}

impl Lab {
    fn new(name: &str) -> Lab {
        let root = scratch(name);
        Lab { engine: Engine::open(&root, None), root, host: FakeHost::default() }
    }

    fn reopen(&mut self) {
        self.engine = Engine::open(&self.root, None);
    }

    fn tick(&self, now: u64) {
        self.engine.tick(&self.host, now).unwrap();
    }

    fn save(&self, draft: TaskDraft, now: u64) -> Task {
        self.engine.save_task(draft, now).unwrap()
    }

    fn runs(&self) -> Vec<Run> {
        let mut runs = self.engine.runs(None, false);
        runs.reverse();
        runs
    }

    fn task(&self, id: &str) -> Option<TaskView> {
        self.engine.view(ListenerView { running: false, origin: None, error: None }, T0).unwrap().tasks.into_iter().find(|view| view.task.id == id)
    }

    fn file(&self, name: &str) -> String {
        std::fs::read_to_string(self.root.join("automations").join(name)).unwrap_or_default()
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn draft(title: &str, trigger: Trigger) -> TaskDraft {
    TaskDraft {
        id: None,
        title: title.into(),
        prompt: "Check the build".into(),
        trigger,
        project: String::new(),
        command: Vec::new(),
        thread: None,
        thread_mode: ThreadMode::NewThread,
        send_mode: SendMode::Queue,
        workflow: None,
        concurrency: None,
        time_zone: String::new(),
        bot: String::new(),
        source: String::new(),
        skip_missed: false,
        enabled: None,
        secret: None,
    }
}

fn every(minutes: u64) -> Trigger {
    Trigger::Interval { every_ms: minutes * MINUTE }
}

fn post(body: &str) -> Request {
    Request {
        method: "POST".into(),
        path: "/hooks/x".into(),
        query: "token=q1".into(),
        headers: vec![("content-type".into(), "application/json".into()), ("authorization".into(), "Bearer top-secret".into())],
        body: body.as_bytes().to_vec(),
    }
}

fn token(lab: &Lab, task: &str) -> String {
    lab.engine.webhook_address(task, None).unwrap().path.trim_start_matches("/hooks/").to_string()
}

fn receiving(lab: &Lab) {
    lab.engine.set_settings(SettingsPatch { webhooks: Some(true), ..SettingsPatch::default() }).unwrap();
}

const SCRIPT: &str = "export const meta = { name: 'triage', description: 'Sort the new issues' };\nreturn await agent('Sort');\n";

fn workflow(lab: &Lab) {
    lab.engine.set_settings(SettingsPatch { workflows: Some(true), ..SettingsPatch::default() }).unwrap();
    workflows::save(&lab.engine.workflows_dir(), "triage.js", SCRIPT, None).unwrap();
}

#[test]
fn a_due_task_runs_once_for_every_time_it_missed_and_is_marked_before_it_starts() {
    let mut lab = Lab::new("due");
    let task = lab.save(draft("Build watch", every(10)), T0);
    assert_eq!(lab.task(&task.id).unwrap().next_run_at, Some(T0 + 10 * MINUTE));
    lab.tick(T0 + 9 * MINUTE);
    assert!(lab.runs().is_empty(), "not due yet");
    assert_eq!(lab.engine.next_wake(T0), Some(T0 + 10 * MINUTE));
    // The app was closed for three hours: eighteen runs were missed, one starts.
    lab.tick(T0 + 180 * MINUTE);
    let runs = lab.runs();
    assert_eq!((runs.len(), runs[0].status, runs[0].cause, runs[0].session.as_deref()), (1, RunStatus::Running, Cause::Schedule, Some("s1")));
    assert_eq!(
        lab.host.launches(),
        [Launch { run: runs[0].id.clone(), target: Target::New { project: String::new(), command: Vec::new(), title: "Build watch".into() }, prompt: "Check the build".into(), bot: String::new() }]
    );
    let view = lab.task(&task.id).unwrap();
    assert_eq!((view.task.last_status, view.task.run_count, view.next_run_at, view.active_runs), (TaskStatus::Running, 1, Some(T0 + 190 * MINUTE), 1));
    // A restart at the same minute finds the run already made and its time already moved.
    lab.reopen();
    lab.tick(T0 + 180 * MINUTE);
    assert_eq!(lab.host.launches().len(), 1, "the minute does not run twice");
}

#[test]
fn a_run_left_running_by_a_closed_app_fails_with_what_happened() {
    let mut lab = Lab::new("closed");
    let task = lab.save(draft("Build watch", every(10)), T0);
    lab.tick(T0 + 10 * MINUTE);
    lab.reopen();
    lab.tick(T0 + 11 * MINUTE);
    let run = &lab.runs()[0];
    assert_eq!((run.status, run.error.as_deref()), (RunStatus::Failed, Some("Agent was closed before the run ended. Its session keeps what was done.")));
    assert_eq!(lab.task(&task.id).unwrap().task.last_status, TaskStatus::Failed);
    // A session whose turn still runs, as a session server's does, keeps its run.
    lab.tick(T0 + 20 * MINUTE);
    lab.host.set("s2", SessionState::Busy { serve: true });
    lab.reopen();
    lab.tick(T0 + 21 * MINUTE);
    assert_eq!(lab.runs()[1].status, RunStatus::Running);
}

#[test]
fn a_request_is_refused_by_token_size_pause_and_signature() {
    let lab = Lab::new("refuse");
    receiving(&lab);
    let signed = Trigger::Webhook {
        signature: Some(Signature { header: "x-hub-signature-256".into(), encoding: Encoding::Hex, prefix: "sha256=".into() }),
        replay_key: None,
        coalesce_key: None,
        coalesce_window_seconds: None,
        filters: Vec::new(),
    };
    assert!(lab.engine.save_task(draft("Signed", signed.clone()), T0).unwrap_err().starts_with("Type the secret"));
    let task = lab.save(TaskDraft { secret: Some("It's a Secret to Everybody".into()), ..draft("Signed", signed.clone()) }, T0);
    assert!(lab.task(&task.id).unwrap().has_secret);
    assert!(!lab.file("tasks.json").contains("Secret to Everybody"));
    let address = token(&lab, &task.id);
    let mut request = post("Hello, World!");
    assert_eq!(lab.engine.deliver("0000", &request, T0).status, 404);
    assert_eq!(lab.engine.deliver("", &request, T0).status, 404);
    let unsigned = lab.engine.deliver(&address, &request, T0);
    assert_eq!((unsigned.status, unsigned.body.contains("header is missing")), (401, true));
    request.headers.push(("x-hub-signature-256".into(), "sha256=757107ea0eb2509fc211221cce984b8a37570b6d7586c22c46f4379c8b043e18".into()));
    assert_eq!(lab.engine.deliver(&address, &request, T0).status, 401);
    request.headers[2].1 = "sha256=757107ea0eb2509fc211221cce984b8a37570b6d7586c22c46f4379c8b043e17".into();
    assert_eq!(lab.engine.deliver(&address, &request, T0).status, 202);
    // Saving again without typing the secret keeps it.
    let mut again = draft("Signed, renamed", signed);
    again.id = Some(task.id.clone());
    lab.save(again, T0);
    assert_eq!(lab.engine.deliver(&address, &request, T0).status, 202);
    let mut large = request.clone();
    large.body = vec![b'a'; MAX_BODY + 1];
    assert_eq!(lab.engine.deliver(&address, &large, T0).status, 413);
    lab.engine.set_enabled(&task.id, false, T0).unwrap();
    assert_eq!(lab.engine.deliver(&address, &request, T0).status, 409);
    lab.engine.set_enabled(&task.id, true, T0).unwrap();
    // Rotating replaces the address at once.
    lab.engine.rotate(&task.id).unwrap();
    assert_eq!(lab.engine.deliver(&address, &request, T0).status, 404);
    assert_eq!(lab.engine.deliver(&token(&lab, &task.id), &request, T0).status, 202);
    let outcomes: Vec<DeliveryOutcome> = lab.engine.deliveries(&task.id).unwrap().iter().rev().map(|delivery| delivery.outcome).collect();
    assert_eq!(outcomes, [DeliveryOutcome::BadSignature, DeliveryOutcome::BadSignature, DeliveryOutcome::Accepted, DeliveryOutcome::Accepted, DeliveryOutcome::Blocked, DeliveryOutcome::Accepted]);
    assert_eq!(lab.runs().len(), 3);
}

#[test]
fn a_file_that_does_not_read_turns_writes_off_and_is_left_alone() {
    let root = scratch("broken");
    std::fs::create_dir_all(root.join("automations")).unwrap();
    let newer = r#"{"format": 2, "tasks": []}"#;
    std::fs::write(root.join("automations/tasks.json"), newer).unwrap();
    let engine = Engine::open(&root, None);
    let host = FakeHost::default();
    let error = engine.save_task(draft("Build watch", every(10)), T0).unwrap_err();
    assert!(error.contains("tasks.json") && error.contains("Agent left the file unchanged"), "{error}");
    assert!(engine.view(ListenerView { running: false, origin: None, error: None }, T0).is_err());
    assert!(engine.tick(&host, T0).is_err());
    assert_eq!(engine.deliver("abc", &post("{}"), T0).status, 503);
    assert_eq!(std::fs::read_to_string(root.join("automations/tasks.json")).unwrap(), newer);
    assert!(!root.join("automations/runs.json").exists());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn an_external_edit_after_scheduling_is_checked_again_before_launch() {
    let lab = Lab::new("edited");
    workflow(&lab);
    let task = lab.save(TaskDraft { workflow: Some("triage.js".into()), ..draft("Watch", every(10)) }, T0);
    let dir = lab.engine.workflows_dir();
    let path = dir.join("triage.js");
    std::fs::write(&path, "not a workflow").unwrap();
    assert!(lab.engine.start_workflow("triage.js", "", None, "", Vec::new(), T0).is_err());
    lab.tick(T0 + 10 * MINUTE);
    assert!(lab.host.launches().is_empty());
    assert_eq!(lab.runs()[0].retry_at, Some(T0 + 15 * MINUTE));
    std::fs::write(&path, SCRIPT).unwrap();
    lab.tick(T0 + 15 * MINUTE);
    assert_eq!(lab.host.launches().len(), 1);
    assert_eq!(lab.runs()[0].task, task.id);
    #[cfg(unix)]
    {
        std::fs::rename(&path, dir.join(".hidden")).unwrap();
        std::os::unix::fs::symlink(dir.join(".hidden"), &path).unwrap();
        assert!(workflows::read(&dir, "triage.js").is_err());
        assert!(lab.engine.start_workflow("triage.js", "", None, "", Vec::new(), T0).is_err());
    }
}
