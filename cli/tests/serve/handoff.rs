use super::*;
use std::fs;
use std::os::unix::fs::PermissionsExt;

const CAPABILITY: &str = "thread_handoff";
const HOST: &str = "127.0.0.1";
const MOVE: &str = "/move 127.0.0.1";

fn refused(window: &mut Window, command: &str) -> String {
    let response = window.control(json!({"method":"command","id":9,"text":command}));
    response.last().unwrap()["control"]["error"].as_str().unwrap_or_else(|| panic!("{command}: {response:?}")).to_string()
}

fn peer(home: &Home) -> (TcpListener, String) {
    let listener = TcpListener::bind((HOST, 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let bin = home.dir.join("bin");
    fs::create_dir(&bin).unwrap();
    let fixture = bin.join("tailscale");
    fs::write(
        &fixture,
        r#"#!/bin/sh
case "$1" in
    status) echo '{"BackendState":"Running","Self":{"UserID":42,"DNSName":"mine.tail."},"Peer":{}}' ;;
    whois) echo '{"UserProfile":{"ID":42},"Node":{"Name":"fixture.tail"}}' ;;
    *) exit 1 ;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(fixture, fs::Permissions::from_mode(0o700)).unwrap();
    let settings = json!({"environments":[HOST],"tailnet_port":listener.local_addr().unwrap().port()});
    fs::write(home.dir.join(".agents/settings.json"), settings.to_string()).unwrap();
    (listener, format!("{}:{}", bin.display(), std::env::var("PATH").unwrap()))
}

fn receive(listener: &TcpListener) -> (BufReader<TcpStream>, Value) {
    let deadline = Instant::now() + WAIT;
    let socket = loop {
        match listener.accept() {
            Ok((socket, _)) => break socket,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            Err(error) => panic!("missing transfer request: {error}"),
        }
    };
    socket.set_nonblocking(false).unwrap();
    socket.set_read_timeout(Some(WAIT)).unwrap();
    socket.set_write_timeout(Some(WAIT)).unwrap();
    let mut reader = BufReader::new(socket);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let request = serde_json::from_str::<Value>(&line).unwrap();
    assert_eq!(request["protocol"], 5);
    (reader, request)
}

