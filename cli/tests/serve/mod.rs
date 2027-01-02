//! Two versions of the events client sharing an actual session process, a temporary Git repository
//! and the same loopback model used by the ACP editor tests.

use super::*;
use std::os::unix::net::UnixStream;
use std::time::Instant;

mod catalog;
mod cli;
mod files;
mod handoff;
mod lent_tools;
mod previous;
mod questions;
mod status;

struct Running {
    child: Child,
    socket: PathBuf,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn local_agent(home: &Home, api: &FakeApi) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_agent"));
    command
        .current_dir(home.project())
        .env_clear()
        .env("HOME", &home.dir)
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("SHELL", "/bin/sh")
        .env("ANTHROPIC_BASE_URL", &api.base)
        .env("OLLAMA_BASE_URL", "http://127.0.0.1:1/v1")
        .stdin(Stdio::null());
    command
}

/// One short-lived invocation. Bound it even when a regression sends it into the interactive loop.
fn capture(command: &mut Command, input: &str, code: i32) -> (String, String) {
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let deadline = Instant::now() + WAIT;
    while child.try_wait().unwrap().is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("agent {:?} did not finish", command.get_args());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(code), "agent {:?}: {output:?}", command.get_args());
    (String::from_utf8(output.stdout).unwrap(), String::from_utf8(output.stderr).unwrap())
}

fn start(home: &Home, api: &FakeApi, args: &[&str]) -> Running {
    start_command(home, local_agent(home, api).arg("serve").args(args))
}

fn start_command(home: &Home, command: &mut Command) -> Running {
    let child = command.spawn().unwrap();
    let socket = home.dir.join(format!(".agents/serve/{}.sock", child.id()));
    let mut running = Running { child, socket };
    let began = Instant::now();
    while UnixStream::connect(&running.socket).is_err() {
        let log = || std::fs::read_to_string(running.socket.with_extension("log")).unwrap_or_default();
        assert!(began.elapsed() < WAIT && running.child.try_wait().unwrap().is_none(), "agent serve did not listen: {}", log());
        std::thread::sleep(Duration::from_millis(20));
    }
    running
}

impl Window {
    fn managed(socket: &Path, resume: Option<(u64, u64)>) -> (Window, Vec<Value>) {
        Self::managed_resume(socket, resume, None)
    }

    fn managed_resume(socket: &Path, resume: Option<(u64, u64)>, generation: Option<u64>) -> (Window, Vec<Value>) {
        let writer = UnixStream::connect(socket).unwrap();
        writer.set_read_timeout(Some(WAIT)).unwrap();
        let mut hello = json!({"protocol":5,"version":"test","capabilities":["events","session_controls","mode_limit"],"max_mode":"ask"});
        if let Some((server, seq)) = resume {
            hello["resume"] = json!({"server":server,"seq":seq});
            if let Some(id) = generation {
                hello["resume"]["generation"] = json!(id);
            }
        }
        let mut window = Window { lines: BufReader::new(writer.try_clone().unwrap()).lines(), writer };
        window.send(&hello);
        let opening = window.until(|line| option(line, "model").is_some());
        assert_eq!(opening[0]["capabilities"], hello["capabilities"]);
        let live = opening.iter().position(|line| line["live"] == true).expect("live");
        assert_eq!(opening[live + 1]["update"]["sessionUpdate"], "available_commands_update");
        // The catalog can arrive after an automatic follow-up has already started a turn.
        for line in opening.iter().skip(live + 1) {
            let snapshot = matches!(line["update"]["sessionUpdate"].as_str(), Some("available_commands_update" | "config_option_update"));
            assert_eq!(line.get("seq").is_none(), snapshot, "{line}");
        }
        let allowed = option(opening.last().unwrap(), "mode").unwrap()["options"].as_array().unwrap();
        assert_eq!(allowed.iter().map(|mode| mode["value"].as_str().unwrap()).collect::<Vec<_>>(), ["ask", "plan"]);
        (window, opening)
    }

    fn control(&mut self, request: Value) -> Vec<Value> {
        self.send(&json!({"control":request}));
        self.until(|line| line["control"]["id"] == request["id"])
    }

    fn command(&mut self, text: &str) -> Value {
        let events = self.control(json!({"id":8,"method":"command","text":text}));
        let reply = &events.last().unwrap()["control"];
        assert!(reply["result"].is_object(), "{text}: {reply}");
        reply["result"].clone()
    }
}

fn option<'a>(line: &'a Value, id: &str) -> Option<&'a Value> {
    line["update"]["configOptions"].as_array()?.iter().find(|row| row["id"] == id)
}

