//! Real request framing, admission and revocation against local, inert handlers. No process or network.
use super::*;
use crate::client_access::{Kinds, Row};

const LIST: Row = Row { name: "widgets_list", scope: Scope::Read, names: Names::None, kinds: Kinds::DEVICE_AND_AGENT };
const SET: Row = Row { name: "widget_set", scope: Scope::Operate, names: Names::None, kinds: Kinds::AGENT };
const EDIT: Row = Row { name: "widget_apply_edits", scope: Scope::Operate, names: Names::None, kinds: Kinds::DEVICE };
const OPEN: Row = Row { name: "terminal_open", scope: Scope::Terminal, names: Names::Id, kinds: Kinds::DEVICE };

#[derive(Default)]
struct Module {
    rows: Vec<Row>,
    events: Vec<(&'static str, Scope)>,
    calls: Mutex<Vec<String>>,
    ended: Mutex<Vec<String>>,
}

impl Methods for Module {
    fn rows(&self) -> Vec<Row> {
        self.rows.clone()
    }

    fn events(&self) -> Vec<(&'static str, Scope)> {
        self.events.clone()
    }

    fn call(&self, caller: &Caller<'_>, name: &str, _: Value) -> Result<Reply, Failure> {
        self.calls.lock().unwrap().push(name.to_string());
        assert!(caller.shared("open") && !caller.shared("secret"));
        Ok(Reply::Json(json!({"method":name,"id":caller.client().id,"kind":caller.kind(),"encrypted":caller.encrypted(),"local":caller.loopback()})))
    }

