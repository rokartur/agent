//! The engine's `Host` over the window's own sessions: the store's index, `ipc`'s commands and the records every
//! session keeps. A run's session is an ordinary one, started with `start_session` and prompted with `send_prompt`,
//! so the settings, permission mode, policy and account that apply to a session the user starts apply to it; nothing
//! here chooses a mode. A turn that runs in a session server takes a prompt through the server's own queue and
//! steer. How a turn went is read from the session's records, never guessed.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::shell::AppHandle;
use ade_core::bots::Job;
use ade_core::event::{Event, Record};
use ade_core::store::tail::Tail;
use ade_core::store::{Section, SessionMeta, Store};
use serde_json::{Map, Value, json};

use super::Automations;
use super::engine::{Host, Launch, Launched, SessionEvent, SessionState, Target, Via};
use super::model::{Choice, Question, Trigger};
use crate::ipc::{self, SessionAction, Sessions};

/// How often a run's session is read for what its turn did.
const POLL: Duration = Duration::from_millis(750);
/// How many looks in a row find no turn before a cancelled prompt counts as gone from the queue.
const GONE_AFTER: u32 = 20;
/// The optional text field beside a choice `<id>`, as `agent` and ade-core name it and the two names T3 Code folds.
const COMPANIONS: [&str; 3] = ["_typed", "__other", "_other"];

pub struct SessionHost {
    app: AppHandle,
    /// The sessions in whose server a run's prompt waits, a cancelled one too.
    queues: Arc<Mutex<HashSet<String>>>,
}

impl SessionHost {
    pub fn new(app: AppHandle) -> SessionHost {
        SessionHost { app, queues: Arc::default() }
    }

    /// The bot the session belongs to, empty for none; None for a session that is gone.
    fn bot_of(&self, session: &str) -> Option<String> {
        self.app.state::<Mutex<Store>>().lock().unwrap().session(session).map(|meta| meta.bot)
    }

    /// The next prompt starts a new agent session there, without the conversation before it. A session that is not
    /// `bot`'s stays as it is: the run is refused there.
    fn fresh(&self, session: &str, bot: Option<&str>) -> Result<(), String> {
        let store = self.app.state::<Mutex<Store>>();
        let mut store = store.lock().unwrap();
        let meta = store.session(session).ok_or("The task's thread was deleted.")?;
        if bot.is_some_and(|bot| meta.bot != bot) {
            return Ok(());
        }
        self.app.state::<Sessions>().forget(session);
        store.save_session(SessionMeta { agent_session: String::new(), handoff: false, ..meta })
    }