fn temporary_repository(tag: &str) -> Home {
    // macOS's SUN_LEN leaves little room for the rest of the socket name.
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let next = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let home = Home { dir: PathBuf::from(format!("/tmp/agent-serve-{tag}-{}-{next}", std::process::id())) };
    std::fs::create_dir_all(home.project()).unwrap();
    home.save_key("sk-fake");
    let git = |args: &[&str]| assert!(Command::new("git").args(args).env("HOME", &home.dir).current_dir(home.project()).output().unwrap().status.success(), "git {args:?}");
    git(&["init", "-q", "-b", "main"]);
    std::fs::write(home.project().join("tracked.txt"), "before\n").unwrap();
    git(&["add", "tracked.txt"]);
    git(&["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "init"]);
    home
}

#[test]
fn a_managed_window_and_a_legacy_client_share_turns_but_never_control_replies() {
    let home = temporary_repository("shared");
    let api = fake_api(vec![
        reply(&[tool_use("toolu_change", "Bash", json!({"command":"echo after > tracked.txt"}))], "tool_use"),
        reply(&[text("Changed it.")], "end_turn"),
        reply(&[text("Still here.")], "end_turn"),
    ]);
    let server = start(&home, &api, &["--ask", "--model", "claude-sonnet-9"]);
    let (mut window, opening) = Window::managed(&server.socket, None);
    let server_id = opening[0]["server"].as_u64().unwrap();
    let client = opening[0]["client"].clone();
    let mut legacy = Window::attach(&server.socket, None);
    assert_eq!(legacy.until(|line| line["live"] == true)[0]["capabilities"], json!(["events"]));
    assert!(window.command("/help")["text"].as_str().unwrap().contains("/changes"));
    let denied = window.control(json!({"id":1,"method":"set_option","option":"mode","value":"full-access"}));
    assert!(denied.last().unwrap()["control"]["error"].is_string());
    let changed = window.control(json!({"id":2,"method":"set_option","option":"model","value":"claude-haiku-9"}));
    assert!(changed.iter().any(|line| option(line, "model").is_some_and(|row| row["currentValue"] == "claude-haiku-9")), "{changed:?}");
    let prompt = "Change the tracked file.";
    window.send(&json!({"id":3,"prompt":[text(prompt)]}));
    let before = window.until(|line| line["request"].is_object() || line["control"]["error"].is_string() || line["turn"] == "end");
    assert!(before.iter().any(|line| line["turn"] == "start" && line["by"] == client), "{before:?}");
    let pending = before.last().unwrap();
    let request = pending["request"]["id"].as_str().expect("permission request");
    assert_eq!(api.requests.recv_timeout(WAIT).unwrap()["model"], "claude-haiku-9");
    window.send(&json!({"id":4,"prompt":[text("Must not steer.")] }));
    let rejection = window.until(|line| line["control"]["id"] == 4);
    assert_eq!(rejection.len(), 1);
    assert!(rejection[0]["control"]["error"].is_string());
    drop(window);
    let (mut window, reopened) = Window::managed(&server.socket, Some((server_id, pending["seq"].as_u64().unwrap())));
    assert_eq!(reopened[1]["replay"], false);
    assert!(reopened.iter().all(|line| line.get("control").is_none() && line.get("request").is_none()));
    assert_eq!(option(reopened.last().unwrap(), "model").unwrap()["currentValue"], "claude-haiku-9");
    let old = legacy.until(|line| line["request"]["id"] == request);
    assert!(old.iter().all(|line| line["seq"].is_u64() && line.get("control").is_none()));
    legacy.send(&json!({"answer":{"id":request,"result":{"outcome":{"outcome":"selected","optionId":"allow_once"}}}}));
    window.until(|line| line["resolved"] == request);
    window.send(&json!({"answer":{"id":request,"result":{"outcome":{"outcome":"selected","optionId":"reject_once"}}}}));
    let end = window.until(|line| line["turn"] == "end");
    assert!(end.last().unwrap()["error"].is_null(), "{end:?}");
    let completed = legacy.until(|line| line["turn"] == "end");
    assert_eq!(completed.iter().filter(|line| line["resolved"] == request).count(), 1);
    let tracked = home.project().join("tracked.txt");
    assert_eq!(std::fs::read_to_string(&tracked).unwrap(), "after\n");
    let own = home.project().join("my-change.txt");
    std::fs::write(&own, "mine\n").unwrap();
    let changes = window.command("/changes");
    let rows = changes["choices"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{changes}");
    assert_eq!(rows[0]["label"], "tracked.txt");
    assert!(window.command(rows[0]["command"].as_str().unwrap())["text"].as_str().unwrap().contains("+after"));
    let git = window.command("/git")["text"].as_str().unwrap().to_string();
    assert!(git.contains("tracked.txt") && git.contains("my-change.txt"), "{git}");
    let rewind = window.control(json!({"method":"rewind","nth":0,"files":true,"id":5,"expected":prompt}));
    assert_eq!(rewind[0]["replay"], true);
    assert_eq!(rewind.last().unwrap()["control"]["result"]["draft"], prompt);
    assert_eq!(std::fs::read_to_string(&tracked).unwrap(), "before\n");
    assert_eq!(std::fs::read_to_string(&own).unwrap(), "mine\n");
    let id = opening[1]["session"].as_str().unwrap();
    let transcript = std::fs::read_to_string(home.dir.join(format!(".agents/sessions/{id}.jsonl"))).unwrap();
    let entries = transcript.lines().map(|line| serde_json::from_str::<Value>(line).unwrap()["type"].clone()).collect::<Vec<_>>();
    for kind in ["tool_checkpoint", "rewind"] {
        assert!(entries.contains(&json!(kind)), "{entries:?}");
    }
    drop(window);
    legacy.send(&json!({"prompt":[text("Are you still there?")]}));
    let after = legacy.until(|line| line["turn"] == "end");
    assert!(after.iter().all(|line| line.get("control").is_none() && line["update"]["sessionUpdate"] != "config_option_update"));
    assert!(after.iter().any(|line| line["update"]["content"]["text"] == "Still here."));
}

#[test]
fn git_checkouts_include_clean_worktrees_stable_selections_counts_and_safe_names() {
    let home = temporary_repository("git-panel");
    let cwd = home.project();
    let linked = home.dir.join("linked");
    assert!(Command::new("git").env("HOME", &home.dir).current_dir(&cwd).args(["worktree", "add", "--quiet", "-b", "spare"]).arg(&linked).output().unwrap().status.success());
    std::fs::write(cwd.join("tracked.txt"), "after\nnext\n").unwrap();
    std::fs::write(cwd.join("new.bin"), [0, 255, 1]).unwrap();
    std::fs::write(cwd.join("sk-test-private-file"), "secret=private").unwrap();
    let api = fake_api(vec![]);
    let server = start(&home, &api, &["--ask"]);
    let (mut owner, _) = Window::managed(&server.socket, None);
    let listing = owner.command("/git");
    let checkouts = listing["git"]["checkouts"].as_array().expect("grouped checkouts");
    assert_eq!(checkouts.len(), 2);
    let (repo, other) = (&checkouts[0], &checkouts[1]);
    assert!(repo["linked"] == false && repo["branch"] == "main" && repo["path"].is_string());
    assert!(other["linked"] == true && other["branch"] == "spare" && other["files"] == json!([]));
    assert_eq!(repo["repo"], other["repo"]);
    let files = repo["files"].as_array().unwrap();
    let changed = files.iter().find(|file| file["path"] == "tracked.txt").unwrap();
    assert_eq!(changed["added"], 2);
    assert_eq!(changed["removed"], 1);
    assert_eq!(changed["status"], " M");
    let binary = files.iter().find(|file| file["path"] == "new.bin").unwrap();
    assert!(binary["added"].is_null() && binary["removed"].is_null());
    assert!(!listing.to_string().contains("sk-test-private-file"));
    let selection = changed["command"].as_str().unwrap();
    assert!(listing["choices"].as_array().unwrap().iter().any(|choice| choice["command"] == selection));
    assert!(owner.command(selection)["text"].as_str().unwrap().contains("+next"));
    std::fs::write(cwd.join("tracked.txt"), "before\n").unwrap();
    let stale = owner.control(json!({"id":8,"method":"command","text":selection}));
    assert!(stale.last().unwrap()["control"]["error"].as_str().unwrap().contains("no longer listed"));
}

#[test]
fn compact_shows_only_a_live_status_without_the_private_focus() {
    let home = temporary_repository("compact-live");
    let api = fake_api(vec![reply(&[text("Summary.")], "end_turn")]);
    let server = start(&home, &api, &["--ask"]);
    let (mut owner, _) = Window::managed(&server.socket, None);
    let (mut observer, _) = Window::managed(&server.socket, None);
    let mut legacy = Window::attach(&server.socket, None);
    legacy.until(|line| line["live"] == true);
    let before = owner.control(json!({"id":8,"method":"command","text":"/compact private focus"}));
    let notice = |line: &&Value| line["update"]["title"] == "Compacting context...";
    assert_eq!(before.iter().filter(notice).count(), 1, "{before:?}");
    let during = observer.until(|line| line["turn"] == "end");
    let notices = during.iter().filter(notice).collect::<Vec<_>>();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0]["update"]["sessionUpdate"], "notice");
    assert!(notices[0].get("seq").is_none());
    assert!(!format!("{during:?}").contains("private focus"));
    let old = legacy.until(|line| line["turn"] == "end");
    assert_eq!(old.iter().filter(notice).count(), 0);
    let (_, replay) = Window::managed(&server.socket, None);
    assert_eq!(replay.iter().filter(notice).count(), 0);
}

#[test]
fn a_manual_todo_edit_survives_an_immediate_restart_without_adding_a_prompt_to_replay() {
    let home = temporary_repository("todos");
    let api = fake_api(vec![
        reply(&[tool_use("toolu_todo", "Todo", json!({"action":"create","subject":"Check the summary"}))], "tool_use"),
        reply(&[text("Created.")], "end_turn"),
        reply(&[text("Read it.")], "end_turn"),
        reply(&[text("Done.")], "end_turn"),
    ]);
    let server = start(&home, &api, &["--ask"]);
    let (mut owner, first) = Window::managed(&server.socket, None);
    let id = first[1]["session"].as_str().unwrap();
    owner.send(&json!({"id":1,"prompt":[text("Add a task.")]}));
    let events = owner.until(|line| line["turn"] == "end" || line["request"].is_object());
    let status = |events: &[Value]| events.iter().rev().find(|line| line["update"]["sessionUpdate"] == "plan").map(|line| line["update"]["entries"][0]["status"].clone());
    assert_eq!(status(&events), Some(json!("pending")), "{events:?}");
    let command = owner.command("/todos")["choices"][0]["command"].clone();
    let edited = owner.control(json!({"id":2,"method":"command","text":command}));
    assert!(edited.last().unwrap()["control"]["result"]["text"].as_str().unwrap().contains("in_progress"));
    drop(owner);
    drop(server);
    let server = start(&home, &api, &["--ask", "--resume", id]);
    let (mut owner, replay) = Window::managed(&server.socket, None);
    assert!(owner.command("/todos")["text"].as_str().unwrap().contains("in_progress"));
    assert_eq!(status(&edited), Some(json!("in_progress")));
    assert_eq!(status(&replay), status(&edited));
    owner.send(&json!({"id":3,"prompt":[text("Read the list.")]}));
    owner.until(|line| line["turn"] == "end");
    for _ in 0..2 {
        api.requests.recv_timeout(WAIT).unwrap();
    }
    let note = "The user set todo #1";
    let request = api.requests.recv_timeout(WAIT).unwrap();
    assert!(request["messages"].as_array().unwrap().last().unwrap().to_string().contains(note));
    drop(owner);
    drop(server);
    let server = start(&home, &api, &["--ask", "--resume", id]);
    let (mut owner, replay) = Window::managed(&server.socket, None);
    let prompts = replay.iter().filter(|line| line["update"]["sessionUpdate"] == "user_message_chunk").map(|line| &line["update"]["content"]["text"]).collect::<Vec<_>>();
    assert_eq!(prompts, ["Add a task.", "Read the list."]);
    assert!(!json!(replay).to_string().contains(note));
    owner.send(&json!({"id":4,"prompt":[text("Finish.")]}));
    owner.until(|line| line["turn"] == "end");
    let request = api.requests.recv_timeout(WAIT).unwrap();
    assert!(!request["messages"].as_array().unwrap().last().unwrap().to_string().contains(note));
    let deleted = owner.control(json!({"id":5,"method":"command","text":"/todos delete 1"}));
    assert!(deleted.iter().any(|line| line["update"]["entries"] == json!([])));
    drop(owner);
    drop(server);
    let session = start(&home, &api, &["--ask", "--resume", id]);
    let (mut owner, _) = Window::managed(&session.socket, None);
    assert!(!owner.command("/todos").to_string().contains("Check the summary"));
}

#[test]
fn window_goals_can_change_during_a_turn_and_clear_does_not_reinterpret_a_saved_objective() {
    let home = temporary_repository("window-goal");
    let complete = |id| reply(&[tool_use(id, "Goal", json!({"action":"complete","evidence":"Finished the check."}))], "tool_use");
    let api = fake_api(vec![
        complete("literal"),
        reply(&[text("The literal objective.")], "end_turn"),
        reply(&[tool_use("edit", "Bash", json!({"command":"echo after > tracked.txt"}))], "tool_use"),
        reply(&[text("First turn finished.")], "end_turn"),
        complete("done"),
        reply(&[text("Goal finished.")], "end_turn"),
    ]);
    let server = start(&home, &api, &["--ask", "--title", "Goal"]);
    let (mut owner, first) = Window::managed(&server.socket, None);
    let id = first[1]["session"].as_str().unwrap();
    let mut terminal = Window::terminal(&server.socket);
    terminal.type_command("/goal clear");
    let ended = owner.until(|line| line["turn"] == "end" || line["request"].is_object());
    assert_eq!(ended.last().unwrap()["turn"], "end", "{ended:?}");
    assert!(owner.command("/goal")["text"].as_str().unwrap().starts_with("Goal (complete): clear\n"));
    drop(terminal);
    drop(owner);
    drop(server);
    let resumed = start(&home, &api, &["--resume", id, "--ask"]);
    let (mut window, _) = Window::managed(&resumed.socket, None);
    assert!(window.command("/goal")["text"].as_str().unwrap().starts_with("Goal (complete): clear\n"));
    assert_eq!(window.command("/goal clear")["text"], "Goal stopped.");
    let empty = "No goal. Set one with /goal <objective>.";
    assert_eq!(window.command("/goal")["text"], empty);
    for action in ["resume", "pause", "stop", "clear", "done"] {
        let denied = window.control(json!({"method":"command","id":9,"text":format!("/goal {action}")}));
        assert_eq!(denied.last().unwrap()["control"]["error"], empty);
    }
    window.send(&json!({"id":10,"prompt":[text("Start the first turn.")]}));
    let first = window.until(|line| line["request"].is_object());
    let request = first.last().unwrap()["request"]["id"].clone();
    for (action, expected) in [
        ("First objective", "Goal set."),
        ("pause", "Goal paused."),
        ("resume", "Goal resumed."),
        ("done", "Goal marked done."),
        ("clear", "Goal stopped."),
        ("Final objective", "Goal set."),
        ("pause", "Goal paused."),
        ("resume", "Goal resumed."),
    ] {
        let result = window.command(&format!("/goal {action}"));
        assert_eq!(result["text"], expected);
        assert!(result.get("started").is_none());
    }
    assert!(window.command("/goal")["text"].as_str().unwrap().starts_with("Goal (active): Final objective\n"));
    window.send(&json!({"answer":{"id":request,"result":{"outcome":{"outcome":"selected","optionId":"allow_once"}}}}));
    let finish = window.until(|line| line["turn"] == "end" || line["request"].is_object());
    assert!(finish.iter().any(|line| line["steered"].as_str().is_some_and(|text| text.contains("Final objective"))), "{finish:?}");
    assert!(window.command("/goal")["text"].as_str().unwrap().starts_with("Goal (complete): Final objective\n"));
    let requests = api.requests.try_iter().collect::<Vec<_>>();
    assert_eq!(requests.len(), 6);
    assert!(requests[4]["messages"].to_string().contains("Final objective"));
    assert!(!json!(requests).to_string().contains("First objective"));
}

#[test]
fn steering_does_not_create_a_phantom_turn_or_change_the_queued_prompt_on_restart() {
    let home = temporary_repository("steering");
    let api = fake_api(vec![
        reply(&[tool_use("toolu_change", "Bash", json!({"command":"echo after > tracked.txt"}))], "tool_use"),
        reply(&[text("Applied your guidance.")], "end_turn"),
        reply(&[text("The next reply.")], "end_turn"),
    ]);
    let server = start(&home, &api, &["--ask", "--model", "claude-sonnet-9"]);
    let (mut window, opening) = Window::managed(&server.socket, None);
    let id = opening[1]["session"].as_str().unwrap();
    window.send(&json!({"id":1,"prompt":[text("Start editing.")]}));
    let mut live = window.until(|line| line["request"].is_object());
    let request = live.last().unwrap()["request"]["id"].clone();
    for (n, method, content) in [(2, "steer", "Check existing files."), (3, "queue", "Review the result.")] {
        let response = window.control(json!({"id":n,"method":method,"text":content}));
        assert!(response.last().unwrap()["control"]["result"].is_object(), "{response:?}");
    }
    window.send(&json!({"answer":{"id":request,"result":{"outcome":{"outcome":"selected","optionId":"allow_once"}}}}));
    for _ in 0..2 {
        live.extend(window.until(|line| line["turn"] == "end"));
        assert!(live.last().unwrap()["error"].is_null(), "{live:?}");
    }
    let check = |events: &[Value]| {
        let prompts = events.iter().filter(|line| line["update"]["sessionUpdate"] == "user_message_chunk").map(|line| &line["update"]["content"]["text"]).collect::<Vec<_>>();
        assert_eq!(prompts, ["Start editing.", "Review the result."]);
        assert_eq!(events.iter().filter(|line| line["turn"] == "start").count(), 2);
        assert_eq!(events.iter().filter(|line| line["steered"] == "Check existing files.").count(), 1);
        assert!(events.iter().take_while(|line| line["turn"] != "end").any(|line| line["steered"].is_string()));
    };
    check(&live);
    check(&Window::managed(&server.socket, None).1);
    let sizes = live.iter().filter(|line| line["update"]["sessionUpdate"] == "usage_update").map(|line| &line["update"]["size"]).collect::<Vec<_>>();
    assert_eq!(sizes, [200000, 200000, 200000]);
    api.requests.recv_timeout(WAIT).unwrap();
    let sent = api.requests.recv_timeout(WAIT).unwrap()["messages"].to_string();
    assert!(sent.contains("Check existing files.") && !sent.contains("Review the result.") && !sent.contains("steered"));
    drop(window);
    drop(server);
    let server = start(&home, &api, &["--resume", id]);
    let (_, replay) = Window::managed(&server.socket, None);
    check(&replay);
}

#[test]
fn usage_follows_the_current_catalog_and_survives_a_cold_replay() {
    let home = temporary_repository("usage");
    let api = fake_api(vec![reply(&[text("The reply.")], "end_turn")]);
    let settings = home.dir.join(".agents/settings.json");
    let windows = |size| json!({"context_windows":{"anthropic/claude-haiku-9":size}});
    std::fs::write(&settings, windows(250_000).to_string()).unwrap();
    let server = start(&home, &api, &["--ask", "--model", "claude-sonnet-9"]);
    let (mut owner, first) = Window::managed(&server.socket, None);
    let id = first[1]["session"].as_str().unwrap();
    let usage = |lines: &[Value]| {
        let frame = lines.iter().rev().find(|line| line["update"]["sessionUpdate"] == "usage_update").expect("usage update");
        assert!(frame["seq"].is_u64() && frame["update"]["used"].as_u64().unwrap() > 0);
        frame["update"].clone()
    };
    owner.send(&json!({"prompt":[text("Hello.")],"id":1}));
    let before = usage(&owner.until(|line| line["turn"] == "end"));
    assert_eq!(before["size"], 200_000);
    assert!(before.get("cost").is_none());
    let changed = usage(&owner.control(json!({"method":"set_option","option":"model","value":"claude-haiku-9","id":2})));
    assert_eq!(changed["used"], before["used"]);
    assert_eq!(changed["size"], 250_000);
    assert!(changed.get("cost").is_none());
    assert_eq!(usage(&Window::managed(&server.socket, None).1), changed);
    drop(owner);
    drop(server);
    // The provider billed one request in an earlier run. The two fake models have no catalog price.
    let path = home.dir.join(format!(".agents/sessions/{id}.jsonl"));
    let mut file = std::fs::OpenOptions::new().append(true).open(path).unwrap();
    writeln!(file, "{}", json!({"type":"usage","input":20,"output":5,"cache_read":2,"cache_write":3,"timestamp":1,"model":"earlier","billed":0.375})).unwrap();
    drop(file);
    std::fs::write(&settings, windows(300_000).to_string()).unwrap();
    let server = start(&home, &api, &["--ask", "--resume", id]);
    let (_, replay) = Window::managed(&server.socket, None);
    assert_eq!(option(replay.last().unwrap(), "model").unwrap()["currentValue"], "claude-haiku-9");
    let resumed = usage(&replay);
    assert_eq!(resumed["size"], 300_000);
    assert_eq!(resumed["cost"], json!({"amount":0.375,"currency":"USD"}));
    let mut old = Window::attach(&server.socket, None);
    assert_eq!(usage(&old.until(|line| line["live"] == true)), resumed);
}

#[test]
fn clear_uses_the_terminal_defaults_in_both_saved_and_private_threads_but_clone_preserves_overrides() {
    let home = temporary_repository("clear-defaults");
    let api = fake_api(vec![]);
    let settings = home.dir.join(".agents/settings.json");
    let defaults = json!({"default_model":"claude-sonnet-9","default_thinking":"medium","permission_mode":"ask","other":"keep"});
    std::fs::write(&settings, defaults.to_string()).unwrap();
    let verify = |socket: &Path, model: &str, level: &str| {
        let (_, events) = Window::managed(socket, None);
        let selected = |id: &str| option(events.last().unwrap(), id).unwrap()["currentValue"].clone();
        assert_eq!(selected("model"), model);
        assert_eq!(selected("effort"), level);
        assert_eq!(selected("mode"), "ask");
    };
    for private in [false, true] {
        let args: &[&str] = if private { &["--ask", "--no-session"] } else { &["--ask"] };
        let server = start(&home, &api, args);
        let (mut owner, _) = Window::managed(&server.socket, None);
        for (option, value) in [("model", "claude-haiku-9"), ("effort", "low")] {
            let events = owner.control(json!({"id":4,"method":"set_option","option":option,"value":value}));
            assert!(events.last().unwrap()["control"]["result"].is_object());
        }
        for command in ["/clone", "/clear"] {
            let question = owner.command(command);
            let reply = owner.command(question["choices"][0]["command"].as_str().unwrap());
            let (model, level) = if command == "/clone" { ("claude-haiku-9", "low") } else { ("claude-sonnet-9", "medium") };
            if private {
                assert!(reply.get("session").is_none());
                verify(&server.socket, model, level);
            } else {
                let id = reply["session"].as_str().unwrap();
                // The picker rechecks both the destination and directory before opening a tab,
                // even if the new thread has no prompts. A normal abandoned session stays hidden.
                let discovered = capture(local_agent(&home, &api).args(["connect", "--sessions"]), "", 0).0;
                let entries = serde_json::from_str::<Vec<Value>>(&discovered).unwrap();
                let target = entries.iter().find(|row| row["session"] == id).unwrap_or_else(|| panic!("can't open {reply} in {entries:?}"));
                assert!(target["saved"] == true && target["running"] == false && target["turns"] == 0);
                assert_eq!(target["cwd"], reply["cwd"]);
                let branch = start(&home, &api, &["--resume", id]);
                verify(&branch.socket, model, level);
                verify(&server.socket, "claude-haiku-9", "low");
            }
        }
    }
    assert_eq!(std::fs::read_to_string(settings).unwrap(), defaults.to_string());
    assert!(api.requests.try_recv().is_err());
}

#[test]
fn restarting_uses_the_current_catalog_and_explicit_flags_and_never_raises_permissions() {
    let home = temporary_repository("restart");
    let api = fake_api(vec![]);
    let settings = home.dir.join(".agents/settings.json");
    let defaults = json!({"model":"claude-sonnet-9","thinking":"medium","permission_mode":"ask","unknown":{"keep":true}});
    std::fs::write(&settings, defaults.to_string()).unwrap();
    let server = start(&home, &api, &["--ask"]);
    let (mut window, opening) = Window::managed(&server.socket, None);
    let id = opening[1]["session"].as_str().unwrap();
    for (field, value) in [("model", "claude-haiku-9"), ("effort", "low")] {
        let changed = window.control(json!({"id":4,"method":"set_option","option":field,"value":value}));
        assert!(changed.last().unwrap()["control"]["result"].is_object());
    }
    drop(window);
    drop(server);
    let check = |args: &[&str], model: &str, effort: &str| {
        let server = start(&home, &api, args);
        let (_, opening) = Window::managed(&server.socket, None);
        let selected = |id: &str| option(opening.last().unwrap(), id).unwrap()["currentValue"].clone();
        assert_eq!(selected("model"), model);
        assert_eq!(selected("effort"), effort);
        assert_eq!(selected("mode"), "ask");
    };
    check(&["--resume", id], "claude-haiku-9", "low");
    check(&["--resume", id, "--model", "claude-sonnet-9", "--thinking", "high", "--ask"], "claude-sonnet-9", "high");
    let path = home.dir.join(format!(".agents/sessions/{id}.jsonl"));
    let mut file = std::fs::OpenOptions::new().append(true).open(path).unwrap();
    writeln!(file, "{}", json!({"type":"config","mode":"full access","model":"provider-no-longer-on-this-computer/model","effort":"unknown"})).unwrap();
    check(&["--resume", id], "claude-sonnet-9", "medium");
    assert_eq!(std::fs::read_to_string(settings).unwrap(), defaults.to_string());
}

#[test]
fn user_messages_show_names_not_file_contents_or_context_live_and_after_a_process_restart() {
    let home = temporary_repository("files");
    let api = fake_api(vec![reply(&[text("I read them.")], "end_turn")]);
    let server = start(&home, &api, &["--ask"]);
    let (mut window, opening) = Window::managed(&server.socket, None);
    let id = opening[1]["session"].as_str().unwrap();
    let image = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFgAI/ScL6UAAAAABJRU5ErkJggg==";
    let blocks = [
        json!({"type":"text","text":"historical context","_meta":{"adeContext":true}}),
        text("Read these files."),
        json!({"type":"resource","resource":{"uri":"file:///private/project/notes.md","text":"attachment contents"}}),
        json!({"type":"resource_link","uri":"file:///private/project/archive.zip","name":"archive.zip"}),
        json!({"type":"image","data":image,"mimeType":"image/png","uri":"file:///private/project/a.png"}),
        json!({"type":"image","data":image,"mimeType":"image/png","uri":"file:///private/project/blobs/1a2d/b.png"}),
    ];
    window.send(&json!({"id":7,"prompt":blocks}));
    let live = window.until(|line| line["turn"] == "end" || line["control"]["error"].is_string());
    let check = |events: &[Value]| {
        let user = events.iter().filter(|line| line["update"]["sessionUpdate"] == "user_message_chunk").map(|line| line["update"]["content"]["text"].as_str().unwrap()).collect::<String>();
        assert_eq!(user, "Read these files.", "{events:?}");
        let turn = events.iter().find(|line| line["turn"] == "start").unwrap();
        assert_eq!(turn["attachments"], json!(["notes.md", "archive.zip", "a.png", "blobs/1a2d/b.png"]));
        let wire = json!(events).to_string();
        for private in ["historical context", "attachment contents", "/private/project/", image] {
            assert!(!wire.contains(private));
        }
    };
    check(&live);
    let sent = api.requests.recv_timeout(WAIT).unwrap()["messages"].to_string();
    assert!(sent.contains("historical context") && sent.contains("attachment contents"));
    assert!(!sent.contains("adeContext") && !sent.contains("attachments"));
    drop(window);
    drop(server);
    let server = start(&home, &api, &["--resume", id]);
    let (mut window, opening) = Window::managed(&server.socket, None);
    check(&opening);
    let rewind = window.control(json!({"id":1,"method":"rewind","nth":0,"files":false,"expected":"Read these files."}));
    assert_eq!(rewind.last().unwrap()["control"]["result"]["draft"], "Read these files.");
}

#[test]
fn a_window_session_round_trips_through_print_json_and_headless_without_changing_their_output() {
    let home = temporary_repository("scripts");
    let rejected = json!({"error":{"type":"invalid_request_error","message":"Rejected by the fixture."}}).to_string();
    let api = fake_api(vec![
        reply(&[text("Window reply.")], "end_turn"),
        reply(&[text("Printed.")], "end_turn"),
        reply(&[text("Summarized.")], "end_turn"),
        reply(&[text("Finished.")], "end_turn"),
        rejected.clone(),
        rejected.clone(),
        rejected,
    ]);
    let server = start(&home, &api, &["--ask"]);
    let (mut owner, first) = Window::managed(&server.socket, None);
    let id = first[1]["session"].as_str().unwrap();
    let context = json!({"type":"text","_meta":{"adeContext":true},"text":"Private model context."});
    let file = json!({"type":"resource","resource":{"uri":"file:///tmp/notes.md","text":"Private file contents."}});
    owner.send(&json!({"id":7,"prompt":[context,text("Use my notes."),file]}));
    owner.until(|line| line["turn"] == "end");
    api.requests.recv_timeout(WAIT).unwrap();
    let path = home.dir.join(format!(".agents/sessions/{id}.jsonl"));
    let exported = home.project().join(format!("session-{id}.jsonl"));
    let before = std::fs::read(&path).unwrap();
    owner.command("/export");
    // The automatic title can finish while the export runs. Only new entries may follow its snapshot.
    let snapshot = std::fs::read(&exported).unwrap();
    assert!(snapshot.starts_with(&before) && std::fs::read(&path).unwrap().starts_with(&snapshot));
    drop(owner);
    drop(server);

    let run = |mode: &str, task: &str, success: bool| {
        let (stdout, stderr) = capture(local_agent(&home, &api).args([mode, "--ask", "--model", "claude-sonnet-9", "--resume", id, task]), "", if success { 0 } else { 1 });
        if !success {
            assert!(stderr.contains("Rejected by the fixture."));
        }
        let messages = api.requests.recv_timeout(WAIT).unwrap()["messages"].to_string();
        assert!(messages.contains("Private model context.") && messages.contains("Private file contents.") && messages.contains(task));
        assert!(!messages.contains("adeContext") && !messages.contains("attachments"));
        assert!(!stdout.contains("Private") && !stdout.contains(r#""control":"#), "{mode}: {stdout}");
        stdout
    };
    assert_eq!(run("-p", "Print.", true), "Printed.\n");
    let summary: Value = serde_json::from_str(&run("--json", "Summarize.", true)).unwrap();
    assert_eq!(summary["session_id"], id);
    assert_eq!(summary["final_output"], "Summarized.");
    assert!(summary["usage"]["input_tokens"].is_u64());
    let events = run("--headless", "Finish.", true).lines().map(|line| serde_json::from_str::<Value>(line).unwrap()).collect::<Vec<_>>();
    assert_eq!(events.iter().map(|line| line["type"].as_str().unwrap()).collect::<Vec<_>>(), ["session", "usage", "done"]);
    assert!(events[0]["path"].as_str().unwrap().ends_with(&format!("/{id}.jsonl")));
    assert_eq!(events[2]["answer"], "Finished.");
    assert!(run("-p", "Reject print.", false).is_empty());
    let failure: Value = serde_json::from_str(&run("--json", "Reject JSON.", false)).unwrap();
    assert!(failure["error"].as_str().unwrap().contains("Rejected by the fixture."));
    let failure = run("--headless", "Reject headless.", false);
    let last: Value = serde_json::from_str(failure.lines().last().unwrap()).unwrap();
    assert_eq!(last["type"], "error");
    assert!(last["message"].as_str().unwrap().contains("Rejected by the fixture."));
    let server = start(&home, &api, &["--ask", "--resume", id]);
    let replay = Window::managed(&server.socket, None).1;
    let prompts = replay.iter().filter(|line| line["update"]["sessionUpdate"] == "user_message_chunk").map(|line| &line["update"]["content"]["text"]).collect::<Vec<_>>();
    assert_eq!(prompts, ["Use my notes.", "Print.", "Summarize.", "Finish."]);
    assert!(replay.iter().any(|line| line["attachments"] == json!(["notes.md"])));
    assert!(!json!(replay).to_string().contains("Private"));
}

#[test]
fn reloading_a_template_publishes_its_hint_and_runs_it_only_once() {
    let home = temporary_repository("templates");
    let api = fake_api(vec![reply(&[text("The result.")], "end_turn")]);
    let server = start(&home, &api, &["--ask"]);
    let (mut owner, _) = Window::managed(&server.socket, None);
    let (mut observer, _) = Window::managed(&server.socket, None);
    let path = home.dir.join(".agents/prompts/demo.md");
    let skill = home.dir.join(".agents/skills/report/SKILL.md");
    std::fs::create_dir_all(skill.parent().unwrap()).unwrap();
    std::fs::write(&skill, "---\nname: report\ndescription: Report on a topic\nargument-hint: \"[scope]\"\n---\nPrivate skill body.").unwrap();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "---\ndescription: Show your work\nargument-hint: \"[topic]\"\n---\nPrivate template body. Topic: $ARGUMENTS").unwrap();
    owner.command("/reload-skills");
    let list = observer.until(|line| line["update"]["sessionUpdate"] == "available_commands_update");
    let update = &list.last().unwrap()["update"];
    let commands = update["availableCommands"].as_array().unwrap();
    let waiting = update["_meta"]["agent"]["waitCommands"].as_array().expect("waitCommands");
    for name in ["rename-title-ai", "clear", "changes", "code-review", "handoff", "skill:report", "prompt:demo"] {
        assert!(waiting.iter().any(|item| item == name), "{name}");
    }
    for name in ["exit", "goal", "workspace", "worktree", "help", "hotkeys", "btw", "rename-title"] {
        assert!(!waiting.iter().any(|item| item == name), "{name}");
    }
    assert!(waiting.iter().all(|item| commands.iter().any(|command| command["name"] == *item)));
    assert!(commands.iter().any(|row| row["name"] == "exit"));
    assert!(commands.iter().any(|row| row["name"] == "skill:report" && row["input"]["hint"] == "[scope]"));
    assert!(!json!(commands).to_string().contains("Private skill body."));
    let command = commands.iter().find(|row| row["name"] == "prompt:demo").expect("new template");
    assert_eq!(command["input"]["hint"], "[topic]");
    assert_eq!(command["description"], "Show your work");
    assert_eq!(owner.command("/prompt:demo tests")["started"], true);
    let events = observer.until(|line| line["turn"] == "end");
    assert_eq!(events.iter().filter(|line| line["turn"] == "start").count(), 1);
    assert!(events.iter().any(|line| line["update"]["content"]["text"] == "/prompt:demo tests"));
    assert!(!json!(events).to_string().contains("Private template body"));
    let req = api.requests.recv_timeout(WAIT).unwrap();
    assert!(req["messages"].to_string().contains("Private template body. Topic: tests"));
    std::fs::remove_file(path).unwrap();
    std::fs::remove_file(skill).unwrap();
    owner.command("/reload-skills");
    let list = observer.until(|line| line["update"]["sessionUpdate"] == "available_commands_update");
    assert!(!json!(list).to_string().contains("prompt:demo"));
    assert!(!json!(list).to_string().contains("skill:report"));
    let stale = owner.control(json!({"id":8,"method":"command","text":"/prompt:demo tests"}));
    assert!(stale.last().unwrap()["control"]["error"].is_string());
    assert!(api.requests.try_recv().is_err());
}

#[test]
fn session_actions_create_independent_threads_and_confirmations_belong_to_one_connection() {
    let home = temporary_repository("branches");
    let api = fake_api(vec![reply(&[text("The original.")], "end_turn")]);
    let server = start(&home, &api, &["--ask"]);
    let (mut owner, initial) = Window::managed(&server.socket, None);
    let (mut observer, _) = Window::managed(&server.socket, None);
    let id = initial[1]["session"].as_str().unwrap();
    owner.send(&json!({"id":4,"prompt":[text("Remember the original.")]}));
    owner.until(|line| line["turn"] == "end");
    let session = home.dir.join(format!(".agents/sessions/{id}.jsonl"));
    let imported = home.project().join("import me.jsonl");
    let original = std::fs::read_to_string(&session).unwrap();
    let mut records = original.lines().map(|line| serde_json::from_str::<Value>(line).unwrap()).collect::<Vec<_>>();
    records[0]["id"] = json!("transferred01");
    std::fs::write(&imported, records.iter().map(|line| format!("{line}\n")).collect::<String>()).unwrap();
    for (action, keep) in [("/clone", true), ("/clear", false), ("/import import me.jsonl", true)] {
        let ask = owner.command(action);
        assert!(ask.get("session").is_none());
        let confirm = ask["choices"][0]["command"].as_str().unwrap();
        let stolen = observer.control(json!({"id":9,"method":"command","text":confirm}));
        assert!(stolen.last().unwrap()["control"]["error"].is_string());
        let created = owner.command(confirm);
        let other_id = created["session"].as_str().unwrap();
        assert_ne!(other_id, id);
        let directory = Path::new(created["cwd"].as_str().unwrap());
        assert!(directory.join("tracked.txt").exists());
        assert!(created.get("host").is_none());
        let copy = std::fs::read_to_string(home.dir.join(format!(".agents/sessions/{other_id}.jsonl"))).unwrap();
        assert_eq!(copy.contains("Remember the original."), keep);
        let replayed = owner.control(json!({"id":10,"method":"command","text":confirm}));
        assert!(replayed.last().unwrap()["control"]["error"].is_string());
        assert!(observer.command("/session")["text"].as_str().unwrap().contains(id));
        assert_eq!(owner.command("/copy")["copy"], "The original.");
    }
    let invalid = owner.control(json!({"id":11,"method":"command","text":"/move local"}));
    assert!(invalid.last().unwrap()["control"]["error"].is_string());
    let result = owner.command("/btw Separate question");
    assert!(result["text"].as_str().unwrap().contains("Fake title"));
    assert!(!observer.command("/btw").to_string().contains("Separate question"));
    assert!(!std::fs::read_to_string(session).unwrap().contains("Separate question"));
}

#[test]
fn a_terminals_clone_asks_again_and_hears_from_the_jobs_the_original_started() {
    let home = temporary_repository("clone");
    let api = fake_api(vec![
        reply(&[tool_use("toolu_job", "Bash", json!({"command":"while [ ! -e ready ]; do sleep 0.1; done; echo pears-sorted","run_in_background":true}))], "tool_use"),
        reply(&[tool_use("toolu_touch", "Bash", json!({"command":"touch one"}))], "tool_use"),
        reply(&[tool_use("toolu_again", "Bash", json!({"command":"touch one"}))], "tool_use"),
        reply(&[text("The job runs.")], "end_turn"),
        reply(&[tool_use("toolu_cloned", "Bash", json!({"command":"touch one"}))], "tool_use"),
        reply(&[text("The job ended.")], "end_turn"),
    ]);
    let server = start(&home, &api, &["--ask", "--model", "claude-sonnet-9"]);
    let (mut owner, opening) = Window::managed(&server.socket, None);
    let original = opening[1]["session"].as_str().unwrap().to_owned();
    let mut terminal = Window::terminal(&server.socket);
    let answer = |window: &mut Window, option: &str| {
        let line = window.until(|line| line["request"].is_object()).pop().unwrap();
        window.send(&json!({"answer":{"id":line["request"]["id"],"result":{"outcome":{"outcome":"selected","optionId":option}}}}));
        line.to_string()
    };
    owner.send(&json!({"id":2,"prompt":[text("Sort the pears.")]}));
    answer(&mut owner, "allow_once");
    assert!(answer(&mut owner, "allow_always").contains("touch one"));
    let turn = owner.until(|line| line["turn"] == "end" || line["request"].is_object());
    assert_eq!(turn.last().unwrap()["turn"], "end", "the session remembers the answer: {turn:?}");

    terminal.type_command("/clone");
    let cloned = owner.until(|line| line["session"].is_string()).pop().unwrap()["session"].as_str().unwrap().to_owned();
    assert_ne!(cloned, original);
    let read = |id: &str| std::fs::read_to_string(home.dir.join(format!(".agents/sessions/{id}.jsonl"))).unwrap();
    let before = read(&original);
    std::fs::write(home.project().join("ready"), "").unwrap();
    assert!(answer(&mut owner, "allow_once").contains("touch one"), "the copy asks again");
    owner.until(|line| line["turn"] == "end");
    assert!(read(&cloned).contains("pears-sorted"));
    assert_eq!(read(&original), before);
}

#[test]
fn a_window_asks_for_the_next_prompt_after_its_turn_and_nobody_else_sees_it() {
    for on in [true, false] {
        let home = temporary_repository("suggest");
        std::fs::write(home.dir.join(".agents/settings.json"), json!({"prompt_suggestions": on, "small_model": "claude-haiku-9"}).to_string()).unwrap();
        let api = fake_api(vec![reply(&[text("Sorted the pears.")], "end_turn")]);
        let server = start(&home, &api, &["--ask", "--model", "claude-sonnet-9"]);
        let (mut owner, _) = Window::managed(&server.socket, None);
        let (mut observer, _) = Window::managed(&server.socket, None);
        let ask = |window: &mut Window, id: u64| window.control(json!({"id":id,"method":"prompt_suggestion"})).pop().unwrap()["control"]["result"].clone();
        assert_eq!(ask(&mut owner, 1), json!({}), "no answer to follow yet");
        owner.send(&json!({"id":2,"prompt":[text("Sort the pears.")]}));
        owner.until(|line| line["turn"] == "end");
        // The fake API answers every request without tools with this text.
        assert_eq!(ask(&mut owner, 3), if on { json!({"suggestion": "Fake title"}) } else { json!({}) });
        let seen = observer.control(json!({"id":4,"method":"command","text":"/session"}));
        assert!(seen.iter().any(|line| line["turn"] == "end") && !seen.iter().any(|line| line.to_string().contains("suggestion")), "{seen:?}");
    }
}

#[test]
fn a_window_gets_the_new_model_list_once_an_account_changed_on_the_device() {
    let home = temporary_repository("models");
    let api = fake_api(vec![]);
    let server = start(&home, &api, &["--ask", "--model", "claude-sonnet-9"]);
    let (mut window, opening) = Window::extended(&server.socket, "memory_documents");
    assert!(option(opening.last().unwrap(), "model").unwrap().to_string().contains("claude-sonnet-9"));
    // The app writes the account file and tells the session to read it again.
    std::fs::write(home.dir.join(".agents/accounts.json"), "{}").unwrap();
    let changed = |line: &Value| option(line, "mode").is_some() && !option(line, "model").is_some_and(|model| model.to_string().contains("claude-sonnet-9"));
    let reply = window.control(json!({"id":1,"method":"command","text":"/account --sync"}));
    assert!(reply.last().unwrap()["control"]["result"].is_object(), "{reply:?}");
    if !reply.iter().any(changed) {
        window.until(changed);
    }
}

impl Window {
    fn terminal(socket: &Path) -> Window {
        let writer = UnixStream::connect(socket).unwrap();
        writer.set_read_timeout(Some(WAIT)).unwrap();
        let mut terminal = Window { lines: BufReader::new(writer.try_clone().unwrap()).lines(), writer };
        terminal.send(&json!({"protocol":5,"version":"test","size":[120,48]}));
        terminal.until(|line| line["server"].is_u64());
        terminal
    }

    fn type_command(&mut self, command: &str) {
        self.send(&json!({"input":{"type":"paste","text":command}}));
        self.send(&json!({"input":{"type":"key","code":"Enter","kind":"press","mods":0,"state":0}}));
    }
}

#[test]
fn a_permission_picker_rechecks_the_exact_snapshot_from_that_connection() {
    let home = temporary_repository("guard");
    let api = fake_api(vec![]);
    let server = start(&home, &api, &["--ask"]);
    let (mut owner, first) = Window::extended(&server.socket, "mode_guard");
    let (mut other, second) = Window::extended(&server.socket, "mode_guard");
    let (mut old, legacy) = Window::extended(&server.socket, "memory_documents");
    let revision = |lines: &[Value]| option(lines.last().unwrap(), "mode").unwrap()["modeRevision"].as_str().unwrap().to_string();
    assert!(option(legacy.last().unwrap(), "mode").unwrap().get("modeRevision").is_none());
    let grant = |revision: &str| json!({"method":"set_option","id":9,"option":"mode","value":"full-access","expected":"ask","modeRevision":revision});
    let initial = revision(&first);
    assert_ne!(initial, revision(&second));
    let rejected = |window: &mut Window, control| {
        let reply = window.control(control);
        assert!(reply.last().unwrap()["control"]["error"].as_str().unwrap().contains("changed"), "{reply:?}");
    };
    rejected(&mut other, grant(&initial));
    rejected(&mut owner, json!({"method":"set_option","id":9,"option":"mode","value":"full-access"}));
    let mut stale = grant(&initial);
    stale["expected"] = json!("plan");
    rejected(&mut owner, stale);
    // Older clients can still change modes. Returning to the original value cannot renew an expired consent.
    for value in ["accept-edits", "ask"] {
        let changed = old.control(json!({"method":"set_option","id":4,"option":"mode","value":value}));
        assert!(changed.last().unwrap()["control"]["result"].is_object(), "{changed:?}");
    }
    let updates = owner.until(|line| option(line, "mode").is_some_and(|mode| mode["currentValue"] == "ask"));
    let current = revision(&updates);
    assert_ne!(current, initial);
    rejected(&mut owner, grant(&initial));
    assert_eq!(other.command("/permissions")["text"], "Mode: ask");
    let (mut joined, _) = Window::extended(&server.socket, "mode_guard");
    rejected(&mut joined, grant(&current));
    let reply = owner.control(grant(&current));
    assert!(reply.last().unwrap()["control"]["result"].is_object(), "{reply:?}");
    assert_eq!(other.command("/permissions")["text"], "Mode: full-access");
    rejected(&mut owner, grant(&current));
    let (mut limited, opened) = Window::extended_with_limit(&server.socket, "mode_guard", Some("ask"));
    let mut over_limit = grant(&revision(&opened));
    over_limit["expected"] = json!("full-access");
    let reply = limited.control(over_limit);
    assert!(reply.last().unwrap()["control"]["error"].is_string());
    assert!(api.requests.try_recv().is_err());
}

#[test]
fn full_access_from_the_menu_and_every_cli_alias_needs_one_private_confirmation() {
    let home = temporary_repository("permissions");
    let api = fake_api(vec![]);
    let server = start(&home, &api, &["--ask"]);
    let (mut owner, _) = Window::extended(&server.socket, "memory_documents");
    let (mut other, _) = Window::extended(&server.socket, "memory_documents");
    let (mut limited, _) = Window::managed(&server.socket, None);
    let refused = |window: &mut Window, command: &str| {
        let lines = window.control(json!({"method":"command","id":9,"text":command}));
        assert!(lines.last().unwrap()["control"]["error"].is_string(), "{command}: {lines:?}");
    };
    let menu = owner.command("/permissions");
    let bad = owner.control(json!({"method":"command","id":9,"text":"/permissions bogus"}));
    assert_eq!(bad.last().unwrap()["control"]["error"], "Unknown mode bogus. Modes: ask, accept edits, auto, full access");
    let secret = owner.control(json!({"method":"command","id":9,"text":"/permissions API_KEY=never-return-this"}));
    assert!(!json!(secret).to_string().contains("never-return-this"));
    let button = menu["choices"].as_array().unwrap().iter().find(|row| row["command"] == "/permissions full-access").unwrap();
    let aliases = [button["command"].as_str().unwrap(), "/permissions full", "/permissions full access", "/permissions yolo", "/permissions FuLL AcCeSs"];
    for alias in aliases {
        refused(&mut limited, alias);
        let question = owner.command(alias);
        assert!(question["text"].as_str().unwrap().contains("without asking"), "{question}");
        let confirm = question["choices"][0]["command"].as_str().unwrap();
        let cancel = question["choices"][1]["command"].as_str().unwrap();
        assert!(confirm.starts_with("/permissions confirm ") && cancel.starts_with("/permissions cancel "));
        assert_eq!(other.command("/permissions")["text"], "Mode: ask");
        refused(&mut other, confirm);
        owner.command(cancel);
        refused(&mut owner, confirm);
        assert_eq!(owner.command("/permissions")["text"], "Mode: ask");
    }
    let question = owner.command("/permissions full");
    let stale = question["choices"][0]["command"].as_str().unwrap();
    other.command("/permissions edits");
    refused(&mut owner, stale);
    assert_eq!(owner.command("/permissions")["text"], "Mode: accept-edits");
    let question = owner.command("/permissions yolo");
    other.command("/permissions auto");
    other.command("/permissions accept edits");
    refused(&mut owner, question["choices"][0]["command"].as_str().unwrap());
    let question = owner.command("/permissions full-access");
    let confirm = question["choices"][0]["command"].as_str().unwrap();
    owner.command(confirm);
    refused(&mut owner, confirm);
    assert_eq!(other.command("/permissions")["text"], "Mode: full-access");
    limited.command("/permissions ask");
    for forged in ["/mode full-access", "/config set [\"Permission mode\",\"full-access\"]", "/permissions confirm 0"] {
        refused(&mut owner, forged);
    }
    assert_eq!(other.command("/permissions")["text"], "Mode: ask");
    assert!(api.requests.try_recv().is_err());
}

#[test]
fn lowering_permissions_during_planning_survives_stop_and_restart_with_a_broader_host_default() {
    let home = temporary_repository("stop");
    let api = fake_api(vec![reply(&[tool_use("t1", "Bash", json!({"command":"echo after > tracked.txt"}))], "tool_use"), reply(&[text("The next turn ran.")], "end_turn")]);
    let settings = home.dir.join(".agents/settings.json");
    std::fs::write(&settings, json!({"permission_mode":"full access"}).to_string()).unwrap();
    let server = start(&home, &api, &["--ask"]);
    let (mut owner, first) = Window::extended(&server.socket, "memory_documents");
    let id = first[1]["session"].as_str().unwrap();
    let question = owner.command("/permissions full");
    owner.command(question["choices"][0]["command"].as_str().unwrap());
    owner.command("/plan");
    assert_eq!(owner.command("/permissions")["text"], "Mode: plan");
    let (mut limited, _) = Window::managed(&server.socket, None);
    limited.command("/permissions ask");
    owner.command("/plan exit");
    assert_eq!(owner.command("/permissions")["text"], "Mode: ask");
    owner.send(&json!({"id":1,"prompt":[text("Check before editing.")]}));
    let ask = owner.until(|line| line["request"].is_object() || line["turn"] == "end");
    let request = ask.last().unwrap()["request"]["id"].as_str().unwrap();
    owner.control(json!({"id":2,"method":"queue","text":"Follow up."}));
    owner.send(&json!({"cancel":true}));
    let mut replies = owner.control(json!({"id":3,"method":"command","text":"/session"}));
    assert_eq!(replies.iter().filter(|line| line["resolved"] == request).count(), 1);
    owner.send(&json!({"answer":{"id":request,"result":{"outcome":{"outcome":"selected","optionId":"allow_always"}}}}));
    while replies.iter().filter(|line| line["turn"] == "end").count() < 2 {
        replies.extend(owner.until(|line| line["turn"] == "end"));
    }
    let ends = replies.iter().filter(|line| line["turn"] == "end").map(|line| &line["stopReason"]).collect::<Vec<_>>();
    assert_eq!(ends, ["cancelled", "end_turn"]);
    assert!(replies.iter().any(|line| line["update"]["content"]["text"] == "The next turn ran."));
    assert_eq!(std::fs::read_to_string(home.project().join("tracked.txt")).unwrap(), "before\n");
    drop(server);
    let server = start(&home, &api, &["--resume", id]);
    let (mut owner, _) = Window::extended(&server.socket, "memory_documents");
    assert_eq!(owner.command("/permissions")["text"], "Mode: ask");
    assert!(std::fs::read_to_string(settings).unwrap().contains("full access"));
}

#[test]
fn a_terminal_fork_keeps_the_earlier_thread_and_updates_the_attached_windows() {
    let home = temporary_repository("fork");
    let api = fake_api(vec![reply(&[text("The first answer.")], "end_turn"), reply(&[text("Only the fork.")], "end_turn")]);
    let server = start(&home, &api, &["--ask"]);
    let (mut owner, first) = Window::managed(&server.socket, None);
    let initial = first[1]["session"].as_str().unwrap();
    let pid = first[0]["server"].as_u64().unwrap();
    owner.send(&json!({"id":7,"prompt":[text("The initial message.")]}));
    owner.until(|line| line["turn"] == "end");
    let no_parent = owner.control(json!({"id":9,"method":"command","text":"/back"}));
    assert!(no_parent.last().unwrap()["control"]["error"].as_str().unwrap().contains("No session started"));
    let child = start(&home, &api, &["--ask", "--started-by", initial]);
    let (mut child_window, _) = Window::managed(&child.socket, None);
    assert_eq!(child_window.command("/back")["session"], initial);
    let mut uncapped = Window::extended(&child.socket, "plugin_panels").0;
    let refused = uncapped.control(json!({"id":29,"method":"command","text":"/permissions auto"}));
    assert!(refused.last().unwrap()["control"]["error"].as_str().unwrap().contains("managed limit"));
    let mut terminal = Window::terminal(&server.socket);
    let mut ids = vec![initial.to_string()];
    for cmd in ["/clone", "/worktree other"] {
        terminal.type_command(cmd);
        let events = owner.until(|line| line["turn"] == "end");
        let next = events.iter().find_map(|line| line["session"].as_str()).expect("session switch");
        assert!(events.iter().all(|line| line["replay"] != true && line["update"]["sessionUpdate"] != "user_message_chunk"));
        assert!(!ids.iter().any(|id| id == next));
        ids.push(next.to_string());
        assert!(owner.command("/session")["text"].as_str().unwrap().contains(next));
        let parent = child_window.command("/back");
        assert_eq!(parent["session"], next);
        assert!(parent["cwd"].as_str().unwrap().ends_with(if cmd == "/clone" { "/project" } else { "/project-other" }));
        let replay = Window::managed(&server.socket, None).1;
        assert_eq!(replay[1]["session"], next);
        assert!(replay.iter().any(|line| line["update"]["content"]["text"] == "The initial message."));
        let seq = events.last().unwrap()["seq"].as_u64().unwrap();
        let resumed = Window::managed(&server.socket, Some((pid, seq))).1;
        assert_eq!(resumed[1], json!({"session":next,"replay":false}));
    }
    owner.send(&json!({"id":11,"prompt":[text("After both moves.")]}));
    owner.until(|line| line["turn"] == "end");
    let read = |id: &str| std::fs::read_to_string(home.dir.join(format!(".agents/sessions/{id}.jsonl"))).unwrap();
    for old in &ids[..2] {
        let earlier = read(old);
        assert!(earlier.contains("The initial message.") && !earlier.contains("After both moves."));
    }
    let now = read(&ids[2]);
    assert!(now.contains("After both moves.") && now.contains("project-other"));
    drop(server);
    let missing = child_window.control(json!({"id":10,"method":"command","text":"/back"}));
    assert!(missing.last().unwrap()["control"]["error"].as_str().unwrap().contains("no longer runs"));
    let original = start(&home, &api, &["--resume", initial]);
    let reopened = Window::managed(&original.socket, None).1;
    assert_eq!(reopened[1]["session"], initial);
    assert!(reopened.iter().any(|line| line["update"]["content"]["text"] == "The first answer."));
    assert!(reopened.iter().all(|line| line["update"]["content"]["text"] != "Only the fork."));
}

#[test]
fn plugin_results_and_history_stay_with_the_requesting_window() {
    let home = temporary_repository("privacy");
    let api = fake_api(vec![reply(&[text("Stored.")], "end_turn"), reply(&[text("Transformed.")], "end_turn")]);
    let plugin = home.dir.join(".agents/plugins/demo");
    std::fs::create_dir_all(&plugin).unwrap();
    std::fs::write(
        plugin.join("plugin.json"),
        json!({
            "version":"1.0.0","command":["sh","demo.sh"],
            "commands":[
                {"name":"probe","description":"Show a report"},
                {"name":"device","description":"Set the device token"},
                {"name":"configtest","description":"Configured with API_KEY=private-description"}
            ]
        })
        .to_string(),
    )
    .unwrap();
    std::fs::write(plugin.join("demo.sh"),r#"while read -r line; do
    id=$(printf '%s\n' "$line" | sed 's/.*"id":\([0-9]*\).*/\1/')
    case "$line" in
    *'"method":"input"'*'"text":"Rewrite once."'*) printf '%s\n' '{"jsonrpc":"2.0","id":'"$id"',"result":{"action":"transform","text":"plugin-expanded-context"}}';;
    *'"method":"input"'*) printf '%s\n' '{"jsonrpc":"2.0","id":'"$id"',"result":{"action":"continue"}}';;
    *'"method":"command"'*)
        echo invoked >> calls
        case "$line" in
            *'"args":"error"'*) printf '%s\n' '{"jsonrpc":"2.0","id":'"$id"',"error":{"code":-1,"message":"Failed.\npassword=do-not-show"}}';;
            *'"args":"terminal"'*) printf '%s\n' '{"jsonrpc":"2.0","id":'"$id"',"result":{"text":"PRIVATE_TERMINAL_REPLY"}}';;
            *) printf '%s\n' '{"jsonrpc":"2.0","id":'"$id"',"result":{"text":"PRIVATE_WINDOW_REPLY\nAuthorization: Bearer do-not-show\nAPI_KEY=not-for-chat\nhttps://bot:fake-password@example.test\npassword hidden\nAPI key: private-value"}}';;
        esac;;
    esac
