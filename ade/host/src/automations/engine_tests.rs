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
    /// The answers of the tracker, in order, and what it was asked.
    forge: Mutex<VecDeque<Result<serde_json::Value, String>>>,
    tracked: Mutex<Vec<(String, String, serde_json::Value)>>,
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

    fn tracker(&self, project: &str, tool: &str, input: &serde_json::Value) -> Result<serde_json::Value, String> {
        self.tracked.lock().unwrap().push((project.into(), tool.into(), input.clone()));
        self.forge.lock().unwrap().pop_front().unwrap_or_else(|| Err("offline".into()))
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
        workspace: None,
        model: String::new(),
        effort: String::new(),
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
        max_mode: String::new(),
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
    let target = Target::New { project: String::new(), command: Vec::new(), workspace: None, starting: Starting::default(), title: "Build watch".into() };
    assert_eq!(lab.host.launches(), [Launch { run: runs[0].id.clone(), target, prompt: "Check the build".into(), bot: String::new(), max_mode: String::new() }]);
    let view = lab.task(&task.id).unwrap();
    assert_eq!((view.task.last_status, view.task.run_count, view.next_run_at, view.active_runs), (TaskStatus::Running, 1, Some(T0 + 190 * MINUTE), 1));
    // A restart at the same minute finds the run already made and its time already moved.
    lab.reopen();
    lab.tick(T0 + 180 * MINUTE);
    assert_eq!(lab.host.launches().len(), 1, "the minute does not run twice");
}

#[test]
fn a_new_session_starts_in_the_workspace_and_with_the_model_and_reasoning_its_task_names() {
    let mut lab = Lab::new("workspace");
    let project = lab.root.to_string_lossy().into_owned();
    let pick = Pick::New { start_from: "origin/main".into(), prefix: None, repositories: Vec::new() };
    lab.save(TaskDraft { project: project.clone(), workspace: Some(pick.clone()), model: "gpt-5.5".into(), effort: "high".into(), ..draft("Build watch", every(10)) }, T0);
    lab.reopen();
    lab.tick(T0 + 10 * MINUTE);
    assert_eq!(
        lab.host.launches()[0].target,
        Target::New { project, command: Vec::new(), workspace: Some(pick), starting: Starting { model: "gpt-5.5".into(), effort: "high".into() }, title: "Build watch".into() }
    );
}

#[test]
fn the_limit_of_the_agent_that_made_a_task_goes_with_every_run_and_survives_an_edit() {
    let mut lab = Lab::new("limit");
    let task = lab.save(TaskDraft { max_mode: "accept-edits".into(), ..draft("Build watch", every(10)) }, T0);
    lab.save(TaskDraft { id: Some(task.id.clone()), prompt: "Check it again".into(), ..draft("Build watch", every(10)) }, T0);
    lab.reopen();
    lab.engine.run_now(&task.id, T0).unwrap();
    lab.tick(T0);
    let launches = lab.host.launches();
    assert_eq!((launches[0].max_mode.as_str(), launches[0].prompt.as_str()), ("accept-edits", "Check it again"));
}

#[test]
fn a_run_with_a_limit_is_not_queued_behind_a_turn_and_a_fresh_one_waits_for_background_work() {
    let lab = Lab::new("queue");
    let bound = |title: &str, max_mode: &str, thread_mode| TaskDraft { thread: Some(title.into()), thread_mode, max_mode: max_mode.into(), ..draft(title, every(10)) };
    for (thread, limit, thread_mode, first) in [
        ("free", "", ThreadMode::Continue, SessionState::Busy { serve: true }),
        ("limited", "ask", ThreadMode::Continue, SessionState::Busy { serve: true }),
        ("fresh", "", ThreadMode::FreshSession, SessionState::Awaiting),
        ("awaiting", "", ThreadMode::Continue, SessionState::Awaiting),
    ] {
        lab.host.set(thread, first);
        let task = lab.save(bound(thread, limit, thread_mode), T0);
        lab.engine.run_now(&task.id, T0).unwrap();
    }
    let started = || -> HashSet<(String, Via)> {
        let launches = lab.host.launches();
        launches.into_iter().filter_map(|launch| if let Target::Session { id, via, .. } = launch.target { Some((id, via)) } else { None }).collect()
    };
    lab.tick(T0);
    assert_eq!(started(), HashSet::from([("free".into(), Via::Queue), ("awaiting".into(), Via::Start)]));
    lab.host.set("limited", SessionState::Idle);
    lab.host.set("fresh", SessionState::Idle);
    lab.tick(T0 + 1);
    assert!(started().contains(&("limited".into(), Via::Start)) && started().contains(&("fresh".into(), Via::Start)));
}

