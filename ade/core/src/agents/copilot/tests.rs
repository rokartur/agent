//! The adapter against `fake_server.py`, which speaks the protocol of Copilot CLI 1's headless server.

use std::time::{Duration, Instant};

use super::account::{self, SignIn, Step};
use super::*;
use crate::agents::tests::block_on;
use crate::agents::{Abilities, abilities, known, side_turn};
use crate::event::Limits;

struct Lab {
    dir: tempfile::TempDir,
    command: Vec<String>,
    launch: Launch,
    events: async_channel::Receiver<Event>,
    sender: async_channel::Sender<Event>,
}

impl Lab {
    fn new(options: Value) -> Lab {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("server.py");
        std::fs::write(&script, include_str!("fake_server.py")).unwrap();
        let env = vec![("FAKE".to_string(), options.to_string()), ("FAKE_LOG".to_string(), dir.path().join("log").to_string_lossy().into_owned())];
        let (sender, events) = async_channel::unbounded();
        let command = ["python3", &script.to_string_lossy(), "--headless", "--stdio"].map(str::to_string).to_vec();
        Lab { dir, command, launch: Launch { env, ..Launch::default() }, events, sender }
    }

    fn cwd(&self) -> String {
        self.dir.path().to_string_lossy().into_owned()
    }

    fn start(&self, resume: &str) -> Result<Copilot, String> {
        block_on(start(&self.command, &self.launch, &self.cwd(), resume, self.sender.clone()))
    }