done"#).unwrap();
    let history = home.dir.join(".agents/history.jsonl");
    let project = home.project().canonicalize().unwrap();
    let samples = [
        json!("Global legacy message"),
        json!({"prompt":"Current project message","cwd":project,"session":"old"}),
        json!({"prompt":"/device sensitive-value","cwd":project,"session":"old"}),
        json!({"prompt":"API_KEY=never-return-this","cwd":project,"session":"old"}),
    ];
    std::fs::write(&history, samples.iter().map(|line| format!("{line}\n")).collect::<String>()).unwrap();
    let server = start(&home, &api, &["--ask"]);
    let (mut owner, first) = Window::managed(&server.socket, None);
    let (mut observer, _) = Window::managed(&server.socket, None);
    let mut terminal = Window::terminal(&server.socket);
    let id = first[1]["session"].as_str().unwrap();
    assert!(!json!(first).to_string().contains("private-description"));
    let update = first.iter().find(|line| line["update"]["sessionUpdate"] == "available_commands_update").unwrap();
    let waits = update["update"]["_meta"]["agent"]["waitCommands"].as_array().unwrap();
    assert!(!waits.iter().any(|item| item == "probe" || item == "device" || item == "configtest"));
    let help = owner.command("/help");
    let descriptions = help["text"].as_str().unwrap();
    assert!(!descriptions.contains("private-description"));
    assert!(descriptions.contains("/probe         \tShow a report"));
    assert!(descriptions.contains("/configtest    \t[secret]"));
    let output = owner.command("/probe test")["text"].as_str().unwrap().to_string();
    assert!(output.contains("PRIVATE_WINDOW_REPLY") && output.contains("[secret]"));
    for secret in ["do-not-show", "not-for-chat", "fake-password", "hidden", "private-value"] {
        assert!(!output.contains(secret), "{output}");
    }
    for cmd in ["/probe error", "/probe password hidden", "/probe api key hidden", "/probe token=hidden", "/device sensitive-value", "/probe sk-abcdefg1234567890abcdefghijk"] {
        let lines = owner.control(json!({"id":1,"method":"command","text":cmd}));
        let error = lines.last().unwrap()["control"]["error"].as_str().unwrap();
        assert!(!error.contains("do-not-show") && !error.contains("sensitive-value") && !error.contains("hidden"));
    }
    terminal.type_command("/probe terminal");
    terminal.until(|line| line["output"].as_str().is_some_and(|s| s.contains("PRIVATE_TERMINAL_REPLY")));
    assert_eq!(std::fs::read_to_string(plugin.join("calls")).unwrap().lines().count(), 3);
    owner.send(&json!({"id":9,"prompt":[{"type":"text","_meta":{"adeContext":true},"text":"Hidden model context"},text("Current session message")]}));
    owner.until(|line| line["turn"] == "end");
    let list = owner.command("/history");
    let all = list.to_string();
    assert!(all.contains("Global legacy message") && all.contains("Current project message") && all.contains("Current session message"), "{all}");
    assert!(!all.contains("sensitive-value") && !all.contains("never-return-this"));
    let here = owner.command("/history project").to_string();
    assert!(here.contains("Current project message") && !here.contains("Global legacy message"));
    let current = owner.command("/history session message");
    assert!(!current.to_string().contains("Current project message"));
    let select = current["choices"].as_array().unwrap().iter().find(|row| row["label"] == "Current session message").unwrap()["command"].as_str().unwrap();
    let stolen = observer.control(json!({"id":3,"method":"command","text":select}));
    assert!(stolen.last().unwrap()["control"]["error"].is_string());
    assert_eq!(owner.command(select)["draft"], "Current session message");
    let history = std::fs::read_to_string(history).unwrap();
    assert!(history.contains("Current session message") && !history.contains("Hidden model context") && !history.contains("/probe"));
    let seen = stolen.iter().chain(&Window::managed(&server.socket, None).1).map(Value::to_string).collect::<String>();
    assert!(!seen.contains("PRIVATE_") && !seen.contains("Global legacy message") && !seen.contains("Current project message"));
    let log = std::fs::read_to_string(home.dir.join(format!(".agents/sessions/{id}.jsonl"))).unwrap();
    assert!(!log.contains("PRIVATE_") && !log.contains("/probe") && !log.contains("sensitive-value"));
    owner.send(&json!({"id":10,"prompt":[text("Rewrite once.")]}));
    owner.until(|line| line["turn"] == "end");
    api.requests.recv_timeout(WAIT).unwrap();
    assert!(api.requests.recv_timeout(WAIT).unwrap()["messages"].to_string().contains("plugin-expanded-context"));
    drop(server);
    let resumed = start(&home, &api, &["--ask", "--resume", id]);
    let replay = Window::managed(&resumed.socket, None).1;
    assert!(replay.iter().any(|line| line["update"]["content"]["text"] == "Rewrite once."));
    assert!(!json!(replay).to_string().contains("plugin-expanded-context"));
}

