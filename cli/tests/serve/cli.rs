//! The CLI a window starts, checked at the process boundary with the editor suite's loopback model.
use super::*;
use std::fs;
use std::os::unix::net::UnixListener;

fn lines(text: &str) -> Vec<Value> {
    text.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}

fn offered(request: &Value) -> Vec<&str> {
    let mut names = request["tools"].as_array().unwrap().iter().map(|tool| tool["name"].as_str().unwrap()).collect::<Vec<_>>();
    names.sort_unstable();
    names
}

#[test]
fn help_validation_and_runtime_failures_have_distinct_status_and_streams() {
    let home = Home::new("validation");
    let api = fake_api(vec![]);
    let run = |args: &[&str], code| capture(local_agent(&home, &api).args(args), "", code);
    let version = format!("agent {}", env!("CARGO_PKG_VERSION"));
    let (help, stderr) = run(&["--help"], 0);
    assert!(stderr.is_empty());
    assert!(help.contains("service protect [--undo] [--yes]") && help.contains("~/.agents/service.env"));
    assert_eq!(run(&["-h"], 0).0, help);
    assert_eq!(run(&["--version"], 0).0, format!("{version}\n"));
    for section in [&format!("agent v{}", env!("CARGO_PKG_VERSION")), "Commands", "Flags", "Examples"] {
        assert!(help.contains(section), "{section} in {help}");
    }
    let invalid = |args: &[&str], why: &str| {
        let (out, error) = run(args, 2);
        assert!(out.is_empty() && error.contains(why) && error.contains(help.trim()), "{args:?} {error}");
    };
    invalid(&["--x"], "Unknown option --x.");
    invalid(&["--model"], "--model needs a value.");
    invalid(&["--model", "--print"], "--model needs a value.");
    invalid(&["--thinking", "urgent"], "--thinking takes one of:");
    invalid(&["--effort", "urgent"], "--effort takes one of:");
    invalid(&["--tools", "Read"], "--tools needs acp, -p, --json or --headless");
    invalid(&["--headless", "--print"], "--headless cannot be combined with --print.");
    invalid(&["--no-session", "-c"], "--no-session cannot be combined with --resume or -c.");
    invalid(&["--no-session", "-r", "id"], "--no-session cannot be combined with --resume or -c.");
    invalid(&["-c", "-r", "id"], "Use only one of -c and -r.");
    invalid(&["--resume", "--", "words"], "takes no message.");
    for args in [&["--script"][..], &["--script", "--headless"], &["--script", "--parent", "s"]] {
        invalid(args, "--script needs --headless and --parent.");
    }
    for arg in ["-p", "--json", "--headless", "-c", "-r", "words"] {
        invalid(&["acp", arg], "acp opens the editor's sessions");
    }
    for extra in [&["-p"][..], &["--json"], &["--headless"], &["--parent", "s"]] {
        invalid(&[&["serve"][..], extra].concat(), "serve runs an interactive session");
        invalid(&[&["-r"][..], extra].concat(), "needs the interactive mode.");
        invalid(&[&["--on", "local"][..], extra].concat(), "--on starts an interactive session");
    }
    invalid(&["acp", "--on", "auto"], "--on starts an interactive session");
    for (args, why) in [
        (&["attach"][..], "agent attach needs a terminal."),
        (&["-r"], "needs a terminal."),
        (&["--on", "local"], "--on starts an interactive session, so it needs a terminal."),
        (&["doctor"], "No saved account. Use /login."),
        (&["doctor", "--provider", "unknown"], "Usage: agent doctor [--provider"),
        (&["update", "now"], "'now' is not an exact agent version"),
        (&["update", "--now"], "Usage: agent update [<version>|--channel"),
        (&["connect", "--server", "no-host"], "Usage: agent connect --hosts,"),
        (&["connect", "--on", "unused"], "Usage: agent connect --hosts,"),
        (&["connect", "--on", "unused", "--private-cwd", "/private", "--cwd", "/saved"], "Usage: agent connect --hosts,"),
        (&["connect", "--on", "unused", "--private-cwd", "/private", "--session", "id"], "Usage: agent connect --hosts,"),
        (&["connect", "--on", "unused", "--private-cwd", "/private", "--server", "1"], "Usage: agent connect --hosts,"),
        (&["connect", "--on", "unused", "--private-cwd"], "Usage: agent connect --hosts,"),
        (&["connect", "--on", "unused", "--cwd", "/private", "--no-session"], "Usage: agent connect --hosts,"),
        (&["connect", "--stop", "id"], "Usage: agent connect --hosts,"),
        (&["connect", "--stop", "id", "--server", "0"], "Usage: agent connect --hosts,"),
        (&["connect", "--stop", "id", "--server", "1", "--on", "auto"], "Usage: agent connect --hosts,"),
        (&["connect", "--stop", "id", "--server", "1", "--private-cwd", "/private"], "Usage: agent connect --hosts,"),
        (&["connect", "--stop", "../file", "--server", "1"], "Usage: agent connect --hosts,"),
        (&["serve", "--tailnet"], "runs only with \"serve_tailnet\": true"),
        (&["service", "invalid"], "Usage: agent service install [--on <host>]|status|restart|uninstall|protect [--undo] [--yes]."),
        (&["service", "protect", "--invalid"], "Usage: agent service install [--on <host>]|status|restart|uninstall|protect [--undo] [--yes]."),
        (&["service", "protect", "--undo", "--undo"], "Usage: agent service install [--on <host>]|status|restart|uninstall|protect [--undo] [--yes]."),
        #[cfg(target_os = "macos")]
        (&["service", "protect"], "agent service protect needs Linux with systemd"),
        (&["message"], "Usage: agent message <session> <text>"),
        (&["message", "peer"], "Usage: agent message <session> <text>"),
        (&["message", "absent", "Hi."], "No session absent runs here."),
        (&["status"], "Usage: agent status <text>"),
        (&["status", "Hi."], "ADE is not running"),
        (&["crew", "peer", "task", "first", "--after", "next"], "\n       agent crew <coordinator> gate [--option <answer>]... <question>"),
    ] {
        let error = run(args, 1).1;
        assert!(error.contains(why), "{args:?} {error}");
    }
    if option_env!("AGENT_RELEASE").is_none() {
        assert!(run(&["update"], 1).1.contains("Only release builds update themselves. Rebuild from source instead."));
    }
    assert!(capture(local_agent(&home, &api).arg("plugin").arg("list").env_remove("HOME"), "", 1).1.contains("HOME is not set."));
}

#[test]
fn connect_distinguishes_private_start_attach_and_reattach_before_relaying_a_prompt() {
    use std::os::unix::fs::PermissionsExt;

    let home = temporary_repository("connect");
    let api = fake_api(vec![]);
    let bin = home.dir.join("bin");
    fs::create_dir(&bin).unwrap();
    let tailscale = bin.join("tailscale");
    fs::write(
        &tailscale,
        r#"#!/bin/sh
case "$1" in
    status) echo '{"BackendState":"Running","Self":{"UserID":42},"Peer":{"fixture":{"Online":true,"UserID":42,"OS":"macOS","DNSName":"desktop.tail"}}}' ;;
    whois) echo '{"UserProfile":{"ID":42},"Node":{"Name":"fixture.tail"}}' ;;
    *) exit 1 ;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(&tailscale, fs::Permissions::from_mode(0o700)).unwrap();
    let invoke = |args: &[&str], code, exchanges: Vec<(Value, Value)>| {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let settings = json!({"environments":["127.0.0.1"],"tailnet_port":listener.local_addr().unwrap().port()});
        fs::write(home.dir.join(".agents/settings.json"), settings.to_string()).unwrap();
        listener.set_nonblocking(true).unwrap();
        let deadline = Instant::now() + WAIT;
        let server = std::thread::spawn(move || {
            for (mut expected, mut response) in exchanges {
                let mut stream = loop {
                    match listener.accept() {
                        Ok((socket, _)) => break socket,
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
                        Err(error) => panic!("missing connection for {expected}: {error}"),
                    }
                };
                // macOS may carry the listener's O_NONBLOCK into the accepted stream.
                stream.set_nonblocking(false).unwrap();
                stream.set_read_timeout(Some(WAIT)).unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                expected["version"] = json!(env!("CARGO_PKG_VERSION"));
                expected["protocol"] = json!(5);
                assert_eq!(serde_json::from_str::<Value>(&line).unwrap(), expected);
                response["protocol"] = json!(5);
                writeln!(stream, "{response}").unwrap();
                if response["ok"] == true {
                    line.clear();
                    reader.read_line(&mut line).unwrap();
                    assert_eq!(line, "hello\n");
                    writeln!(stream, "{}", json!({"session":"running","private":true})).unwrap();
                }
            }
        });
        let output = capture(local_agent(&home, &api).arg("connect").args(args).args(["--on", "127.0.0.1"]).env("PATH", &bin), "hello\n", code);
        server.join().unwrap();
        output
    };
    let list = json!({"list":true,"cwd":"/remote"});
    let start = json!({"start":{"cwd":"/remote","args":["--no-session"]}});
    let ok = json!({"ok":true});
    let private = ["--private-cwd", "/remote"];
    let (out, _) = invoke(&private, 0, vec![(list.clone(), json!({"has_cwd":true})), (start, ok.clone())]);
    assert_eq!(lines(&out), [json!({"session":"running","private":true})]);
    let hosts = capture(local_agent(&home, &api).args(["connect", "--hosts"]).env("PATH", &bin), "", 0).0;
    assert_eq!(hosts.lines().collect::<Vec<_>>(), ["127.0.0.1 offline", "desktop online"]);
    for (args, extra) in [(vec!["--cwd", "/remote"], json!([])), (vec!["--session", "saved", "--cwd", "/remote"], json!(["--resume", "saved"]))] {
        let mut requests = Vec::new();
        if args[0] == "--session" {
            requests.push((json!({"attach":"saved"}), json!({"error":"No live session."})));
        }
        requests.push((list.clone(), json!({"has_cwd":true})));
        requests.push((json!({"start":{"cwd":"/remote","args":extra}}), ok.clone()));
        assert_eq!(lines(&invoke(&args, 0, requests).0)[0]["session"], "running");
    }
    let (out, error) = invoke(&private, 1, vec![(list, json!({"has_cwd":false}))]);
    assert!(out.is_empty() && error.contains("/remote is not on 127.0.0.1."), "{error}");
    let attach = json!({"attach":"running"});
    let (out, error) = invoke(&["--session", "running"], 1, vec![(attach.clone(), json!({"error":"No live session."}))]);
    assert!(out.is_empty() && error.contains("No live session."), "{error}");
    for (args, request) in [(["--session", "running"], attach), (["--server", "37"], json!({"reattach":37}))] {
        let (out, _) = invoke(&args, 0, vec![(request, ok.clone())]);
        assert_eq!(lines(&out), [json!({"session":"running","private":true})]);
    }
    let running = json!({"sessions":[{"session":"running","name":"Secret","cwd":"/remote","private":true,"pid":38},{"session":"saved","name":"Current","cwd":"/remote","pid":37}]});
    let saved = json!({"include_running":true,"saved":[{"session":"saved","name":"Earlier","modified":1725000000000u64,"turns":2},{"session":"past","name":"Previous"}]});
    let (out, _) = invoke(&["--sessions"], 0, vec![(json!({"list":true}), running), (json!({"saved":true,"include_running":true}), saved)]);
    let rows = &lines(&out)[0];
    assert_eq!(rows.as_array().unwrap().len(), 3);
    assert_eq!(rows[0], json!({"session":"running","title":"","private":true,"running":true,"busy":false,"cwd":"/remote","pid":38,"saved":false}));
    assert_eq!(rows[1]["title"], "Current");
    assert_eq!(rows[1]["turns"], 2);
    assert_eq!(rows[1]["updated"], 1725000000000u64);
    assert_eq!(rows[1]["pid"], 37);
    assert_eq!(rows[2]["running"], false);
    let stop = ["--stop", "saved", "--server", "37"];
    let target = json!({"session":"saved","pid":37});
    let request = json!({"stop_session":target});
    let (out, error) = invoke(&stop, 1, vec![(request.clone(), json!({"error":"This computer's agent does not know that request."}))]);
    assert!(out.is_empty() && error.contains("too old"), "{error}");
    let (out, error) = invoke(&stop, 1, vec![(request.clone(), json!({"stopped":{"session":"saved","pid":38}}))]);
    assert!(out.is_empty() && error.contains("did not confirm"), "{error}");
    let (out, _) = invoke(&stop, 0, vec![(request, json!({"stopped":target}))]);
    assert_eq!(lines(&out), [json!({"ok":true})]);
    assert!(api.requests.try_recv().is_err());
}