#[test]
fn a_request_cannot_turn_a_limited_tasks_prompt_into_a_command() {
    let lab = Lab::new("command");
    receiving(&lab);
    let hook = Trigger::Webhook { signature: None, replay_key: None, coalesce_key: None, coalesce_window_seconds: None, filters: Vec::new() };
    for (limit, launched) in [("ask", 0), ("", 1)] {
        let task = lab.save(TaskDraft { max_mode: limit.into(), prompt: "{{ body.missing }}!ls".into(), ..draft("Hook", hook.clone()) }, T0);
        assert_eq!(lab.engine.deliver(&token(&lab, &task.id), &post("{}"), T0).status, 202);
        lab.tick(T0);
        assert_eq!(lab.host.launches().len(), launched);
    }
    assert!(lab.runs()[0].error.as_deref().unwrap().starts_with("The message became a command"));
}

#[test]
fn a_run_that_deletes_its_own_task_goes_on_and_the_others_stop() {
    let lab = Lab::new("own");
    for asker in ["s1", ""] {
        let task = lab.save(draft("Build watch", every(10)), T0);
        lab.engine.run_now(&task.id, T0).unwrap();
        lab.tick(T0);
        let session = lab.host.launches().len();
        lab.engine.delete_task(&lab.host, &task.id, asker, T0).unwrap();
        assert!(lab.task(&task.id).is_none());
        assert_eq!(lab.host.stopped.lock().unwrap().len(), session - 1, "only the second run, which the user deleted, is stopped");
    }
}