#[test]
fn a_lost_handoff_receipt_is_recovered_after_restart_without_sending_the_conversation_twice() {
    let home = temporary_repository("move-lost");
    let api = fake_api(vec![reply(&[text("The visible answer.")], "end_turn")]);
    let (listener, path) = peer(&home);
    let remote = std::thread::spawn(move || {
        let (mut probe, hello) = receive(&listener);
        let request = &hello["handoff"];
        assert_eq!(request["maxMode"], "ask");
        assert_eq!(request["branch"], "main");
        assert!(request["addProject"] == true);
        let target = json!({"session":request["session"],"cwd":"/worktrees/received","project":"/example/added","scratch":false,"maxMode":"ask"});
        writeln!(probe.get_mut(), "{}", json!({"target":target,"add":true,"bases":[]})).unwrap();
        let (mut upload, body) = receive(&listener);
        let packet = &body["handoff_in"];
        assert_eq!(packet["request"], *request);
        writeln!(upload.get_mut(), "{}", json!({"ready":true})).unwrap();
        let mut history = vec![0; packet["journal"].as_u64().unwrap() as usize];
        let mut bundle = vec![0; packet["bytes"].as_u64().unwrap() as usize];
        upload.read_exact(&mut history).unwrap();
        upload.read_exact(&mut bundle).unwrap();
        let history = String::from_utf8(history).unwrap();
        assert!(history.contains("Visible words") && history.contains("The visible answer."));
        for secret in ["secret_source", "sk-fake", "provider", "accounts", "tool_checkpoint", "MyHiddenContext"] {
            assert!(!history.contains(secret), "{history}");
        }
        assert!(bundle.starts_with(b"# v2 git bundle") || bundle.starts_with(b"# v3 git bundle"));
        drop(upload);
        // The import succeeded, but both the final acknowledgment and the
        // automatic recovery connection disappear before reaching the source.
        let (unanswered, check) = receive(&listener);
        assert_eq!(check["handoff_receipt"]["ticket"], request["ticket"]);
        drop(unanswered);
        let (mut response, resumed) = receive(&listener);
        assert_eq!(resumed["handoff_receipt"], check["handoff_receipt"]);
        let mut receipt = target.clone();
        receipt["ticket"] = request["ticket"].clone();
        receipt["privateReport"] = json!("internal-only");
        writeln!(response.get_mut(), "{}", json!({"received":true,"target":receipt})).unwrap();
        target
    });
    let launch = |extra: &[&str]| start_command(&home, local_agent(&home, &api).env("PATH", &path).args(["serve", "--trust", "--ask"]).args(extra));
    let server = launch(&[]);
    let (mut owner, first) = Window::extended_with_limit(&server.socket, CAPABILITY, Some("ask"));
    let id = first[1]["session"].as_str().unwrap();
    let (mut other, _) = Window::extended(&server.socket, CAPABILITY);
    let old = owner.command(MOVE);
    let action = old["choices"][0]["command"].as_str().unwrap();
    assert!(refused(&mut other, action).contains("expired"));
    owner.command(old["choices"][1]["command"].as_str().unwrap());
    assert!(refused(&mut owner, action).contains("expired"));
    let stale = owner.command(MOVE);
    owner.send(&json!({"id":1,"prompt":[{"type":"text","text":"MyHiddenContext secret_source","_meta":{"adeContext":true}},text("Visible words")]}));
    owner.until(|line| line["turn"] == "end");
    assert!(refused(&mut owner, stale["choices"][0]["command"].as_str().unwrap()).contains("expired"));
    let journal = home.dir.join(format!(".agents/sessions/{id}.jsonl"));
    // The turn's time is written after its last line reached the windows, and the title by a thread of its own.
    let start = std::time::Instant::now();
    while let saved = fs::read_to_string(&journal).unwrap()
        && let Some(missing) = [r#""type":"spent""#, r#""type":"session_info""#].into_iter().find(|entry| !saved.contains(entry))
    {
        assert!(start.elapsed() < WAIT, "{missing} was not saved");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let original = fs::read(&journal).unwrap();
    let offer = owner.control(json!({"method":"command","id":7,"text":MOVE,"handoff":{"addProject":true,"project":"/example/added"}}));
    let choice = &offer.last().unwrap()["control"]["result"]["choices"][0];
    assert_eq!(choice["label"], "Add project and move");
    let error = refused(&mut owner, choice["command"].as_str().unwrap());
    assert!(error.contains("Transfer pending"), "{error}");
    other.until(|line| line["movePending"] == HOST);
    assert!(refused(&mut other, "/clone").contains("Transfer pending"));
    drop((owner, other, server));
    let server = launch(&["--resume", id]);
    let (mut owner, reopened) = Window::extended_with_limit(&server.socket, CAPABILITY, Some("ask"));
    assert_eq!(reopened[1]["movePending"], HOST);
    let finished = owner.command(MOVE);
    let expected = remote.join().unwrap();
    assert_eq!(finished["session"], expected["session"]);
    assert_eq!(finished["host"], HOST);
    assert_eq!(finished["moved"], true);
    assert!(finished.get("ticket").is_none() && finished.get("privateReport").is_none());
    let (mut other, opening) = Window::extended(&server.socket, CAPABILITY);
    assert_eq!(opening[1]["moved"]["session"], expected["session"]);
    assert!(opening[1].get("movePending").is_none());
    assert!(opening.iter().any(|line| line["update"]["content"]["text"] == "The visible answer."));
    let mut terminal = Window::terminal(&server.socket);
    terminal.until(|line| line["output"].as_str().is_some_and(|s| s.contains("read-only")));
    terminal.type_command("Do not start a turn.");
    for action in ["/clone", "/worktree", "/reload", "/clear", "/permissions full"] {
        assert!(refused(&mut other, action).contains("read-only"));
    }
    other.send(&json!({"id":42,"prompt":[text("Do not start a turn.")]}));
    let denied = other.until(|line| line["control"]["id"] == 42);
    assert!(denied.last().unwrap()["control"]["error"].as_str().unwrap().contains("read-only"));
    let listing = capture(local_agent(&home, &api).args(["connect", "--sessions"]), "", 0).0;
    let row = &serde_json::from_str::<Value>(&listing).unwrap()[0];
    assert_eq!(row["moved"]["session"], expected["session"]);
    assert!(!listing.contains("ticket"));
    let history = fs::read_to_string(home.dir.join(".agents/history.jsonl")).unwrap_or_default();
    assert!(!history.contains("Do not start a turn."));
    assert_eq!(fs::read(home.dir.join(format!(".agents/sessions/{id}.jsonl"))).unwrap(), original);
    let _ = api.requests.recv_timeout(WAIT).unwrap();
    assert!(api.requests.try_recv().is_err());
}

#[test]
fn scratch_is_recognized_from_the_host_cwd_and_old_managed_windows_cannot_send_unrestricted_copies() {
    let home = temporary_repository("auto-scratch");
    let cwd = home.dir.join(".agents/app/scratch/thread");
    fs::create_dir_all(&cwd).unwrap();
    let api = fake_api(vec![]);
    let server = start_command(&home, local_agent(&home, &api).current_dir(cwd).args(["serve", "--ask"]));
    let (mut owner, _) = Window::extended(&server.socket, CAPABILITY);
    let question = owner.command(MOVE);
    assert!(question["text"].as_str().unwrap().contains("No project"), "{question}");
    owner.command(question["choices"][1]["command"].as_str().unwrap());
    let conflict = owner.control(json!({"id":8,"method":"command","text":MOVE,"handoff":{"scratch":true,"project":"/elsewhere"}}));
    assert!(conflict.last().unwrap()["control"]["error"].is_string());
    let (mut managed, _) = Window::managed(&server.socket, None);
    assert!(refused(&mut managed, MOVE).contains("Update"));
}

#[test]
fn limited_handoff_survives_restart_and_only_a_trusted_unrestricted_owner_can_lift_it() {
    let home = temporary_repository("limited");
    let api = fake_api(vec![reply(&[tool_use("delegate", "StartSession", json!({"title":"Other","prompt":"No"}))], "tool_use"), reply(&[text("Still limited.")], "end_turn")]);
    let dir = home.dir.join(".agents/sessions");
    fs::create_dir_all(&dir).unwrap();
    let id = "cafe3456";
    let header = json!({"type":"session","id":id,"cwd":home.project(),"model":"claude-sonnet-9"});
    let config = json!({"type":"config","mode":"full access","model":"claude-sonnet-9","effort":"off","window_target":true});
    fs::write(dir.join(format!("{id}.jsonl")), format!("{header}\n{config}\n")).unwrap();
    let stored = dir.join(format!("{id}.move"));
    fs::write(&stored, json!({"maxMode":"ask","ticket":"do-not-show"}).to_string()).unwrap();
    let server = start(&home, &api, &["--resume", id, "--full-access"]);
    let (mut owner, opening) = Window::extended(&server.socket, CAPABILITY);
    assert_eq!(opening[1]["maxMode"], "ask");
    assert!(!json!(opening).to_string().contains("do-not-show"));
    assert!(refused(&mut owner, "/move normal").contains("trusted"));
    drop((owner, server));
    let server = start(&home, &api, &["--resume", id, "--full-access", "--trust"]);
    let (mut owner, opening) = Window::extended(&server.socket, CAPABILITY);
    let mode = option(opening.last().unwrap(), "mode").unwrap();
    assert_eq!(mode["currentValue"], "ask");
    assert_eq!(mode["options"].as_array().unwrap().len(), 2);
    let (mut managed, _) = Window::extended_with_limit(&server.socket, CAPABILITY, Some("ask"));
    let (mut legacy, _) = Window::extended(&server.socket, "workspace_paths");
    for command in ["/clone", "/worktree", "/reload", "/clear", "/handoff", "/permissions yolo", "/move 127.0.0.1"] {
        assert!(!refused(&mut owner, command).is_empty());
        assert!(!refused(&mut legacy, command).is_empty());
    }
    let limited = owner.control(json!({"id":55,"method":"set_option","option":"mode","value":"auto"}));
    assert!(limited.last().unwrap()["control"]["error"].is_string());
    assert!(refused(&mut managed, "/move normal").contains("unrestricted"));
    assert!(refused(&mut legacy, "/move normal").contains("Update"));
    owner.send(&json!({"id":4,"prompt":[text("Try delegation")]}));
    let events = owner.until(|line| line["turn"] == "end" || line["request"].is_object());
    assert_eq!(events.last().unwrap()["turn"], "end", "{events:?}");
    let _ = api.requests.recv_timeout(WAIT).unwrap();
    assert!(api.requests.recv_timeout(WAIT).unwrap()["messages"].to_string().contains("cannot delegate"));
    let confirm = owner.command("/move normal");
    let action = confirm["choices"][0]["command"].as_str().unwrap();
    assert!(refused(&mut managed, action).contains("expired"));
    owner.command(confirm["choices"][1]["command"].as_str().unwrap());
    assert!(refused(&mut owner, action).contains("expired"));
    assert!(fs::read_to_string(&stored).unwrap().contains("maxMode"));
    let next = owner.command("/move normal");
    assert_eq!(owner.command(next["choices"][0]["command"].as_str().unwrap())["normal"], true);
    assert!(!fs::read_to_string(&stored).unwrap().contains("maxMode"));
    assert_eq!(owner.command("/permissions")["text"], "Mode: ask");
    assert!(!refused(&mut managed, "/permissions auto").is_empty());
    assert!(owner.command("/permissions auto")["text"].as_str().unwrap().contains("auto"));
}

#[test]
fn a_started_session_is_no_moved_thread_and_takes_its_starters_mode_along_when_it_moves() {
    let home = temporary_repository("started");
    let api = fake_api(vec![]);
    let (listener, path) = peer(&home);
    let server = start_command(&home, local_agent(&home, &api).env("PATH", &path).args(["serve", "--trust", "--ask", "--started-by", "cafe1234"]));
    let (mut owner, opening) = Window::extended(&server.socket, CAPABILITY);
    assert!(opening[1]["session"].is_string() && opening[1].get("maxMode").is_none(), "{:?}", opening[1]);
    assert_eq!(option(opening.last().unwrap(), "mode").unwrap()["options"].as_array().unwrap().len(), 2);
    let wider = owner.control(json!({"id":5,"method":"set_option","option":"mode","value":"auto"}));
    assert!(wider.last().unwrap()["control"]["error"].is_string());
    assert!(refused(&mut owner, "/move normal").contains("unrestricted"));
    let offer = owner.command(MOVE);
    let remote = std::thread::spawn(move || {
        let (mut probe, hello) = receive(&listener);
        writeln!(probe.get_mut(), "{}", json!({"error":"No room here."})).unwrap();
        hello["handoff"]["maxMode"].clone()
    });
    refused(&mut owner, offer["choices"][0]["command"].as_str().unwrap());
    assert_eq!(remote.join().unwrap(), "ask");
}

#[test]
fn the_agent_lists_remote_sessions_and_routes_messages_without_forwarding_local_idle_subscriptions() {
    let home = temporary_repository("peer-tools");
    let (listener, path) = peer(&home);
    let api = fake_api(vec![
        reply(&[tool_use("list", "ListAgents", json!({}))], "tool_use"),
        reply(&[tool_use("empty", "SendMessage", json!({"to":"missing","message":""}))], "tool_use"),
        reply(&[tool_use("unknown", "SendMessage", json!({"to":"missing","message":"hello"}))], "tool_use"),
        reply(&[tool_use("saved", "SendMessage", json!({"to":"api pagination","message":"hello"}))], "tool_use"),
        reply(&[tool_use("stop", "TaskStop", json!({"task_id":"5a5ed001"}))], "tool_use"),
        reply(&[tool_use("idle", "SendMessage", json!({"to":"127.0.0.1:abc","message":"not sent","notify_when_idle":true}))], "tool_use"),
        reply(&[tool_use("send", "SendMessage", json!({"to":"127.0.0.1:abc","message":"check the fruit"}))], "tool_use"),
        reply(&[text("Delivery complete.")], "end_turn"),
    ]);
    let saved = [
        json!({"type":"session","id":"5a5ed001","cwd":"/repo","model":"m"}),
        json!({"type":"session_info","name":"api pagination"}),
        json!({"type":"message","message":{"role":"user","content":[text("Add pages.")]}}),
    ];
    std::fs::create_dir_all(home.dir.join(".agents/sessions")).unwrap();
    std::fs::write(home.dir.join(".agents/sessions/5a5ed001.jsonl"), saved.map(|entry| format!("{entry}\n")).concat()).unwrap();
    let server = start_command(&home, local_agent(&home, &api).env("PATH", &path).args(["serve", "--trust", "--full-access"]));
    let (mut owner, first) = Window::extended(&server.socket, CAPABILITY);
    let id = first[1]["session"].as_str().unwrap().to_string();
    let remote = std::thread::spawn(move || {
        let (mut list, request) = receive(&listener);
        assert_eq!(request["list"], true);
        let busy = json!({"session":"abc123","title":"Fruit","busy":true,"cwd":"/garden","started_by":format!("other:{id}")});
        let idle = json!({"session":"xyz456","title":"Seed","busy":false,"cwd":"/shed"});
        writeln!(list.get_mut(), "{}", json!({"sessions":[busy,idle]})).unwrap();
        drop(list);
        let (mut reply, request) = receive(&listener);
        assert_eq!(request["message"]["from"], id);
        assert_eq!(request["message"]["to"], "abc");
        assert_eq!(request["message"]["text"], "check the fruit");
        writeln!(reply.get_mut(), "{}", json!({"ok":true,"sent":"Sent to session abc123 in /garden."})).unwrap();
    });
    owner.send(&json!({"id":1,"prompt":[text("Check peer delivery.")]}));
    let lines = owner.until(|line| line["turn"] == "end" || line["request"].is_object());
    assert_eq!(lines.last().unwrap()["stopReason"], "end_turn", "{lines:?}");
    remote.join().unwrap();
    for _ in 1..8 {
        api.requests.recv_timeout(WAIT).unwrap();
    }
    let sent = api.requests.recv_timeout(WAIT).unwrap();
    let messages = sent["messages"].to_string();
    let not_running = "is saved but not running, so nothing reached it. `agent --on local --resume 5a5ed001` or /resume on its computer opens it again";
    assert_eq!(messages.matches(not_running).count(), 2, "SendMessage and TaskStop: {messages}");
    for expected in [
        "127.0.0.1:abc123",
        "working, in /garden, started by you",
        "127.0.0.1:xyz456",
        "idle, in /shed",
        "SendMessage needs a message.",
        "No subagent or session named missing. ListAgents lists the ones you can message.",
        "notify_when_idle works only for sessions on this computer.",
        "Sent to session abc123 in /garden. (on 127.0.0.1)",
    ] {
        assert!(messages.contains(expected), "missing {expected}: {messages}");
    }
}

#[test]
fn a_session_started_on_another_computer_is_listed_opened_and_stopped_from_tasks() {
    let home = temporary_repository("remote-tasks");
    let (listener, path) = peer(&home);
    let settings = home.dir.join(".agents/settings.json");
    let mut stored: Value = serde_json::from_str(&fs::read_to_string(&settings).unwrap()).unwrap();
    stored["serve_tailnet"] = json!(true);
    fs::write(&settings, stored.to_string()).unwrap();
    let api = fake_api(vec![]);
    let server = start_command(&home, local_agent(&home, &api).env("PATH", &path).args(["serve", "--trust", "--ask"]));
    let (mut owner, first) = Window::extended(&server.socket, CAPABILITY);
    let id = first[1]["session"].as_str().unwrap().to_string();
    let remote = std::thread::spawn(move || {
        let (mut list, request) = receive(&listener);
        assert_eq!(request["list"], true);
        let child = json!({"session":"abc123","title":"Fruit","busy":true,"cwd":"/garden","started_by":format!("mine:{id}")});
        let other = json!({"session":"xyz456","title":"Seed","busy":false,"cwd":"/shed","started_by":"mine:someone"});
        writeln!(list.get_mut(), "{}", json!({"sessions":[child,other]})).unwrap();
        drop(list);
        let (mut stop, request) = receive(&listener);
        assert_eq!(request["stop"], json!({"session":"abc123","by":id}));
        writeln!(stop.get_mut(), "{}", json!({"ok":true})).unwrap();
        listener
    });
    let panel = owner.command("/tasks");
    assert_eq!(panel["tasks"], json!([{"kind":"session","id":"127.0.0.1:abc123","summary":"127.0.0.1:abc123 · working · Fruit"}]));
    let commands: Vec<_> = panel["choices"].as_array().unwrap().iter().map(|choice| choice["command"].as_str().unwrap()).collect();
    assert_eq!(commands, ["/attach 127.0.0.1:abc123", "/tasks stop session 127.0.0.1:abc123"]);
    // Nothing is asked of the other computer until the person confirms.
    let confirm = owner.command(commands[1]);
    assert_eq!(owner.command(confirm["choices"][0]["command"].as_str().unwrap())["text"], "Stopped session 127.0.0.1:abc123.");
    let listener = remote.join().unwrap();

    // For the window, the starter is on this computer, on another one, or on the host itself.
    let host = std::thread::spawn(move || {
        let row = |id: &str, by: &str| json!({"session":id,"title":id,"busy":false,"cwd":"/garden","started_by":by});
        let (mut list, _) = receive(&listener);
        writeln!(list.get_mut(), "{}", json!({"sessions":[row("a", "mine:root"), row("b", "nas:root"), row("c", "root"), row("d", "../x:root")]})).unwrap();
        let (mut saved, request) = receive(&listener);
        assert_eq!(request["saved"], true);
        writeln!(saved.get_mut(), "{}", json!({"saved":[],"include_running":true})).unwrap();
    });
    let listed = capture(local_agent(&home, &api).env("PATH", &path).args(["connect", "--sessions", "--on", HOST]), "", 0).0;
    host.join().unwrap();
    let rows: Vec<Value> = serde_json::from_str(&listed).unwrap();
    let starters: Vec<_> = rows.iter().map(|row| (&row["started_by"], &row["starter"])).collect();
    let on = |host: &str| json!({"host":host,"session":"root"});
    assert_eq!(starters, [(&Value::Null, &on("local")), (&Value::Null, &on("nas")), (&json!("root"), &Value::Null), (&Value::Null, &Value::Null)]);
}