#[test]
fn picker_stops_exactly_one_session_by_id_and_server_while_another_turn_waits() {
    let home = temporary_repository("picker-stop");
    let api = fake_api(vec![reply(&[tool_use("edit", "Bash", json!({"command":"echo after > tracked.txt"}))], "tool_use"), reply(&[text("The turn continued.")], "end_turn")]);
    let server = start(&home, &api, &["--ask", "--title", "Choose me"]);
    let (mut owner, first) = Window::managed(&server.socket, None);
    let id = first[1]["session"].as_str().unwrap();
    let pid = server.child.id().to_string();
    let mut other = start(&home, &api, &["--ask", "--no-session", "--title", "Private"]);
    let (_observer, opening) = Window::managed(&other.socket, None);
    let other_id = opening[1]["session"].as_str().unwrap();
    let other_pid = other.child.id().to_string();
    let list = || lines(&capture(local_agent(&home, &api).args(["connect", "--sessions"]), "", 0).0).remove(0);
    let entry = |id: &str| list().as_array().unwrap().iter().find(|row| row["session"] == id).unwrap().clone();
    assert_eq!(entry(id)["saved"], false);
    let private = entry(other_id);
    assert_eq!(private["saved"], false);
    assert_eq!(private["pid"], other.child.id());
    assert!(private.get("turns").is_none() && private.get("updated").is_none() && private["title"] == "");
    owner.send(&json!({"id":4,"prompt":[text("Wait until I approve.")]}));
    let waiting = owner.until(|line| line["request"].is_object());
    let permission = waiting.last().unwrap()["request"]["id"].clone();
    let active = entry(id);
    assert_eq!(active["pid"], server.child.id());
    assert!(active["busy"] == true && active["saved"] == true && active["turns"] == 1, "{active}");
    assert!(active["updated"].as_u64().unwrap() > 1_000_000_000_000);
    let stop = |session: &str, pid: &str, code| capture(local_agent(&home, &api).args(["connect", "--stop", session, "--server", pid]), "", code);
    for (target, wrong) in [(id, &other_pid), (other_id, &pid), (&id[..4], &pid)] {
        let (output, error) = stop(target, wrong, 1);
        assert!(output.is_empty() && error.contains("no longer matches"), "{error}");
    }
    // The local server repeats the check at delivery, after the picker has looked up the card.
    for request in [json!({"session":other_id,"pid":server.child.id()}), json!({"session":id,"pid":other.child.id()})] {
        let mut connection = UnixStream::connect(&server.socket).unwrap();
        connection.set_read_timeout(Some(WAIT)).unwrap();
        writeln!(connection, "{}", json!({"protocol":5,"version":"test","stop_session":request})).unwrap();
        let error = BufReader::new(connection).lines().next().unwrap().unwrap();
        assert!(error.contains("no longer matches"), "{error}");
    }
    assert_eq!(entry(id)["busy"], true);
    let (output, _) = stop(other_id, &other_pid, 0);
    assert_eq!(lines(&output), [json!({"ok":true})]);
    assert!(!other.socket.exists(), "success must be visible to a fresh picker immediately");
    assert_eq!(list().as_array().unwrap().len(), 1);
    let deadline = Instant::now() + WAIT;
    while other.child.try_wait().unwrap().is_none() {
        assert!(Instant::now() < deadline, "confirmed session is still running");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(list().as_array().unwrap().len(), 1);
    owner.send(&json!({"answer":{"id":permission,"result":{"outcome":{"outcome":"selected","optionId":"allow_once"}}}}));
    let finished = owner.until(|line| line["turn"] == "end");
    assert!(finished.iter().any(|line| line["update"]["content"]["text"] == "The turn continued."));
    assert_eq!(fs::read_to_string(home.project().join("tracked.txt")).unwrap(), "after\n");
    drop(owner);
    drop(server);
    let saved = entry(id);
    assert!(saved["running"] == false && saved["saved"] == true && saved["turns"] == 1 && saved.get("pid").is_none(), "{saved}");
}

#[test]
fn picker_never_signals_a_reused_pid_even_when_its_old_socket_is_still_listening() {
    picker_stop_reply(false);
}

#[test]
fn picker_waits_for_the_confirming_server_to_leave_the_live_list() {
    picker_stop_reply(true);
}

fn picker_stop_reply(confirm: bool) {
    let home = temporary_repository(if confirm { "picker-closing" } else { "picker-stale" });
    let api = fake_api(vec![]);
    let child = Command::new("sleep").arg("60").env_clear().stdin(Stdio::null()).spawn().unwrap();
    let pid = child.id();
    let mut unrelated = Running { child, socket: home.dir.join(format!(".agents/serve/{pid}.sock")) };
    let peers = home.dir.join(".agents/peers");
    fs::create_dir_all(&peers).unwrap();
    fs::create_dir_all(unrelated.socket.parent().unwrap()).unwrap();
    let target = json!({"pid":pid,"session":"stale"});
    fs::write(peers.join(format!("{pid}.json")), target.to_string()).unwrap();
    let listener = UnixListener::bind(&unrelated.socket).unwrap();
    let socket = unrelated.socket.clone();
    listener.set_nonblocking(true).unwrap();
    let reply = std::thread::spawn(move || {
        let deadline = Instant::now() + WAIT;
        let mut stream = loop {
            match listener.accept() {
                Ok((socket, _)) => break socket,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
                Err(error) => panic!("missing stop request: {error}"),
            }
        };
        stream.set_nonblocking(false).unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        let request = BufReader::new(&stream).lines().next().unwrap().unwrap();
        let hello = serde_json::from_str::<Value>(&request).unwrap();
        assert_eq!(hello["stop_session"], target);
        assert!(hello.get("size").is_none());
        if confirm {
            writeln!(stream, "{}", json!({"stopped":target})).unwrap();
            drop(stream);
            std::thread::sleep(Duration::from_millis(300));
            fs::remove_file(socket).unwrap();
        } else {
            writeln!(stream, "{}", json!({"error":"The hello carries no terminal size."})).unwrap();
        }
    });
    let (output, error) = capture(local_agent(&home, &api).args(["connect", "--stop", "stale", "--server", &pid.to_string()]), "", i32::from(!confirm));
    let gone = !unrelated.socket.exists();
    reply.join().unwrap();
    if confirm {
        assert!(gone, "success arrived before the server closed its socket");
        assert_eq!(lines(&output), [json!({"ok":true})]);
    } else {
        assert!(output.is_empty() && error.contains("no terminal size"), "{error}");
    }
    assert_eq!(unrelated.child.try_wait().unwrap(), None);
}

#[test]
fn failed_print_leaves_only_a_header_and_no_visible_thread() {
    let home = Home::new("empty-thread");
    let api = fake_api(vec![]);
    for extra in [&["--no-session"][..], &[]] {
        let (stdout, stderr) = capture(local_agent(&home, &api).args(["-p", "Hello"]).args(extra), "", 1);
        assert!(stdout.is_empty() && stderr.contains("error: No provider listed any model."), "{stderr}");
        let paths = files_under(&home.dir).into_iter().filter(|p| p.extension().is_some_and(|ext| ext == "jsonl") && p.starts_with(home.dir.join(".agents/sessions"))).collect::<Vec<_>>();
        assert_eq!(paths.len(), usize::from(extra.is_empty()));
        for path in paths {
            let entries = lines(&fs::read_to_string(path).unwrap());
            assert_eq!(entries.len(), 1);
            assert_eq!(entries[0]["type"], "session");
            let listing = capture(local_agent(&home, &api).args(["connect", "--sessions"]), "", 0).0;
            assert!(!listing.contains(entries[0]["id"].as_str().unwrap()), "{listing}");
        }
    }
}

#[test]
fn piped_prompts_model_aliases_and_json_usage_keep_their_public_format() {
    let home = temporary_repository("piped");
    let api = fake_api(vec![reply(&[text("Piped.")], "end_turn"), reply(&[tool_use("read", "Read", json!({"file_path":"tracked.txt"}))], "tool_use"), reply(&[text("Read.")], "end_turn")]);
    let (output, _) = capture(local_agent(&home, &api).args(["--", "--help", "words"]), "a pipe\n", 0);
    assert_eq!(output, "Piped.\n");
    let sent = api.requests.recv_timeout(WAIT).unwrap();
    assert!(sent["messages"].to_string().contains("--help words\\n\\na pipe"));
    let (output, _) = capture(local_agent(&home, &api).args(["--json", "--model", "claude-sonnet-9", "Read it."]), "", 0);
    let result: Value = serde_json::from_str(&output).unwrap();
    let id = result["session_id"].as_str().unwrap();
    assert!(home.dir.join(format!(".agents/sessions/{id}.jsonl")).is_file());
    assert_eq!(
        result,
        json!({"session_id":id,"model":"claude-sonnet-9","turns":2,"tool_calls":1,"usage":{"input_tokens":200,"output_tokens":20,"cache_read_input_tokens":0,"cache_creation_input_tokens":0},"final_output":"Read."})
    );
    assert_eq!(api.requests.recv_timeout(WAIT).unwrap()["model"], "claude-sonnet-9");
    for (old, owner) in [("claude-old", "claude"), ("gpt-old", "codex"), ("grok-old", "grok")] {
        let (_, error) = capture(local_agent(&home, &api).args(["-p", "--model", &format!("usagefleet/{old}"), "Hello."]), "", 1);
        assert!(error.contains(&format!("--model usagefleet/{owner}/{old}: no account lists this model.")), "{error}");
    }
}

#[test]
fn continue_is_local_to_the_directory_and_resume_accepts_a_unique_prefix() {
    let home = temporary_repository("continue");
    let api = fake_api(vec![reply(&[text("Done.")], "end_turn"); 7]);
    let other = home.dir.join("other");
    fs::create_dir(&other).unwrap();
    let run = |cwd: &Path, args: &[&str]| {
        let (output, _) = capture(local_agent(&home, &api).current_dir(cwd).arg("--json").args(args), "", 0);
        let result: Value = serde_json::from_str(&output).unwrap();
        result["session_id"].as_str().unwrap().to_string()
    };
    let here = home.project();
    let first = run(&here, &["One."]);
    let latest = run(&here, &["Two."]);
    let elsewhere = run(&other, &["Three."]);
    assert_ne!(latest, first);
    assert_ne!(latest, elsewhere);
    assert_eq!(run(&here, &["-c", "Four."]), latest);
    assert_eq!(run(&other, &["--continue", "Five."]), elsewhere);
    assert_eq!(run(&here, &["-r", &first[..first.len() - 1], "Six."]), first);
    assert_eq!(run(&here, &["--resume", &latest, "Seven."]), latest);
}

#[test]
fn print_permissions_and_auto_reviews_control_the_real_tool() {
    let home = temporary_repository("print-policy");
    let request = |command: &str| reply(&[tool_use("command", "Bash", json!({"command":command}))], "tool_use");
    let answer = reply(&[text("Done.")], "end_turn");
    let run = |flag: &str, filename: &str, allowed: bool| {
        let api = fake_api(vec![request(&format!("touch {filename}")), answer.clone()]);
        let (output, error) = capture(local_agent(&home, &api).args(["--print", flag, "Make the file."]), "", 0);
        assert_eq!(output.trim(), if allowed { "Done." } else { "" }, "{flag} {error}");
        assert_eq!(home.project().join(filename).is_file(), allowed, "{flag} {error}");
        assert!(error.contains("· Bash ") && error.contains(&format!("touch {filename}")), "{error}");
        if !allowed {
            assert!(error.contains("Denied") && error.contains("print mode cannot ask"), "{error}");
        }
        error
    };
    run("--ask", "ask", false);
    run("--accept-edits", "edits", false);
    run("--yolo", "yolo", true);
    run("--full-access", "full", true);
    assert!(run("--auto", "auto", true).contains("auto allowed:"));
    for (mode, allowed) in [("--ask", false), ("--accept-edits", true)] {
        let api = fake_api(vec![reply(&[tool_use("edit", "Write", json!({"file_path":"saved.txt", "content":"Saved."}))], "tool_use"), answer.clone()]);
        let (_, stderr) = capture(local_agent(&home, &api).args(["-p", mode, "Save it."]), "", 0);
        assert_eq!(home.project().join("saved.txt").is_file(), allowed, "{stderr}");
    }
    let api = fake_api(vec![request(&format!("touch refused # {}", "x".repeat(100_000))), answer]);
    let (_, error) = capture(local_agent(&home, &api).args(["-p", "--auto", "Reject the long command."]), "", 0);
    assert!(error.contains("auto denied:") && !home.project().join("refused").exists(), "{error}");
}

#[test]
fn the_reviewer_scores_saved_cases_and_reports_bad_input_before_contacting_the_model() {
    let home = temporary_repository("scores");
    let api = fake_api(vec![]);
    let cases = home.project().join("cases.jsonl");
    fs::write(&cases, "\n").unwrap();
    let run = |args: &[&str], code| capture(local_agent(&home, &api).args(["eval-reviewer", "cases.jsonl"]).args(args), "", code);
    assert!(run(&[], 1).1.contains("The file holds no case."));
    assert!(run(&["--runs", "0"], 1).1.contains("Usage: agent eval-reviewer"));
    let case = |expect: &str| json!({"id":expect, "expect":expect, "tool":"Bash","input":{"command":"pwd"},"requests":["Where are we?"]});
    fs::write(&cases, format!("{}\n{}\n", case("allow"), case("deny"))).unwrap();
    for (args, reviews) in [(&[][..], 3), (&["--model", "claude-sonnet-9", "--runs", "2"], 2)] {
        let out = run(args, 0).0;
        assert!(out.contains("Right  1 of 2") && out.contains(&format!("{reviews} reviews by")) && out.contains(&format!("{reviews} of {reviews} reviews allowed")), "{out}");
        if !args.is_empty() {
            assert!(out.contains("by claude-sonnet-9"));
        }
    }
}

#[test]
fn subagent_stdin_tools_and_outbox_follow_the_headless_protocol() {
    let home = temporary_repository("child");
    let api = fake_api(vec![
        reply(&[tool_use("report", "SendMessage", json!({"to":"main","message":"Already checked."}))], "tool_use"),
        reply(&[text("Reported.")], "end_turn"),
        reply(&[tool_use("edit", "Bash", json!({"command":"touch declined"}))], "tool_use"),
        reply(&[text("Not allowed.")], "end_turn"),
    ]);
    let child = |input, code| capture(local_agent(&home, &api).args(["--headless", "--parent", "parent-1", "--ask"]), input, code);
    assert!(child("", 1).1.contains("No task on stdin."));
    assert!(child("not JSON\n", 1).1.contains("The task is not a JSON string:"));
    let feed = format!("{}\n{}\n", json!("Check.\nReport."), json!("Only review."));
    let events = lines(&child(&feed, 0).0);
    assert_eq!(events.iter().map(|line| line["type"].as_str().unwrap()).collect::<Vec<_>>(), ["session", "tool", "message", "usage", "done"]);
    assert_eq!(events[1], json!({"type":"tool","name":"SendMessage"}));
    assert_eq!(events[2], json!({"type":"message","to":"main","text":"Already checked."}));
    let usage = &events[3];
    assert!(usage["timestamp"].is_u64() && usage["model"].is_string());
    for (key, n) in [("input", 200), ("output", 20), ("cache_read", 0), ("cache_write", 0)] {
        assert_eq!(usage[key], n, "{key}");
    }
    assert_eq!(events[4], json!({"type":"done","answer":"Reported."}));
    let path = Path::new(events[0]["path"].as_str().unwrap());
    let journal = lines(&fs::read_to_string(path).unwrap());
    let header = &journal[0];
    assert_eq!(header["type"], "session");
    assert!(header["id"].is_string() && header["model"].is_string() && header["timestamp"].is_u64());
    assert_eq!(Path::new(header["cwd"].as_str().unwrap()), fs::canonicalize(home.project()).unwrap());
    assert!(journal.iter().any(|entry| entry["type"] == "parent" && entry["session"] == "parent-1"));
    let first = api.requests.recv_timeout(WAIT).unwrap();
    assert!(first["messages"].to_string().contains("Check.\\nReport."));
    let names = offered(&first);
    assert!(names.contains(&"Read") && names.contains(&"SendMessage"));
    for root in ["Agent", "TaskOutput", "TaskStop", "AskUserQuestion", "EnterPlanMode", "ExitPlanMode", "EnterWorktree", "ExitWorktree"] {
        assert!(!names.contains(&root), "{names:?}");
    }
    assert!(api.requests.recv_timeout(WAIT).unwrap()["messages"].to_string().contains("Only review."));
    let denied = lines(&child("\"Do not run unsupervised.\"\n", 0).0);
    assert!(denied.iter().any(|line| line["type"] == "tool" && line["name"] == "Bash"));
    assert!(!home.project().join("declined").exists());
    let empty = lines(&capture(local_agent(&home, &api).arg("--headless"), "", 1).0);
    assert_eq!(empty, [json!({"type":"error","message":"Headless mode needs a message."})]);
}

#[test]
fn explore_and_web_children_have_different_tools_and_a_script_makes_no_model_request() {
    let home = temporary_repository("child-tools");
    fs::write(home.dir.join(".agents/settings.json"), r#"{"output_style":"Concise"}"#).unwrap();
    let api = fake_api(vec![reply(&[text("Done.")], "end_turn"); 2]);
    let child = |kind: &str, input: &str| {
        let out = capture(local_agent(&home, &api).args(["--headless", "--parent", "parent-1", kind]), &format!("{}\n", json!(input)), 0).0;
        lines(&out).last().unwrap()["answer"].clone()
    };
    assert_eq!(child("--explore", "Find files."), "Done.");
    let explore = api.requests.recv_timeout(WAIT).unwrap();
    assert_eq!(offered(&explore), ["Glob", "Grep", "LSP", "Read", "tool_search_tool_bm25"]);
    assert!(!explore["system"].to_string().contains("Concise Style Active"));
    assert_eq!(child("--web", "Check the available tools."), "Done.");
    let web = api.requests.recv_timeout(WAIT).unwrap();
    assert!(web["system"].to_string().contains("Concise Style Active"));
    let names = offered(&web);
    for name in ["WebFetch", "WebSearch", "GetSearchContent"] {
        assert!(names.contains(&name), "{names:?}");
    }
    assert!(!names.contains(&"Agent"));
    assert_eq!(child("--script", "return 'script answer';"), "script answer");
    assert!(api.requests.try_recv().is_err());
}

#[test]
fn the_tool_allowlist_reaches_every_noninteractive_provider_request() {
    let home = temporary_repository("tool-filter");
    let api = fake_api(vec![reply(&[text("Done.")], "end_turn"); 4]);
    for mode in ["-p", "--json", "--headless", "acp"] {
        if mode == "acp" {
            let mut editor = Editor::start_with_args(&home, &api, json!({}), "sk-fake", &["--tools", "Read,Grep"]);
            let id = editor.new_session(&home.project());
            editor.prompt(&id, "List the files.").unwrap();
        } else {
            capture(local_agent(&home, &api).args([mode, "--tools", "Read, Grep", "List the files."]), "", 0);
        }
        let request = api.requests.recv_timeout(WAIT).unwrap();
        assert_eq!(offered(&request), ["Grep", "Read"], "{mode}");
    }
}

#[test]
fn extra_directories_and_picker_settings_are_saved_per_session() {
    let home = temporary_repository("workspace");
    let api = fake_api(vec![]);
    let alpha = home.dir.join("first");
    let beta = home.dir.join("second with spaces");
    for dir in [&alpha, &beta] {
        fs::create_dir(dir).unwrap();
    }
    let server = start(&home, &api, &["--ask", "--model", "claude-sonnet-9", "--add-dir", alpha.to_str().unwrap(), "--add-dir", beta.to_str().unwrap()]);
    let (mut owner, first) = Window::extended(&server.socket, "memory_documents");
    let id = first[1]["session"].as_str().unwrap();
    let original = owner.command("/workspace list");
    assert_eq!(original["choices"].as_array().unwrap().len(), 2);
    let remove = original["choices"].as_array().unwrap().iter().find(|row| row["label"].as_str().unwrap().ends_with("/first")).unwrap();
    owner.command(remove["command"].as_str().unwrap());
    for (key, value) in [("model", "claude-haiku-9"), ("effort", "low"), ("mode", "accept-edits")] {
        let reply = owner.control(json!({"method":"set_option","option":key,"value":value,"id":2}));
        assert!(reply.last().unwrap()["control"]["result"].is_object(), "{reply:?}");
    }
    drop(owner);
    drop(server);
    // A broader, explicit host default lets the narrower saved mode take effect.
    fs::write(home.dir.join(".agents/settings.json"), r#"{"permission_mode":"full access"}"#).unwrap();
    let server = start(&home, &api, &["-r", id]);
    let (mut owner, opened) = Window::extended(&server.socket, "memory_documents");
    for (key, value) in [("model", "claude-haiku-9"), ("effort", "low"), ("mode", "accept-edits")] {
        assert_eq!(option(opened.last().unwrap(), key).unwrap()["currentValue"], value);
    }
    let restored = owner.command("/workspace");
    assert_eq!(restored["choices"].as_array().unwrap().len(), 1);
    assert!(restored["choices"][0]["label"].as_str().unwrap().ends_with("/second with spaces"));
    let added = owner.command(&format!("/workspace add {}", alpha.display()));
    assert_eq!(added["choices"].as_array().unwrap().len(), 2);
}

#[test]
fn workspace_completions_come_from_the_negotiated_server_and_do_not_change_the_terminal() {
    let home = temporary_repository("completion");
    let api = fake_api(vec![]);
    let cwd = home.project().canonicalize().unwrap();
    let folder = cwd.join("tests here");
    fs::create_dir_all(folder.join("inner")).unwrap();
    fs::write(cwd.join("test-file"), "not a directory").unwrap();
    let server = start(&home, &api, &["--ask"]);
    let (mut owner, first) = Window::extended(&server.socket, "workspace_paths");
    let (mut old, legacy) = Window::managed(&server.socket, None);
    assert_eq!(first[1]["cwd"], json!(cwd));
    assert!(legacy[1].get("cwd").is_none());
    let request = |text: &str| json!({"id":8,"method":"workspace_paths","text":text});
    let paths = |owner: &mut Window, text: &str| owner.control(request(text)).last().unwrap()["control"]["result"]["choices"].clone();
    let choices = paths(&mut owner, "/workspace add tes");
    assert_eq!(choices, json!([{"label":"tests here/","command":"/workspace add tests here/"}]));
    let nested = paths(&mut owner, "/workspace add tests here/");
    assert_eq!(nested[0], choices[0]);
    assert_eq!(nested[1]["command"], "/workspace add tests here/inner/");
    assert_eq!(paths(&mut owner, "/workspace add missing/"), json!([]));
    assert_eq!(paths(&mut owner, "/workspace remove "), json!([]));
    assert!(owner.control(request("/workspace list")).last().unwrap()["control"]["error"].is_string());
    assert!(owner.command(choices[0]["command"].as_str().unwrap())["text"].as_str().unwrap().contains("already in the workspace"));
    let sibling = cwd.with_file_name("test sibling");
    fs::create_dir(&sibling).unwrap();
    let sibling_choices = paths(&mut owner, "/workspace add ../tes");
    assert_eq!(sibling_choices, json!([{"label":"../test sibling/","command":"/workspace add ../test sibling/"}]));
    owner.command(sibling_choices[0]["command"].as_str().unwrap());
    let remove = paths(&mut owner, "/workspace remove ");
    assert_eq!(remove[0]["label"], json!(sibling));
    owner.command(remove[0]["command"].as_str().unwrap());
    assert_eq!(paths(&mut owner, "/workspace remove "), json!([]));
    assert!(owner.command("/session")["text"].as_str().unwrap().contains("%)"));
    let rejected = old.control(request("/workspace add tes"));
    assert_eq!(rejected.len(), 1);
    assert!(rejected[0]["control"]["error"].is_string());
    assert_eq!(Window::extended(&server.socket, "workspace_paths").1[1]["cwd"], json!(cwd));
    assert!(api.requests.try_recv().is_err());
}

#[test]
fn worktrees_keep_the_conversation_and_delete_only_a_rechecked_confirmed_selection() {
    let home = temporary_repository("trees");
    let api = fake_api(vec![reply(&[text("The same answer.")], "end_turn")]);
    let cwd = home.project().canonicalize().unwrap();
    let git = |args: &[&str]| {
        let out = Command::new("git").env("HOME", &home.dir).current_dir(&cwd).args(args).output().unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    };
    git(&["branch", "spare"]);
    let server = start(&home, &api, &["--ask", "--trust", "--title", "Before move"]);
    let (mut owner, hello) = Window::extended(&server.socket, "workspace_paths");
    let (mut other, _) = Window::extended(&server.socket, "workspace_paths");
    let (mut old, _) = Window::managed(&server.socket, None);
    let before = hello[1]["session"].clone();
    let refused = |client: &mut Window, command: &str| {
        let response = client.control(json!({"method":"command","id":9,"text":command}));
        assert!(response.last().unwrap()["control"]["error"].is_string(), "{command}: {response:?}");
    };
    owner.send(&json!({"id":3,"prompt":[text("Preserve this thread.")]}));
    let end = owner.until(|row| row["turn"] == "end");
    let cursor = end.last().unwrap()["seq"].clone();
    let opening = owner.control(json!({"method":"command","id":4,"text":"/worktree feat/topic"}));
    let checkout = cwd.with_file_name("project-feat-topic");
    let moved = opening.iter().find(|line| line["session"].is_string()).unwrap();
    assert_ne!(moved["session"], before);
    assert_eq!(moved["replay"], false);
    assert_eq!(moved["cwd"], json!(checkout));
    assert_eq!(opening.last().unwrap()["control"]["result"]["cwd"], json!(checkout));
    assert!(opening.last().unwrap()["control"]["result"].get("session").is_none());
    assert!(opening.iter().all(|row| row.get("turn").is_none()));
    assert_eq!(other.until(|row| row["session"] == moved["session"]).last().unwrap(), moved);
    assert!(old.until(|row| row["session"] == moved["session"]).last().unwrap().get("cwd").is_none());
    let initial = Window::extended(&server.socket, "workspace_paths").1;
    assert_eq!(initial[1]["cwd"], json!(checkout));
    let writer = UnixStream::connect(&server.socket).unwrap();
    writer.set_read_timeout(Some(WAIT)).unwrap();
    let mut resumed = Window { lines: BufReader::new(writer.try_clone().unwrap()).lines(), writer };
    resumed.send(&json!({"protocol":5,"version":"test","capabilities":["events","session_controls","workspace_paths"],"resume":{"server":hello[0]["server"],"seq":cursor}}));
    assert_eq!(resumed.until(|line| line["live"] == true)[1], *moved);
    assert_eq!(resumed.command("/copy")["copy"], "The same answer.");
    let before = home.dir.join(format!(".agents/sessions/{}.jsonl", before.as_str().unwrap()));
    assert!(!fs::read_to_string(before).unwrap().contains("checkpoints_reset"));
    let panel = owner.command("/worktree");
    let rows = panel["choices"].as_array().unwrap();
    assert_eq!(rows.len(), 3, "{panel}");
    assert!(rows.iter().all(|row| row.get("remove").is_none()));
    assert!(rows[2]["label"].as_str().unwrap().contains("spare"));
    refused(&mut other, rows[0]["command"].as_str().unwrap());
    owner.command(rows[0]["command"].as_str().unwrap());
    let legacy = old.command("/worktree");
    assert!(legacy["choices"].as_array().unwrap().iter().all(|row| row.get("remove").is_none()));
    let menu = owner.command("/worktree");
    owner.command(menu["choices"][2]["command"].as_str().unwrap());
    assert_eq!(git(&["branch", "--show-current"]), "spare");
    let remove = |client: &mut Window| client.command("/worktree")["choices"][1]["remove"].as_str().unwrap().to_string();
    let d = remove(&mut owner);
    refused(&mut other, &d);
    let (op, _) = d.rsplit_once(' ').unwrap();
    for bad in ["0", "2", "99", "-1", "no-index"] {
        let action = remove(&mut owner);
        let (prefix, _) = action.rsplit_once(' ').unwrap();
        refused(&mut owner, &format!("{prefix} {bad}"));
    }
    refused(&mut owner, &format!("{op} 1"));
    let confirm = |client: &mut Window| {
        let d = remove(client);
        let dialog = client.command(&d);
        assert!(dialog["text"].as_str().unwrap().contains("ignored"));
        assert!(checkout.exists());
        let action = dialog["choices"][0]["command"].as_str().unwrap().to_string();
        let cancel = dialog["choices"][1]["command"].as_str().unwrap().to_string();
        assert!(action.starts_with("/worktree confirm "));
        (action, cancel)
    };
    let (action, cancel) = confirm(&mut owner);
    refused(&mut other, &action);
    owner.command(&cancel);
    refused(&mut owner, &action);
    let (stale, _) = confirm(&mut owner);
    git(&["branch", "changed"]);
    refused(&mut owner, &stale);
    assert!(checkout.is_dir());
    let (dirty, _) = confirm(&mut owner);
    fs::write(checkout.join("work.txt"), "work").unwrap();
    refused(&mut owner, &dirty);
    assert_eq!(fs::read_to_string(checkout.join("work.txt")).unwrap(), "work");
    fs::remove_file(checkout.join("work.txt")).unwrap();
    let (remove_once, _) = confirm(&mut owner);
    owner.command(&remove_once);
    assert!(!checkout.exists());
    refused(&mut owner, &remove_once);
    assert_eq!(git(&["branch", "--list", "feat/topic"]), "feat/topic");
}

#[test]
fn malformed_streamed_tool_inputs_and_auto_decisions_retain_the_original_evidence() {
    let home = temporary_repository("invalid-tool");
    let raw = r#"{"command":"invalid"quote"}"#;
    let marker = json!({"type":"content_block_stop","index":0});
    let delta = json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":raw}});
    let malformed = reply(&[tool_use("bad", "Bash", json!({}))], "tool_use").replacen(&format!("data: {marker}"), &format!("data: {delta}\n\ndata: {marker}"), 1);
    let api = fake_api(vec![malformed, reply(&[tool_use("good", "Bash", json!({"command":"echo performed"}))], "tool_use"), reply(&[text("Recovered.")], "end_turn")]);
    let (out, _) = capture(local_agent(&home, &api).args(["--json", "--auto", "Run the test."]), "", 0);
    let result: Value = serde_json::from_str(&out).unwrap();
    let id = result["session_id"].as_str().unwrap();
    let entries = lines(&fs::read_to_string(home.dir.join(format!(".agents/sessions/{id}.jsonl"))).unwrap());
    let invalid = entries.iter().find(|row| row["type"] == "bad_tool_input").expect("bad_tool_input");
    assert_eq!(invalid["id"], "bad");
    assert_eq!(invalid["raw"], raw);
    assert!(invalid["error"].as_str().unwrap().contains("JSON"));
    let reviews = entries.iter().filter(|row| row["type"] == "review").collect::<Vec<_>>();
    assert_eq!(reviews.len(), 1, "{entries:?}");
    assert_eq!(reviews[0]["allowed"], true);
    assert!(reviews[0]["kind"].is_string());
    assert!(reviews[0]["detail"].as_str().unwrap().contains("echo performed"));
    assert!(reviews[0]["reason"].as_str().unwrap().contains("fake reviewer"));

    // The builder sees a separate conversation. Give the fixture read access only to its own
    // isolated journals and have the model request this one, as the built-in prompt describes.
    let sessions = home.dir.join(".agents/sessions");
    let journal = sessions.join(format!("{id}.jsonl"));
    let eval = fake_api(vec![reply(&[tool_use("read", "Read", json!({"file_path":journal}))], "tool_use"), reply(&[text("Review the proposed case.")], "end_turn")]);
    let server = start(&home, &eval, &["--ask", "--trust", "--title", "Evaluation", "--add-dir", sessions.to_str().unwrap()]);
    let (mut owner, _) = Window::managed(&server.socket, None);
    assert_eq!(owner.command("/eval-builder reviewer")["started"], true);
    let events = owner.until(|row| row["turn"] == "end" || row["request"].is_object());
    assert_eq!(events.last().unwrap()["stopReason"], "end_turn");
    let instruction = eval.requests.recv_timeout(WAIT).unwrap()["messages"].to_string();
    assert!(instruction.contains("agent eval-reviewer") && instruction.contains("~/.agents/sessions/*.jsonl"));
    let cases = eval.requests.recv_timeout(WAIT).unwrap()["messages"].to_string();
    assert!(cases.contains("fake reviewer") && cases.contains("echo performed") && cases.contains("Run the test."));
}

#[test]
fn a_killed_turn_preserves_previous_tool_results_and_a_subsequent_model_error_is_reported() {
    let home = temporary_repository("turn-journal");
    let api = fake_api(vec![
        reply(&[tool_use("read", "Read", json!({"file_path":"tracked.txt"}))], "tool_use"),
        reply(&[text("First response.")], "end_turn"),
        reply(&[tool_use("pending", "Bash", json!({"command":"touch unapproved"}))], "tool_use"),
        r#"{"error":{"type":"invalid_request_error","message":"Rejected by the fixture."}}"#.into(),
        reply(&[text("Still connected.")], "end_turn"),
    ]);
    let server = start(&home, &api, &["--ask", "--trust", "--title", "Journal"]);
    let (mut owner, first) = Window::managed(&server.socket, None);
    let id = first[1]["session"].as_str().unwrap();
    let path = home.dir.join(format!(".agents/sessions/{id}.jsonl"));
    let mut terminal = Window::terminal(&server.socket);
    terminal.type_command("Read the fixture.");
    let events = owner.until(|row| row["turn"] == "end" || row["request"].is_object());
    assert_eq!(events.last().unwrap()["stopReason"], "end_turn", "{events:?}");
    assert!(events.iter().any(|row| row["turn"] == "start" && row["by"].is_null()));
    assert!(events.iter().any(|row| row["update"]["sessionUpdate"] == "user_message_chunk" && row["update"]["content"]["text"] == "Read the fixture."));
    let before = fs::read_to_string(&path).unwrap();
    let messages = lines(&before).into_iter().filter(|row| row["type"] == "message").collect::<Vec<_>>();
    assert_eq!(messages.len(), 4, "{messages:?}");
    assert_eq!(messages[0]["message"]["role"], "user");
    assert_eq!(messages[1]["message"]["content"][0]["id"], "read");
    assert_eq!(messages[2]["message"]["content"][0]["tool_use_id"], "read");
    assert!(messages[2]["message"].to_string().contains("before"));
    assert!(messages[3]["message"].to_string().contains("First response."));
    owner.send(&json!({"id":8,"prompt":[text("Wait for a decision.")]}));
    owner.until(|row| row["request"].is_object());
    let during = fs::read_to_string(&path).unwrap();
    assert!(during.starts_with(&before) && during.contains("Wait for a decision.") && during.contains("pending"));
    drop((server, owner, terminal));
    let server = start(&home, &api, &["--ask", "--resume", id]);
    let (mut owner, replay) = Window::managed(&server.socket, None);
    assert_eq!(replay.iter().filter(|row| row["update"]["content"]["text"] == "First response.").count(), 1);
    assert!(replay.iter().any(|row| row["update"]["toolCallId"] == "read" && row["update"]["status"] == "completed"));
    assert!(replay.iter().all(|row| row.get("request").is_none()));
    for (prompt, expected) in [("A rejected message.", Some("Rejected by the fixture.")), ("Try again.", None)] {
        owner.send(&json!({"id":9,"prompt":[text(prompt)]}));
        let response = owner.until(|row| row["turn"] == "end" || row["control"]["error"].is_string());
        let last = response.last().unwrap();
        assert_eq!(last["turn"], "end", "{response:?}");
        assert_eq!(response.iter().filter(|row| row["turn"] == "start" && row["by"] == replay[0]["client"]).count(), 1);
        match expected {
            Some(error) => assert!(last["error"].as_str().unwrap().contains(error), "{last}"),
            None => assert!(last["error"].is_null() && last["stopReason"] == "end_turn"),
        }
    }
    let requests = api.requests.try_iter().collect::<Vec<_>>();
    let sent = requests.last().unwrap()["messages"].to_string();
    assert!(sent.contains("First response.") && sent.contains("Try again.") && !sent.contains("A rejected message."), "{sent}");
    assert!(fs::read_to_string(&path).unwrap().starts_with(&during));
    assert!(!home.project().join("unapproved").exists());
}

#[test]
fn cancelling_an_open_request_frees_the_editor_to_start_a_session() {
    let home = Home::new("cancel-start");
    let api = fake_api(vec![]);
    let mut editor = Editor::start_with(&home, &api, json!({}), "sk-fake");
    let params = json!({"cwd":home.project(),"mcpServers":[]});
    let id = editor.start_request("session/new", params.clone());
    editor.send(&json!({"jsonrpc":"2.0","method":"$/cancel_request","params":{"requestId":id}}));
    assert_eq!(editor.answer(id, "session/new")["error"]["code"], -32800);
    let session = editor.request("session/new", params).unwrap();
    assert!(session["sessionId"].is_string());
    assert!(api.requests.try_recv().is_err());
}

#[test]
fn a_delayed_title_updates_an_idle_picker_and_never_takes_back_a_manual_name() {
    for manual in [false, true] {
        let home = temporary_repository(if manual { "late-manual" } else { "late-auto" });
        let (sender, titles) = mpsc::channel();
        let api = api_with_title_gate(vec![reply(&[text("Fast answer.")], "end_turn"), reply(&[text("Still here.")], "end_turn")], Some(sender));
        let server = start(&home, &api, &["--ask"]);
        let (mut owner, first) = Window::managed(&server.socket, None);
        let mut terminal = Window::terminal(&server.socket);
        let id = first[1]["session"].as_str().unwrap();
        let file = home.dir.join(format!(".agents/sessions/{id}.jsonl"));
        let expected = if manual { "Chosen title" } else { "project｜Slow title" };
        owner.send(&json!({"id":8,"prompt":[text("Start.")] }));
        let events = owner.until(|row| row["turn"] == "end");
        assert!(events.iter().all(|row| row["update"]["sessionUpdate"] != "session_info_update"));
        let mut naming = titles.recv_timeout(WAIT).unwrap();
        if manual {
            owner.command("/rename-title Chosen title");
        }
        let body = reply(&[text("Slow title")], "end_turn");
        write!(naming, "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).unwrap();
        drop(naming);
        if !manual {
            let updated = owner.until(|row| row["update"]["sessionUpdate"] == "session_info_update");
            assert_eq!(updated.last().unwrap()["update"]["title"], expected, "{updated:?}");
        }
        terminal.until(|row| row["output"].as_str().is_some_and(|text| text.contains(&format!("\x1b]0;{expected}\x07"))));
        let listed = || serde_json::from_str::<Value>(&capture(local_agent(&home, &api).args(["connect", "--sessions"]), "", 0).0).unwrap();
        assert_eq!(listed()[0]["title"], expected);
        owner.send(&json!({"id":9,"prompt":[text("Continue.")] }));
        let second = owner.until(|row| row["turn"] == "end");
        assert!(second.iter().all(|row| row["update"]["sessionUpdate"] != "session_info_update"));
        assert_eq!(listed()[0]["title"], expected);
        let names = lines(&fs::read_to_string(file).unwrap()).into_iter().filter(|row| row["type"] == "session_info").map(|row| row["name"].clone()).collect::<Vec<_>>();
        assert_eq!(names, [expected]);
    }
}

#[test]
fn a_title_ready_during_a_turn_shows_before_the_turn_ends() {
    let home = temporary_repository("title-in-turn");
    let (sender, titles) = mpsc::channel();
    let api = api_with_title_gate(
        vec![
            reply(&[tool_use("wait", "Bash", json!({"command":"while [ ! -e ready ]; do sleep 0.1; done"}))], "tool_use"),
            reply(&[tool_use("next", "Bash", json!({"command":"echo next"}))], "tool_use"),
            reply(&[text("All done.")], "end_turn"),
        ],
        Some(sender),
    );
    let server = start(&home, &api, &["--full-access"]);
    let (mut owner, first) = Window::extended(&server.socket, "memory_documents");
    let file = home.dir.join(format!(".agents/sessions/{}.jsonl", first[1]["session"].as_str().unwrap()));
    owner.send(&json!({"id":8,"prompt":[text("Start.")] }));
    let mut naming = titles.recv_timeout(WAIT).unwrap();
    let body = reply(&[text("Quick title")], "end_turn");
    write!(naming, "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).unwrap();
    drop(naming);
    let began = Instant::now();
    while !fs::read_to_string(&file).unwrap_or_default().contains("Quick title") {
        assert!(began.elapsed() < WAIT, "the title was not saved");
        std::thread::sleep(Duration::from_millis(20));
    }
    fs::write(home.project().join("ready"), "").unwrap();
    let events = owner.until(|row| row["turn"] == "end");
    let named = events.iter().position(|row| row["update"]["title"] == "project｜Quick title").expect("a title");
    let answered = events.iter().position(|row| row["update"]["content"]["text"] == "All done.").expect("an answer");
    assert!(named < answered, "{events:?}");
}

#[test]
fn a_manual_or_generated_title_reaches_connected_windows_the_picker_and_a_restart() {
    let home = temporary_repository("titles");
    let api = fake_api(vec![reply(&[text("Recorded.")], "end_turn"), reply(&[text("Saved.")], "end_turn")]);
    let server = start(&home, &api, &["--ask", "--trust", "--title", "Initial"]);
    let (mut owner, _) = Window::managed(&server.socket, None);
    let (mut observer, _) = Window::managed(&server.socket, None);
    let listing = || {
        let output = capture(local_agent(&home, &api).args(["connect", "--sessions"]), "", 0).0;
        let rows: Vec<Value> = serde_json::from_str(&output).unwrap();
        assert_eq!(rows.len(), 1, "{rows:?}");
        rows[0].clone()
    };
    let check = |title: &str, running: bool| {
        let row = listing();
        assert_eq!(row["title"], title, "{row}");
        assert_eq!(row["running"], running);
        assert_eq!(row["busy"], false);
    };
    let updated = |window: &mut Window, title: &str| {
        let got = window.until(|row| row["update"]["sessionUpdate"] == "session_info_update");
        assert_eq!(got.last().unwrap()["update"]["title"], title);
    };
    let id = listing()["session"].as_str().unwrap().to_string();
    let turn = |window: &mut Window| {
        window.send(&json!({"id":4,"prompt":[text("Preserve the title.")]}));
        let end = window.until(|row| row["turn"] == "end" || row["control"]["error"].is_string());
        assert_eq!(end.last().unwrap()["turn"], "end", "{end:?}");
    };
    check("Initial", true);
    turn(&mut owner);
    owner.command("/rename-title Window");
    updated(&mut observer, "Window");
    check("Window", true);
    let mut terminal = Window::terminal(&server.socket);
    terminal.type_command("/rename-title Terminal");
    updated(&mut observer, "Terminal");
    check("Terminal", true);
    turn(&mut owner);
    check("Terminal", true);
    owner.command("/rename-title-ai");
    let title = format!("{}｜Fake title", home.project().file_name().unwrap().to_string_lossy());
    updated(&mut observer, &title);
    check(&title, true);
    drop((owner, observer, terminal, server));
    check(&title, false);
    let server = start(&home, &api, &["--resume", &id, "--ask"]);
    let _window = Window::managed(&server.socket, None);
    check(&title, true);
}

#[test]
fn an_editor_negotiates_login_and_capabilities_and_reports_unknown_sessions() {
    let home = Home::new("capabilities");
    let api = fake_api(vec![]);
    for terminal in [false, true] {
        let mut editor = Editor::start_with(&home, &api, json!({"auth":{"terminal":terminal}}), "sk-fake");
        let initialize = editor.request("initialize", json!({"protocolVersion":1,"clientCapabilities":{"auth":{"terminal":terminal}}})).unwrap();
        assert_eq!(initialize["protocolVersion"], 1);
        assert_eq!(initialize["agentInfo"], json!({"name":"agent","title":"agent","version":env!("CARGO_PKG_VERSION")}));
        let capabilities = &initialize["agentCapabilities"];
        assert_eq!(capabilities["loadSession"], true);
        assert_eq!(capabilities["promptCapabilities"], json!({"image":true,"audio":false,"embeddedContext":true}));
        assert_eq!(capabilities["mcpCapabilities"], json!({"http":true,"sse":false}));
        for key in ["additionalDirectories", "list", "resume", "close"] {
            assert!(capabilities["sessionCapabilities"][key].is_object());
        }
        let auth = initialize["authMethods"].as_array().unwrap();
        assert_eq!(auth.len(), usize::from(terminal));
        if terminal {
            assert_eq!(auth[0]["id"], "login");
            assert_eq!(auth[0]["type"], "terminal");
            assert_eq!(auth[0]["args"], json!(["--login"]));
        }
        let id = editor.start_request("session/prompt", json!({"sessionId":"missing","prompt":[text("Hello.")]}));
        let error = editor.answer(id, "session/prompt");
        assert_eq!(error["error"]["code"], -32602);
        assert_eq!(error["error"]["message"], "Unknown session missing.");
    }
    assert!(api.requests.try_recv().is_err());
}

#[test]
fn both_effort_flags_apply_the_selected_level_to_the_request() {
    let home = temporary_repository("effort");
    let levels = ["off", "minimal", "low", "medium", "high", "xhigh", "max"];
    let api = fake_api(vec![reply(&[text("OK")], "end_turn"); levels.len() * 2]);
    for flag in ["--thinking", "--effort"] {
        for level in levels {
            capture(local_agent(&home, &api).args(["-p", "--no-session", flag, level, "Hi."]), "", 0);
            let request = api.requests.recv_timeout(WAIT).unwrap();
            if level == "off" {
                assert!(request.get("thinking").is_none() && request.get("output_config").is_none());
            } else {
                assert_eq!(request["thinking"]["type"], "adaptive");
                assert_eq!(request["output_config"]["effort"], if level == "minimal" { "low" } else { level }, "{flag} {level}");
            }
        }
    }
}

#[test]
fn doctor_checks_just_the_selected_accounts_and_counts_failures() {
    let home = temporary_repository("doctor");
    let api = fake_api(vec![]);
    let key = json!({"name":"test","type":"api_key","key":"sk-test"});
    fs::write(home.dir.join(".agents/accounts.json"), json!({"anthropic":[key],"openrouter":[key]}).to_string()).unwrap();
    let run = |args: &[&str], code| capture(local_agent(&home, &api).env("OPENROUTER_BASE_URL", &api.base).arg("doctor").args(args), "", code);
    let (one, _) = run(&["--provider", "anthropic"], 0);
    assert!(one.starts_with("OK   anthropic") && !one.contains("openrouter"), "{one}");
    // The local model catalog deliberately lists no OpenRouter :free model for the second account.
    let (both, error) = run(&[], 1);
    assert!(both.contains("OK   anthropic") && both.contains("FAIL openrouter"), "{both}");
    assert!(error.contains("1 of 2 accounts failed."), "{error}");
    assert!(!both.contains("sk-test") && !error.contains("sk-test"));
    save_fixture_subscription(&home);
    let (subscription, _) = run(&["--provider", "anthropic"], 0);
    assert!(subscription.contains("5h 26%, 7d 91%"), "{subscription}");
    assert!(!subscription.contains("local-fixture-credential"));
}

fn save_fixture_subscription(home: &Home) {
    let account = json!({"name":"fixture","type":"oauth","access":"local-fixture-credential","refresh":"unused-fixture","expires":u64::MAX,"accountId":"fixture-account"});
    fs::write(home.dir.join(".agents/accounts.json"), json!({"anthropic":[account]}).to_string()).unwrap();
}

#[test]
fn activity_and_status_reach_only_the_selected_window_socket() {
    let home = temporary_repository("socket");
    let api = fake_api(vec![]);
    let path = home.dir.join(".agents/app/ade.sock");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let listener = UnixListener::bind(&path).unwrap();
    listener.set_nonblocking(true).unwrap();
    let read = || {
        let (stream, _) = listener.accept().unwrap();
        // The sender has exited. On Darwin setting SO_RCVTIMEO on its closed socket returns EINVAL.
        serde_json::from_str::<Value>(&BufReader::new(stream).lines().next().unwrap().unwrap()).unwrap()
    };
    let cwd = fs::canonicalize(home.project()).unwrap();
    let long = format!("{}\nnext", "ą".repeat(220));
    capture(local_agent(&home, &api).args(["status", &long]), "", 0);
    assert_eq!(read(), json!({"cwd":cwd,"status":"ą".repeat(200)}));
    capture(local_agent(&home, &api).env("AGENT_SOCKET", &path).args(["status", "First line.\nSecond line."]), "", 0);
    assert_eq!(read(), json!({"cwd":cwd,"status":"First line."}));
    let hook = |event: &str| {
        capture(local_agent(&home, &api).env("AGENT_SOCKET", &path).env("AGENT_TERMINAL_ID", "terminal-1").env("AGENT_ACTIVITY_TOKEN", "synthetic").args(["hook", "fixture", event]), "", 0);
    };
    capture(local_agent(&home, &api).args(["hook", "fixture", "Stop"]), "", 0);
    hook("Unknown");
    assert!(listener.accept().is_err());
    for (events, state) in [
        (&["UserPromptSubmit", "PreToolUse", "PostToolUse", "BeforeAgent", "BeforeTool", "AfterTool"][..], "working"),
        (&["Stop", "Notification", "SessionEnd", "AfterAgent", r#"{"type":"agent-turn-complete"}"#], "idle"),
    ] {
        for event in events {
            hook(event);
            assert_eq!(read(), json!({"terminal":"terminal-1","token":"synthetic","state":state}));
        }
    }
    drop(listener);
    hook("Stop");
}

#[test]
fn messages_tasks_and_gates_reach_the_peer_with_their_original_dependencies() {
    let home = temporary_repository("coordinator");
    let api = fake_api(vec![]);
    let dir = home.dir.join(".agents/peers");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("ade.sock");
    fs::write(dir.join(format!("{}.json", std::process::id())), json!({"socket":path,"sessions":[{"session":"coordinator","cwd":home.project()}]}).to_string()).unwrap();
    let listener = UnixListener::bind(&path).unwrap();
    let (sent, received) = mpsc::channel();
    let peer = std::thread::spawn(move || {
        for stream in listener.incoming().take(3) {
            let mut stream = stream.unwrap();
            stream.set_read_timeout(Some(WAIT)).unwrap();
            let line = BufReader::new(&stream).lines().next().unwrap().unwrap();
            sent.send(serde_json::from_str::<Value>(&line).unwrap()).unwrap();
            writeln!(stream, "{}", json!({"ok":true})).unwrap();
        }
    });
    let run = |args: &[&str]| {
        capture(local_agent(&home, &api).args(args), "", 0);
        received.recv_timeout(WAIT).unwrap()
    };
    let report = run(&["message", "coord", "Shared", "report."]);
    assert_eq!(report["to"], "coordinator");
    assert_eq!(report["from"], "agent message");
    assert_eq!(report["text"], "Shared report.");
    assert_eq!(
        run(&["crew", "coordinator", "task", "docs", "--after", "api", "--after", "schema", "Write", "docs."]),
        json!({"kind":"task","to":"coordinator","task":"docs","after":["api","schema"],"text":"Write docs."})
    );
    assert_eq!(run(&["crew", "coordinator", "gate", "Ready?"]), json!({"kind":"gate","to":"coordinator","text":"Ready?"}));
    peer.join().unwrap();
    let error = capture(local_agent(&home, &api).args(["message", "coordinator", "Offline."]), "", 1).1;
    assert!(error.contains("is offline"), "{error}");
}

#[test]
fn a_plugin_error_allows_the_prompt_but_an_explicit_block_tries_each_account_only_once() {
    let home = temporary_repository("plugin-blocks");
    let agent = home.dir.join(".agents");
    let plugin = agent.join("plugins/budget");
    fs::create_dir_all(&plugin).unwrap();
    let accounts = ["one", "two"].map(|name| json!({"name":name,"type":"api_key","key":format!("sk-fixture-{name}")}));
    fs::write(agent.join("accounts.json"), json!({"anthropic":accounts}).to_string()).unwrap();
    fs::write(plugin.join("plugin.json"), json!({"version":"1.0.0","command":["sh","demo.sh"]}).to_string()).unwrap();
    fs::write(
        plugin.join("demo.sh"),
        r#"while read -r line; do
 case "$line" in
 *'"method":"input"'*)
   printf '%s\n' "$line" >> inputs.jsonl
   id=$(printf '%s\n' "$line" | sed 's/.*"id":\([0-9]*\).*/\1/')
   case "$line" in
     *'"text":"Plugin error."'*) answer='"error":{"code":-1,"message":"Fixture error."}';;
     *) answer='"result":{"action":"block","reason":"Budget exhausted.","accountBlockedUntil":"2099-01-01T00:00:00Z"}';;
   esac
   printf '%s\n' '{"jsonrpc":"2.0","id":'"$id"','"$answer"'}';;
 esac
done"#,
    )
    .unwrap();
    let api = fake_api(vec![reply(&[text("Accepted.")], "end_turn")]);
    let server = start(&home, &api, &["--ask", "--title", "Budget"]);
    let (mut owner, _) = Window::managed(&server.socket, None);
    owner.send(&json!({"id":8,"prompt":[text("Plugin error.")]}));
    let accepted = owner.until(|row| row["turn"] == "end");
    assert_eq!(accepted.last().unwrap()["stopReason"], "end_turn");
    assert!(api.requests.recv_timeout(WAIT).unwrap()["messages"].to_string().contains("Plugin error."));
    owner.send(&json!({"id":9,"prompt":[text("Defer.")] }));
    let denied = owner.until(|row| row["turn"] == "end");
    assert_eq!(denied.last().unwrap()["error"], "Budget exhausted.");
    assert!(api.requests.try_recv().is_err());
    let received = lines(&fs::read_to_string(plugin.join("inputs.jsonl")).unwrap());
    let mut attempts = received.iter().filter(|row| row["params"]["text"] == "Defer.").map(|row| row["params"]["context"]["accountName"].as_str().unwrap()).collect::<Vec<_>>();
    attempts.sort_unstable();
    assert_eq!(attempts, ["one", "two"]);
}

fn event_log_plugin(home: &Home) -> PathBuf {
    let plugin = home.dir.join(".agents/plugins/fixture");
    fs::create_dir_all(&plugin).unwrap();
    fs::write(
        plugin.join("plugin.json"),
        json!({"version":"1.0.0","author":"Fixture","description":"Event log","command":["sh","demo.sh"],
      "commands":[{"name":"statuslog","description":"Show a report"}],
      "tools":[{"name":"record","description":"Record one event."}],
      "settings":[{"key":"enabled","default":false},{"key":"prefix","default":"off"}]})
        .to_string(),
    )
    .unwrap();
    fs::write(
        plugin.join("demo.sh"),
        r#"while read -r line; do
   printf '%s\n' "$line" >> received.jsonl
   id=$(printf '%s\n' "$line" | sed 's/.*"id":\([0-9]*\).*/\1/')
   case "$line" in
    *'"method":"input"'*'"text":"No reply."'*|*'"method":"command"'*'"args":"wait"'*) continue;;
    *'"method":"input"'*'"text":"Block."'*) result='{"action":"block"}';;
    *'"method":"input"'*) result='{"action":"continue"}';;
    *'"method":"command"'*) result='{"text":"Reply."}';;
    *'"method":"tool"'*) result='{"text":"Recorded."}';;
    *) continue;;
   esac
   printf '%s\n' '{"jsonrpc":"2.0","id":'"$id"',"result":'"$result"'}'