    /// Follows the run's turn in its session's records and reports it, until the turn ends or the run does. `queued`:
    /// the prompt, when it waits in the server's queue. It cannot be taken out of there, so once the run is cancelled
    /// its turn is stopped as it begins. `tail`: what was read of the session as the run began.
    fn watch(&self, run: String, session: String, mut tail: Tail, mut scan: Scan, queued: Option<String>) {
        let mark = scan.cursor;
        let app = self.app.clone();
        let mut place = queued.is_some().then(|| {
            self.queues.lock().unwrap().insert(session.clone());
            Queued(self.queues.clone(), session.clone())
        });
        let spawned = std::thread::Builder::new().name("ade-automation-run".into()).spawn(move || {
            let mut idle = 0;
            loop {
                std::thread::sleep(POLL);
                let automations = app.state::<Automations>();
                if !automations.run_open(&run) {
                    // Its turn may have begun as the run was cancelled, so it is looked at even once the scan saw it.
                    let Some(prompt) = &queued else { return };
                    let Ok(runs) = Sessions::look(&app, &session, &mut tail, |records, dropped| at_work(records, mark - dropped, prompt)) else { return };
                    match runs {
                        Some(true) => {
                            if let Err(error) = ipc::stop_turn(&app, &session) {
                                eprintln!("ade: automations: a cancelled run goes on: {error}");
                            }
                            return;
                        }
                        Some(false) => return,
                        // Nothing runs that it could wait behind: the queue was emptied.
                        None if app.state::<Mutex<Store>>().lock().unwrap().running().contains(&session) => idle = 0,
                        None if idle == GONE_AFTER => return,
                        None => idle += 1,
                    }
                    continue;
                }
                // A session that is gone is found by the engine's own check of the sessions its tasks use.
                let Ok(seen) = Sessions::look(&app, &session, &mut tail, |records, dropped| scan.read(records, dropped)) else { return };
                tail.drop_first(unneeded(&tail.records, mark - tail.dropped));
                for seen in seen {
                    let (event, last) = match seen {
                        Seen::Started => {
                            drop(place.take());
                            (SessionEvent::TurnStarted { run: run.clone() }, false)
                        }
                        Seen::Asked(question) => (SessionEvent::Asked { run: run.clone(), question }, false),
                        Seen::Answered(question) => (SessionEvent::Answered { run: run.clone(), question }, false),
                        Seen::Ended { replied, reply, error } => (SessionEvent::TurnEnded { run: run.clone(), replied, reply, error }, true),
                    };
                    automations.report(&app, event);
                    if last {
                        return;
                    }
                }
            }
        });
        if let Err(error) = spawned {
            eprintln!("ade: automations: a run is not followed: {error}");
        }
    }
}

/// A session among those in whose queue a run's prompt waits, until it is dropped.
struct Queued(Arc<Mutex<HashSet<String>>>, String);

impl Drop for Queued {
    fn drop(&mut self) {
        self.0.lock().unwrap().remove(&self.1);
    }
}

/// How many of the first `records` a run that began after `mark` of them needs no more: those before the turn it may have
/// joined, whose last words can be its reply.
fn unneeded(records: &[Record], mark: usize) -> usize {
    records[..mark.min(records.len())].iter().rposition(|record| matches!(record.event, Event::TurnStart)).unwrap_or(0)
}

/// Whether the turn of `prompt`, sent after the first `mark` records, runs. None before it began.
fn at_work(records: &[Record], mark: usize, prompt: &str) -> Option<bool> {
    let sent = ade_core::bots::delivered(records, records.get(mark)?.seq, prompt)?;
    Some(!records.iter().any(|record| record.seq > sent && matches!(record.event, Event::TurnEnd { .. })))
}

/// Runs a future of the app to its end on a thread of its own, from any thread.
fn wait<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    std::thread::spawn(work).join().map_err(|_| "The thread did not answer. Nothing was sent.".to_string())
}

impl Host for SessionHost {
    fn items(&self, trigger: &Trigger) -> Result<Vec<Value>, String> {
        crate::forge::watched_items(&self.app.state::<Mutex<Store>>(), trigger)
    }

    fn tracker(&self, project: &str, tool: &str, input: &Value) -> Result<Value, String> {
        crate::forge::workflow_tool(&self.app.state::<Mutex<Store>>(), project, tool, input.clone())
    }

    fn session(&self, id: &str) -> SessionState {
        let store = self.app.state::<Mutex<Store>>();
        let store = store.lock().unwrap();
        match store.session(id) {
            None => SessionState::Missing,
            Some(meta) if meta.archived => SessionState::Archived,
            Some(meta) if store.running().contains(id) => SessionState::Busy { serve: ade_core::agents::attaches(&ipc::command_of(&meta)) },
            Some(_) => {
                let awaiting = store.is_busy(id);
                drop(store);
                // A bot's job may wait between two turns: for its parts, a decision or CI.
                if crate::bots::holds(&self.app, id) || self.app.state::<Sessions>().moving(id) {
                    SessionState::Busy { serve: false }
                } else if awaiting {
                    SessionState::Awaiting
                } else {
                    SessionState::Idle
                }
            }
        }
    }