#[test]
fn no_session_never_saves_window_or_terminal_input_to_history() {
    let home = temporary_repository("unsaved");
    let api = fake_api(vec![reply(&[text("Window.")], "end_turn"), reply(&[text("Terminal.")], "end_turn")]);
    let server = start(&home, &api, &["--ask", "--no-session"]);
    let (mut owner, _) = Window::managed(&server.socket, None);
    assert!(owner.command("/session")["text"].as_str().unwrap().contains("not saved"));
    let refused = owner.control(json!({"method":"command","id":9,"text":"/reload"}));
    assert!(refused.last().unwrap()["control"]["error"].as_str().unwrap().contains("not saved"));
    for action in ["/move", "/move elsewhere", "/copy-session-path", "/import other.jsonl"] {
        let refused = owner.control(json!({"method":"command","id":10,"text":action}));
        assert!(refused.last().unwrap()["control"]["error"].as_str().unwrap().contains("not saved"));
    }
    owner.send(&json!({"id":1,"prompt":[text("Window input.")]}));
    owner.until(|line| line["turn"] == "end");
    let mut terminal = Window::terminal(&server.socket);
    terminal.type_command("Terminal input.");
    owner.until(|line| line["turn"] == "end");
    let reply = owner.control(json!({"method":"command","id":11,"text":"/export"}));
    assert!(reply.last().unwrap()["control"]["error"].as_str().unwrap().contains(".md"));
    let filename = "API_KEY=never-return-this.md";
    let export = format!("/export {filename}");
    let saved = owner.command(&export);
    let path = home.project().join(filename);
    let contents = std::fs::read_to_string(&path).unwrap();
    assert!(contents.contains("Window input.") && contents.contains("Terminal input."));
    let exists = owner.control(json!({"method":"command","id":12,"text":export}));
    let error = exists.last().unwrap()["control"]["error"].as_str().unwrap();
    assert!(error.contains("exists") && !error.contains(filename), "{error}");
    assert!(saved["text"].as_str().unwrap().contains("Exported") && !saved.to_string().contains(filename));
    assert_eq!(std::fs::read_to_string(path).unwrap(), contents);
    assert!(!home.dir.join(".agents/history.jsonl").exists());
    assert!(!files_under(&home.dir).iter().any(|path| path.extension().is_some_and(|ext| ext == "jsonl") && path.starts_with(home.dir.join(".agents/sessions"))));
}