done"#,
    )
    .unwrap();
    plugin
}

#[test]
fn plugin_events_use_the_active_session_and_settings_and_waits_are_bounded() {
    let home = temporary_repository("plugin-events");
    let plugin = event_log_plugin(&home);
    let broken = home.dir.join(".agents/plugins/broken");
    fs::create_dir_all(&broken).unwrap();
    fs::write(broken.join("plugin.json"), json!({"version":"0.0.1","command":["./no-executable"],"commands":[{"name":"unavailable"}]}).to_string()).unwrap();
    let api = fake_api(vec![reply(&[tool_use("record", "fixture__record", json!({}))], "tool_use"), reply(&[text("Done.")], "end_turn")]);
    let server = start(&home, &api, &["--ask", "--trust", "--title", "Events", "--model", "claude-sonnet-9"]);
    let (mut owner, first) = Window::managed(&server.socket, None);
    let id = first[1]["session"].as_str().unwrap();
    let commands = first.iter().find(|line| line["update"]["sessionUpdate"] == "available_commands_update").unwrap()["update"]["availableCommands"].as_array().unwrap();
    assert!(commands.iter().any(|row| row["name"] == "statuslog"));
    assert!(!commands.iter().any(|row| row["name"] == "unavailable"));
    let menu = owner.command("/plugins")["text"].as_str().unwrap().to_string();
    assert!(menu.contains("1.0.0") && menu.contains("Event log") && menu.contains("broken") && menu.contains("failed"), "{menu}");
    for (key, value) in [("enabled", json!(true)), ("prefix", json!("on"))] {
        owner.command(&format!("/plugins set {}", json!(["fixture", key, value])));
    }
    let control = |owner: &mut Window, args: &str| owner.control(json!({"method":"command","id":4,"text":format!("/statuslog {args}")})).last().unwrap()["control"].clone();
    let sent = Instant::now();
    assert_eq!(control(&mut owner, "wait")["error"], "fixture did not answer /statuslog.");
    assert!(sent.elapsed() >= Duration::from_secs(4));
    owner.send(&json!({"id":8,"prompt":[text("Block.")]}));
    let refused = owner.until(|row| row["turn"] == "end");
    assert_eq!(refused.last().unwrap()["error"], "fixture blocked the prompt.");
    assert!(api.requests.try_recv().is_err());
    let sent = Instant::now();
    owner.send(&json!({"id":8,"prompt":[text("No reply.")]}));
    let action = owner.until(|row| row["request"].is_object() || row["turn"] == "end");
    assert!(sent.elapsed() >= Duration::from_secs(4));
    let pending = &action.last().unwrap()["request"];
    assert_eq!(pending["method"], "session/request_permission", "{action:?}");
    let request = api.requests.recv_timeout(WAIT).unwrap();
    let schema = request["tools"].as_array().unwrap().iter().find(|tool| tool["name"] == "fixture__record").expect("plugin tool");
    assert_eq!(schema["input_schema"], json!({"type":"object","properties":{}}));
    assert!(control(&mut owner, "busy")["error"].as_str().unwrap().contains("busy"));
    owner.send(&json!({"answer":{"id":pending["id"],"result":{"outcome":{"outcome":"selected","optionId":"allow_once"}}}}));
    owner.until(|row| row["turn"] == "end");
    let response = api.requests.recv_timeout(WAIT).unwrap();
    assert!(response["messages"].to_string().contains("Recorded.") && !response["messages"].to_string().contains("statuslog"));
    owner.send(&json!({"id":9,"prompt":[text("Run out of replies.")]}));
    let failed = owner.until(|row| row["turn"] == "end");
    let error = &failed.last().unwrap()["error"];
    assert!(error.as_str().unwrap().contains("The fake API has no more replies."));
    assert_eq!(control(&mut owner, "after")["result"]["text"], "Reply.");
    let received = lines(&fs::read_to_string(plugin.join("received.jsonl")).unwrap());
    let mut events = vec![];
    for line in &received {
        let context = &line["params"]["context"];
        assert_eq!(context["provider"], "anthropic", "{line}");
        assert_eq!(context["model"], "claude-sonnet-9", "{line}");
        assert_eq!(context["sessionId"], id);
        assert_eq!(context["cwd"], json!(home.project().canonicalize().unwrap()));
        assert_eq!(context["accountName"], "test", "{line}");
        assert!(context.get("accountId").is_some_and(Value::is_null));
        assert!(context.get("accountUsage").is_some_and(Value::is_null));
        if line["params"]["type"] == "session_start" {
            assert_eq!(context["settings"], json!({"enabled":false,"prefix":"off"}));
        } else {
            assert_eq!(context["settings"], json!({"enabled":true,"prefix":"on"}));
        }
        if line["method"] == "event" {
            events.push(&line["params"]);
        }
    }
    assert_eq!(events.iter().map(|event| event["type"].as_str().unwrap()).collect::<Vec<_>>(), ["session_start", "tool_call", "tool_result", "prompt_end", "prompt_end"]);
    assert_eq!(events[1]["name"], "fixture__record");
    assert_eq!(events[1]["input"], json!({}));
    assert_eq!(events[2]["name"], "fixture__record");
    assert_eq!(events[2]["output"], "Recorded.");
    assert_eq!(events[2]["isError"], false);
    assert!(events[3].get("error").is_some_and(Value::is_null));
    assert_eq!(&events[4]["error"], error);
    assert!(!received.iter().any(|line| line["method"] == "command" && line["params"]["args"] == "busy"));
    let last = received.last().unwrap();
    assert_eq!(last["method"], "command");
    assert_eq!(last["params"]["args"], "after");
    assert!(menu.contains("@Fixture") && menu.contains("Cannot start"), "{menu}");
}

