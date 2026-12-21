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
    Gate { context: &lab.context, via: &Via::Loopback, kind, generation: lab.context.generation.load(Ordering::Acquire), origin: "http://127.0.0.1:4000".into() }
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
    let Outcome::Answer(reply) = handle(&lab.context, &mut head, &mut read) else { panic!("expected refusal") };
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