    /// Every event so far; the channel is read until `last` came.
    fn until(&self, last: impl Fn(&Event) -> bool) -> Vec<Event> {
        let mut seen = Vec::new();
        let started = Instant::now();
        loop {
            match self.events.try_recv() {
                Ok(event) => {
                    let ends = last(&event);
                    seen.push(event);
                    if ends {
                        return seen;
                    }
                }
                Err(_) => {
                    assert!(started.elapsed() < Duration::from_secs(10), "{seen:#?}");
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        }
    }

    fn rest(&self) -> Vec<Event> {
        std::iter::from_fn(|| self.events.try_recv().ok()).collect()
    }

    /// The params of each call of `method` the server got, answers of ADE's under the empty name.
    fn calls(&self, method: &str) -> Vec<Value> {
        let log = std::fs::read_to_string(self.dir.path().join("log")).unwrap_or_default();
        let messages = log.lines().filter_map(|line| serde_json::from_str::<Value>(line).ok());
        messages.filter(|message| message["method"].as_str().unwrap_or_default() == method).map(|message| message[if method.is_empty() { "result" } else { "params" }].clone()).collect()
    }

    fn called(&self, method: &str) -> Value {
        let started = Instant::now();
        loop {
            if let Some(call) = self.calls(method).pop() {
                return call;
            }
            assert!(started.elapsed() < Duration::from_secs(10), "{method} was never called");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

fn say(text: &str) -> Vec<Value> {
    vec![json!({"type": "text", "text": text})]
}

fn reply(events: &[Event]) -> String {
    events.iter().filter_map(|event| if let Event::AgentText { text } = event { Some(text.as_str()) } else { None }).collect()
}

fn option(copilot: &Copilot, id: &str) -> ConfigOption {
    let state = copilot.session.state.lock().unwrap();
    state.catalog.options(&state.picked).into_iter().find(|option| option.id == id).unwrap()
}

fn pick(copilot: &Copilot, id: &str, value: &str) -> Result<String, String> {
    let options = block_on(copilot.set_option(&option(copilot, id), value))?;
    Ok(options.into_iter().find(|option| option.id == id).unwrap().current)
}

/// Runs `prompt` on a thread of its own, so the test can act while the turn runs.
fn during<T>(copilot: &Copilot, prompt: &str, act: impl FnOnce() -> T) -> ((String, Option<Tokens>), T) {
    std::thread::scope(|scope| {
        let turn = scope.spawn(|| block_on(copilot.prompt(say(prompt))).unwrap());
        let acted = act();
        (turn.join().unwrap(), acted)
    })
}

fn picked(option: &str) -> Value {
    json!({"outcome": {"outcome": "selected", "optionId": option}})
}

fn asks(event: &Event) -> bool {
    matches!(event, Event::Permission { .. } | Event::Question { .. })
}

fn request(events: &[Event]) -> Value {
    match events.iter().rfind(|event| asks(event)) {
        Some(Event::Permission { request, .. } | Event::Question { request, .. }) => request.clone(),
        _ => panic!("{events:#?}"),
    }
}

#[test]
fn a_turn_streams_and_the_thread_learns_its_session_with_the_first_prompt() {
    let lab = Lab::new(json!({}));
    let copilot = lab.start("").unwrap();
    let opened = lab.rest();
    assert!(matches!(&opened[0], Event::Started { agent_session, resumed: false, version, .. } if agent_session.is_empty() && version == "1.2.3"), "{opened:#?}");
    assert!(opened.iter().any(|event| matches!(event, Event::Commands { commands, .. } if commands.iter().map(|command| command.name.as_str()).eq(["compact", "review", "ship"]))));
    let (reason, tokens) = block_on(copilot.prompt(say("hello"))).unwrap();
    assert_eq!((reason.as_str(), tokens), ("end_turn", Some(Tokens { input: 30, output: 5, cached: 60, total: 105 })));
    let turn = lab.rest();
    let id = copilot.session.id().to_string();
    assert!(turn.iter().any(|event| matches!(event, Event::Started { agent_session, .. } if *agent_session == id)));
    assert!(turn.iter().any(|event| matches!(event, Event::Config { .. })), "a start without pickers would leave the thread without them");
    assert_eq!(reply(&turn), "Hi.\n\nThere.", "what was streamed is not shown again, and a draft never");
    assert!(turn.iter().any(|event| matches!(event, Event::Thought { text } if text == "Hm.")));
    assert!(turn.iter().any(|event| matches!(event, Event::ToolUpdate { status: Some(status), .. } if status == "completed")));
    assert!(turn.iter().any(|event| matches!(event, Event::Usage { used: 105, size: 1000, .. })));

    block_on(copilot.prompt(say("again"))).unwrap();
    assert!(!lab.rest().iter().any(|event| matches!(event, Event::Started { .. })), "once is enough");
    let sent = lab.calls("session.send");
    assert_ne!(sent[0]["clientTurnId"], sent[1]["clientTurnId"]);
    assert_eq!(copilot.checkpoint(), Some((id, sent[1]["clientTurnId"].as_str().unwrap().to_string())));
}

#[test]
fn a_message_sent_into_a_turn_joins_it_and_one_that_came_too_late_does_not_hold_it() {
    let lab = Lab::new(json!({}));
    let copilot = lab.start("").unwrap();
    assert_eq!(block_on(copilot.steer("x")), Ok(false), "no turn runs");
    let ((reason, _), ()) = during(&copilot, "wait", || {
        lab.called("session.send");
        assert_eq!(block_on(copilot.steer("left")), Ok(true));
    });
    assert_eq!((reason.as_str(), reply(&lab.rest()).as_str()), ("end_turn", "steered: left"));
    let [prompt, steer] = lab.calls("session.send").try_into().unwrap();
    assert_eq!(steer["clientTurnId"], format!("{}/steer/1", prompt["clientTurnId"].as_str().unwrap()));

    let ((reason, _), ()) = during(&copilot, "wait", || {
        while lab.calls("session.send").len() < 3 {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(block_on(copilot.steer("late")), Ok(true));
    });
    assert_eq!(reason, "end_turn");
}

#[test]
fn stop_ends_the_turn_its_questions_and_its_background_work() {
    let lab = Lab::new(json!({}));
    let copilot = lab.start("").unwrap();
    block_on(copilot.prompt(say("agents"))).unwrap();
    copilot.read_background().unwrap();
    let ((reason, _), ()) = during(&copilot, "path", || {
        lab.until(asks);
        copilot.cancel().unwrap();
    });
    assert_eq!(reason, "cancelled");
    assert!(lab.rest().iter().any(|event| matches!(event, Event::Answered { answer, .. } if answer.is_null())));
    assert_eq!(lab.called("session.permissions.handlePendingPermissionRequest")["result"]["kind"], "user-not-available");
    assert_eq!(lab.called("session.tasks.cancel")["id"], "w");
    lab.called("session.abort");
    assert_eq!(lab.calls("session.abort").len(), 1);
}

fn ends(event: &Event) -> bool {
    matches!(event, Event::TurnEnd { .. })
}

fn starts(event: &Event) -> bool {
    matches!(event, Event::TurnStart)
}

fn woke(event: &Event) -> bool {
    matches!(event, Event::AgentText { text } if text.ends_with("ke."))
}

#[test]
fn what_copilot_does_by_itself_is_a_turn_the_user_can_stop() {
    let lab = Lab::new(json!({}));
    let copilot = lab.start("").unwrap();
    block_on(copilot.prompt(say("wake"))).unwrap();
    let seen = lab.until(ends);
    let own = &seen[seen.iter().position(starts).unwrap()..];
    assert_eq!(reply(own), "Woke.");
    assert!(matches!(own.last(), Some(Event::TurnEnd { stop_reason, tokens: Some(tokens) }) if stop_reason == "end_turn" && tokens.total == 8));

    block_on(copilot.prompt(say("wakes"))).unwrap();
    lab.until(woke);
    assert!(copilot.works_alone());
    copilot.cancel().unwrap();
    assert!(matches!(lab.until(ends).last(), Some(Event::TurnEnd { stop_reason, .. }) if stop_reason == "cancelled"));
    assert_eq!(lab.calls("session.abort").len(), 1);
    assert!(!copilot.works_alone());

    block_on(copilot.prompt(say("wakes"))).unwrap();
    lab.until(woke);
    drop(copilot.close());
    lab.until(ends);
}

#[test]
fn a_turn_of_copilots_own_never_runs_into_one_the_thread_shows() {
    let lab = Lab::new(json!({}));
    let copilot = lab.start("").unwrap();
    copilot.begin_turn();
    block_on(copilot.prompt(say("wakes"))).unwrap();
    assert!(!lab.until(woke).iter().any(starts), "the thread has not ended the prompt's turn yet");
    copilot.end_turn();
    lab.until(starts);

    copilot.begin_turn();
    assert!(ends(&lab.until(ends)[0]), "the next prompt takes the turn over");
    block_on(copilot.prompt(say("hello"))).unwrap();
    copilot.end_turn();
    assert!(!lab.rest().iter().any(|event| starts(event) || ends(event)));
}

#[test]
fn what_is_asked_outside_a_prompts_turn_can_be_answered() {
    let lab = Lab::new(json!({}));
    let copilot = lab.start("").unwrap();
    block_on(copilot.prompt(say("asks-later"))).unwrap();
    let asked = lab.until(asks);
    assert!(asked.iter().any(starts));
    copilot.answer(&request(&asked), &picked("accept")).unwrap();
    assert!(matches!(lab.until(ends).last(), Some(Event::TurnEnd { stop_reason, .. }) if stop_reason == "end_turn"));
    assert_eq!(lab.called("session.permissions.handlePendingPermissionRequest")["result"]["kind"], "approve-once");

    block_on(copilot.prompt(say("asks-later"))).unwrap();
    lab.until(asks);
    copilot.begin_turn();
    during(&copilot, "hello", || {
        let again = lab.until(asks);
        assert!(again.iter().any(ends), "the thread closes what was asked before a message, so it is asked again");
        copilot.answer(&request(&again), &picked("accept")).unwrap();
    });
    copilot.end_turn();

    let ((reason, _), ()) = during(&copilot, "asks-before", || {
        let asked = lab.until(|event| matches!(event, Event::AgentText { text } if text.ends_with("ne.")));
        std::thread::sleep(Duration::from_millis(100));
        assert!(copilot.session.state.lock().unwrap().turn.is_some(), "the turn stays open for the answer");
        copilot.answer(&request(&asked), &picked("accept")).unwrap();
    });
    assert_eq!(reason, "end_turn");
}

#[test]
fn a_message_of_a_stopped_turn_never_joins_the_next_one() {
    let lab = Lab::new(json!({}));
    let copilot = lab.start("").unwrap();
    let ((reason, _), ()) = during(&copilot, "wait", || {
        lab.called("session.send");
        assert_eq!(block_on(copilot.steer("held")), Ok(true));
        copilot.cancel().unwrap();
    });
    assert_eq!(reason, "cancelled");
    lab.rest();
    assert_eq!(block_on(copilot.prompt(say("next"))).unwrap().0, "end_turn");
    let seen = lab.rest();
    assert_eq!(reply(&seen), "read: next");
    assert!(!seen.iter().any(starts));
    let log = std::fs::read_to_string(lab.dir.path().join("log")).unwrap();
    let sent = log.lines().position(|line| line.contains("\"next\"")).unwrap();
    assert_eq!(log.lines().take(sent).filter(|line| line.contains("session.abort")).count(), 2);
}

#[test]
fn a_message_waits_for_the_prompt_and_does_not_stand_in_for_it() {
    let lab = Lab::new(json!({}));
    let copilot = lab.start("").unwrap();
    lab.until(|event| matches!(event, Event::Limits { .. }));
    assert!(copilot.session.open_turn(Turn::new("first", false).0));
    assert_eq!(block_on(copilot.steer("x")), Ok(false), "the prompt is still being written out");
    drop(copilot.session.send("send", json!({"prompt": "x", "clientTurnId": "first/steer/1"})));
    let early = lab.until(|event| matches!(event, Event::AgentText { text } if text.contains(": x") || text.ends_with(" x")));
    assert!(!early.iter().any(|event| matches!(event, Event::Started { .. })));
    drop(copilot.session.send("send", json!({"prompt": "wait", "clientTurnId": "first"})));
    lab.until(|event| matches!(event, Event::Started { agent_session, .. } if !agent_session.is_empty()));
}

#[test]
fn two_commands_at_once_are_each_allowed_once() {
    let lab = Lab::new(json!({}));
    let copilot = lab.start("").unwrap();
    during(&copilot, "paths", || {
        for _ in 0..2 {
            copilot.answer(&request(&lab.until(asks)), &picked("accept")).unwrap();
        }
        while lab.calls("session.permissions.handlePendingPermissionRequest").len() < 4 {
            if lab.rest().iter().any(asks) {
                copilot.cancel().unwrap();
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    });
    let settled = lab.calls("session.permissions.handlePendingPermissionRequest");
    assert!(settled.iter().all(|call| call["result"]["kind"] == "approve-once"), "both were shown with their paths: {settled:?}");
}

#[test]
fn a_stop_before_copilot_read_the_prompt_waits_for_it() {
    let lab = Lab::new(json!({}));
    let copilot = lab.start("").unwrap();
    let (turn, ended) = Turn::new("early", false);
    copilot.session.state.lock().unwrap().turn = Some(turn);
    copilot.cancel().unwrap();
    assert!(lab.calls("session.abort").is_empty(), "Copilot ignores an abort without a prompt");
    drop(copilot.session.send("send", json!({"prompt": "wait", "clientTurnId": "early"})));
    assert_eq!(block_on(ended.recv()).unwrap().reason, "cancelled");
}

#[test]
fn a_thread_resumes_its_session_once_no_other_client_has_it() {
    let lab = Lab::new(json!({"busy": 2}));
    let _copilot = lab.start("old").unwrap();
    assert!(matches!(&lab.rest()[0], Event::Started { agent_session, resumed: true, .. } if agent_session == "old"));
    let resumed = lab.called("session.resume");
    assert_eq!((&resumed["sessionId"], &resumed["suppressResumeEvent"]), (&json!("old"), &json!(true)));
    assert_eq!(Lab::new(json!({"busy": 99})).start("old").err().unwrap(), IN_USE);
    let gone = Lab::new(json!({"fails": {"session.resume": "Session not found: old"}}));
    assert_eq!(gone.start("old").err().unwrap(), MISSING_SESSION);
}

#[test]
fn a_rewind_and_a_fork_copy_the_conversation_up_to_their_turn() {
    for (run, until) in [("one", json!("event-two")), ("three", Value::Null)] {
        let mut lab = Lab::new(json!({}));
        lab.launch.copilot_fork = Some(("source".into(), run.into()));
        let _copilot = lab.start("").unwrap();
        let forked = lab.called("sessions.fork");
        assert_eq!((&forked["sessionId"], &forked["toEventId"]), (&json!("source"), &until), "{run}");
        assert_eq!(lab.called("session.detach")["sessionId"], "source");
        let resumed: Vec<Value> = lab.calls("session.resume").iter().map(|call| call["sessionId"].clone()).collect();
        assert_eq!(resumed, ["source", "copy"]);
        assert!(lab.calls("session.history.truncate").is_empty(), "the source keeps its turns");
        assert!(matches!(&lab.rest()[0], Event::Started { agent_session, .. } if agent_session == "copy"));
    }
    let mut lab = Lab::new(json!({}));
    lab.launch.copilot_fork = Some(("source".into(), "unknown".into()));
    assert!(lab.start("").err().unwrap().contains("could not find this turn"));
}

#[test]
fn compact_runs_in_copilot_and_says_why_it_could_not() {
    let lab = Lab::new(json!({}));
    let copilot = lab.start("").unwrap();
    block_on(copilot.prompt(say("hello"))).unwrap();
    let run = copilot.checkpoint();
    lab.rest();
    assert_eq!(block_on(copilot.prompt(say("/compact keep the plan"))).unwrap().0, "end_turn");
    assert_eq!(lab.called("session.history.compact")["customInstructions"], "keep the plan");
    lab.until(|event| matches!(event, Event::Compacted));
    assert_eq!(copilot.checkpoint(), run, "a fork after it goes on behind the last prompt");

    let refused = Lab::new(json!({"compacts": false}));
    assert_eq!(block_on(refused.start("").unwrap().prompt(say("/compact"))).unwrap().0, "error");
    refused.until(|event| matches!(event, Event::Error { text } if text == "GitHub Copilot could not compact this conversation."));
    let nothing = Lab::new(json!({"fails": {"session.history.compact": "Nothing to compact"}}));
    assert_eq!(block_on(nothing.start("").unwrap().prompt(say("/compact"))).unwrap().0, "end_turn");
}

#[test]
fn the_user_answers_for_a_command_once_and_a_file_they_attached_needs_no_answer() {
    let lab = Lab::new(json!({}));
    let copilot = lab.start("").unwrap();
    let settled = || lab.calls("session.permissions.handlePendingPermissionRequest");
    let ((reason, _), ()) = during(&copilot, "path", || {
        let asked = lab.until(asks);
        copilot.answer(&request(&asked), &picked("accept")).unwrap();
        assert!(copilot.answer(&request(&asked), &picked("accept")).is_err(), "answered once");
    });
    assert_eq!(reason, "end_turn");
    let [path, command] = settled().try_into().unwrap();
    assert_eq!(path["decisionContext"]["source"], "human_response");
    assert_eq!((&command["requestId"], &command["result"]["kind"]), (&json!("p2"), &json!("approve-once")));
    assert!(!lab.rest().iter().any(asks), "the command was shown with its path");

    let file = lab.dir.path().join("notes.txt");
    std::fs::write(&file, "x").unwrap();
    std::thread::scope(|scope| {
        let blocks = vec![json!({"type": "text", "text": "read"}), json!({"type": "resource_link", "uri": format!("file://{}", file.display())})];
        let turn = scope.spawn(|| block_on(copilot.prompt(blocks)).unwrap());
        let asked = lab.until(asks);
        assert!(matches!(asked.last(), Some(Event::Permission { title, .. }) if title == "Read /etc/hosts"), "only the file nobody attached is asked about");
        copilot.answer(&request(&asked), &picked("decline")).unwrap();
        turn.join().unwrap();
    });
    assert_eq!(settled().pop().unwrap()["result"]["kind"], "reject");
}

#[test]
fn an_access_opens_the_projects_own_commands_only_when_it_is_full() {
    let lab = Lab::new(json!({}));
    let copilot = lab.start("").unwrap();
    let opened = lab.called("session.create");
    assert_eq!((&opened["permissions"]["mode"], &opened["hooks"]["enableRepositoryHooks"], &opened["mcp"]["disabledServers"]), (&json!("manual"), &json!(false), &json!(["theirs"])));
    assert_eq!(lab.called("session.permissions.configure")["paths"]["includeTempDirectory"], false);
    assert_eq!(pick(&copilot, "mode", "accept-edits").unwrap(), "accept-edits");
    assert!(lab.calls("session.mcp.enable").is_empty());
    assert_eq!(pick(&copilot, "mode", "full-access").unwrap(), "full-access");
    assert_eq!(lab.called("session.mcp.enable")["serverName"], "theirs");
    let withheld = lab.calls("session.mcp.disable").len();
    assert_eq!(pick(&copilot, "mode", "ask").unwrap(), "ask");
    assert_eq!(lab.calls("session.mcp.disable").len(), withheld + 1, "and closes them again");

    let company = Lab::new(json!({"forbids": ["allow-all"]}));
    let copilot = company.start("").unwrap();
    assert_eq!(pick(&copilot, "mode", "full-access").unwrap(), "ask");
    assert!(company.calls("session.mcp.enable").is_empty());
    assert!(company.rest().iter().any(|event| matches!(event, Event::Notice { text } if text == NO_ACCESS_MODE)));
}

#[test]
fn a_plan_waits_for_the_user_and_ends_in_an_access_that_asks() {
    let lab = Lab::new(json!({}));
    let copilot = lab.start("").unwrap();
    pick(&copilot, "mode", "full-access").unwrap();
    assert_eq!(pick(&copilot, "mode", "plan").unwrap(), "plan");
    assert_eq!((lab.called("session.mode.set")["mode"].as_str(), lab.calls("session.permissions.setMode").pop().unwrap()["mode"].as_str()), (Some("plan"), Some("manual")));
    for (answer, approved, mode) in [("decline", false, "plan"), ("accept", true, "ask")] {
        lab.rest();
        during(&copilot, "plan", || {
            let asked = lab.until(asks);
            assert!(asked.iter().any(|event| matches!(event, Event::ToolCall { kind, input, .. } if kind == "switch_mode" && input["plan"] == "Do it")));
            copilot.answer(&request(&asked), &picked(answer)).unwrap();
        });
        let result = lab.calls("").pop().unwrap();
        assert_eq!((&result["approved"], result["selectedAction"].as_str()), (&json!(approved), approved.then_some("interactive")));
        assert!(lab.rest().iter().any(|event| matches!(event, Event::Mode { id } if id == mode)));
    }
}

#[test]
fn a_question_goes_back_with_the_choice() {
    let lab = Lab::new(json!({}));
    let copilot = lab.start("").unwrap();
    let (_, seen) = during(&copilot, "question", || {
        let asked = lab.until(asks);
        copilot.answer(&request(&asked), &json!({"action": "accept", "content": {"answer": "b"}})).unwrap();
        lab.until(|event| matches!(event, Event::AgentText { text } if text.ends_with("b\"") || text.contains('b')))
    });
    assert!(!seen.is_empty());
    assert_eq!(lab.calls("").pop().unwrap()["wasFreeform"], false);
}

#[test]
fn a_background_subagent_has_a_row_and_its_tools_show_under_its_call() {
    let lab = Lab::new(json!({}));
    let copilot = lab.start("").unwrap();
    block_on(copilot.prompt(say("agents"))).unwrap();
    let seen = lab.until(|event| matches!(event, Event::Background { .. }));
    let rows: Vec<&Event> = seen.iter().filter(|event| matches!(event, Event::Agents { .. })).collect();
    assert!(matches!(rows[0], Event::Agents { id, status, agents, .. } if id == "task" && status == "running" && agents[0].label == "Explore"));
    assert!(matches!(rows[1], Event::Agents { status, agents, .. } if status == "completed" && agents[0].steps == 1 && agents[0].result == "Found it" && agents[0].ended.is_some()));
    assert!(seen.iter().any(|event| matches!(event, Event::ToolCall { id, parent, .. } if id == "inner" && parent == "task")));
    assert_eq!(reply(&seen), "", "a subagent's words are not the thread's");
    assert!(matches!(seen.last(), Some(Event::Background { running }) if *running == ["w"]), "a shell its call waits for is no background work");
}

#[test]
fn a_custom_agent_keeps_the_model_of_the_thread() {
    let lab = Lab::new(json!({}));
    let copilot = lab.start("").unwrap();
    assert_eq!(pick(&copilot, "model", "auto").unwrap(), "auto");
    pick(&copilot, "model", "gpt").unwrap();
    assert_eq!(pick(&copilot, "agent", "reviewer").unwrap(), "reviewer");
    assert_eq!(lab.called("session.agent.select")["name"], "reviewer");
    let switched = lab.calls("session.model.switchTo");
    assert_eq!((switched.len(), &switched[2]["modelId"]), (3, &json!("gpt")));
    let agents = option(&copilot, "agent");
    assert!(block_on(copilot.set_option(&agents, "gone")).unwrap_err().contains("no GitHub Copilot agent named \"gone\""));
    pick(&copilot, "agent", "default").unwrap();
    assert_eq!(lab.calls("session.agent.deselect").len(), 1);
}

#[test]
fn an_error_ends_the_turn_unless_copilot_goes_on() {
    let lab = Lab::new(json!({}));
    let copilot = lab.start("").unwrap();
    lab.until(|event| matches!(event, Event::Limits { .. }));
    assert_eq!(block_on(copilot.prompt(say("recover"))).unwrap().0, "end_turn");
    assert!(!lab.rest().iter().any(|event| matches!(event, Event::Error { .. })));
    assert_eq!(block_on(copilot.prompt(say("fail"))).unwrap().0, "error");
    let failed = lab.rest();
    assert!(failed.iter().any(|event| matches!(event, Event::Error { text } if text == "No allowance left\nhttps://github.com/upgrade")));
    assert!(failed.iter().any(|event| matches!(event, Event::Limits { limits: Limits { reached: true, windows, .. } } if windows[0].used == 25.)));
    block_on(copilot.prompt(say("signed-out"))).unwrap();
    assert!(lab.rest().iter().any(|event| matches!(event, Event::Error { text } if text == NOT_SIGNED_IN)));
    assert_eq!(block_on(copilot.prompt(say("blocked"))).unwrap().0, "error");
    assert_eq!(block_on(copilot.prompt(say("full"))).unwrap_err(), "Context window exceeded");
}

#[test]
fn a_command_is_written_out_by_copilot_and_the_to_do_list_follows() {
    let lab = Lab::new(json!({}));
    let copilot = lab.start("").unwrap();
    block_on(copilot.prompt(say("/review the diff"))).unwrap();
    assert_eq!(lab.calls("session.send").pop().unwrap()["prompt"], "expanded review: the diff");
    block_on(copilot.prompt(say("/quit now"))).unwrap();
    assert_eq!(lab.calls("session.send").pop().unwrap()["prompt"], "/quit now", "a command of the CLI's own screen stays text");
    lab.rest();
    assert_eq!(block_on(copilot.prompt(say("/ship"))).unwrap().0, "end_turn");
    assert_eq!((reply(&lab.rest()).as_str(), lab.calls("session.send").len()), ("Name a topic.", 2));
    block_on(copilot.prompt(say("todos"))).unwrap();
    let plan = lab.until(|event| matches!(event, Event::Plan { .. }));
    assert!(
        matches!(plan.last(), Some(Event::Plan { entries }) if entries.iter().map(|entry| (entry.content.as_str(), entry.status.as_str())).eq([("First", "completed"), ("Second", "in_progress")]))
    );
}

#[test]
fn a_side_turn_has_no_tools_and_leaves_no_session() {
    let lab = Lab::new(json!({}));
    let answer = block_on(side_turn(&(lab.command.clone(), lab.launch.clone()), &lab.cwd(), "Name this".into(), std::future::pending()));
    assert_eq!(answer.unwrap(), "read: Name this");
    let opened = lab.called("session.create");
    assert_eq!((&opened["tools"]["availableTools"], &opened["mcp"]["disabledServers"]), (&json!([]), &json!(["github-mcp-server", "mine"])));
    assert_eq!(lab.calls("session.delete")[0]["sessionId"], opened["sessionId"]);
}

#[test]
fn a_cli_of_another_protocol_is_named_and_an_older_handshake_is_tried() {
    assert_eq!(Lab::new(json!({"protocol": 3})).start("").err().unwrap(), INCOMPATIBLE);
    assert!(Lab::new(json!({"fails": {"connect": "Unhandled method connect"}})).start("").is_ok());
}

#[test]
fn a_sign_in_ends_on_the_new_account_and_keeps_the_token_in_copilot() {
    let flow = json!([{"kind": "open-url", "url": "https://github.com/login/oauth"}, {"kind": "plaintext-consent-required"}, {"kind": "completed", "account": {"accountId": "two"}}]);
    let lab = Lab::new(json!({"flow": flow}));
    let begin = |lab: &Lab, host: Option<&str>| block_on(SignIn::begin(&lab.command, &lab.launch, &lab.cwd(), host));
    let sign_in = begin(&lab, None).unwrap();
    assert_eq!(block_on(sign_in.advance(None)).unwrap(), Step::Open { url: "https://github.com/login/oauth".into() });
    assert_eq!(block_on(sign_in.advance(None)).unwrap(), Step::PlainFile);
    assert_eq!(block_on(sign_in.advance(Some(true))).unwrap(), Step::Done { account: "two".into() });
    assert_eq!(lab.calls("account.authenticate.advance")[2]["allowPlaintext"], true);
    block_on(sign_in.select("two")).unwrap();
    assert_eq!(lab.called("session.account.setActive")["accountId"], "two");
    assert_eq!(lab.calls("session.delete").len(), 1);

    let company = Lab::new(
        json!({"auth": {"isAuthenticated": false}, "flow": [{"kind": "device-code", "verificationUri": "https://acme.ghe.com/login/device", "userCode": "AB-12"}, {"kind": "failed", "reason": "tenant-denied", "message": "x"}]}),
    );
    let sign_in = begin(&company, Some("acme.ghe.com")).unwrap();
    assert_eq!(company.called("account.authenticate.begin"), json!({"kind": "gitHubEnterpriseCloud", "host": "acme.ghe.com", "method": "web"}));
    assert_eq!(block_on(sign_in.advance(None)).unwrap(), Step::Code { url: "https://acme.ghe.com/login/device".into(), code: "AB-12".into() });
    assert_eq!(block_on(sign_in.advance(None)).unwrap_err(), "Your company does not allow this sign-in.");
    block_on(sign_in.select("two")).unwrap();
    assert!(company.calls("session.account.setActive").is_empty(), "nobody was signed in before");

    let hostile = Lab::new(json!({"flow": [{"kind": "open-url", "url": "file:///etc/passwd"}]}));
    assert!(block_on(begin(&hostile, None).unwrap().advance(None)).unwrap_err().contains("invalid sign-in link"));
}

#[test]
fn a_check_reads_the_account_and_signing_out_says_what_is_left() {
    let check = |options: Value| {
        let lab = Lab::new(options);
        block_on(account::probe(&lab.command, &lab.launch, &lab.cwd(), Duration::from_secs(20), true)).unwrap()
    };
    let found = check(json!({}));
    assert_eq!((found.version.as_str(), found.login.as_str(), found.plan.as_str(), found.signed_in, found.own_login), ("1.2.3", "octo", "Copilot Pro", true, true));
    assert_eq!(found.models.iter().map(|model| model.value.as_str()).collect::<Vec<_>>(), ["auto", "gpt"]);
    assert_eq!(found.limits.unwrap().windows[0].used, 25.);
    assert!(!check(json!({"auth": {"isAuthenticated": false}})).signed_in);
    let refused = check(json!({"models": [], "user": {"chat_enabled": false}})).refused;
    assert_eq!(refused, "This GitHub account cannot use GitHub Copilot. Check your plan, or ask your company for access.");

    let out = |options: Value| {
        let lab = Lab::new(options);
        block_on(account::sign_out(&lab.command, &lab.launch, &lab.cwd())).map(|()| lab.calls("account.logoutCurrent").len())
    };
    assert_eq!(out(json!({})), Ok(1));
    assert!(out(json!({"auth": {"isAuthenticated": true, "authType": "gh-cli"}})).unwrap_err().contains("GitHub CLI"));
    assert!(out(json!({"fails": {"account.logoutCurrent": "keyring: no service for ghu_secret"}})).unwrap_err().starts_with("GitHub Copilot cannot remove its saved login"));
    assert_eq!(out(json!({"fails": {"account.logoutCurrent": "ghu_secret"}})).unwrap_err(), "GitHub Copilot could not sign out. Try again.");
}

#[test]
fn a_thread_from_before_keeps_speaking_acp_and_a_new_one_gets_the_server() {
    let acp = ACP.map(str::to_string);
    let server = COMMAND.map(str::to_string);
    assert_eq!(known(&acp).unwrap().name, "GitHub Copilot");
    assert_eq!(known(&server).unwrap().name, "GitHub Copilot");
    assert!(!speaks(&acp) && speaks(&server));
    assert!(same_agent(&acp, &server) && !same_agent(&acp, &["codex".to_string()]));
    assert!(abilities(&acp).replays);
    assert_eq!(abilities(&server), Abilities { in_terminal: false, replays: false, side_turns: true, chat: None });

    let own = |command: &[&str]| command.iter().map(|arg| arg.to_string()).collect::<Vec<_>>();
    let line = |own: &[String], command: &[String]| with_transport(own, command).join(" ");
    for set in [own(&["/opt/copilot", "--acp"]), own(&["/opt/copilot"]), own(&["/opt/copilot", "--headless", "--stdio"])] {
        assert_eq!(line(&set, &acp), "/opt/copilot --acp");
        assert_eq!(line(&set, &server), "/opt/copilot --headless --no-auto-update --stdio");
    }
    assert_eq!(line(&own(&["my-bridge", "stdio"]), &server), "my-bridge stdio");
}

#[test]
fn copilot_gets_no_token_of_the_apps_and_never_its_own_approval_switch() {
    let launch = Launch { env: vec![("GH_TOKEN".into(), "mine".into()), ("copilot_assisted_approval".into(), "1".into())], ..Launch::default() };
    let names: Vec<String> = environment(&launch).into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["GH_TOKEN", "COPILOT_RUNTIME_PROCESS_FILE_LOGGING"], "a token of the provider's settings is the user's choice");
    assert!(WITHHELD_ENV.contains(&"GH_TOKEN") && WITHHELD_ENV.contains(&"GITHUB_TOKEN"));
}