    fn launch(&self, launch: &Launch) -> Result<Launched, String> {
        // A bot's run is a job: its engine follows it over more than one turn and reports how it ended.
        if !launch.bot.is_empty() {
            let (session, project, title) = match &launch.target {
                Target::New { project, title, .. } => (String::new(), project.clone(), title.clone()),
                Target::Session { id, fresh, .. } => {
                    if *fresh {
                        crate::bots::refused(&self.app, &launch.bot)?;
                        self.fresh(id, Some(&launch.bot))?;
                    }
                    (id.clone(), String::new(), String::new())
                }
            };
            let title = if title.is_empty() { launch.prompt.lines().next().unwrap_or_default().chars().take(80).collect() } else { title };
            let job = Job { id: launch.run.clone(), bot: launch.bot.clone(), title, prompt: launch.prompt.clone(), session, project, about: launch.about.clone(), ..Job::default() };
            let session = crate::bots::run_task(&self.app, job)?;
            return Ok(Launched { session, queued: false });
        }
        let (session, via) = match &launch.target {
            Target::New { project, command, workspace, starting, title } => {
                // Agent makes worktrees on this computer only, so a project that wants one starts in its checkout on another.
                let worktree = workspace.is_none() && ade_core::agents::attach::host(command).is_none() && ipc::unattended_mode(&self.app.state::<Mutex<Store>>().lock().unwrap(), project)?;
                let start = ipc::start_unattended(self.app.clone(), command.clone(), project.clone(), worktree, workspace.clone(), launch.max_mode.clone(), starting.clone());
                let id = wait(move || crate::shell::task::block_on(start))??;
                let store = self.app.state::<Mutex<Store>>();
                let mut store = store.lock().unwrap();
                if let Some(meta) = store.session(&id) {
                    store.save_session(SessionMeta { title: title.clone(), ..meta })?;
                }
                (id, Via::Start)
            }
            Target::Session { id, fresh, via } => {
                if *fresh {
                    self.fresh(id, None)?;
                }
                (id.clone(), *via)
            }
        };
        let mut tail = Tail::default();
        let mark = Sessions::look(&self.app, &session, &mut tail, |records, _| records.len()).unwrap_or(0);
        let (app, id, text, run, limit) = (self.app.clone(), session.clone(), launch.prompt.clone(), launch.run.clone(), launch.max_mode.clone());
        match via {
            Via::Start => {
                crate::shell::task::spawn(async move {
                    // A prompt that was refused leaves no record: its error is the run's.
                    if let Err(error) = ipc::send_run(app.clone(), id, text, run.clone(), limit).await {
                        let error = Some(ade_core::log::redact(&error));
                        let _ = crate::shell::task::spawn_blocking(move || app.state::<Automations>().job_ended(&app, &run, false, error)).await;
                    }
                });
            }
            Via::Steer | Via::Queue => {
                crate::client_access::within_limit(&app, &id, &limit)?;
                let action = if via == Via::Steer { SessionAction::Steer } else { SessionAction::Queue };
                wait(move || crate::shell::task::block_on(ipc::session_action(app, id, action, text)))??;
            }
        }
        // A steered prompt joins the turn that runs; any other waits for a turn to start after it.
        let queued = (via == Via::Queue).then(|| launch.prompt.clone());
        self.watch(launch.run.clone(), session.clone(), tail, Scan { cursor: mark, armed: via == Via::Steer, replied: false, error: None }, queued);
        Ok(Launched { session, queued: via == Via::Queue })
    }

    fn queues(&self, session: &str) -> bool {
        self.queues.lock().unwrap().contains(session)
    }

    fn full(&self, bot: &str) -> bool {
        crate::bots::full(&self.app, bot)
    }