#[test]
fn private_clones_and_resets_stay_in_memory_on_every_client_and_reconnect() {
    let home = temporary_repository("private-copy");
    let api = fake_api(vec![reply(&[text("Memory only.")], "end_turn"), reply(&[text("After copy.")], "end_turn"), reply(&[text("New thread.")], "end_turn")]);
    let server = start(&home, &api, &["--ask", "--no-session", "--title", "Unpublished note"]);
    let (mut owner, first) = Window::managed(&server.socket, None);
    let mut observer = Window::attach(&server.socket, None);
    let (mut other, _) = Window::managed(&server.socket, None);
    let mut id = first[1]["session"].clone();
    assert_eq!(first[1]["private"], true);
    assert_eq!(observer.until(|line| line["live"] == true)[1]["private"], true);
    let inspect = |id: &Value| {
        let rows: Value = serde_json::from_str(&capture(local_agent(&home, &api).args(["connect", "--sessions"]), "", 0).0).unwrap();
        assert_eq!(rows[0]["session"], *id, "{rows}");
        assert!(rows[0]["private"] == true && rows[0]["title"] == "");
        for path in files_under(&home.dir).into_iter().filter(|p| p.starts_with(home.dir.join(".agents")) && p.is_file()) {
            let contents = std::fs::read_to_string(&path).unwrap_or_default();
            for private in ["Unpublished note", "Only in memory.", "Memory only.", "After copy.", "New thread."] {
                assert!(!contents.contains(private), "private content in {}", path.display());
            }
        }
        assert!(!home.dir.join(".agents/history.jsonl").exists() && !home.dir.join(".agents/sessions").join(format!("{}.jsonl", id.as_str().unwrap())).exists());
    };
    let send = |window: &mut Window, prompt: &str| {
        window.send(&json!({"prompt":[text(prompt)],"id":1}));
        let turn = window.until(|line| line["turn"] == "end");
        assert_eq!(turn.last().unwrap()["stopReason"], "end_turn");
        api.requests.recv_timeout(WAIT).unwrap()["messages"].to_string()
    };
    let stale = owner.command("/clear")["choices"][0]["command"].clone();
    send(&mut owner, "Only in memory.");
    let refuse = |window: &mut Window, command: &Value| {
        let reply = window.control(json!({"method":"command","id":11,"text":command}));
        assert!(reply.last().unwrap()["control"]["error"].as_str().unwrap().contains("expired"));
    };
    refuse(&mut owner, &stale);
    inspect(&id);
    for command in ["/clone", "/clear"] {
        let panel = owner.command(command);
        assert!(panel["text"].as_str().unwrap().contains("unsaved"), "{panel}");
        owner.command(panel["choices"][1]["command"].as_str().unwrap());
        refuse(&mut owner, &panel["choices"][0]["command"]);
        let (mut restored, replay) = Window::managed(&server.socket, None);
        assert_eq!(replay[1]["session"], id);
        assert!(json!(replay).to_string().contains("Only in memory."));
        let confirm = restored.command(command)["choices"][0]["command"].clone();
        refuse(&mut other, &confirm);
        let changes = restored.control(json!({"method":"command","id":12,"text":confirm}));
        assert!(changes.last().unwrap()["control"]["result"]["text"].is_string(), "{changes:?}");
        let changed = changes.iter().find(|line| line["session"].is_string()).unwrap();
        assert!(changed["private"] == true && changed["session"] != id);
        assert_eq!(changed["replay"], command == "/clear");
        id = changed["session"].clone();
        for window in [&mut owner, &mut observer] {
            let seen = window.until(|line| line["session"].is_string());
            assert_eq!(seen.last().unwrap(), changed);
            assert!(!seen.iter().any(|line| line["control"].is_object()));
        }
        let (mut connected, replay) = Window::managed(&server.socket, None);
        assert!(replay[1]["private"] == true && replay[1]["session"] == id);
        assert_eq!(json!(replay).to_string().contains("Only in memory."), command == "/clone");
        let messages = send(&mut connected, "Continue.");
        assert_eq!(messages.contains("Only in memory."), command == "/clone");
        assert!(connected.command("/session")["text"].as_str().unwrap().contains("not saved"));
        inspect(&id);
    }
}

#[test]
fn private_sessions_keep_child_tasks_and_attachments_out_of_saved_threads() {
    let home = temporary_repository("private-tool");
    let api = fake_api(vec![
        reply(&[tool_use("delegate", "Agent", json!({"description":"Private child","prompt":"Report from memory."}))], "tool_use"),
        reply(&[text("The private child finished.")], "end_turn"),
        reply(&[tool_use("resume", "SendMessage", json!({"to":"sa-1","message":"Resume the child."}))], "tool_use"),
        reply(&[text("Done.")], "end_turn"),
    ]);
    let server = start(&home, &api, &["--auto", "--no-session", "--title", "Private parent"]);
    let (mut owner, _) = Window::extended(&server.socket, "workspace_paths");
    let image = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFgAI/ScL6UAAAAABJRU5ErkJggg==";
    let blocks = [
        json!({"type":"text","text":"Earlier private context.","_meta":{"adeContext":true}}),
        text("Delegate the check."),
        json!({"type":"resource","resource":{"uri":"file:///private/project/parent-secret.md","text":"Private attachment bytes."}}),
        json!({"type":"image","data":image,"mimeType":"image/png","uri":"file:///private/project/parent-secret.png"}),
    ];
    owner.send(&json!({"id":4,"prompt":blocks}));
    let live = owner.until(|line| line["turn"] == "end" || line["request"].is_object());
    assert_eq!(live.last().unwrap()["stopReason"], "end_turn", "{live:?}");
    let sent = || api.requests.recv_timeout(WAIT).unwrap()["messages"].to_string();
    let parent = sent();
    assert!(parent.contains("Private attachment bytes.") && parent.contains("Earlier private context."));
    let child = sent();
    assert!(child.contains("Report from memory.") && !child.contains("Private attachment bytes.") && !child.contains(image));
    assert!(sent().contains("The private child finished."));
    let resume = sent();
    assert!(resume.contains("--no-session") && resume.contains("cannot be resumed"), "{resume}");
    let details = owner.command("/tasks show agent sa-1");
    assert!(details["text"].as_str().unwrap().contains("--no-session"));
    let (mut check, replay) = Window::extended(&server.socket, "workspace_paths");
    assert_eq!(replay[1]["private"], true);
    for lines in [live, replay] {
        let view = json!(lines).to_string();
        assert!(view.contains("parent-secret.md") && view.contains("parent-secret.png"));
        assert!(!view.contains("Private attachment bytes.") && !view.contains("Earlier private context.") && !view.contains(image));
    }
    let denied = check.control(json!({"method":"command","id":9,"text":"/move studio"}));
    assert!(denied.last().unwrap()["control"]["error"].as_str().unwrap().contains("not saved"));
    for path in files_under(&home.dir).into_iter().filter(|path| path.starts_with(home.dir.join(".agents")) && path.is_file()) {
        assert!(!path.starts_with(home.dir.join(".agents/sessions")) || !path.extension().is_some_and(|ext| ext == "jsonl"), "unexpected saved child {}", path.display());
        let content = std::fs::read_to_string(&path).unwrap_or_default();
        for needle in ["Report from memory.", "parent-secret", "Earlier private context.", "Private attachment bytes.", image] {
            assert!(!content.contains(needle), "private content in {}", path.display());
        }
    }
}

#[test]
fn file_attribution_survives_an_external_edit_reconnect_and_a_fresh_server_without_file_bodies() {
    let home = temporary_repository("wrote");
    let path = home.project().join("tracked.txt");
    std::fs::write(&path, "alpha\nOriginal text only on disk.\nend\n").unwrap();
    let api = fake_api(vec![
        reply(&[tool_use("write", "Write", json!({"file_path":"tracked.txt","content":"alpha\n123456789\n\nend\n"}))], "tool_use"),
        reply(&[text("Recorded.")], "end_turn"),
        reply(&[tool_use("failed", "Write", json!({"file_path":".","content":"invalid"}))], "tool_use"),
        reply(&[text("Skipped.")], "end_turn"),
    ]);
    let server = start(&home, &api, &["--auto", "--title", "Write"]);
    let (mut owner, first) = Window::extended(&server.socket, "workspace_paths");
    let id = first[1]["session"].as_str().unwrap();
    let marks = |events: &[Value]| events.iter().filter_map(|line| line["update"]["_meta"]["agent"].get("wrote").cloned()).collect::<Vec<_>>();
    // CRC-32 check value for "123456789", followed by the empty line.
    let expected = json!({"path":std::fs::canonicalize(&path).unwrap(),"first":1,"removed":1,"added":2,"hashes":[0xcbf43926u32,0]});
    owner.send(&json!({"id":1,"prompt":[text("Write the new lines.")]}));
    let live = owner.until(|line| line["turn"] == "end" || line["request"].is_object());
    assert_eq!(marks(&live), std::slice::from_ref(&expected), "{live:?}");
    owner.send(&json!({"id":2,"prompt":[text("Try an invalid path.")]}));
    let failed = owner.until(|line| line["turn"] == "end" || line["request"].is_object());
    assert!(failed.iter().any(|line| line["update"]["status"] == "failed"));
    assert!(marks(&failed).is_empty());
    for _ in 0..4 {
        let body = api.requests.recv_timeout(WAIT).unwrap()["messages"].to_string();
        assert!(!body.contains("3421780262") && !body.contains("\"wrote\"") && !body.contains("Original text only on disk."), "{body}");
    }
    std::fs::write(&path, "Manual changes after the turn.\n").unwrap();
    let open = |server: &Running| {
        let (_, events) = Window::extended(&server.socket, "workspace_paths");
        assert_eq!(marks(&events), std::slice::from_ref(&expected));
        assert!(!json!(events).to_string().contains("Manual changes after the turn."));
    };
    open(&server);
    drop(owner);
    drop(server);
    let log = std::fs::read_to_string(home.dir.join(format!(".agents/sessions/{id}.jsonl"))).unwrap();
    let entries = log.lines().map(|line| serde_json::from_str::<Value>(line).unwrap()).collect::<Vec<_>>();
    let recorded = entries.iter().filter_map(|entry| entry.get("wrote")).collect::<Vec<_>>();
    assert_eq!(recorded, [&expected]);
    assert!(!log.contains("Original text only on disk.") && !log.contains("Manual changes after the turn."));
    open(&start(&home, &api, &["--auto", "--resume", id]));
}

