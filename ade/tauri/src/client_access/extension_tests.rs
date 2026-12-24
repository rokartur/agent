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

#[test]
fn registration_is_closed_atomic_and_cannot_replace_a_method_or_lower_its_scope() {
    let lab = Lab::new();
    for bad in [
        Row { name: "sessions", ..LIST },
        Row { name: "other", ..LIST },
        Row { scope: Scope::Read, ..SET },
        Row { kinds: Kinds::AGENT, ..OPEN },
        Row { names: Names::None, ..OPEN },
        Row { scope: Scope::Operate, ..OPEN },
        LIST,
    ] {
        let module = Module { rows: vec![LIST, bad], ..Module::default() };
        assert!(lab.context.extensions.extend(Arc::new(module)).is_err());
        assert!(!lab.context.offers_as("", "widgets_list"));
    }
    for event in ["sessions", "hello", "widgets\n", ""] {
        let module = Module { rows: vec![LIST], events: vec![(event, Scope::Read)], ..Module::default() };
        assert!(lab.context.extensions.extend(Arc::new(module)).is_err());
        assert!(!lab.context.offers_as("", "widgets_list"));
    }
    let module = install(&lab);
    assert!(lab.context.extensions.extend(module).is_err());
    assert!(lab.context.offers_as("", "widgets_list"));
    assert!(lab.context.offers_as("agent", "widget_set"));
    assert!(!lab.context.offers_as("", "widget_set"));
    assert!(!lab.context.offers_as("agent", "widget_apply_edits"));
    for kind in ["agent", "link", "unknown"] {
        for method in ["terminal_open", "draft_attachment", "session_files", "usage_summary", "save_draft"] {
            assert!(!lab.context.offers_as(kind, method), "{kind} {method}");
        }
    }
}