    fn stop(&self, run: &str, session: &str, queued: bool) -> Result<(), String> {
        // A bot's job outlives its turns: it ends as a whole, with what it handed on.
        match crate::bots::stop_run(&self.app, run) {
            Ok(true) => return Ok(()),
            // Bots that do not read are no reason to let an ordinary run go on.
            Err(error) if self.bot_of(session).is_some_and(|bot| !bot.is_empty()) => return Err(error),
            _ => {}
        }
        // `watch` stops it when its turn comes; the one that runs now is not its own.
        if queued {
            return Ok(());
        }
        ipc::cancel_work(&self.app, session, |work| work == run)
    }

    fn settle(&self, session: &str) -> Result<(), String> {
        let store = self.app.state::<Mutex<Store>>();
        let mut store = store.lock().unwrap();
        let Some(meta) = store.session(session) else { return Ok(()) };
        // Pinned, snoozed, watching a pull request, archived or at work again: it stays where it is.
        if meta.section != Section::Active || meta.archived || meta.wake.is_some() || store.is_busy(session) {
            return Ok(());
        }
        store.save_session(SessionMeta { section: Section::Settled, unread: false, ..meta })
    }

    fn answer(&self, session: &str, question: &Question, choice: Option<&str>, reason: Option<&str>) -> Result<(), String> {
        let request: Value = serde_json::from_str(&question.id).map_err(|_| "The question's id does not read. Answer it in its thread.")?;
        let answer = reply(question, choice, reason)?;
        let (app, id) = (self.app.clone(), session.to_string());
        wait(move || crate::shell::task::block_on(async { ipc::answer(app.state::<Sessions>(), id, request, answer).await }))?
    }
}

/// The form answer for a choice, or the refusal that withdraws the question.
fn reply(question: &Question, choice: Option<&str>, reason: Option<&str>) -> Result<Value, String> {
    let Some(choice) = choice else { return Ok(json!({"action": "decline"})) };
    let field = question.field.as_ref().ok_or("This question is a form with more than one choice. Open its thread to answer it.")?;
    let mut content = Map::new();
    content.insert(field.clone(), Value::String(choice.to_string()));
    if let (Some(reason), Some(field)) = (reason, &question.reason_field) {
        content.insert(field.clone(), Value::String(reason.to_string()));
    }
    Ok(json!({"action": "accept", "content": content}))
}

fn choices(property: &Value) -> Vec<Choice> {
    let plain = |value: &Value| value.as_str().map(|value| Choice { value: value.to_string(), description: String::new(), require_reason: false });
    if let Some(values) = property["enum"].as_array() {
        return values.iter().filter_map(plain).collect();
    }
    property["oneOf"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|option| {
            let value = option["const"].as_str()?;
            let described = option["description"].as_str().or(option["title"].as_str().filter(|title| *title != value)).unwrap_or("");
            Some(Choice { value: value.to_string(), description: described.to_string(), require_reason: false })
        })
        .collect()
}

/// A session's question as the run shows it. A form with one choice, and at most its typed companion, can be
/// answered from the run; any other form names no field and is answered in the session.
pub fn question_of(request: &Value, message: &str, schema: &Value, now: u64) -> Question {
    let properties: Vec<(&String, &Value)> = schema["properties"].as_object().into_iter().flatten().collect();
    let picks: Vec<&(&String, &Value)> = properties.iter().filter(|(_, property)| !choices(property).is_empty()).collect();
    let single = match picks[..] {
        [(name, property)] => {
            let companion = |other: &String| COMPANIONS.iter().any(|suffix| *other == format!("{name}{suffix}"));
            properties
                .iter()
                .all(|(other, _)| other == name || companion(other))
                .then(|| ((*name).clone(), choices(property), properties.iter().find(|(other, _)| companion(other)).map(|(other, _)| (*other).clone())))
        }
        _ => None,
    };
    let (field, choices, reason_field) = match single {
        Some((field, choices, reason_field)) => (Some(field), choices, reason_field),
        None => (None, Vec::new(), None),
    };
    Question {
        id: request.to_string(),
        title: message.trim().to_string(),
        choices,
        links: Vec::new(),
        kind: None,
        field,
        reason_field,
        asked_at: now,
        expires_at: None,
        kind_label: None,
        answered_at: None,
        answer: None,
        reason: None,
    }
}