#[test]
fn nested_writes_keep_execution_order_after_a_failed_script_and_a_fresh_server() {
    let home = temporary_repository("wrote-code");
    std::fs::write(home.dir.join(".agents/settings.json"), r#"{"code_mode":true}"#).unwrap();
    let script = r#"
        await tool("Read", {file_path: "tracked.txt"});
        for (let i=2; i<=10; ++i) {
            await tool("Write", {file_path:"script.txt", content:"generated " + i + "\n"});
        }
        throw new Error("After writing");
    "#;
    let api = fake_api(vec![reply(&[tool_use("code-with-dashes", "Code", json!({"code":script}))], "tool_use"), reply(&[text("The files were written.")], "end_turn")]);
    let server = start(&home, &api, &["--auto", "--title", "Script"]);
    let (mut owner, first) = Window::extended(&server.socket, "workspace_paths");
    let id = first[1]["session"].as_str().unwrap();
    owner.send(&json!({"id":4,"prompt":[text("Run the script.")]}));
    let live = owner.until(|line| line["turn"] == "end" || line["request"].is_object() || line["control"]["error"].is_string());
    let marks = |events: &[Value]| {
        events
            .iter()
            .filter_map(|line| {
                let update = &line["update"];
                Some((update["toolCallId"].as_str()?.to_string(), update["_meta"]["agent"].get("wrote")?.clone()))
            })
            .collect::<Vec<_>>()
    };
    let written = marks(&live);
    assert_eq!(written.iter().map(|(id, _)| id.clone()).collect::<Vec<_>>(), (2..=10).map(|i| format!("code-with-dashes-{i}")).collect::<Vec<_>>(), "{live:?}");
    assert!(live.iter().any(|entry| entry["update"]["toolCallId"] == "code-with-dashes" && entry["update"]["status"] == "failed"));
    drop(owner);
    drop(server);
    let path = home.project().join("script.txt");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "generated 10\n");
    std::fs::write(&path, "manual replacement").unwrap();
    let restarted = start(&home, &api, &["--resume", id]);
    let (_, replay) = Window::managed(&restarted.socket, None);
    assert_eq!(marks(&replay), written);
    for (id, _) in written {
        let calls = replay.iter().map(|line| &line["update"]).filter(|update| update["toolCallId"] == id).collect::<Vec<_>>();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0]["name"], "Write");
        assert!(calls[0]["rawInput"].get("content").is_none());
        assert_eq!(calls[1]["status"], "completed");
    }
    assert!(!json!(replay).to_string().contains("manual replacement"));
}

#[test]
fn an_empty_context_estimates_its_instructions_and_tools_without_calling_the_model() {
    let home = temporary_repository("context");
    let api = fake_api(vec![]);
    let server = start(&home, &api, &["--ask"]);
    let (mut owner, _) = Window::managed(&server.socket, None);
    let context = owner.command("/context");
    let report = context["text"].as_str().unwrap();
    let fields = |name| report.lines().find_map(|line| line.trim_start().strip_prefix(name)).unwrap_or_else(|| panic!("{name} in {report}")).split_whitespace().collect::<Vec<_>>();
    for row in ["System prompt", "Tool schemas"] {
        assert_ne!(fields(row)[0], "0", "{report}");
    }
    for row in ["Messages", "Tool results", "Images"] {
        assert_eq!(fields(row), ["0", "0%"], "{report}");
    }
    for row in ["Session", "Last request"] {
        assert_eq!(fields(row), ["0", "0", "0%"], "{report}");
    }
    assert!(api.requests.try_recv().is_err());
}

#[test]
fn a_handover_is_consumed_once_and_a_broken_one_is_reported_without_losing_the_session() {
    let home = temporary_repository("handover");
    let api = fake_api(vec![reply(&[text("Queued work received.")], "end_turn")]);
    let path = home.dir.join("handover.json");
    let start_server = || start_command(&home, local_agent(&home, &api).args(["serve", "--ask"]).env("AGENT_HANDOVER", &path).env("AGENT_USER_DEVICE", "fixture-device"));
    let diagnostic = "Cannot read what /reload handed over:";
    std::fs::write(&path, "broken").unwrap();
    {
        let server = start_server();
        let (mut window, _) = Window::managed(&server.socket, None);
        assert!(window.command("/help")["text"].as_str().unwrap().contains("/reload"));
        assert!(!path.exists());
        assert!(std::fs::read_to_string(server.socket.with_extension("log")).unwrap().contains(diagnostic));
    }
    {
        let server = start_server();
        Window::managed(&server.socket, None);
        assert!(!std::fs::read_to_string(server.socket.with_extension("log")).unwrap().contains(diagnostic));
        assert!(api.requests.try_recv().is_err());
    }
    std::fs::write(&path, json!({"follow_ups":[{"source":"fixture","text":"Queued before restart."}],"first_session":"origin"}).to_string()).unwrap();
    let server = start_server();
    let (mut window, _) = Window::managed(&server.socket, None);
    let request = api.requests.recv_timeout(WAIT).unwrap();
    assert!(!path.exists());
    assert_eq!(request["messages"].to_string().matches("Queued before restart.").count(), 1);
    assert!(request["system"].to_string().contains("fixture-device"), "{request}");
    assert!(window.command("/help")["text"].as_str().unwrap().contains("/reload"));
}

fn wait_for_restart(server: &Running) {
    let start = Instant::now();
    while UnixStream::connect(&server.socket).is_err() {
        assert!(start.elapsed() < WAIT, "server did not reconnect");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn stopping_a_live_subagent_reports_stopped_in_the_panel_and_details() {
    let home = temporary_repository("stop-child");
    let (sender, child) = mpsc::channel();
    let task = tool_use("child", "Agent", json!({"description":"Local worker","prompt":"Send a report.","run_in_background":true}));
    let api = api_with_gates(vec![reply(&[task], "tool_use"), reply(&[text("Started.")], "end_turn"), reply(&[text("Acknowledged.")], "end_turn")], None, Some(sender));
    let server = start(&home, &api, &["--auto", "--title", "Subagent"]);
    let (mut owner, _) = Window::extended(&server.socket, "workspace_paths");
    owner.send(&json!({"id":1,"prompt":[text("Start the local job.")]}));
    let turn = owner.until(|line| line["turn"] == "end" || line["request"].is_object() || line["control"]["error"].is_string());
    assert_eq!(turn.last().unwrap()["stopReason"], "end_turn", "{turn:?}");
    let (_stream, _) = child.recv_timeout(WAIT).unwrap();
    for action in ["/tasks stop agent sa-1", "/tasks show agent sa-1"] {
        let panel = owner.command(action);
        let text = panel["text"].as_str().unwrap();
        assert!(text.contains("sa-1 Local worker stopped:") && !text.contains("Error:") && !text.contains("without an answer"), "{text}");
    }
}

#[test]
fn task_stop_ends_a_session_and_its_command_and_keeps_its_transcript_and_worktree() {
    let home = temporary_repository("stop-session");
    let checkout = home.project().join(".agents/worktrees/orchard");
    let beat = checkout.join("beat");
    let child = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let id = child.clone();
    let mut parent = 0;
    let api = fake_api_for(move |request| {
        if request["messages"][0].to_string().contains("Watch the orchard.") {
            return Some(reply(&[tool_use("beat", "Bash", json!({"command": HEARTBEAT}))], "tool_use"));
        }
        parent += 1;
        Some(match parent {
            1 => reply(&[tool_use("start", "StartSession", json!({"title": "Orchard", "prompt": "Watch the orchard.", "worktree": "orchard"}))], "tool_use"),
            2 => {
                let started = request["messages"].to_string();
                *id.lock().unwrap() = started.split("Started session ").nth(1).unwrap().split(' ').next().unwrap().to_string();
                reply(&[tool_use("ready", "Bash", json!({"command": "while [ ! -s .agents/worktrees/orchard/beat ]; do sleep 0.1; done"}))], "tool_use")
            }
            3 => reply(&[tool_use("stop", "TaskStop", json!({"task_id": *id.lock().unwrap()}))], "tool_use"),
            4 => reply(&[tool_use("again", "TaskStop", json!({"task_id": *id.lock().unwrap()}))], "tool_use"),
            _ => reply(&[text("Stopped it.")], "end_turn"),
        })
    });
    let server = start(&home, &api, &["--full-access", "--trust"]);
    let (mut owner, _) = Window::extended(&server.socket, "workspace_paths");
    owner.send(&json!({"id":1,"prompt":[text("Start a session, then stop it.")]}));
    let turn = owner.until(|line| line["turn"] == "end" || line["request"].is_object());
    assert_eq!(turn.last().unwrap()["stopReason"], "end_turn", "{turn:?}");

    let id = child.lock().unwrap().clone();
    let sent = api.requests.try_iter().last().unwrap()["messages"].to_string();
    let answer = format!("Stopped session {id}. It stays saved, with its worktree and branch; `agent attach {id}` opens it again.");
    assert!(sent.contains(&answer), "{sent}");
    assert!(sent.contains(&format!("Session {id} \\\"Orchard\\\" is saved but not running")), "{sent}");
    let sockets = std::fs::read_dir(home.dir.join(".agents/serve")).unwrap().filter(|entry| entry.as_ref().unwrap().path().extension().is_some_and(|ext| ext == "sock")).count();
    assert_eq!(sockets, 1, "only the parent still serves");
    assert!(silent(&beat), "a command of the stopped session still runs");
    assert!(std::fs::read_to_string(home.dir.join(format!(".agents/sessions/{id}.jsonl"))).unwrap().contains("Watch the orchard."));
    let branch = Command::new("git").args(["branch", "--show-current"]).current_dir(&checkout).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&branch.stdout).trim(), "worktree-orchard");
}