    fn lost(&self, what: &Lost<'_>) {
        self.ended.lock().unwrap().push(match what {
            Lost::Client { id } => id.to_string(),
            Lost::Scope(scope) => scope.name().into(),
            Lost::Access => "access".into(),
        });
    }
}

fn install(lab: &Lab) -> Arc<Module> {
    let module = Arc::new(Module { rows: vec![LIST, SET, EDIT, OPEN], events: vec![("widgets", Scope::Read)], ..Module::default() });
    lab.context.extensions.extend(module.clone()).unwrap();
    module
}

fn terminal(lab: &Lab) -> (String, String) {
    lab.context.set_terminals(true, true).unwrap();
    let ticket = lab.context.access.lock().unwrap().pair_terminal("Browser", None, true, NOW).unwrap();
    let code = ticket.code().expose();
    assert_eq!(lab.send(request("POST", "pair").json(json!({"code":code,"bearer":true}))).0, 403);
    let (status, body, response) = lab.send(request("POST", "pair").json(json!({"code":code})));
    assert_eq!(status, 200);
    assert!(body["result"].get("token").is_none());
    let methods = body["result"]["methods"].as_array().unwrap();
    assert!(methods.contains(&json!("terminal_open")));
    assert!(!methods.contains(&json!("send_prompt")));
    let cookie = response.header("Set-Cookie").unwrap();
    assert!(cookie.contains("HttpOnly") && cookie.contains("SameSite=Strict"));
    (cookie.split(';').next().unwrap().to_string(), body["result"]["client"]["id"].as_str().unwrap().into())
}

fn outside(lab: &Lab, scopes: &[Scope]) -> (Client, String) {
    let code = lab.code_as("agent", scopes);
    let (client, token) = lab.context.access.lock().unwrap().redeem(&code, "", "agent", &Via::Loopback, NOW).unwrap();
    (client, token.expose().to_string())
}

fn test_gate<'a>(lab: &'a Lab, kind: &'static str) -> Gate<'a> {
    Gate { context: &lab.context, via: &Via::Loopback, kind, generation: lab.context.generation.load(Ordering::Acquire), origin: "http://127.0.0.1:4000".into(), owner: false }
}

#[test]
fn a_terminal_stream_rechecks_revocation_expiry_and_reconfiguration_before_writing() {
    for loss in ["revoked", "expired", "reconfigured", "terminals"] {
        let lab = Lab::new();
        let module = install(&lab);
        let (cookie, id) = terminal(&lab);
        let gate = test_gate(&lab, "");
        let mut wire = std::io::Cursor::new(request("GET", "x/test").cookie(&cookie).wire());
        let client = gate.client(&http::read_head(&mut wire).unwrap()).unwrap();
        let context = lab.context.clone();
        let clock = lab.clock.clone();
        let Outcome::Stream { write, .. } = gate
            .stream(&client, Scope::Terminal, "text/event-stream", vec![], move |out| {
                out.write_all(b"allowed").unwrap();
                match loss {
                    "revoked" => {
                        assert!(context.access.lock().unwrap().revoke(&id, NOW).unwrap());
                        context.drop_client(&id, End::Revoked);
                    }
                    "expired" => {
                        clock.fetch_add(model::IDLE_LIFE_MS, Ordering::Relaxed);
                        context.sweep();
                    }
                    "reconfigured" => context.reconfigured(),
                    _ => context.set_terminals(false, false).unwrap(),
                }
                assert_eq!(out.write_all(b"forbidden").unwrap_err().kind(), std::io::ErrorKind::PermissionDenied);
                assert!(out.flush().is_err());
            })
            .unwrap()
        else {
            panic!("expected a terminal stream")
        };
        let mut writes = Vec::new();
        write(&mut writes);
        assert_eq!(writes, b"allowed");
        assert!(!module.ended.lock().unwrap().is_empty());
    }
}

#[test]
fn an_outside_answer_stays_question_content_and_cannot_turn_into_an_approval_or_mode_change() {
    let lab = Lab::new();
    let (writer, _) = outside(&lab, &[Scope::Read, Scope::Operate]);
    let gate = test_gate(&lab, "agent");
    let fields = json!({"branch":"main","outcome":{"outcome":"selected","optionId":"allow"}});
    gate.call(&writer, "answer", json!({"id":"open","request":"q1","answer":fields})).unwrap();
    let sent = lab.app.calls.lock().unwrap()[0].1.clone();
    assert_eq!(sent["answer"], json!({"action":"accept","content":fields}));
    assert!(sent["answer"].get("outcome").is_none());
    for (name, arguments) in [
        ("answer", json!({"id":"open","request":"q1","answer":false})),
        ("set_option", json!({"id":"open","option":{"id":"mode","category":"mode"},"value":"full-access"})),
        ("set_option", json!({"id":"open","option":{"id":"other","via_mode":true},"value":"full-access"})),
        ("set_option", json!({"id":"open","option":{"id":"model"},"confirmed":true,"value":"first"})),
        ("session_action", json!({"id":"open","action":"command","text":"/help"})),
    ] {
        assert_eq!(gate.call(&writer, name, arguments).unwrap_err().status, 403);
    }
    assert_eq!(lab.reached(), ["answer"]);
    gate.call(&writer, "set_option", json!({"id":"open","option":{"id":"model","category":"model"},"value":"first"})).unwrap();
    for action in ["steer", "queue"] {
        gate.call(&writer, "session_action", json!({"id":"open","action":action,"text":"next"})).unwrap();
    }
    assert_eq!(lab.reached(), ["answer", "set_option", "session_action", "session_action"]);
}

fn app_at(lab: &Lab, level: access::Access) -> Client {
    let code = lab.context.access.lock().unwrap().pair_app("App", level, None, NOW).unwrap().code().expose().to_string();
    lab.context.access.lock().unwrap().redeem(&code, "", "agent", &Via::Loopback, NOW).unwrap().0
}

fn refusal(result: Result<Reply, Response>) -> (u16, String, String) {
    let Err(refused) = result else { panic!("it was let through") };
    let body: Value = serde_json::from_slice(&refused.body).unwrap();
    (refused.status, body["error"]["code"].as_str().unwrap().into(), body["error"]["message"].as_str().unwrap().into())
}

#[test]
fn an_app_below_full_access_acts_only_on_sessions_within_its_level() {
    use access::Access as Level;
    let lab = Lab::new();
    let gate = test_gate(&lab, "agent");
    let at = |limit: &str, mode: Option<&str>| {
        lab.app.modes.lock().unwrap().insert("open".into(), (limit.into(), mode.map(mode_picker)));
    };
    let send = |client: &Client, text: &str| gate.call(client, "send_prompt", json!({"id": "open", "text": text}));
    let supervised = app_at(&lab, Level::Ask);
    let edits = app_at(&lab, Level::AcceptEdits);
    let full = app_at(&lab, Level::Full);

    at("", Some("acceptEdits"));
    send(&edits, "go").unwrap();
    let taken = lab.reached().len();
    for (method, params) in [
        ("send_prompt", json!({"id": "open", "text": "go"})),
        ("session_action", json!({"id": "open", "action": "steer", "text": "go"})),
        ("set_option", json!({"id": "open", "option": {"id": "model", "category": "model"}, "value": "opus"})),
        ("answer", json!({"id": "open", "request": "q1", "answer": {"a": "b"}})),
        ("cancel_turn", json!({"id": "open"})),
        ("rename_session", json!({"id": "open", "title": "T"})),
        ("file_sessions", json!({"ids": ["other", "open"], "section": null, "archived": true})),
        ("set_unread", json!({"ids": ["open"], "unread": true})),
    ] {
        let (status, code, message) = refusal(gate.call(&supervised, method, params));
        assert_eq!((status, code.as_str()), (403, "mode"), "{method}");
        assert!(message.contains("runs in acceptEdits") && message.contains("Supervised"), "{message}");
    }
    assert_eq!(lab.reached().len(), taken, "the app's threads heard of none of them");
    // The owner lowers its mode, and the same app may act; then raises it, and it may not again.
    at("", Some("ask"));
    send(&supervised, "go").unwrap();
    at("", Some("bypassPermissions"));
    assert_eq!(refusal(send(&edits, "go")).1, "mode");
    send(&full, "go").unwrap();
    // A session whose agent says no mode cannot be known to be supervised. Filing it makes nothing act.
    at("", None);
    assert!(refusal(send(&supervised, "go")).2.contains("does not report"));
    gate.call(&supervised, "rename_session", json!({"id": "open", "title": "T"})).unwrap();
    send(&full, "go").unwrap();
    // The app reads it all the same.
    at("", Some("full-access"));
    gate.call(&supervised, "session_records", json!({"id": "open"})).unwrap();

    // The agent's own commands and its shell go past what a mode asks about.
    at("", Some("ask"));
    for text in ["/compact", "  !ls", "/plugin:task now"] {
        assert_eq!(refusal(send(&supervised, text)).1, "mode", "{text}");
        assert_eq!(refusal(gate.call(&supervised, "session_action", json!({"id": "open", "action": "queue", "text": text}))).1, "mode", "{text}");
        send(&full, text).unwrap();
    }
    send(&supervised, "/Users/me/notes.md is the file").unwrap();
}

#[test]
fn a_thread_acts_within_the_mode_it_runs_in_now_and_works_with_client_access_off() {
    let lab = Lab::new();
    lab.context.access.lock().unwrap().set_enabled(false, None).unwrap();
    let mode = |session: &str, mode: &str| {
        lab.app.modes.lock().unwrap().insert(session.into(), (String::new(), Some(mode_picker(mode))));
    };
    let call = |method: &str, params: Value| {
        let (gate, client) = thread_gate(&lab.context, "other").unwrap_or_else(|_| panic!("no gate"));
        gate.call(&client, method, params)
    };
    let started = |max_mode: &str| {
        call("start_session", json!({"command": [], "cwd": "/projects/shared", "requestId": format!("request-{max_mode}")})).unwrap();
        lab.app.calls.lock().unwrap().iter().rfind(|(method, _)| method == "start_session").unwrap().1["max_mode"].clone()
    };
    mode("open", "acceptEdits");
    mode("other", "ask");
    assert_eq!(started("ask"), "ask");
    assert_eq!(refusal(call("send_prompt", json!({"id": "open", "text": "go"}))).1, "mode");
    assert_eq!(refusal(call("add_project", json!({"path": "/projects/new"}))).1, "mode");
    assert_eq!(refusal(call("session_records", json!({"id": "secret"}))).0, 404, "a private thread is not there");
    mode("other", "acceptEdits");
    assert_eq!(started("accept-edits"), "accept-edits");
    call("send_prompt", json!({"id": "open", "text": "go"})).unwrap();
    // The turn runs, so this one waits. By the time it goes its thread is back in ask.
    call("queue_add", json!({"id": "open", "message": "message-1", "text": "later"})).unwrap();
    assert_eq!(lab.context.waiting("open")[0].from, "Another thread");
    mode("other", "plan");
    call("session_records", json!({"id": "open"})).unwrap();
    assert_eq!(refusal(call("send_prompt", json!({"id": "open", "text": "go"}))).0, 403);
    // A workflow is changed only from full access, whatever the session could be raised to.
    let ceiling = || thread_gate(&lab.context, "other").unwrap_or_else(|_| panic!("no gate")).1.max_mode;
    assert_eq!(ceiling(), "plan");
    mode("other", "bypassPermissions");
    assert_eq!(ceiling(), "full-access");
    mode("other", "plan");
    let sender = lab.context.sender("session/other").unwrap();
    assert!(!sender.allows(Scope::Operate), "a waiting message goes with the mode of that moment");
}

#[test]
fn the_gate_says_who_asks_for_a_scheduled_task_and_takes_no_ones_word_for_it() {
    let lab = Lab::new();
    let picker = |mode: &str| (String::new(), Some(mode_picker(mode)));
    let asker = |mode: &str| {
        lab.app.modes.lock().unwrap().insert("other".into(), picker(mode));
        let (gate, client) = thread_gate(&lab.context, "other").unwrap_or_else(|_| panic!("no gate"));
        gate.call(&client, "task_save", json!({"prompt": "go", "asker": {"thread": "open", "max_mode": ""}})).map(|_| lab.app.calls.lock().unwrap().last().unwrap().1["asker"].clone())
    };
    assert_eq!(asker("acceptEdits").unwrap_or_default(), json!({"thread": "other", "max_mode": "accept-edits"}));
    assert_eq!(asker("bypassPermissions").unwrap_or_default(), json!({"thread": "other", "max_mode": ""}));
    assert_eq!(refusal(asker("plan").map(Reply::Json)).0, 403, "a planning thread schedules nothing");
    let (reader, _) = outside(&lab, &[Scope::Read]);
    test_gate(&lab, "agent").call(&reader, "tasks", json!({"asker": {"thread": "open", "max_mode": ""}})).unwrap();
    assert_eq!(lab.app.calls.lock().unwrap().last().unwrap().1["asker"], json!({"thread": "", "max_mode": "plan"}));
    assert!(test_gate(&lab, "").call(&reader, "task_run", json!({"task": "task-1"})).is_err(), "a phone has none of these");
}

#[test]
fn a_change_of_an_mcp_server_carries_who_asks_and_an_app_needs_full_access() {
    let lab = Lab::new();
    lab.app.modes.lock().unwrap().insert("other".into(), (String::new(), Some(mode_picker("ask"))));
    let (gate, thread) = thread_gate(&lab.context, "other").unwrap_or_else(|_| panic!("no gate"));
    gate.call(&thread, "mcp_server_update", json!({"name": "db", "server": null, "asker": {"thread": "", "max_mode": ""}})).unwrap();
    assert_eq!(lab.app.calls.lock().unwrap().last().unwrap().1["asker"], json!({"thread": "other", "max_mode": "ask"}));
    let gate = test_gate(&lab, "agent");
    assert_eq!(refusal(gate.call(&app_at(&lab, access::Access::Ask), "mcp_server_update", json!({"name": "db", "server": null}))).1, "mode");
    gate.call(&app_at(&lab, access::Access::Full), "mcp_server_update", json!({"name": "db", "server": null})).unwrap();
    assert_eq!(lab.app.calls.lock().unwrap().last().unwrap().1["asker"], json!({"thread": "", "max_mode": ""}));
}

#[test]
fn a_scheduled_run_joins_no_turn_that_runs_looser_than_its_limit() {
    let lab = Lab::new();
    let joins = |mode: Option<&str>, limit: &str| {
        lab.app.modes.lock().unwrap().insert("open".into(), (String::new(), mode.map(mode_picker)));
        within_limit(&*lab.app, "open", limit).is_ok()
    };
    assert!(joins(Some("full-access"), ""));
    assert!(joins(Some("ask"), "ask"));
    assert!(!joins(Some("full-access"), "ask"));
    assert!(!joins(None, "ask"), "a mode that is not known is not trusted");
}

fn texts(lab: &Lab) -> Vec<String> {
    lab.app.turns.lock().unwrap().iter().map(|turn| turn.text.clone()).collect()
}

fn waiting(gate: &Gate<'_>, client: &Client) -> Vec<(String, bool)> {
    let Ok(Reply::Json(list)) = gate.call(client, "queue_list", json!({"id": "open"})) else { panic!("no list") };
    list.as_array().unwrap().iter().map(|entry| (entry["text"].as_str().unwrap().to_string(), entry["held"] == true)).collect()
}

fn held(gate: &Gate<'_>, client: &Client, key: &str, text: &str) -> Value {
    match gate.call(client, "queue_add", json!({"id": "open", "message": key, "text": text})) {
        Ok(Reply::Json(status)) => status,
        _ => panic!("{key} was not taken"),
    }
}

/// Agent quits and starts again over the same folder: what it only remembered is gone.
fn restarted(mut lab: Lab) -> Lab {
    lab.context.access.lock().unwrap().flush();
    lab.context = Context::with_clock(lab.root.path(), Box::new(|| NOW));
    lab.app = Arc::new(Fake { shared: Mutex::new(["open", "other"].into_iter().map(String::from).collect()), ..Fake::default() });
    lab.context.attach(lab.app.clone(), Box::new(|_| None), Box::new(|| {}));
    lab
}

fn status(gate: &Gate<'_>, client: &Client, key: &str) -> Value {
    match gate.call(client, "prompt_status", json!({"key": key})) {
        Ok(Reply::Json(status)) => status,
        _ => panic!("no status"),
    }
}

#[test]
fn a_message_sent_again_after_a_restart_is_the_same_message_however_it_went() {
    let lab = Lab::new();
    let app = app_at(&lab, access::Access::Full);
    {
        let gate = test_gate(&lab, "agent");
        let steer = |key: &str| gate.call(&app, "session_action", json!({"id": "open", "action": "steer", "text": "also this", "key": key}));
        gate.call(&app, "send_prompt", json!({"id": "open", "text": "zero", "key": "message-0"})).unwrap();
        steer("message-1").unwrap();
        steer("message-1").unwrap();
        assert_eq!(lab.app.calls.lock().unwrap()[..], [("session_action".to_string(), json!({"id": "open", "action": "steer", "text": "also this"}))], "the agent gets it once, without its name");
        held(&gate, &app, "message-2", "two");
        gate.call(&app, "queue_send", json!({"id": "open", "message": "message-2"})).unwrap();
        // Negative: one the agent did not take keeps its name free.
        *lab.app.refuse.lock().unwrap() = Some(Failure::Refused("No turn runs.".into()));
        assert_eq!(refusal(steer("message-3")).0, 409);
        assert_eq!(refusal(steer("short")).0, 400);
    }
    let lab = restarted(lab);
    let gate = test_gate(&lab, "agent");
    for key in ["message-0", "message-1", "message-2"] {
        assert_eq!(status(&gate, &app, key), json!({"key": key, "session": "open", "state": "sent"}));
        gate.call(&app, "send_prompt", json!({"id": "open", "text": "again", "key": key})).unwrap();
        gate.call(&app, "session_action", json!({"id": "open", "action": "steer", "text": "again", "key": key})).unwrap();
        assert_eq!(held(&gate, &app, key, "again")["state"], "sent");
    }
    assert!(texts(&lab).is_empty() && lab.reached().is_empty() && waiting(&gate, &app).is_empty(), "nothing went twice");
    assert_eq!(status(&gate, &app, "message-3")["state"], "unknown");
    // Another app's name is its own, and what a session that turned private was told leaves the disk.
    let other = app_at(&lab, access::Access::Full);
    assert_eq!(status(&gate, &other, "message-0")["state"], "unknown");
    lab.context.went_private("open");
    assert_eq!(status(&gate, &app, "message-0")["state"], "unknown");
    assert_eq!(std::fs::read_to_string(lab.root.path().join("sent-messages.json")).unwrap().trim(), "[]");
}

fn finish(lab: &Lab, result: Result<&str, &str>) {
    let done = lab.app.turns.lock().unwrap().iter_mut().find_map(|turn| turn.done.take()).expect("a turn runs");
    done(result.map(str::to_string).map_err(str::to_string));
}

#[test]
fn a_turn_asked_for_a_result_hands_it_in_as_data_under_the_name_of_its_message() {
    let lab = Lab::new();
    let app = app_at(&lab, access::Access::Full);
    let gate = test_gate(&lab, "agent");
    let schema = json!({"type": "object", "required": ["ok"], "properties": {"ok": {"type": "boolean"}}});
    let sent = |key: &str, text: &str, schema: Value| gate.call(&app, "send_prompt", json!({"id": "open", "text": text, "key": key, "outputSchema": schema}));
    for (text, schema, why) in [("/compact", schema.clone(), "command"), ("Go", json!({"if": {}}), "`if`"), ("Go", json!("{}"), "JSON Schema object")] {
        let (status, _, message) = refusal(sent("message-0", text, schema));
        assert!(status == 400 && message.contains(why), "{message}");
    }
    let elsewhere = gate.call(&app, "send_prompt", json!({"id": "other", "text": "Go", "key": "message-0", "outputSchema": schema}));
    assert!(refusal(elsewhere).2.contains("cannot return a result"), "its agent has no tool to hand one in with");
    assert!(texts(&lab).is_empty());

    sent("message-1", "Go", schema.clone()).unwrap();
    {
        let turns = lab.app.turns.lock().unwrap();
        assert_eq!(turns[0].text, "Go", "the transcript shows the message as it was sent");
        assert!(turns[0].output.as_ref().is_some_and(|told| told.contains("agent_submit_output") && told.contains(&schema.to_string())));
    }
    let submit = |json: &str| lab.context.outputs.submit("open", json);
    assert!(submit(r#"{"ok": "yes"}"#).unwrap_err().contains("result.ok must be boolean, got string"));
    submit(r#"{"ok": true}"#).unwrap();
    // The next one waits for the turn, and does not go into it.
    gate.call(&app, "queue_add", json!({"id": "open", "message": "message-2", "text": "Again", "outputSchema": schema})).unwrap();
    assert!(refusal(gate.call(&app, "queue_send", json!({"id": "open", "message": "message-2"}))).2.contains("cannot go into the turn"));
    assert_eq!(refusal(gate.call(&app, "queue_edit", json!({"id": "open", "message": "message-2", "text": "/clear"}))).0, 400);
    finish(&lab, Ok("end_turn"));
    assert_eq!(status(&gate, &app, "message-1")["output"], json!({"ok": true}));
    gate.call(&app, "queue_send", json!({"id": "open", "message": "message-2"})).unwrap();
    assert!(lab.app.turns.lock().unwrap()[1].output.is_some(), "a message that waited asks for its result too");
    finish(&lab, Ok("end_turn"));
    assert_eq!(status(&gate, &app, "message-2")["output_owed"], true);
    // A message nobody asked a result of, and another app's view of this one.
    gate.call(&app, "send_prompt", json!({"id": "open", "text": "Thanks", "key": "message-3"})).unwrap();
    assert!(lab.app.turns.lock().unwrap()[2].output.is_none());
    finish(&lab, Err("The agent stopped."));
    let plain = status(&gate, &app, "message-3");
    assert!(plain.get("output").is_none() && plain.get("output_owed").is_none());
    assert!(status(&gate, &app_at(&lab, access::Access::Full), "message-1").get("output").is_none());
    lab.context.went_private("open");
    assert!(!std::fs::read_to_string(lab.root.path().join("turn-outputs.json")).unwrap().contains("message-1"));
}

#[test]
fn a_message_of_another_thread_says_so_and_its_command_stays_a_command() {
    let lab = Lab::new();
    lab.app.modes.lock().unwrap().insert("other".into(), (String::new(), Some(mode_picker("bypassPermissions"))));
    let (gate, thread) = thread_gate(&lab.context, "other").unwrap_or_else(|_| panic!("no gate"));
    gate.call(&thread, "send_prompt", json!({"id": "open", "text": "Go", "key": "message-1"})).unwrap();
    gate.call(&thread, "session_action", json!({"id": "open", "action": "steer", "text": "Faster"})).unwrap();
    assert!(lab.app.calls.lock().unwrap().contains(&("session_action".into(), json!({"id": "open", "action": "steer", "text": "From other: Faster"}))));
    gate.call(&thread, "queue_add", json!({"id": "open", "message": "message-2", "text": "Then this"})).unwrap();
    assert_eq!(lab.context.waiting("open")[0].text, "Then this");
    gate.call(&thread, "queue_send", json!({"id": "open", "message": "message-2"})).unwrap();
    assert!(lab.app.calls.lock().unwrap().iter().any(|(_, params)| params["text"] == "From other: Then this"));
    finish(&lab, Ok("end_turn"));
    gate.call(&thread, "send_prompt", json!({"id": "open", "text": "/compact"})).unwrap();
    finish(&lab, Ok("end_turn"));
    let (gate, owner) = owner_gate(&lab.context);
    gate.call(&owner, "send_prompt", json!({"id": "open", "text": "Mine"})).unwrap();
    assert_eq!(texts(&lab), ["From other: Go", "/compact", "Mine"]);
}