/// Where the reading of a session's records is: how many were read, and what the run's turn has done so far.
#[derive(Debug, PartialEq)]
struct Scan {
    cursor: usize,
    /// The run's turn has begun; records before that belong to the turn it waits behind.
    armed: bool,
    replied: bool,
    error: Option<String>,
}

#[derive(Debug, PartialEq)]
enum Seen {
    Started,
    Asked(Box<Question>),
    Answered(String),
    Ended { replied: bool, reply: Option<String>, error: Option<String> },
}

impl Scan {
    /// What the records after the cursor say about the run's turn, in order. Nothing follows an end. `dropped` of the
    /// session's records are missing before `records`, none that the cursor was not past.
    fn read(&mut self, records: &[Record], dropped: usize) -> Vec<Seen> {
        let mut seen = Vec::new();
        // A rewind made the list shorter: go on from its end.
        self.cursor = self.cursor.min(dropped + records.len());
        for record in &records[self.cursor - dropped..] {
            self.cursor += 1;
            match &record.event {
                Event::TurnStart if !self.armed => {
                    self.armed = true;
                    seen.push(Seen::Started);
                }
                _ if !self.armed => {}
                Event::AgentText { text } if !text.trim().is_empty() => self.replied = true,
                Event::Error { text } => self.error = Some(ade_core::log::redact(text)),
                Event::Question { request, message, schema } => seen.push(Seen::Asked(Box::new(question_of(request, message, schema, record.at)))),
                Event::Answered { request, .. } => seen.push(Seen::Answered(request.to_string())),
                Event::TurnEnd { stop_reason, .. } => {
                    let error = self.error.take().or_else(|| match stop_reason.as_str() {
                        "error" => Some("The turn ended with an error. Open the thread to see it.".to_string()),
                        "cancelled" => Some("The turn was stopped.".to_string()),
                        _ => None,
                    });
                    let reply = records[..self.cursor - dropped].iter().rev().take_while(|record| !matches!(record.event, Event::TurnStart)).find_map(|record| match &record.event {
                        Event::AgentText { text } if !text.trim().is_empty() => Some(text.clone()),
                        _ => None,
                    });
                    seen.push(Seen::Ended { replied: self.replied, reply, error });
                    return seen;
                }
                _ => {}
            }
        }
        seen
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scheduled_new_threads_refuse_unapproved_layout_before_opening_a_session() {
        let root = tempfile::tempdir().unwrap();
        let store = Store::open(&root.path().join("store")).unwrap();
        let target = root.path().join("project");
        std::fs::create_dir(&target).unwrap();
        let project = target.to_string_lossy();
        let text = "echo blocked > proof";
        std::fs::write(target.join("t3.json"), json!({"defaultThreadEnvMode":"worktree","worktreeLayout":{"create":text}}).to_string()).unwrap();
        assert!(ipc::unattended_mode(&store, &project).unwrap_err().contains("worktreeLayout.create"));
        assert!(store.sessions().is_empty() && !target.join("proof").exists());
        assert!(!ipc::unattended_mode(&store, "").unwrap());
        std::fs::write(target.join("t3.json"), json!({"defaultThreadEnvMode":"local","worktreeLayout":{"create":text}}).to_string()).unwrap();
        assert!(!ipc::unattended_mode(&store, &project).unwrap());
    }

    #[test]
    fn a_thread_that_waits_on_background_work_is_neither_idle_nor_settled() {
        let root = tempfile::tempdir().unwrap();
        let mut store = Store::open(root.path()).unwrap();
        store.save_session(SessionMeta { id: "s".into(), ..Default::default() }).unwrap();
        store.set_awaiting(["s".to_owned()].into());
        let (app, _requests) = crate::shell::app();
        app.manage(Mutex::new(store));
        app.manage(Sessions::default());
        app.manage(crate::bots::Bots::open(root.path()));
        let host = SessionHost::new(app.clone());
        let section = || app.state::<Mutex<Store>>().lock().unwrap().session("s").unwrap().section;
        assert_eq!(host.session("s"), SessionState::Awaiting);
        host.settle("s").unwrap();
        assert_eq!(section(), Section::Active);
        app.state::<Mutex<Store>>().lock().unwrap().set_awaiting(Default::default());
        assert_eq!(host.session("s"), SessionState::Idle);
        host.settle("s").unwrap();
        assert_eq!(section(), Section::Settled);
    }

    fn records(events: Vec<Event>) -> Vec<Record> {
        events.into_iter().enumerate().map(|(seq, event)| Record { seq: seq as u64, at: 100 + seq as u64, event }).collect()
    }

    fn text(text: &str) -> Event {
        Event::AgentText { text: text.into() }
    }

    fn end(reason: &str) -> Event {
        Event::TurnEnd { stop_reason: reason.into(), tokens: None }
    }

    fn scan(cursor: usize, armed: bool) -> Scan {
        Scan { cursor, armed, replied: false, error: None }
    }

    #[test]
    fn an_error_or_a_stop_is_the_turns_error_without_credentials() {
        let failed = records(vec![Event::TurnStart, Event::Error { text: "401 for key sk-ant-api03-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".into() }, end("error")]);
        let [Seen::Started, Seen::Ended { replied: false, error: Some(error), .. }] = &scan(0, false).read(&failed, 0)[..] else { panic!("an error was expected") };
        assert!(error.starts_with("401 for key") && !error.contains("AAAAAAAA"), "{error}");
        let bare = records(vec![Event::TurnStart, end("error")]);
        assert_eq!(scan(0, false).read(&bare, 0)[1], Seen::Ended { replied: false, reply: None, error: Some("The turn ended with an error. Open the thread to see it.".into()) });
        let stopped = records(vec![Event::TurnStart, text("half"), end("cancelled")]);
        assert_eq!(scan(0, false).read(&stopped, 0)[1], Seen::Ended { replied: true, reply: Some("half".into()), error: Some("The turn was stopped.".into()) });
        // After a rewind the list is shorter than what was read.
        assert!(scan(9, true).read(&bare, 0).is_empty());
    }

    #[test]
    fn a_run_reads_the_same_without_the_records_it_needs_no_more() {
        let user = |text: &str| Event::User { text: text.into(), attachments: Vec::new() };
        let asked = Event::Question { request: json!(7), message: "Which?".into(), schema: json!({}) };
        let before = [user("a"), Event::TurnStart, text("1"), end("end_turn"), user("b"), Event::TurnStart, text("2")];
        let mark = before.len();
        let steered = vec![user("run"), asked, end("end_turn")];
        let queued = vec![text("3"), end("end_turn"), user("run"), Event::TurnStart, text("4"), end("end_turn"), user("c"), Event::TurnStart];
        for (added, armed, said) in [(steered, true, "2"), (queued, false, "4")] {
            let all = records(before.iter().cloned().chain(added).collect());
            let dropped = unneeded(&all, mark);
            assert_eq!(dropped, 5);
            for first in mark..=all.len() {
                let (mut whole, mut rest) = (scan(mark, armed), scan(mark, armed));
                let seen = whole.read(&all[..first], 0);
                assert_eq!(rest.read(&all[dropped..first], dropped), seen);
                assert_eq!(at_work(&all[dropped..first], mark - dropped, "run"), at_work(&all[..first], mark, "run"));
                let last = if matches!(seen.last(), Some(Seen::Ended { .. })) { seen } else { rest.read(&all[dropped..], dropped) };
                assert!(matches!(last.last(), Some(Seen::Ended { reply: Some(reply), .. }) if reply == said), "{last:?}");
            }
        }
    }
}