#[test]
fn reload_preserves_a_running_shell_child_schedule_and_their_follow_ups() {
    if option_env!("AGENT_RELEASE").is_some() {
        return;
    }
    let home = temporary_repository("reload-tasks");
    let (sender, child) = mpsc::channel();
    let shell = r#"n=0; while [ ! -f release ] && [ "$n" -lt 250 ]; do n=$((n+1)); sleep 0.1; done; printf 'shell done'"#;
    let jobs = [
        tool_use("shell", "Bash", json!({"command":shell,"description":"Local report","run_in_background":true})),
        tool_use("job", "CronCreate", json!({"cron":"0 0 31 2 *","prompt":"Remember this schedule."})),
        tool_use("child", "Agent", json!({"description":"Local worker","prompt":"Send a report.","run_in_background":true})),
    ];
    let replies = vec![reply(&jobs, "tool_use"), reply(&[text("Started.")], "end_turn"), reply(&[text("Read report.")], "end_turn"), reply(&[text("Read output.")], "end_turn")];
    let api = api_with_gates(replies, None, Some(sender));
    let server = start_command(&home, local_agent(&home, &api).args(["serve", "--auto", "--title", "Tasks"]).env("AGENT_USER_DEVICE", "fixture-device"));
    let (mut owner, first) = Window::extended(&server.socket, "workspace_paths");
    owner.send(&json!({"id":1,"prompt":[text("Start the local jobs.")]}));
    let first_turn = owner.until(|line| line["turn"] == "end" || line["request"].is_object());
    assert_eq!(first_turn.last().unwrap()["stopReason"], "end_turn", "{first_turn:?}");
    let submitted = || api.requests.recv_timeout(WAIT).unwrap();
    assert!(submitted()["system"].to_string().contains("fixture-device"));
    let started = submitted()["messages"].take();
    let verify = |owner: &mut Window| {
        let panel = owner.command("/tasks");
        let tasks = panel["tasks"].as_array().expect("structured tasks");
        assert_eq!(tasks.iter().map(|task| task["summary"].as_str().unwrap()).collect::<Vec<_>>().join("\n"), panel["text"]);
        for id in ["shell bt-1", "agent sa-1", "job cr-1"] {
            let (kind, key) = id.split_once(' ').unwrap();
            assert!(tasks.iter().any(|task| task["kind"] == kind && task["id"] == key));
            assert!(panel["choices"].as_array().unwrap().iter().any(|choice| choice["command"] == format!("/tasks stop {id}")), "{panel} {started}");
        }
    };
    verify(&mut owner);
    let (mut stream, task) = child.recv_timeout(WAIT).unwrap();
    assert!(task["system"].to_string().contains("fixture-device"));
    let choice = owner.command("/reload");
    assert_eq!(owner.command(choice["choices"][0]["command"].as_str().unwrap())["reloading"], true);
    owner.until(|line| line["reloading"] == true);
    assert!(owner.lines.next().is_none());
    wait_for_restart(&server);
    let (mut window, after) = Window::extended(&server.socket, "workspace_paths");
    assert_eq!(after[0]["server"], first[0]["server"]);
    assert_ne!(after[0]["generation"], first[0]["generation"]);
    assert_eq!(after[1]["session"], first[1]["session"]);
    verify(&mut window);
    assert!(window.command("/tasks show job cr-1")["text"].as_str().unwrap().contains("Remember this schedule."));
    assert!(!window.command("/tasks stop job cr-1").to_string().contains("cr-1"));
    let body = reply(&[text("Child report received.")], "end_turn");
    write!(stream, "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).unwrap();
    drop(stream);
    for (answer, response) in [("Child report received.", "Read report."), ("shell done", "Read output.")] {
        if answer == "shell done" {
            std::fs::write(home.project().join("release"), "").unwrap();
        }
        let request = submitted();
        let final_message = request["messages"].as_array().unwrap().last().unwrap().to_string();
        assert!(final_message.contains(answer), "{final_message}");
        let events = window.until(|line| line["turn"] == "end");
        assert!(events.iter().any(|line| line["update"]["content"]["text"] == response), "{events:?}");
    }
    let tasks = window.command("/tasks");
    assert!(!tasks.to_string().contains("/tasks stop"), "{tasks}");
}

#[test]
fn reload_preserves_process_trust_without_turning_it_into_saved_project_trust() {
    if option_env!("AGENT_RELEASE").is_some() {
        return;
    }
    let home = temporary_repository("reload-trust");
    let api = fake_api(vec![]);
    let prompt = home.project().join(".agents/prompts/checked.md");
    std::fs::create_dir_all(prompt.parent().unwrap()).unwrap();
    std::fs::write(prompt, "Test-only project prompt").unwrap();
    let settings = home.dir.join(".agents/settings.json");
    let original = json!({"trusted_projects":[],"unknown":"keep"});
    std::fs::write(&settings, original.to_string()).unwrap();
    let saved = || serde_json::from_slice::<Value>(&std::fs::read(&settings).unwrap()).unwrap();
    let enabled =
        |opening: &[Value]| opening.iter().any(|line| line["update"]["availableCommands"].as_array().is_some_and(|commands| commands.iter().any(|command| command["name"] == "prompt:checked")));
    let current = |server: &Running| Window::extended(&server.socket, "workspace_paths");
    let restart = |server: &Running, window: &mut Window| {
        let question = window.command("/reload");
        let accepted = window.command(question["choices"][0]["command"].as_str().unwrap());
        assert_eq!(accepted["reloading"], true);
        window.until(|line| line["reloading"] == true);
        assert!(window.lines.next().is_none());
        wait_for_restart(server);
        current(server)
    };
    let server = start(&home, &api, &["--ask", "--trust"]);
    let (mut owner, first) = current(&server);
    let id = first[1]["session"].as_str().unwrap();
    assert!(enabled(&first));
    let (after, reloaded) = restart(&server, &mut owner);
    assert!(enabled(&reloaded));
    assert_eq!(saved(), original);
    drop(after);
    drop(server);
    let normal = start(&home, &api, &["--resume", id, "--ask"]);
    let (mut owner, resumed) = current(&normal);
    assert!(!enabled(&resumed));
    let trust = owner.command("/trust");
    owner.command(trust["choices"][0]["command"].as_str().unwrap());
    assert_eq!(saved()["trusted_projects"], json!([home.project().canonicalize().unwrap()]));
    let (mut owner, reloaded) = restart(&normal, &mut owner);
    assert!(enabled(&reloaded));
    let stale = owner.command("/reload")["choices"][0]["command"].clone();
    let (mut observer, _) = current(&normal);
    observer.command("/untrust");
    let denied = owner.control(json!({"method":"command","id":9,"text":stale}));
    assert!(denied.last().unwrap()["control"]["error"].is_string());
    // Saving a preference also writes defaults to a previously sparse file.
    let revoked = saved();
    assert_eq!(revoked["trusted_projects"], original["trusted_projects"]);
    assert_eq!(revoked["unknown"], original["unknown"]);
    let (_, untrusted) = restart(&normal, &mut owner);
    assert!(!enabled(&untrusted));
    assert_eq!(saved(), revoked);
    // A second process can revoke the saved permission while this server is still open.
    // Reload must read that decision again, not turn stale settings into a fresh --trust.
    let (mut owner, _) = current(&normal);
    let trust = owner.command("/trust");
    owner.command(trust["choices"][0]["command"].as_str().unwrap());
    let other_server = start(&home, &api, &["--ask"]);
    let (mut other, trusted) = current(&other_server);
    assert!(enabled(&trusted));
    owner.command("/untrust");
    let (_, after_revocation) = restart(&other_server, &mut other);
    assert!(!enabled(&after_revocation), "a saved grant was revoked by the first process");
    assert_eq!(saved(), revoked);
    assert!(api.requests.try_recv().is_err());
}

#[test]
fn reload_execs_a_local_build_on_the_same_pid_and_invalidates_every_old_cursor() {
    // Installation is a release-only side effect. Never enter it from this integration test.
    if option_env!("AGENT_RELEASE").is_some() {
        return;
    }
    let home = temporary_repository("reload");
    let api = fake_api(vec![reply(&[text("Before restart.")], "end_turn"), reply(&[text("After restart.")], "end_turn")]);
    let server = start(&home, &api, &["--ask"]);
    let (mut owner, first) = Window::managed(&server.socket, None);
    let (mut observer, other) = Window::managed(&server.socket, None);
    let pid = first[0]["server"].as_u64().unwrap();
    let generation = first[0]["generation"].as_u64().expect("server generation");
    assert_eq!(other[0]["generation"], generation);
    owner.send(&json!({"id":1,"prompt":[text("Keep this conversation.")]}));
    owner.until(|line| line["turn"] == "end");
    let confirmation = owner.command("/reload");
    let command = confirmation["choices"][0]["command"].as_str().unwrap();
    assert!(command.starts_with("/reload confirm "));
    let denied = observer.control(json!({"id":2,"method":"command","text":command}));
    assert!(denied.last().unwrap()["control"]["error"].is_string());
    let accepted = owner.command(command);
    assert_eq!(accepted["started"], true);
    assert_eq!(accepted["reloading"], true);
    for window in [&mut owner, &mut observer] {
        let last = window.until(|line| line["reloading"] == true);
        assert!(last.last().unwrap().get("seq").is_none());
        assert!(window.lines.next().is_none());
    }
    wait_for_restart(&server);
    // Zero is a valid cursor both before and after exec. The old generation must force a full replay.
    let (mut resumed, live) = Window::managed_resume(&server.socket, Some((pid, 0)), Some(generation));
    assert_eq!(live[0]["server"], pid);
    let next = live[0]["generation"].as_u64().unwrap();
    assert_ne!(next, generation);
    assert_eq!(live[1], first[1]);
    assert_eq!(live[1]["replay"], true);
    assert_eq!(live.iter().filter(|line| line["update"]["content"]["text"] == "Keep this conversation.").count(), 1);
    assert_eq!(option(live.last().unwrap(), "mode").unwrap()["currentValue"], "ask");
    let current = Window::managed_resume(&server.socket, Some((pid, 0)), Some(next)).1;
    assert_eq!(current[1]["replay"], false);
    resumed.send(&json!({"id":3,"prompt":[text("Still attached?")]}));
    let events = resumed.until(|line| line["turn"] == "end");
    assert!(events.iter().any(|line| line["update"]["content"]["text"] == "After restart."));
}

#[test]
fn a_window_implements_a_ready_plan_in_a_fresh_session_and_keeps_the_original() {
    let home = temporary_repository("plan");
    let api = fake_api(vec![
        reply(&[tool_use("toolu_plan", "ExitPlanMode", json!({"plan":"# Keep both histories"}))], "tool_use"),
        reply(&[text("The plan is ready.")], "end_turn"),
        reply(&[text("Implemented it.")], "end_turn"),
    ]);
    let server = start(&home, &api, &["--ask"]);
    let (mut owner, first) = Window::managed(&server.socket, None);
    let initial = first[1]["session"].as_str().unwrap();
    assert_eq!(owner.command("/plan Review both histories.")["started"], true);
    let planning = owner.until(|line| line["turn"] == "end" || line["request"].is_object());
    assert_eq!(planning.last().unwrap()["turn"], "end", "{planning:?}");
    let result = owner.command("/plan");
    assert_eq!(result["text"], "# Keep both histories");
    let command = result["choices"][0]["command"].as_str().unwrap();
    assert_eq!(command, "/plan implement");
    assert_eq!(result["choices"][0]["label"], "Start fresh and implement");
    assert_eq!(result["choices"][1], json!({"label":"Implement in this session","command":"/plan implement-here"}));
    assert_eq!(owner.command(command)["started"], true);
    let events = owner.until(|line| line["turn"] == "end");
    let index = events.iter().position(|line| line["replay"] == true).expect("replacement");
    let next = &events[index..];
    assert_ne!(next[0]["session"], initial);
    assert_eq!(next.iter().filter(|line| line["turn"] == "start").count(), 1);
    assert!(next.iter().any(|line| line["update"]["content"]["text"] == "Implement this plan:\n\n# Keep both histories"));
    assert!(next.iter().any(|line| line["update"]["content"]["text"] == "Implemented it."));
    let reopened = Window::managed(&server.socket, None).1;
    assert_eq!(reopened[1]["session"], next[0]["session"]);
    assert_eq!(option(reopened.last().unwrap(), "mode").unwrap()["currentValue"], "ask");
    let original = start(&home, &api, &["--resume", initial]);
    let earlier = Window::managed(&original.socket, None).1;
    assert_eq!(earlier[1]["session"], initial);
    assert!(earlier.iter().any(|line| line["update"]["content"]["text"] == "The plan is ready."));
    assert!(earlier.iter().all(|line| line["update"]["content"]["text"] != "Implemented it."));
}

#[test]
fn handoff_summary_failure_keeps_the_original_session_and_messages() {
    let home = temporary_repository("handoff-failure");
    let (sender, pending) = mpsc::channel();
    let api = api_with_title_gate(vec![reply(&[text("Original answer")], "end_turn"), reply(&[text("Still here")], "end_turn")], Some(sender));
    let server = start(&home, &api, &["--ask"]);
    let (mut owner, first) = Window::managed(&server.socket, None);
    owner.send(&json!({"id":8,"prompt":[text("Initial question")]}));
    owner.until(|line| line["turn"] == "end");
    let mut naming = pending.recv_timeout(WAIT).unwrap();
    let title = reply(&[text("Original title")], "end_turn");
    write!(naming, "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{title}", title.len()).unwrap();
    drop(naming);
    owner.until(|line| line["update"]["sessionUpdate"] == "session_info_update");
    let started = owner.control(json!({"id":9,"method":"command","text":"/handoff"}));
    assert_eq!(started.last().unwrap()["control"]["result"]["started"], true);
    let mut summary = pending.recv_timeout(WAIT).unwrap();
    let body = r#"{"error":{"type":"invalid_request_error","message":"Summary refused"}}"#;
    write!(summary, "HTTP/1.1 400 Bad Request\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).unwrap();
    drop(summary);
    let failed = owner.until(|line| line["turn"] == "end");
    assert!(failed.iter().all(|line| line["replay"] != true));
    let replay = Window::managed(&server.socket, None).1;
    assert_eq!(replay[1]["session"], first[1]["session"]);
    assert!(replay.iter().any(|line| line["update"]["content"]["text"] == "Original answer"));
    owner.send(&json!({"id":10,"prompt":[text("Continue")]}));
    let next = owner.until(|line| line["turn"] == "end");
    assert!(next.iter().any(|line| line["update"]["content"]["text"] == "Still here"));
    let follow_up = api.requests.recv_timeout(WAIT).and_then(|_| api.requests.recv_timeout(WAIT)).unwrap();
    assert!(follow_up["messages"].to_string().contains("Original answer"));
}

#[test]
fn handoff_replaces_the_session_and_replays_its_generated_prompt_once() {
    let home = temporary_repository("handoff");
    let api = fake_api(vec![reply(&[text("The first answer.")], "end_turn"), reply(&[text("The next answer.")], "end_turn")]);
    let server = start(&home, &api, &["--ask"]);
    let (mut owner, first) = Window::managed(&server.socket, None);
    let initial = first[1]["session"].as_str().unwrap();
    owner.send(&json!({"id":8,"prompt":[text("The initial message.")]}));
    owner.until(|line| line["turn"] == "end");
    let mut switched = owner.control(json!({"id":9,"method":"command","text":"/handoff Continue reviewing."}));
    assert_eq!(switched.last().unwrap()["control"]["result"]["started"], true);
    switched.extend(owner.until(|line| line["turn"] == "end"));
    let transition = switched.iter().position(|line| line["session"].is_string() && line["replay"] == true).expect("replacement");
    let live = &switched[transition..];
    let new_id = live[0]["session"].as_str().unwrap();
    assert_ne!(new_id, initial);
    let next = Window::managed(&server.socket, None).1;
    assert_eq!(next[1]["session"], new_id);
    for stream in [live, next.as_slice()] {
        assert_eq!(stream.iter().filter(|line| line["turn"] == "start").count(), 1, "{stream:?}");
        assert_eq!(stream.iter().filter(|line| line["update"]["sessionUpdate"] == "user_message_chunk").count(), 1);
        assert!(stream.iter().any(|line| line["update"]["content"]["text"].as_str().is_some_and(|text| text.contains("Continue reviewing."))));
        assert!(stream.iter().any(|line| line["update"]["content"]["text"] == "The next answer."));
    }
}

impl Window {
    fn panels(socket: &Path) -> (Self, Vec<Value>) {
        Self::extended(socket, "plugin_panels")
    }

    fn extended(socket: &Path, capability: &str) -> (Self, Vec<Value>) {
        Self::extended_with_limit(socket, capability, None)
    }

    fn extended_with_limit(socket: &Path, capability: &str, limit: Option<&str>) -> (Self, Vec<Value>) {
        let writer = UnixStream::connect(socket).unwrap();
        writer.set_read_timeout(Some(WAIT)).unwrap();
        let mut window = Self { lines: BufReader::new(writer.try_clone().unwrap()).lines(), writer };
        let mut hello = json!({"protocol":5,"version":"test","capabilities":["events","session_controls",capability]});
        if capability == "panel_request_ids" {
            hello["capabilities"] = json!(["events", "session_controls", "plugin_panels", capability]);
        }
        if let Some(limit) = limit {
            hello["capabilities"] = json!(["events", "session_controls", "mode_limit", capability]);
            hello["max_mode"] = json!(limit);
        }
        if capability == "workspace_write" {
            let caps = hello["capabilities"].as_array_mut().unwrap();
            caps.insert(caps.len() - 1, json!("workspace_files"));
        }
        window.send(&hello);
        let first = window.until(|line| option(line, "model").is_some());
        assert_eq!(first[0]["capabilities"], hello["capabilities"]);
        (window, first)
    }
}

#[test]
fn an_external_instruction_import_needs_a_current_private_confirmation_and_expires_on_restart() {
    let home = temporary_repository("import");
    let api = fake_api(vec![reply(&[text("With instructions.")], "end_turn"), reply(&[text("Fresh process.")], "end_turn")]);
    let external = home.dir.join("external.md");
    std::fs::write(&external, "First external instructions.").unwrap();
    std::fs::write(home.project().join("CLAUDE.md"), "@../external.md").unwrap();
    let session = start(&home, &api, &["--ask", "--trust"]);
    let (mut owner, first) = Window::extended(&session.socket, "memory_documents");
    let (mut observer, _) = Window::extended(&session.socket, "memory_documents");
    let (mut limited, _) = Window::extended_with_limit(&session.socket, "memory_documents", Some("ask"));
    let review = |window: &mut Window| {
        let list = window.command("/memory");
        list["choices"].as_array().unwrap().iter().find_map(|row| row["command"].as_str().filter(|command| command.starts_with("/memory review ")).map(str::to_string))
    };
    let confirm = |window: &mut Window| {
        let select = review(window).expect("a pending import");
        let question = window.command(&select);
        let caption = question["text"].as_str().unwrap();
        assert!(caption.contains("CLAUDE.md") && caption.contains("external.md") && caption.contains("model"));
        assert!(!caption.contains("external instructions") && !caption.contains("marker-allowed") && !caption.contains("never-show"));
        question["choices"][0]["command"].as_str().unwrap().to_string()
    };
    let denied = |window: &mut Window, command: &str| {
        let events = window.control(json!({"id":4,"method":"command","text":command}));
        assert!(events.last().unwrap()["control"]["error"].is_string());
        assert!(!json!(events).to_string().contains("never-show"));
    };
    assert!(review(&mut limited).is_none());
    let stale = confirm(&mut owner);
    denied(&mut observer, &stale);
    std::fs::write(&external, "API_KEY=never-show").unwrap();
    denied(&mut owner, &stale);
    let sensitive = confirm(&mut owner);
    denied(&mut owner, &sensitive);
    std::fs::write(&external, "marker-allowed").unwrap();
    let stale = confirm(&mut owner);
    observer.command("/untrust");
    let trust = observer.command("/trust");
    observer.command(trust["choices"][0]["command"].as_str().unwrap());
    denied(&mut owner, &stale);
    let accept = confirm(&mut owner);
    assert!(owner.command(&accept)["text"].as_str().unwrap().contains("until"));
    denied(&mut owner, &accept);
    owner.send(&json!({"id":5,"prompt":[text("Check the rules.")]}));
    owner.until(|line| line["turn"] == "end");
    let first_request = api.requests.recv_timeout(WAIT).unwrap();
    assert!(first_request["system"].to_string().contains("marker-allowed"));
    let id = first[1]["session"].as_str().unwrap();
    let log = std::fs::read_to_string(home.dir.join(format!(".agents/sessions/{id}.jsonl"))).unwrap();
    assert!(!log.contains("marker-allowed") && !log.contains("never-show"));
    drop(session);
    let session = start(&home, &api, &["--ask", "--trust", "--resume", id]);
    let (mut owner, replay) = Window::extended(&session.socket, "memory_documents");
    assert!(!json!(replay).to_string().contains("marker-allowed"));
    assert!(review(&mut owner).is_some());
    owner.send(&json!({"id":6,"prompt":[text("Check again.")]}));
    owner.until(|line| line["turn"] == "end");
    assert!(!api.requests.recv_timeout(WAIT).unwrap()["system"].to_string().contains("marker-allowed"));
}

#[test]
fn memory_documents_use_one_private_ticket_and_compare_the_original_before_saving() {
    let home = temporary_repository("memory");
    let api = fake_api(vec![]);
    let notes = home.project().join(".agents/memory");
    std::fs::create_dir_all(&notes).unwrap();
    let path = notes.join("MEMORY.md");
    std::fs::write(&path, "First line.\r\n").unwrap();
    std::fs::write(notes.join("misleading\nchoice.md"), "Not a normal label").unwrap();
    let choose = |panel: &Value, name: &str| {
        panel["choices"].as_array().unwrap().iter().find(|row| row["label"].as_str().unwrap().starts_with(name)).unwrap_or_else(|| panic!("no {name} in {panel}"))["command"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let open = |window: &mut Window| {
        let list = window.command("/memory");
        let folder = window.command(&choose(&list, "Project memory folder"));
        window.command(&choose(&folder, "MEMORY.md"))
    };
    let save = |window: &mut Window, document: &Value, text: &str| window.control(json!({"method":"save_memory","id":9,"ticket":document["ticket"],"text":text})).last().unwrap()["control"].clone();
    {
        let session = start(&home, &api, &["--ask"]);
        let (mut owner, _) = Window::extended(&session.socket, "memory_documents");
        assert!(!owner.command("/memory").to_string().contains("/memory open"));
        for invalid in ["/memory bogus", "/memory neither 1 4"] {
            let reply = owner.control(json!({"id":7,"method":"command","text":invalid}));
            assert_eq!(reply.last().unwrap()["control"]["error"], "Usage: /memory [on|off]");
        }
        assert_eq!(owner.command("/memory on")["text"], "Memory mode on");
        assert_eq!(owner.command("/memory off")["text"], "Memory mode off");
    }
    {
        let session = start(&home, &api, &["--ask", "--trust", "--no-session"]);
        let (mut owner, _) = Window::extended(&session.socket, "memory_documents");
        let preview = open(&mut owner);
        assert!(preview.get("document").is_none());
        assert!(preview["text"].as_str().unwrap().contains("not saved") && preview["text"].as_str().unwrap().contains("First line."));
    }
    let session = start(&home, &api, &["--ask", "--trust"]);
    let (mut owner, first) = Window::extended(&session.socket, "memory_documents");
    let (mut other, _) = Window::extended(&session.socket, "memory_documents");
    let doc = &open(&mut owner)["document"];
    let (mut restricted, _) = Window::managed(&session.socket, None);
    let (mut limited, _) = Window::extended_with_limit(&session.socket, "memory_documents", Some("ask"));
    for window in [&mut restricted, &mut limited] {
        let preview = open(window);
        assert!(preview.get("document").is_none() && preview["text"].as_str().unwrap().contains("First line."));
    }
    assert_eq!(doc["content"], "First line.\n");
    assert!(doc["path"].as_str().unwrap().ends_with("/MEMORY.md"));
    assert!(save(&mut other, doc, "stolen")["error"].is_string());
    assert!(save(&mut restricted, doc, "unavailable")["error"].is_string());
    assert!(save(&mut limited, doc, "policy")["error"].is_string());
    {
        let sibling = start(&home, &api, &["--ask", "--trust"]);
        let (mut sibling, _) = Window::extended(&sibling.socket, "memory_documents");
        let sibling_doc = &open(&mut sibling)["document"];
        assert_ne!(sibling_doc["ticket"], doc["ticket"]);
        assert!(save(&mut sibling, doc, "wrong session")["error"].is_string());
    }
    other.command("/untrust");
    let confirm = other.command("/trust");
    other.command(confirm["choices"][0]["command"].as_str().unwrap());
    assert!(save(&mut owner, doc, "previous trust")["error"].is_string());
    let doc = &open(&mut owner)["document"];
    assert!(save(&mut owner, doc, &"\n".repeat(600_000))["error"].is_string());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "First line.\r\n");
    let doc = &open(&mut owner)["document"];
    std::fs::write(&path, "Other editor.\r\n").unwrap();
    assert!(save(&mut owner, doc, "outdated")["error"].is_string());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "Other editor.\r\n");
    let doc = &open(&mut owner)["document"];
    assert!(save(&mut owner, doc, "private note\nsecond line\n")["result"]["text"].is_string());
    assert!(save(&mut owner, doc, "repeat")["error"].is_string());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "private note\r\nsecond line\r\n");
    let doc = &open(&mut owner)["document"];
    assert!(save(&mut owner, doc, "API_KEY=never-return-this")["error"].is_string());
    let replay = Window::extended(&session.socket, "memory_documents").1;
    let observed = other.control(json!({"method":"command","id":10,"text":"/copy-session-path"}));
    let id = first[1]["session"].as_str().unwrap();
    let saved = std::fs::read_to_string(home.dir.join(format!(".agents/sessions/{id}.jsonl"))).unwrap();
    for channel in [json!(replay).to_string(), json!(observed).to_string(), saved] {
        assert!(!channel.contains("private note") && !channel.contains("never-return-this"));
    }
    std::fs::write(&path, "API_KEY=never-return-this").unwrap();
    let redacted = open(&mut owner);
    assert!(redacted.get("document").is_none() && !redacted.to_string().contains("never-return-this"));
    std::fs::write(&path, "unchanged").unwrap();
    let doc = &open(&mut owner)["document"];
    let outside = home.dir.join("outside.txt");
    std::fs::write(&outside, "unchanged").unwrap();
    std::fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink(&outside, &path).unwrap();
    assert!(save(&mut owner, doc, "unexpected change")["error"].is_string());
    assert_eq!(std::fs::read_to_string(&outside).unwrap(), "unchanged");
    assert!(path.is_symlink());
    let invalid = owner.control(json!({"id":11,"method":"command","text":"/memory open ../../outside.txt"}));
    assert!(invalid.last().unwrap()["control"]["error"].is_string());
    std::fs::remove_file(&path).unwrap();
    std::fs::hard_link(&outside, &path).unwrap();
    let list = owner.command("/memory");
    let folder = owner.command(&choose(&list, "Project memory folder"));
    assert!(!folder.to_string().contains("misleading"));
    let invalid = owner.control(json!({"id":12,"method":"command","text":choose(&folder, "MEMORY.md")}));
    assert!(invalid.last().unwrap()["control"]["error"].is_string());
    std::fs::remove_file(&path).unwrap();
    std::fs::write(&path, "original").unwrap();
    let doc = &open(&mut owner)["document"];
    std::fs::rename(&notes, notes.with_file_name("original")).unwrap();
    std::fs::write(home.dir.join("MEMORY.md"), "original").unwrap();
    std::os::unix::fs::symlink(&home.dir, &notes).unwrap();
    assert!(save(&mut owner, doc, "redirected")["error"].is_string());
    assert_eq!(std::fs::read_to_string(home.dir.join("MEMORY.md")).unwrap(), "original");
}

#[test]
fn plugin_panels_are_private_ephemeral_and_never_report_unassigned_rows_to_windows() {
    let home = temporary_repository("panel");
    let api = fake_api(vec![]);
    let plugin = home.dir.join(".agents/plugins/list");
    std::fs::create_dir_all(&plugin).unwrap();
    std::fs::write(
        plugin.join("plugin.json"),
        json!({
            "version":"1.0.0","command":["sh","demo.sh"],"commands":[{"name":"pick","description":"Choose a row"}]
        })
        .to_string(),
    )
    .unwrap();
    std::fs::write(plugin.join("demo.sh"),r#"while read -r line; do
    case "$line" in
      *'"method":"command"'*)
        id=$(printf '%s\n' "$line" | sed 's/.*"id":\([0-9]*\).*/\1/')
        case "$line" in
          *'"args":"later"'*) (sleep 1; printf '%s\n' '{"jsonrpc":"2.0","method":"ui.showPanel","params":{"title":"Unaffiliated title","hint":"PRIVATE","rows":[{"id":"x","left":"Do not relay"}]}}') & ;;
          *'"args":"close"'*) printf '%s\n' '{"jsonrpc":"2.0","method":"ui.showPanel","params":null}';;
          *) printf '%s\n' '{"jsonrpc":"2.0","method":"ui.showPanel","params":{"title":"Private choices","hint":"Select row","rows":[{"id":"private-id","left":"Row one","right":"API_KEY=never-return-this"}]}}';;
        esac
        printf '%s\n' '{"jsonrpc":"2.0","id":'"$id"',"result":{"text":"Ready"}}';;
      *'"type":"panel_select"'*)
        case "$line" in *'"id":"private-id"'*) echo selected >> done;; esac
        printf '%s\n' '{"jsonrpc":"2.0","method":"ui.showPanel","params":{"title":"Second page","rows":[]}}';;
    esac