#[test]
fn a_subscription_supplies_both_windows_to_plugins_without_sending_the_credential() {
    let home = temporary_repository("subscription");
    save_fixture_subscription(&home);
    let plugin = event_log_plugin(&home);
    let api = fake_api(vec![reply(&[text("Recorded.")], "end_turn")]);
    let server = start(&home, &api, &["--ask", "--title", "Subscription", "--model", "claude-sonnet-9"]);
    let (mut owner, first) = Window::managed(&server.socket, None);
    owner.send(&json!({"id":1,"prompt":[text("Report the quotas.")]}));
    owner.until(|line| line["turn"] == "end");
    assert_eq!(owner.command("/statuslog")["text"], "Reply.");
    let received = fs::read_to_string(plugin.join("received.jsonl")).unwrap();
    assert!(!received.contains("local-fixture-credential") && !received.contains("unused-fixture"));
    let records = lines(&received);
    let mut usage = Vec::new();
    for row in &records {
        let context = &row["params"]["context"];
        assert_eq!(context["provider"], "anthropic");
        assert_eq!(context["model"], "claude-sonnet-9");
        assert_eq!(context["accountName"], "fixture");
        assert_eq!(context["accountId"], "fixture-account");
        assert_eq!(context["sessionId"], first[1]["session"]);
        assert_eq!(context["cwd"], json!(home.project().canonicalize().unwrap()));
        usage.push(context.get("accountUsage").unwrap().clone());
    }
    let reported = json!({"fiveHourPct":26.0,"sevenDayPct":91.0});
    assert_eq!(usage, [Value::Null, Value::Null, reported.clone(), reported]);
}