#[test]
fn device_methods_are_advertised_and_dispatched_by_the_same_permissions() {
    let lab = Lab::new();
    let module = install(&lab);
    let read = lab.paired(&[Scope::Read]);
    let full = lab.paired(&Scope::ALL);
    let methods = |token: &str| lab.send(request("GET", "me").bearer(token)).1["result"]["methods"].as_array().unwrap().clone();
    assert!(methods(&read).contains(&json!("widgets_list")));
    assert!(!methods(&read).contains(&json!("widget_apply_edits")));
    assert!(methods(&full).contains(&json!("widget_apply_edits")));
    assert!(!methods(&full).contains(&json!("widget_set")));
    assert!(!methods(&full).contains(&json!("terminal_open")));
    assert_eq!(lab.unread(request("POST", "call/widget_apply_edits").bearer(&read)).0, 403);
    assert_eq!(lab.unread(request("POST", "call/widget_set").bearer(&full)).0, 404);
    assert_eq!(lab.unread(request("POST", "call/terminal_open").bearer(&full)).0, 403);
    assert_eq!(lab.call(&full, "widgets_list", json!([])).0, 400);
    assert!(module.calls.lock().unwrap().is_empty());
    assert_eq!(lab.call(&read, "widgets_list", json!({})).1["result"]["id"], lab.client_id(&read));
    assert_eq!(lab.call(&full, "widget_apply_edits", json!({})).0, 200);
    assert_eq!(*module.calls.lock().unwrap(), ["widgets_list", "widget_apply_edits"]);
    assert!(lab.reached().is_empty());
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

#[test]
fn terminal_calls_need_a_current_grant_a_browser_a_secure_origin_and_a_shared_session() {
    let lab = Lab::new();
    let module = install(&lab);
    let (cookie, id) = terminal(&lab);
    let open = |session: &str| request("POST", "call/terminal_open").cookie(&cookie).json(json!({"id":session}));
    let lan = "192.168.10.2:4000";
    let encrypted = "studio.example.test";
    for address in [format!("http://{lan}"), format!("https://{encrypted}")] {
        lab.context.access.lock().unwrap().add_address(&address).unwrap();
    }
    assert_eq!(lab.unread(open("open").header("Host", lan)).0, 403);
    assert_eq!(lab.unread(open("open").header("Sec-Fetch-Site", "cross-site")).0, 403);
    assert_eq!(lab.unread(request("POST", "call/terminal_open").header("Cookie", &cookie)).0, 403);
    assert_eq!(lab.unread(request("POST", "call/terminal_open").bearer(cookie.split_once('=').unwrap().1)).0, 403);
    assert_eq!(lab.send(open("secret")).0, 404);
    assert_eq!(lab.send(open("missing")).0, 404);
    assert!(module.calls.lock().unwrap().is_empty());
    assert_eq!(lab.send(open("open")).1["result"]["local"], true);
    assert_eq!(lab.send(open("open").header("Host", encrypted)).1["result"]["encrypted"], true);
    assert_eq!(lab.unread(request("POST", "call/send_prompt").cookie(&cookie)).0, 403);
    lab.context.set_terminals(false, false).unwrap();
    assert_eq!(*module.ended.lock().unwrap(), [Scope::Terminal.name(), &id]);
    assert_eq!(lab.unread(open("open")).0, 401);
    lab.context.set_terminals(true, true).unwrap();
    assert_eq!(lab.unread(open("open")).0, 401);
    assert_eq!(module.calls.lock().unwrap().len(), 2);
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
fn agent_methods_and_uploads_only_reach_their_own_routes_and_permissions() {
    let lab = Lab::new();
    let module = install(&lab);
    let (reader, read) = outside(&lab, &[Scope::Read]);
    let (writer, write) = outside(&lab, &[Scope::Read, Scope::Operate]);
    let gate = test_gate(&lab, "agent");
    assert!(!gate.offers_as("", "widget_apply_edits"));
    assert!(gate.offers_as("agent", "widget_set"));
    assert_eq!(gate.client_of(&write).unwrap().id, writer.id);
    assert_eq!(gate.call(&reader, "widget_set", json!({})).unwrap_err().status, 403);
    assert_eq!(gate.call(&writer, "widget_apply_edits", json!({})).unwrap_err().status, 404);
    assert_eq!(gate.call(&writer, "terminal_open", json!({"id":"open"})).unwrap_err().status, 404);
    assert_eq!(gate.call(&writer, "session_records", json!({"id":"secret"})).unwrap_err().status, 404);
    assert_eq!(test_gate(&lab, "link").client_of(&write).unwrap_err().status, 403);
    assert!(module.calls.lock().unwrap().is_empty());
    let Reply::Json(answer) = gate.call(&writer, "widget_set", json!({})).unwrap() else { panic!("expected JSON") };
    assert_eq!(answer["id"], writer.id);
    assert_eq!(answer["kind"], "agent");
    let upload = |token: &str| request("POST", "attachments").bearer(token).header("X-Agent-Session", "open").header("X-Name", "note.txt").bytes(b"local test data");
    assert_eq!(lab.unread(upload(&read)).0, 403);
    assert_eq!(lab.send(upload(&write).header("X-Agent-Session", "secret")).0, 404);
    lab.context.access.lock().unwrap().add_address("http://studio.local").unwrap();
    assert_eq!(lab.unread(upload(&write).header("Host", "studio.local")).0, 403);
    assert_eq!(lab.send(upload(&write)).0, 200);
    for path in ["call/widget_set", "call/send_prompt", "call/answer", "uploads", "unpair"] {
        assert_eq!(lab.unread(request("POST", path).bearer(&write)).0, 403);
    }
    assert_eq!(lab.send(request("GET", "me").bearer(&write)).0, 403);
    lab.revoke(&writer.id);
    assert_eq!(gate.call(&writer, "widget_set", json!({})).unwrap_err().status, 401);
    assert_eq!(*module.calls.lock().unwrap(), ["widget_set"]);
}

#[test]
fn widget_events_carry_no_data_are_coalesced_and_never_reach_an_outside_client() {
    let lab = Lab::new();
    install(&lab);
    let (agent, _) = outside(&lab, &[Scope::Read]);
    let gate = test_gate(&lab, "agent");
    let other = gate.follow(&agent, Follow::All, false).unwrap();
    let device = lab.paired(&[Scope::Read]);
    let Outcome::Events { stream, client, hello } = lab.outcome(request("GET", "events").bearer(&device)) else { panic!("expected an event stream") };
    lab.context.emit("widgets", json!({"title":"do not share"}));
    lab.context.emit("hello", json!({}));
    assert!(stream.items.try_recv().is_err());
    for _ in 0..10 {
        lab.context.emit("widgets", json!({}));
    }
    assert!(other.items.try_recv().is_err());
    lab.context.hub.sessions_changed();
    let wire = Wire::default();
    let (context, mut out) = (lab.context.clone(), wire.clone());
    let thread = std::thread::spawn(move || run_events(&context, stream, &client, &hello, &mut out, Duration::from_secs(30)));
    wire.until("event: widgets");
    lab.revoke(&lab.client_id(&device));
    joined(thread);
    let text = wire.text();
    let notices = events_of(&text).into_iter().filter(|(name, _)| matches!(name.as_str(), "widgets" | "sessions")).collect::<Vec<_>>();
    assert_eq!(notices, [("sessions".to_string(), json!({})), ("widgets".to_string(), json!({}))]);
    assert!(!text.contains("do not share"));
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
fn revocation_during_a_slow_body_prevents_a_late_terminal_open() {
    let lab = Lab::new();
    let module = install(&lab);
    let (cookie, id) = terminal(&lab);
    let open = request("POST", "call/terminal_open").cookie(&cookie).json(json!({"id":"open"}));
    // Send only the headers first. A single buffer would let read_head prefetch the entire body.
    let mut head = http::read_head(&mut open.head().as_slice()).unwrap();
    let body = std::io::Cursor::new(open.body);
    struct Revoke<'a> {
        lab: &'a Lab,
        before: Option<String>,
        body: std::io::Cursor<Vec<u8>>,
    }
    impl Read for Revoke<'_> {
        fn read(&mut self, data: &mut [u8]) -> std::io::Result<usize> {
            if let Some(id) = self.before.take() {
                self.lab.revoke(&id);
            }
            self.body.read(data)
        }
    }
    let mut read = Revoke { lab: &lab, before: Some(id), body };
    let Outcome::Answer(reply) = handle(&lab.context, &Door::Loopback, &mut head, &mut read) else { panic!("expected refusal") };
    assert_eq!(reply.status, 401);
    assert!(read.before.is_none());
    assert!(module.calls.lock().unwrap().is_empty());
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
fn what_an_app_starts_keeps_the_apps_level_as_its_own_limit() {
    use access::Access as Level;
    let lab = Lab::new();
    let gate = test_gate(&lab, "agent");
    for (level, limit) in [(Level::Ask, "ask"), (Level::AcceptEdits, "accept-edits"), (Level::Auto, "auto"), (Level::Full, "")] {
        let app = app_at(&lab, level);
        // Negative: the app cannot name a looser limit itself.
        gate.call(&app, "start_session", json!({"command": [], "cwd": "", "max_mode": "full-access", "requestId": "request-1"})).unwrap();
        let sent = lab.app.calls.lock().unwrap().last().unwrap().clone();
        assert_eq!(sent, ("start_session".to_string(), json!({"command": [], "cwd": "", "max_mode": limit, "request": format!("{}/request-1", app.id)})), "{level:?}");
    }
    let reader = app_at(&lab, Level::ReadOnly);
    assert_eq!(gate.call(&reader, "start_session", json!({})).unwrap_err().status, 403);
    assert_eq!(lab.reached().len(), 4);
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
    assert_eq!(lab.reached().len(), taken, "the app's sessions heard of none of them");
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
fn a_limited_session_that_starts_looser_is_brought_within_its_limit_before_the_prompt() {
    use access::Access as Level;
    let lab = Lab::new();
    let gate = test_gate(&lab, "agent");
    let edits = app_at(&lab, Level::AcceptEdits);
    lab.app.modes.lock().unwrap().insert("open".into(), ("accept-edits".into(), Some(mode_picker("full-access"))));
    gate.call(&edits, "send_prompt", json!({"id": "open", "text": "go"})).unwrap();
    assert_eq!(lab.reached(), ["warm_session", "set_option"]);
    let set = lab.app.calls.lock().unwrap()[1].1.clone();
    assert_eq!((set["value"].as_str(), set["option"]["current"].as_str()), (Some("acceptEdits"), Some("full-access")), "the loosest the limit allows, and no confirmation is given");
    assert!(set.get("confirmed").is_none());
    assert_eq!(lab.app.turns.lock().unwrap().len(), 1);
    // An agent with no such mode is not prompted at all.
    let only_full = ConfigOption { choices: vec![ade_core::event::Choice { value: "full-access".into(), ..Default::default() }], ..mode_picker("full-access") };
    lab.app.modes.lock().unwrap().insert("open".into(), ("accept-edits".into(), Some(only_full)));
    assert!(refusal(gate.call(&edits, "send_prompt", json!({"id": "open", "text": "go"}))).2.contains("offers no mode within accept-edits"));
    assert_eq!(lab.app.turns.lock().unwrap().len(), 1);
}

/// Ends the turn that runs in `open`, as the app says it: the prompt's own end, then the turn's in the history.
fn ended(lab: &Lab, result: Result<&str, &str>) {
    let done = lab.app.turns.lock().unwrap().iter_mut().rev().find_map(|turn| turn.done.take()).expect("a turn runs");
    done(result.map(str::to_string).map_err(str::to_string));
    if let Ok(reason) = result {
        lab.context.turn_over("open", reason);
    }
}

fn texts(lab: &Lab) -> Vec<String> {
    lab.app.turns.lock().unwrap().iter().map(|turn| turn.text.clone()).collect()
}

/// Waits for the queue's own thread to send.
fn sends(lab: &Lab, count: usize) {
    for _ in 0..500 {
        if texts(lab).len() >= count {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("{count} messages were not sent: {:?}", texts(lab));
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

#[test]
fn the_methods_beyond_a_devices_are_for_outside_apps_and_projects_need_full_access() {
    use access::Access as Level;
    let lab = Lab::new();
    let device = lab.paired(&ALL);
    let gate = test_gate(&lab, "agent");
    for method in OUTSIDE {
        assert_eq!(lab.call(&device, method.name, params_for(method, "open")).0, 404, "{} is not a paired device's", method.name);
        assert!(!lab.context.offers_as("link", method.name) && !lab.context.offers_as("", method.name) && gate.offers_as("agent", method.name), "{}", method.name);
    }
    let (reader, auto, full) = (app_at(&lab, Level::ReadOnly), app_at(&lab, Level::Auto), app_at(&lab, Level::Full));
    for method in OUTSIDE {
        let called = |client: &Client| gate.call(client, method.name, params_for(method, "open"));
        if method.scope == Scope::Operate {
            assert_eq!(refusal(called(&reader)).1, "scope", "{}", method.name);
        } else {
            called(&reader).unwrap_or_else(|_| panic!("{} only reads", method.name));
        }
        if FULL.contains(&method.name) {
            let (status, code, message) = refusal(called(&auto));
            assert_eq!((status, code.as_str()), (403, "mode"), "{}", method.name);
            assert!(message.contains("Full access") && message.contains("Auto"), "{message}");
            called(&full).unwrap_or_else(|_| panic!("{} at full access", method.name));
        }
    }
    // A managed limit makes the level that reaches it the most there is.
    lab.app.modes.lock().unwrap().insert(String::new(), ("auto".into(), None));
    assert!(gate.unlimited(&auto) && !gate.unlimited(&app_at(&lab, Level::AcceptEdits)) && !gate.unlimited(&reader));
    gate.call(&auto, "add_project", json!({"path": "/work/new"})).unwrap();
    // A fork keeps the app's level, as a session it starts does.
    gate.call(&auto, "fork_session", json!({"id": "open", "max_mode": "full-access"})).unwrap();
    assert_eq!(lab.app.calls.lock().unwrap().last().unwrap().1["max_mode"], "auto");
}

#[test]
fn messages_wait_for_the_turn_and_go_one_at_a_time_in_their_order() {
    let lab = Lab::new();
    let gate = test_gate(&lab, "agent");
    let app = app_at(&lab, access::Access::Ask);
    // With no turn running the first goes at once, and its name is its prompt's.
    assert_eq!(held(&gate, &app, "message-0", "zero"), json!({"key": "message-0", "session": "open", "state": "running"}));
    for (key, text) in [("message-1", "one"), ("message-2", "two"), ("message-3", "three")] {
        assert_eq!(held(&gate, &app, key, text), json!({"key": key, "session": "open", "state": "queued", "held": false}));
    }
    // The same message again waits once, and one that was sent is not queued again.
    held(&gate, &app, "message-1", "one again");
    assert_eq!(held(&gate, &app, "message-0", "zero")["state"], "running");
    assert_eq!(waiting(&gate, &app).iter().map(|(text, _)| text.as_str()).collect::<Vec<_>>(), ["one", "two", "three"]);
    let change = |method: &str, params: Value| gate.call(&app, method, params);
    change("queue_edit", json!({"id": "open", "message": "message-2", "text": "two, better"})).unwrap();
    change("queue_move", json!({"id": "open", "message": "message-3", "before": "message-1"})).unwrap();
    change("queue_cancel", json!({"id": "open", "message": "message-1"})).unwrap();
    assert_eq!(texts(&lab), ["zero"], "nothing goes while the turn runs");
    ended(&lab, Ok("end_turn"));
    sends(&lab, 2);
    assert_eq!(texts(&lab), ["zero", "three"], "one message for one turn");
    ended(&lab, Ok("end_turn"));
    sends(&lab, 3);
    assert_eq!(texts(&lab), ["zero", "three", "two, better"]);
    assert!(waiting(&gate, &app).is_empty());
    // Negative: a change after it left the queue fails, and says so.
    for (method, params) in [
        ("queue_edit", json!({"id": "open", "message": "message-3", "text": "late"})),
        ("queue_cancel", json!({"id": "open", "message": "message-3"})),
        ("queue_move", json!({"id": "open", "message": "message-3"})),
        ("queue_send", json!({"id": "open", "message": "message-3"})),
    ] {
        let (status, code, message) = refusal(change(method, params));
        assert_eq!((status, code.as_str()), (409, "conflict"), "{method}");
        assert!(message.contains("no longer in this thread's queue"), "{message}");
    }
    // Below full access a queued command is refused, as a sent one is.
    assert_eq!(refusal(change("queue_add", json!({"id": "open", "message": "message-9", "text": "/compact"}))).1, "mode");
}

#[test]
fn a_stopped_or_failed_turn_holds_the_queue_until_someone_goes_on() {
    let lab = Lab::new();
    let gate = test_gate(&lab, "agent");
    let app = app_at(&lab, access::Access::Ask);
    held(&gate, &app, "message-0", "zero");
    held(&gate, &app, "message-1", "one");
    held(&gate, &app, "message-2", "two");
    ended(&lab, Ok("cancelled"));
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(texts(&lab), ["zero"]);
    assert_eq!(waiting(&gate, &app), [("one".to_string(), true), ("two".to_string(), true)]);
    let Ok(Reply::Json(status)) = gate.call(&app, "prompt_status", json!({"key": "message-1"})) else { panic!() };
    assert_eq!((status["state"].as_str(), status["held"].as_bool()), (Some("queued"), Some(true)));
    // Sending one on lets it go first and frees the rest.
    gate.call(&app, "queue_send", json!({"id": "open", "message": "message-2"})).unwrap();
    assert_eq!(texts(&lab), ["zero", "two"]);
    assert_eq!(waiting(&gate, &app), [("one".to_string(), false)]);
    // Into a turn that runs, it is steered; one the agent does not take stays where it was.
    held(&gate, &app, "message-3", "three");
    *lab.app.refuse.lock().unwrap() = Some(Failure::Refused("The agent takes no message while it works.".into()));
    assert!(refusal(gate.call(&app, "queue_send", json!({"id": "open", "message": "message-1"}))).2.contains("takes no message"));
    assert_eq!(waiting(&gate, &app).iter().map(|(text, _)| text.as_str()).collect::<Vec<_>>(), ["one", "three"]);
    let Ok(Reply::Json(sent)) = gate.call(&app, "queue_send", json!({"id": "open", "message": "message-3"})) else { panic!() };
    assert_eq!(sent, json!({"steered": true}));
    assert_eq!(lab.app.calls.lock().unwrap().last().unwrap().1, json!({"id": "open", "action": "steer", "text": "three"}));
    // A prompt that ends without a turn holds what waits behind it.
    ended(&lab, Err("The agent stopped answering."));
    assert_eq!(waiting(&gate, &app), [("one".to_string(), true)]);
    // The window shows whose it is, and the person at the computer cancels it there.
    let shown = lab.context.waiting("open");
    assert_eq!((shown.len(), shown[0].from.as_str(), shown[0].text.as_str(), shown[0].held), (1, "App", "one", true));
    lab.context.cancel_waiting("open", &shown[0].id).unwrap();
    assert!(lab.context.waiting("open").is_empty() && lab.context.cancel_waiting("open", "message-1").is_err());
}

#[test]
fn what_waits_goes_with_its_app_and_with_a_session_that_turns_private() {
    let lab = Lab::new();
    let gate = test_gate(&lab, "agent");
    let (app, other) = (app_at(&lab, access::Access::Ask), app_at(&lab, access::Access::Ask));
    held(&gate, &app, "message-0", "zero");
    held(&gate, &app, "message-1", "one");
    held(&gate, &other, "message-7", "another app's");
    lab.revoke(&app.id);
    assert_eq!(refusal(gate.call(&app, "queue_list", json!({"id": "open"}))).0, 401);
    assert_eq!(waiting(&gate, &other), [("another app's".to_string(), false)]);
    ended(&lab, Ok("end_turn"));
    sends(&lab, 2);
    assert_eq!(texts(&lab), ["zero", "another app's"]);
    held(&gate, &other, "message-2", "two");
    lab.app.shared.lock().unwrap().remove("open");
    lab.context.went_private("open");
    assert!(lab.context.waiting("open").is_empty());
    let kept = std::fs::read_to_string(lab.root.path().join("queued-messages.json")).unwrap();
    assert!(!kept.contains("two"), "nothing of it stays on the disk: {kept}");
}

#[test]
fn this_computers_own_command_line_calls_without_a_token_and_never_sees_a_private_session() {
    let lab = Lab::new();
    let (gate, owner) = owner_gate(&lab.context);
    assert!(gate.unlimited(&owner));
    lab.app.modes.lock().unwrap().insert("open".into(), (String::new(), Some(mode_picker("full-access"))));
    gate.call(&owner, "send_prompt", json!({"id": "open", "text": "/compact"})).unwrap();
    gate.call(&owner, "add_project", json!({"path": "/work/new"})).unwrap();
    assert_eq!(refusal(gate.call(&owner, "session_records", json!({"id": "secret"}))).0, 404);
    // Negative: another gate does not take the name, and what no outside app may do stays refused.
    assert!(test_gate(&lab, "agent").call(&owner, "sessions", json!({})).is_err());
    assert_eq!(refusal(gate.call(&owner, "set_option", json!({"id": "open", "option": {"id": "mode", "category": "mode"}, "value": "auto"}))).0, 403);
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

#[test]
fn what_an_app_left_is_not_sent_once_the_owner_turns_client_access_off() {
    let lab = Lab::new();
    let gate = test_gate(&lab, "agent");
    let app = app_at(&lab, access::Access::Ask);
    held(&gate, &app, "message-0", "zero");
    held(&gate, &app, "message-1", "one");
    held(&gate, &app, "message-2", "two");
    lab.context.access.lock().unwrap().set_enabled(false, None).unwrap();
    lab.context.stopped();
    let shown = || lab.context.waiting("open").into_iter().map(|entry| (entry.text, entry.held)).collect::<Vec<_>>();
    assert_eq!(shown(), [("one".to_string(), true), ("two".to_string(), true)], "the window shows them as paused");
    ended(&lab, Ok("end_turn"));
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(texts(&lab), ["zero"], "the turn's end sends nothing of theirs");
    // The computer's own command line goes on, and takes nothing of theirs along.
    let (own, owner) = owner_gate(&lab.context);
    assert_eq!(held(&own, &owner, "message-8", "mine")["state"], "running");
    ended(&lab, Ok("end_turn"));
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!((texts(&lab), shown().len()), (vec!["zero".to_string(), "mine".into()], 2));
    // The person at the computer may still send one on, by hand, and only that one goes.
    lab.context.send_waiting("open", "message-2").unwrap();
    assert_eq!(texts(&lab), ["zero", "mine", "two"]);
    ended(&lab, Ok("end_turn"));
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!((texts(&lab).len(), shown()), (3, vec![("one".to_string(), true)]));
}

#[test]
fn a_message_that_meets_another_on_its_way_in_is_sent_without_a_turn_to_wake_it() {
    let lab = Lab::new();
    let gate = test_gate(&lab, "agent");
    let app = app_at(&lab, access::Access::Ask);
    // The window's own message is on its way: the session takes none, and no turn of it runs or will end.
    *lab.app.refuse.lock().unwrap() = Some(Failure::Busy("The previous message is still being sent. Your draft is unchanged.".into()));
    assert_eq!(held(&gate, &app, "message-1", "one")["state"], "queued");
    assert!(texts(&lab).is_empty());
    sends(&lab, 1);
    assert_eq!((texts(&lab), waiting(&gate, &app).len()), (vec!["one".to_string()], 0));
    // So is one that came while another sender held the session's queue.
    ended(&lab, Ok("end_turn"));
    assert!(lab.context.queue.begin("open"));
    assert_eq!(held(&gate, &app, "message-2", "two")["state"], "queued");
    lab.context.queue.sent("open");
    sends(&lab, 2);
    // Negative: one cancelled meanwhile is not sent by the retry.
    ended(&lab, Ok("end_turn"));
    assert!(lab.context.queue.begin("open"));
    held(&gate, &app, "message-3", "three");
    lab.context.cancel_waiting("open", "message-3").unwrap();
    lab.context.queue.sent("open");
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(texts(&lab), ["one", "two"]);
}