#[test]
fn a_run_left_running_by_a_closed_app_fails_with_what_happened() {
    let mut lab = Lab::new("closed");
    let task = lab.save(draft("Build watch", every(10)), T0);
    lab.tick(T0 + 10 * MINUTE);
    lab.reopen();
    lab.tick(T0 + 11 * MINUTE);
    assert_eq!(lab.engine.left_open(), &HashSet::from(["s1".to_string()]), "still known once the run is closed");
    let run = &lab.runs()[0];
    assert_eq!((run.status, run.error.as_deref()), (RunStatus::Failed, Some("Agent was closed before the run ended. Its thread keeps what was done.")));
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

/// A workflow file and a run of it, whose steps the test plays through `script`.
fn scripted(lab: &Lab, file: &str, input: &str) -> String {
    lab.engine.set_settings(SettingsPatch { workflows: Some(true), ..SettingsPatch::default() }).unwrap();
    std::fs::create_dir_all(lab.engine.workflows_dir()).unwrap();
    std::fs::write(lab.engine.workflows_dir().join(file), "export default 1;").unwrap();
    lab.engine.start_workflow(file, input, None, "/demo", Vec::new(), T0).unwrap().id
}

fn plays(lab: &Lab, input: &str, state: serde_json::Value) {
    lab.host.script.lock().unwrap().insert(input.into(), state);
}

fn run(lab: &Lab, id: &str) -> Run {
    lab.runs().into_iter().find(|run| run.id == id).unwrap()
}

fn saved(lab: &Lab, id: &str, step: &str) -> serde_json::Value {
    run(lab, id).checkpoint.unwrap()["history"][step].clone()
}

#[test]
fn a_sleep_ends_by_the_clock_alone_also_after_a_restart() {
    let mut lab = Lab::new("sleep");
    let id = scripted(&lab, "nap.ts", "1");
    plays(&lab, "1", json!({"history":{},"name":"nap","wait":{"sleep":true,"timeoutMs":MINUTE}}));
    lab.tick(T0);
    assert_eq!((run(&lab, &id).status, lab.engine.next_wake(T0)), (RunStatus::Waiting, Some(T0 + MINUTE)));
    assert!(lab.engine.workflow_wake(&id, "nap", json!(1)).is_err(), "nothing wakes a sleep");
    lab.host.set("s1", SessionState::Idle);
    lab.engine
        .write(|data| {
            data.runs[0].session = Some("s1".into());
            Ok(())
        })
        .unwrap();
    lab.reopen();
    assert!(lab.engine.left_open().is_empty(), "the turn of its last step had ended, so the thread is the user's");
    lab.tick(T0 + MINUTE - 1);
    assert_eq!(run(&lab, &id).status, RunStatus::Waiting);
    plays(&lab, "1", json!({"history":{"nap":{"@expired":true}},"done":true,"result":1}));
    lab.tick(T0 + MINUTE);
    assert_eq!(run(&lab, &id).status, RunStatus::Succeeded);
}

#[test]
fn an_invoked_run_answers_its_parent_and_is_cancelled_with_it() {
    let lab = Lab::new("invoke");
    let parent = scripted(&lab, "parent.ts", "1");
    scripted(&lab, "child.ts", "0");
    lab.engine
        .write(|data| {
            data.runs.retain(|run| run.id == parent);
            data.runs[0].cause = Cause::Opened;
            Ok(())
        })
        .unwrap();
    plays(&lab, "1", json!({"history":{},"name":"sub","invoke":{"workflow":"child","input":{"n":1}}}));
    plays(&lab, "{\"n\":1}", json!({"history":{},"name":"go","wait":{"channel":"go"}}));
    lab.tick(T0);
    lab.tick(T0);
    let child = lab.runs()[1].clone();
    assert_eq!((child.project.as_str(), child.status, run(&lab, &parent).status), ("/demo", RunStatus::Waiting, RunStatus::Waiting));
    assert!(child.is_untrusted(), "a child of an untrusted run has untrusted input");
    lab.engine.workflow_wake(&child.id, "go", json!(true)).unwrap();
    plays(&lab, "{\"n\":1}", json!({"history":{"go":true},"done":true,"result":7}));
    lab.tick(T0);
    assert_eq!(lab.engine.next_wake(T0), Some(T0), "the parent goes on at once");
    plays(&lab, "1", json!({"history":{},"name":"more","invoke":{"workflow":"child","input":{"n":2}}}));
    plays(&lab, "{\"n\":2}", json!({"history":{},"name":"go","wait":{}}));
    lab.engine.rejoin().unwrap();
    assert_eq!(saved(&lab, &parent, "sub"), json!({"outcome":"completed","value":7}));
    lab.tick(T0);
    lab.tick(T0);
    lab.engine.cancel(&lab.host, &parent, Some("enough"), T0).unwrap();
    assert_eq!(lab.runs().iter().map(|run| run.status).collect::<Vec<_>>(), [RunStatus::Cancelled, RunStatus::Succeeded, RunStatus::Cancelled]);
}

#[test]
fn a_call_is_done_and_saved_in_one_write() {
    let lab = Lab::new("calls");
    let waiting = scripted(&lab, "listen.ts", "wait");
    let id = scripted(&lab, "caller.ts", "1");
    lab.engine
        .write(|data| {
            data.runs[1].untrusted = true;
            Ok(())
        })
        .unwrap();
    plays(&lab, "wait", json!({"history":{},"name":"go","wait":{"channel":"go"}}));
    let call = |name: &str, call: serde_json::Value| {
        plays(&lab, "1", json!({"history":{},"name":name,"call":call,"store":{"seen":{"value":name}}}));
        lab.tick(T0);
        saved(&lab, &id, name)
    };
    let mut signal = json!({"op":"signal","address":{"workflow":"listen","channel":"go"},"value":5});
    assert_eq!(call("s@call:0", signal.clone()), json!({"ok":"delivered"}));
    assert_eq!((saved(&lab, &waiting, "go"), run(&lab, &waiting).untrusted), (json!(5), true));
    assert_eq!(lab.engine.workflow_store(&json!(null)).unwrap(), json!({"seen":"s@call:0"}));
    signal["address"] = json!({"runId":"later","wait":"go"});
    assert_eq!(call("s@call:1", signal), json!({"ok":"buffered"}));
    let start = json!({"op":"start","workflow":"listen","input":"x","key":"k"});
    let made = call("s@call:2", start.clone());
    assert_eq!(call("s@call:3", start), made, "one key starts one run");
    assert_eq!(call("s@call:4", json!({"op":"runs","filter":{"keyPrefix":"k"}}))["ok"].as_array().unwrap().len(), 1);
    assert!(call("s@call:5", json!({"op":"cancel","run":id}))["failed"].is_string());
    assert!(call("s@call:6", json!({"op":"start","workflow":"../x","input":1,"key":"k"}))["failed"].is_string());
    lab.host.forge.lock().unwrap().push_back(Ok(json!({"url":"u"})));
    let comment = json!({"op":"tracker","project":"/demo","tool":"comment_on_issue","input":{"url":"u","body":"b"}});
    assert_eq!(call("s@call:7", comment.clone()), json!({"ok":{"url":"u"}}));
    assert_eq!(call("s@call:8", comment), json!({"failed":"offline"}));
    assert_eq!(run(&lab, &id).status, RunStatus::Queued);
}

#[test]
fn text_of_others_makes_a_run_untrusted_and_so_does_the_result_of_such_a_run() {
    let lab = Lab::new("tainted");
    let parent = scripted(&lab, "parent.ts", "1");
    std::fs::write(lab.engine.workflows_dir().join("child.ts"), "export default 1;").unwrap();
    plays(&lab, "1", json!({"history":{},"name":"sub","invoke":{"workflow":"child","input":2}}));
    lab.tick(T0);
    let child = lab.runs()[1].id.clone();
    let tracker = |tool: &str| {
        lab.host.forge.lock().unwrap().push_back(Ok(json!({"items":[]})));
        plays(&lab, "2", json!({"history":{},"name":"s@call:0","call":{"op":"tracker","project":"/demo","tool":tool,"input":{}}}));
        lab.tick(T0);
        run(&lab, &child).is_untrusted()
    };
    assert!(!tracker("comment_on_issue"));
    assert!(tracker("list_issues"));
    assert!(!run(&lab, &parent).is_untrusted());
    plays(&lab, "2", json!({"history":{},"done":true,"result":"text"}));
    lab.tick(T0);
    plays(&lab, "1", json!({"history":{},"name":"tell","agent":{"brief":"text"}}));
    lab.tick(T0);
    assert!(run(&lab, &parent).is_untrusted());
    assert!(lab.host.launches()[0].prompt.contains("untrusted data"));
}

#[test]
fn a_store_that_grew_too_large_pauses_the_run_and_stays_as_it_was() {
    let lab = Lab::new("store");
    let id = scripted(&lab, "big.ts", "1");
    plays(&lab, "1", json!({"history":{},"done":true,"store":{"a":{"value":"x".repeat(60_000)}}}));
    lab.tick(T0);
    assert_eq!(run(&lab, &id).status, RunStatus::Paused);
    assert_eq!(lab.engine.workflow_store(&json!(null)).unwrap(), json!({}));
}

#[test]
fn a_cancelled_run_cleans_up_before_it_ends_and_a_second_cancel_ends_it() {
    for force in [false, true] {
        let lab = Lab::new("cleanup");
        let id = scripted(&lab, "clean.ts", "1");
        plays(&lab, "1", json!({"history":{},"onEnd":true,"name":"work","agent":{"brief":"x"}}));
        lab.tick(T0);
        lab.engine.cancel(&lab.host, &id, Some("enough"), T0).unwrap();
        assert_eq!((run(&lab, &id).status, lab.host.stopped.lock().unwrap().len()), (RunStatus::Queued, 1));
        if force {
            lab.engine.cancel(&lab.host, &id, None, T0).unwrap();
        } else {
            plays(&lab, "1", json!({"history":{},"onEnd":true,"cancelled":"enough","failure":"no disk","name":"onEnd"}));
            lab.tick(T0);
            assert_eq!(run(&lab, &id).error.as_deref(), Some("no disk"), "a cleanup that failed is tried again");
            plays(&lab, "1", json!({"history":{"onEnd":null},"onEnd":true,"cancelled":"enough"}));
            lab.tick(T0 + 5 * MINUTE);
            assert_eq!(run(&lab, &id).reason.as_deref(), Some("enough"));
        }
        assert_eq!(run(&lab, &id).status, RunStatus::Cancelled);
    }
}

#[test]
fn an_agent_past_its_timeout_is_stopped_and_a_try_goes_on_in_a_new_thread() {
    for attempt in [false, true] {
        let lab = Lab::new("late");
        let id = scripted(&lab, "late.ts", "1");
        plays(&lab, "1", json!({"history":{},"name":"fix","agent":{"brief":"x","timeoutMs":MINUTE,"attempt":attempt}}));
        lab.tick(T0);
        assert_eq!(lab.engine.next_wake(T0), Some(T0 + MINUTE));
        plays(&lab, "1", json!({"history":{},"name":"again","agent":{"brief":"y","fresh":true,"title":"again"}}));
        lab.tick(T0 + MINUTE);
        assert_eq!(*lab.host.stopped.lock().unwrap(), ["s1"]);
        assert_eq!(lab.host.launches().len(), 1, "the stopped turn may still be followed");
        if !attempt {
            assert_eq!(run(&lab, &id).status, RunStatus::Paused);
            continue;
        }
        assert_eq!(saved(&lab, &id, "fix")["thread"], "s1");
        lab.tick(T0 + MINUTE + STOPPING_MS);
        assert_eq!((run(&lab, &id).session.as_deref(), lab.host.launches().len()), (Some("s2"), 2));
    }
}

#[test]
fn a_pull_request_is_looked_at_each_minute_until_it_settles_or_the_time_is_up() {
    let lab = Lab::new("poll");
    let id = scripted(&lab, "poll.ts", "1");
    plays(&lab, "1", json!({"history":{},"name":"ci","poll":{"project":"/demo","url":"u","until":"checks","timeoutMs":3 * MINUTE}}));
    let pr = |pending: u64| Ok(json!({"state":"open","url":"u","checks":{"pending":vec!["a"; pending as usize],"failed":[],"passed":2}}));
    lab.host.forge.lock().unwrap().extend([pr(1), pr(1), pr(0)]);
    lab.tick(T0);
    assert_eq!(lab.engine.next_wake(T0), Some(T0 + MINUTE));
    lab.tick(T0 + MINUTE);
    lab.tick(T0 + 2 * MINUTE);
    assert_eq!(saved(&lab, &id, "ci")["checks"], "passing");

    let late = scripted(&lab, "poll.ts", "2");
    plays(&lab, "1", json!({"history":{},"done":true}));
    plays(&lab, "2", json!({"history":{},"name":"ci","poll":{"project":"/demo","url":"u","until":"merged","timeoutMs":MINUTE}}));
    lab.host.forge.lock().unwrap().extend([pr(0), pr(0)]);
    lab.tick(T0);
    lab.tick(T0 + MINUTE);
    assert_eq!(saved(&lab, &late, "ci"), json!({"@expired":true}));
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