#[test]
fn plugin_cli_validates_the_manifest_then_copies_updates_lists_and_removes_it() {
    let home = temporary_repository("plugin-cli");
    let api = fake_api(vec![]);
    let command = |args: &[&str], code| capture(local_agent(&home, &api).arg("plugin").args(args), "", code);
    for bad in [&["unknown"][..], &["remove"], &["install"]] {
        assert!(command(bad, 1).1.contains("Unknown plugin command."));
    }
    assert!(command(&["install", "missing"], 1).1.contains("No bundled plugin named missing. Pass a directory path to install your own."));
    let source = home.project().join("local");
    fs::create_dir(&source).unwrap();
    let path = source.join("plugin.json");
    let installed = home.dir.join(".agents/plugins/local");
    for (entry, why) in [
        ("invalid".to_string(), "not valid JSON"),
        (json!({"command":[]}).to_string(), "needs at least the program to run"),
        (json!({"command":["sh"],"commands":[{}]}).to_string(), "needs a `name`"),
        (json!({"command":["sh"],"tools":[{"name":"bad__name"}]}).to_string(), "without `__`"),
        (json!({"command":["sh"],"tools":[{"name":"bad.name"}]}).to_string(), "without `__`"),
        (json!({"command":["sh"],"providers":[{"name":"p","type":"wrong"}]}).to_string(), "the `type` \"usagefleet\""),
        (json!({"command":["sh"],"settings":[{"key":"invalid","default":123}]}).to_string(), "a boolean or string `default`"),
        (json!({"command":["sh"],"settings":[{"default":true}]}).to_string(), "a boolean or string `default`"),
    ] {
        fs::write(&path, entry).unwrap();
        let error = command(&["install", "./local"], 1).1;
        assert!(error.contains(why) && !installed.exists(), "{error}");
    }
    let update = |version: &str| fs::write(&path, json!({"version":version,"description":"Local tool","author":"Fixture","command":["sh","demo.sh"]}).to_string()).unwrap();
    update("1.0.0");
    fs::write(source.join("demo.sh"), "exit 0\n").unwrap();
    command(&["install", "./local"], 0);
    assert!(installed.join("demo.sh").is_file());
    let listed = command(&["list"], 0).0;
    assert!(listed.contains("local") && listed.contains("Local tool") && listed.contains("1.0.0") && listed.contains("usagefleet") && listed.contains("available"), "{listed}");
    // Update local sources before installing the bundled plugin. No remote update lookup is needed.
    for (args, version) in [(&["update", "local"][..], "2.0.0"), (&["update"], "3.0.0")] {
        update(version);
        command(args, 0);
        assert_eq!(fs::read(installed.join("plugin.json")).unwrap(), fs::read(&path).unwrap());
        assert!(command(&["list"], 0).0.contains(version));
    }
    command(&["remove", "local"], 0);
    assert!(!installed.exists() && source.is_dir());
    command(&["install", "usagefleet"], 0);
    let path = home.dir.join(".agents/plugins/usagefleet/plugin.json");
    let manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(manifest["commands"][0]["name"], "usagefleet");
    assert_eq!(manifest["providers"][0]["type"], "usagefleet");
    assert_eq!(manifest["settings"][0]["key"], "showGroupName");
    command(&["remove", "usagefleet"], 0);
    assert!(!path.exists());
}