done"#).unwrap();
    let server = start(&home, &api, &["--ask"]);
    let (mut owner, _) = Window::extended(&server.socket, "panel_request_ids");
    let (mut observer, _) = Window::panels(&server.socket);
    let (mut ordinary, _) = Window::managed(&server.socket, None);
    let open = owner.control(json!({"method":"command","id":1,"text":"/pick"}));
    let event = open.iter().find(|line| line["plugin_panel"].is_object()).expect("reply panel");
    assert!(event.get("seq").is_none());
    assert_eq!(event["panel_request"], 1);
    let panel = &event["plugin_panel"];
    assert_eq!(panel["plugin"], "list");
    assert_eq!(panel["title"], "Private choices");
    assert_eq!(panel["hint"], "Select row");
    assert_eq!(panel["rows"][0]["label"], "Row one");
    assert_eq!(panel["rows"][0]["detail"], "[secret]");
    assert!(!panel.to_string().contains("private-id") && !panel.to_string().contains("never-return-this"));
    let select = panel["rows"][0]["command"].as_str().unwrap();
    let other = observer.control(json!({"method":"command","id":2,"text":select}));
    assert!(other.last().unwrap()["control"]["error"].is_string());
    assert!(other.iter().all(|line| line.get("plugin_panel").is_none()));
    let response = owner.control(json!({"method":"command","id":3,"text":select}));
    assert!(response.last().unwrap()["control"]["result"].is_object());
    assert!(response.iter().any(|line| line.get("plugin_panel").is_some_and(Value::is_null) && line["panel_request"] == 3));
    // The page a picked row opens goes to the window that picked it, ahead of the reply.
    let page = response.iter().find(|line| line["plugin_panel"]["title"] == "Second page").expect("the next page");
    assert_eq!(page["panel_request"], 3);
    // One that no request or selection asked for names no window, and shows none its rows.
    owner.control(json!({"method":"command","id":10,"text":"/pick later"}));
    let anon = observer.until(|line| line.get("plugin_panel").is_some());
    assert!(anon.last().unwrap().get("panel_request").is_none());
    let hidden = &anon.last().unwrap()["plugin_panel"];
    assert_eq!(hidden["rows"], json!([]));
    assert!(!hidden.to_string().contains("Unaffiliated") && !hidden.to_string().contains("PRIVATE") && !hidden.to_string().contains("Do not relay"));
    assert_eq!(std::fs::read_to_string(plugin.join("done")).unwrap(), "selected\n");
    let stale = owner.control(json!({"method":"command","id":4,"text":select}));
    assert!(stale.last().unwrap()["control"]["error"].is_string());
    let closed = owner.control(json!({"method":"command","id":5,"text":"/pick close"}));
    assert!(closed.iter().any(|line| line.get("plugin_panel").is_some_and(Value::is_null) && line["panel_request"] == 5));
    let untouched = ordinary.control(json!({"method":"command","id":6,"text":"/copy-session-path"}));
    assert!(untouched.iter().all(|line| line.get("plugin_panel").is_none()));
    let reopened = Window::panels(&server.socket).1;
    assert!(reopened.iter().all(|line| line.get("plugin_panel").is_none()));
    let active = owner.control(json!({"method":"command","id":7,"text":"/pick"}));
    let button = active.iter().find(|line| line["plugin_panel"].is_object()).unwrap()["plugin_panel"]["rows"][0]["command"].clone();
    drop(owner);
    let (mut owner, reopened) = Window::panels(&server.socket);
    assert!(reopened.iter().all(|line| line.get("plugin_panel").is_none()));
    let expired = owner.control(json!({"method":"command","id":8,"text":button}));
    assert!(expired.last().unwrap()["control"]["error"].is_string());
    let old = owner.control(json!({"method":"command","id":9,"text":"/pick"}));
    let original = old.iter().find(|line| line["plugin_panel"].is_object()).unwrap();
    assert!(original.get("panel_request").is_none());
    assert_eq!(original["plugin_panel"]["title"], "Private choices");
}

#[test]
fn foreground_agents_respect_batch_size_and_report_their_tools_results_and_status() {
    let home = temporary_repository("agent-batch");
    std::fs::write(home.dir.join(".agents/settings.json"), r#"{"subagents":{"concurrency":2,"max_running":2}}"#).unwrap();
    let (sender, children) = mpsc::channel();
    let tasks = json!({"tasks":[
        {"description":"Reader","prompt":"Read the pear report.","explore":true},
        {"description":"Writer","prompt":"Write about the apple."},
        {"description":"Reviewer","prompt":"Check the plum."}
    ]});
    let api = api_with_gates(
        vec![reply(&[tool_use("batch", "Agent", tasks)], "tool_use"), reply(&[tool_use("inspect", "ListAgents", json!({}))], "tool_use"), reply(&[text("All workers done.")], "end_turn")],
        None,
        Some(sender),
    );
    let server = start(&home, &api, &["--full-access", "--trust"]);
    let (mut owner, _) = Window::extended(&server.socket, "workspace_paths");
    owner.send(&json!({"id":1,"prompt":[text("Run the batch.")]}));
    let first = children.recv_timeout(WAIT).unwrap();
    let second = children.recv_timeout(WAIT).unwrap();
    let finish = |(mut stream, request): (TcpStream, Value)| {
        let prompt = request["messages"].to_string();
        let mut tools = offered_tools(&request);
        tools.sort();
        let answer = if prompt.contains("Read the pear report.") {
            assert_eq!(tools, ["Glob", "Grep", "LSP", "Read", "tool_search_tool_bm25"]);
            "Pear report complete."
        } else {
            for forbidden in ["Agent", "StartSession", "AskUserQuestion"] {
                assert!(!tools.contains(&forbidden), "{tools:?}");
            }
            if prompt.contains("Write about the apple.") { "Apple draft complete." } else { "Plum review complete." }
        };
        let body = reply(&[text(answer)], "end_turn");
        write!(stream, "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).unwrap();
    };
    finish(first);
    assert!(matches!(children.recv_timeout(Duration::from_millis(200)), Err(mpsc::RecvTimeoutError::Timeout)));
    finish(second);
    let last = children.recv_timeout(WAIT).unwrap();
    assert!(last.1["messages"].to_string().contains("Check the plum."));
    finish(last);
    let lines = owner.until(|line| line["turn"] == "end" || line["request"].is_object());
    assert_eq!(lines.last().unwrap()["stopReason"], "end_turn", "{lines:?}");
    for _ in 1..3 {
        api.requests.recv_timeout(WAIT).unwrap();
    }
    let sent = api.requests.recv_timeout(WAIT).unwrap();
    let messages = sent["messages"].to_string();
    for answer in ["Pear report complete.", "Apple draft complete.", "Plum review complete.", "sa-1 (Reader), done", "sa-2 (Writer), done", "sa-3 (Reviewer), done"] {
        assert!(messages.contains(answer), "missing {answer}: {messages}");
    }
}

#[test]
fn a_busy_child_receives_steering_then_resumes_with_history_after_finishing() {
    let home = temporary_repository("child-messages");
    std::fs::write(home.dir.join(".agents/settings.json"), r#"{"subagents":{"max_running":1}}"#).unwrap();
    let (sender, children) = mpsc::channel();
    let job = json!({"description":"Picker","prompt":"Report on pears.","run_in_background":true});
    let api = api_with_gates(
        vec![
            reply(&[tool_use("child", "Agent", job.clone())], "tool_use"),
            reply(&[tool_use("limit", "Agent", job)], "tool_use"),
            reply(&[tool_use("list", "ListAgents", json!({}))], "tool_use"),
            reply(&[tool_use("steer", "SendMessage", json!({"to":"Picker","message":"Count apples too."}))], "tool_use"),
            reply(&[text("Waiting for the report.")], "end_turn"),
            reply(&[text("I have the count.")], "end_turn"),
            reply(&[tool_use("resume", "SendMessage", json!({"to":"sa-1","message":"Also count plums."}))], "tool_use"),
            reply(&[text("I asked for plums.")], "end_turn"),
            reply(&[text("The last count arrived.")], "end_turn"),
        ],
        None,
        Some(sender),
    );
    let server = start(&home, &api, &["--full-access", "--trust"]);
    let (mut owner, _) = Window::extended(&server.socket, "workspace_paths");
    let end = |window: &mut Window| {
        let lines = window.until(|line| line["turn"] == "end" || line["request"].is_object());
        assert_eq!(lines.last().unwrap()["stopReason"], "end_turn", "{lines:?}");
    };
    let respond = |mut stream: TcpStream, body: String| {
        write!(stream, "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).unwrap();
    };
    let sent = || api.requests.recv_timeout(WAIT).unwrap()["messages"].to_string();
    owner.send(&json!({"id":1,"prompt":[text("Start the fruit count.")]}));
    end(&mut owner);
    for _ in 1..5 {
        sent();
    }
    let summary = sent();
    for phrase in ["the limit in subagents.max_running", "sa-1 (Picker), running", "Delivered to sa-1 (Picker)"] {
        assert!(summary.contains(phrase), "missing {phrase}: {summary}");
    }
    let (stream, _) = children.recv_timeout(WAIT).unwrap();
    respond(stream, reply(&[tool_use("read", "Grep", json!({"pattern":"pears"}))], "tool_use"));
    let (stream, steered) = children.recv_timeout(WAIT).unwrap();
    assert!(steered["messages"].to_string().contains("Count apples too."), "{steered}");
    respond(stream, reply(&[text("One pear and two apples.")], "end_turn"));
    end(&mut owner);
    assert!(sent().contains("One pear and two apples."));
    owner.send(&json!({"id":2,"prompt":[text("Ask the same picker again.")]}));
    end(&mut owner);
    let _ = sent();
    assert!(sent().contains("resumed in the background"));
    let (stream, resumed) = children.recv_timeout(WAIT).unwrap();
    let history = resumed["messages"].to_string();
    assert!(history.contains("One pear and two apples.") && history.contains("Also count plums."), "{history}");
    respond(stream, reply(&[text("Three plums.")], "end_turn"));
    end(&mut owner);
    assert!(sent().contains("Three plums."));
}