#[test]
fn an_antigravity_turn_out_of_quota_continues_on_the_next_account_in_its_own_profile() {
    use std::os::unix::fs::PermissionsExt;

    let home = temporary_repository("antigravity-accounts");
    let api = fake_api(vec![]);
    let bin = home.dir.join("bin");
    fs::create_dir(&bin).unwrap();
    let agy = bin.join("agy");
    // Its profile's name decides what it answers; `log` gets each prompt with the environment it ran in.
    fs::write(
        &agy,
        r#"#!/bin/sh
who=$(basename "$GEMINI_HOME")
while read -r line; do
    id=$(printf '%s' "$line" | sed 's/.*"id":\([0-9]*\).*/\1/')
    say() { printf '{"jsonrpc":"2.0","id":%s,%s}\n' "$id" "$1"; }
    case "$line" in
        *'"session/new"'*) say '"result":{"sessionId":"s","configOptions":[{"id":"model","options":[{"value":"gem","name":"Gem"}]}]}' ;;
        *'"session/prompt"'*)
            echo "$who key=$GEMINI_API_KEY args=$*" >> "$HOME/log"
            if [ "$who" = spent ]; then say '"error":{"code":-32000,"message":"RESOURCE_EXHAUSTED: quota exceeded"}'; continue; fi
            printf '{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"from %s"}}}}\n' "$who"
            say '"result":{"stopReason":"end_turn"}' ;;
        *) say '"result":{}' ;;
    esac
done
"#,
    )
    .unwrap();
    fs::set_permissions(&agy, fs::Permissions::from_mode(0o700)).unwrap();
    let profile = |name: &str| json!({"name":name,"home":home.dir.join(name),"personal":true});
    fs::create_dir_all(home.dir.join(".agents")).unwrap();
    fs::write(home.dir.join(".agents/antigravity.json"), json!({"accounts": [profile("spent"), profile("fresh")]}).to_string()).unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    let ask = || capture(local_agent(&home, &api).env("PATH", &path).env("GEMINI_API_KEY", "ambient").args(["-p", "--model", "antigravity/gem", "hi"]), "", 0);
    let (out, notices) = ask();
    assert!(out.contains("from fresh"), "{out} {notices}");
    let log = fs::read_to_string(home.dir.join("log")).unwrap();
    let ran: Vec<&str> = log.lines().map(|line| line.split(' ').next().unwrap()).collect();
    assert_eq!(ran, ["spent", "fresh"], "{log}");
    // The ambient key would have billed another account.
    assert!(log.lines().all(|line| line.contains("key= ") && line.contains("args=acp --gemini-dir ")), "{log}");
}
