//! Question uploads stay on their requesting connection until the answer wins.
use super::*;
use std::os::unix::fs::PermissionsExt;

const PIXEL: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFgAI/ScL6UAAAAABJRU5ErkJggg==";

fn ask() -> FakeApi {
    let choice = json!({"question":"Which fruit?", "header":"Fruit","options":[{"label":"Apple"},{"label":"Pear"}]});
    let comments = json!({"question":"Any notes?", "header":"Notes","multiSelect":true,"options":[{"label":"Sweet"},{"label":"Round"}]});
    fake_api(vec![reply(&[tool_use("toolu_fruit", "AskUserQuestion", json!({"questions":[choice, comments]}))], "tool_use"), reply(&[text("Thank you.")], "end_turn")])
}

fn pending(window: &mut Window, private: bool) -> Value {
    window.send(&json!({"id":1,"prompt":[text("Ask about the orchard.")]}));
    let events = window.until(|line| line["request"].is_object() || line["turn"] == "end");
    let request = &events.last().unwrap()["request"];
    assert_eq!(request["method"], "elicitation/create", "{events:?}");
    let offer = &request["params"]["requestedSchema"]["_meta"]["agent"]["questionAttachments"];
    assert_eq!(offer["private"], private);
    assert_eq!(offer["maxTotalBytes"], if private { 64 << 20 } else { 256 << 20 });
    request["id"].clone()
}

fn upload(request: &Value, size: usize, data: &str) -> Value {
    json!({"id":2,"method":"question_upload","request":request,"name":"orchard.txt","kind":"file","mimeType":"text/plain","size":size,"offset":0,"data":data})
}

fn image(request: &Value) -> Value {
    json!({"id":2,"method":"question_upload","request":request,"name":"pear.png","kind":"image","mimeType":"image/png","size":70,"offset":0,"data":PIXEL})
}

fn submit(request: &Value, files: Value) -> Value {
    json!({"id":3,"method":"question_answer","request":request,"result":{"action":"accept","content":{"q0":"Pear","q1":["Round"],"q1_typed":"From the tree."}},"attachments":files})
}

fn accepted(window: &mut Window, control: Value) -> Value {
    let events = window.control(control);
    let response = &events.last().unwrap()["control"];
    assert!(response["result"].is_object(), "{response}");
    response["result"].clone()
}

fn refused(window: &mut Window, control: Value) {
    let events = window.control(control);
    let response = &events.last().unwrap()["control"];
    assert!(response["error"].is_string() && !response.to_string().contains("YWJjZA"), "{response}");
}

fn files(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir).into_iter().flatten().map(|file| file.unwrap().path()).collect()
}

#[test]
fn a_clone_uses_only_committed_answers_and_discards_a_partial_copy_on_conflict() {
    let home = temporary_repository("qcopy");
    let api = ask();
    let server = start(&home, &api, &["--ask"]);
    let (mut owner, first) = Window::extended(&server.socket, "question_attachments");
    let id = first[1]["session"].as_str().unwrap();
    let root = home.dir.join(".agents/sessions");
    let dir = root.join(id).join("answers");
    let request = pending(&mut owner, false);
    let (mut observer, _) = Window::managed(&server.socket, None);
    let answer = accepted(&mut owner, upload(&request, 4, "YWJjZA=="));
    accepted(&mut owner, submit(&request, json!([{"question":1,"ticket":answer["ticket"]}])));
    observer.until(|line| line["turn"] == "end");
    let path = files(&dir).pop().unwrap();
    // A concurrent fork can read the journal between file publication and
    // the next tool result. Even a generated name isn't enough to copy it.
    let unpublished = dir.join("999-0123456789abcdef0123456789abcdef.txt");
    std::fs::write(&unpublished, "not part of this answer").unwrap();
    let offer = owner.command("/clone");
    let copy = owner.command(offer["choices"][0]["command"].as_str().unwrap());
    let copied = root.join(copy["session"].as_str().unwrap()).join("answers");
    assert_eq!(files(&copied), [copied.join(path.file_name().unwrap())]);
    let source = home.dir.join("original.txt");
    std::fs::rename(&path, &source).unwrap();
    let counts = || {
        let all = files(&root);
        (all.iter().filter(|p| p.extension().is_some_and(|ext| ext == "jsonl")).count(), all.iter().filter(|p| p.join("answers").is_dir()).count())
    };
    let before = counts();
    let reject = |owner: &mut Window| {
        let offer = owner.command("/clone");
        refused(owner, json!({"method":"command","id":9,"text":offer["choices"][0]["command"]}));
        assert_eq!(counts(), before);
    };
    reject(&mut owner);
    std::os::unix::fs::symlink(&source, &path).unwrap();
    reject(&mut owner);
    std::fs::remove_file(&path).unwrap();
    std::fs::hard_link(&source, &path).unwrap();
    reject(&mut owner);
    std::fs::remove_file(&source).unwrap();
    // A malformed later record must not leave the copied file or journal.
    let mut journal = std::fs::OpenOptions::new().append(true).open(root.join(format!("{id}.jsonl"))).unwrap();
    writeln!(journal, "broken record").unwrap();
    reject(&mut owner);
    assert_eq!(std::fs::read(path).unwrap(), b"abcd");
    assert_eq!(std::fs::read_to_string(unpublished).unwrap(), "not part of this answer");
}

#[test]
fn a_question_uses_only_complete_files_from_the_winning_client_and_rewinds_them_on_resume() {
    let home = temporary_repository("qfiles");
    let api = ask();
    let server = start(&home, &api, &["--ask"]);
    let (mut owner, first) = Window::extended(&server.socket, "question_attachments");
    let id = first[1]["session"].as_str().unwrap();
    let dir = home.dir.join(format!(".agents/sessions/{id}/answers"));
    let request = pending(&mut owner, false);
    let (mut second, replay) = Window::extended(&server.socket, "question_attachments");
    let (mut old, previous) = Window::managed(&server.socket, None);
    let schema = |events: &[Value]| events.iter().find(|line| line["request"]["id"] == request).unwrap()["request"]["params"]["requestedSchema"].clone();
    assert_eq!(schema(&replay)["_meta"]["agent"]["questionAttachments"]["private"], false);
    assert!(schema(&previous)["_meta"]["agent"]["questionAttachments"].is_null());
    let part = upload(&request, 6, "YWJjZA==");
    refused(&mut old, part.clone());
    let begin = accepted(&mut owner, part.clone());
    assert_eq!(begin["offset"], 4);
    assert_eq!(accepted(&mut owner, part), begin);
    let ticket = &begin["ticket"];
    let file = json!({"question":1,"ticket":ticket});
    let single = submit(&request, json!([file]));
    refused(&mut owner, single.clone());
    let mut last = upload(&request, 6, "ZWY=");
    last["ticket"] = ticket.clone();
    last["offset"] = json!(4);
    refused(&mut second, last.clone());
    for (field, bad) in [("name", json!("different.txt")), ("offset", json!(3)), ("size", json!(8)), ("request", json!("older"))] {
        let mut invalid = last.clone();
        invalid[field] = bad;
        refused(&mut owner, invalid);
    }
    assert_eq!(accepted(&mut owner, last.clone()), json!({"ticket":ticket,"offset":6}));
    last["id"] = json!(12);
    assert_eq!(accepted(&mut owner, last), json!({"ticket":ticket,"offset":6}));
    refused(&mut second, single.clone());
    refused(&mut owner, submit(&request, json!([file, file])));
    refused(&mut owner, submit(&request, json!([{"question":2,"ticket":ticket}])));
    let photo = accepted(&mut owner, image(&request));
    let mut finish = submit(&request, json!([file,{"question":0,"ticket":photo["ticket"]}]));
    assert_eq!(accepted(&mut owner, finish.clone()), json!({"answered":true}));
    finish["id"] = json!(42);
    assert_eq!(accepted(&mut owner, finish.clone()), json!({"answered":true}));
    let completed = second.until(|line| line["turn"] == "end");
    refused(&mut second, finish);
    assert_eq!(completed.iter().filter(|line| line["resolved"] == request).count(), 1);
    let shown = json!(completed).to_string();
    assert!(shown.contains("orchard.txt") && shown.contains("pear.png") && shown.contains("From the tree.") && shown.contains("Round") && shown.contains("Pear"), "{shown}");
    assert!(!shown.contains(PIXEL) && !shown.contains("/answers/") && !shown.contains(ticket.as_str().unwrap()));
    refused(&mut owner, single);
    let paths = files(&dir);
    assert_eq!(paths.len(), 2, "{paths:?}");
    let path = paths.iter().find(|file| file.to_string_lossy().ends_with(".txt")).unwrap();
    assert_eq!(std::fs::read(path).unwrap(), b"abcdef");
    for file in &paths {
        assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    }
    api.requests.recv_timeout(WAIT).unwrap();
    let sent = api.requests.recv_timeout(WAIT).unwrap()["messages"].to_string();
    assert!(sent.contains(path.to_str().unwrap()) && sent.contains(PIXEL), "{sent}");
    let button = owner.command("/clone");
    let copy = owner.command(button["choices"][0]["command"].as_str().unwrap());
    let copy_id = copy["session"].as_str().unwrap();
    let copied_dir = home.dir.join(format!(".agents/sessions/{copy_id}/answers"));
    let copied_file = copied_dir.join(path.file_name().unwrap());
    let journal = std::fs::read_to_string(home.dir.join(format!(".agents/sessions/{copy_id}.jsonl"))).unwrap();
    assert!(journal.contains(copied_file.to_str().unwrap()) && !journal.contains(path.to_str().unwrap()));
    assert_eq!(files(&copied_dir).len(), 2);
    std::fs::write(path, "source only").unwrap();
    drop(server);
    let resumed = start(&home, &api, &["--resume", id, "--ask"]);
    let (mut again, replay) = Window::extended(&resumed.socket, "question_attachments");
    let events = json!(replay).to_string();
    assert!(events.contains("orchard.txt") && !events.contains("/answers/") && !events.contains(PIXEL));
    assert_eq!(files(&dir).len(), 2);
    accepted(&mut again, json!({"method":"rewind","nth":0,"files":false,"id":5,"expected":"Ask about the orchard."}));
    assert!(files(&dir).is_empty());
    assert_eq!(std::fs::read(&copied_file).unwrap(), b"abcdef");
    // The append-only journal still names the discarded files. A later
    // clone must not try to open those files or resurrect their contents.
    let offer = again.command("/clone");
    let rewound = again.command(offer["choices"][0]["command"].as_str().unwrap());
    let rewound_id = rewound["session"].as_str().unwrap();
    assert!(files(&home.dir.join(format!(".agents/sessions/{rewound_id}/answers"))).is_empty());
    // Let the host delete the closed clone through its real retention policy.
    // A session still held by another process must survive the same cutoff.
    std::fs::write(home.dir.join(".agents/settings.json"), r#"{"prune_sessions":"24h"}"#).unwrap();
    let old = std::time::SystemTime::now() - Duration::from_secs(3 * 24 * 3600);
    for session in [id, copy_id] {
        std::fs::File::options().write(true).open(home.dir.join(format!(".agents/sessions/{session}.jsonl"))).unwrap().set_modified(old).unwrap();
    }
    let _pruner = start(&home, &api, &["--ask"]);
    assert!(!copied_dir.exists() && !home.dir.join(format!(".agents/sessions/{copy_id}.jsonl")).exists());
    assert!(home.dir.join(format!(".agents/sessions/{id}.jsonl")).exists());
}

#[test]
fn a_private_question_keeps_text_and_pictures_only_in_memory_and_validates_the_whole_draft() {
    let home = temporary_repository("qpriv");
    let api = ask();
    let server = start(&home, &api, &["--no-session", "--ask"]);
    let (mut owner, _) = Window::extended(&server.socket, "question_attachments");
    let request = pending(&mut owner, true);
    let part = upload(&request, 4, "YWJjZA==");
    for (key, value) in [
        ("path", json!("/etc/example")),
        ("name", json!("../orchard.txt")),
        ("name", json!("a\\b")),
        ("data", json!("YWJjZA==junk")),
        ("size", json!((50 << 20) + 1)),
        ("kind", json!("image")),
        ("size", json!((1 << 20) + 1)),
        ("data", json!("AP+A/w==")),
    ] {
        let mut invalid = part.clone();
        invalid[key] = value;
        refused(&mut owner, invalid);
    }
    let file = accepted(&mut owner, part);
    let remove = json!({"id":9,"method":"question_remove","request":request,"ticket":file["ticket"]});
    assert_eq!(accepted(&mut owner, remove.clone()), json!({"removed":true}));
    refused(&mut owner, remove);
    let text = accepted(&mut owner, upload(&request, 6, "b3JhY2xl"));
    let mut untyped = image(&request);
    untyped["mimeType"] = json!("application/octet-stream");
    let picture = accepted(&mut owner, untyped);
    let mut answer = submit(&request, json!([{"question":0,"ticket":picture["ticket"]},{"question":1,"ticket":text["ticket"]}]));
    answer["result"]["content"] = json!({});
    assert_eq!(accepted(&mut owner, answer), json!({"answered":true}));
    let end = owner.until(|line| line["turn"] == "end");
    let visible = json!(end).to_string();
    assert!(visible.contains("orchard.txt") && visible.contains("pear.png") && !visible.contains("oracle") && !visible.contains(PIXEL), "{visible}");
    api.requests.recv_timeout(WAIT).unwrap();
    let sent = api.requests.recv_timeout(WAIT).unwrap()["messages"].to_string();
    assert!(sent.contains("oracle") && sent.contains(PIXEL) && !sent.contains("/answers/"), "{sent}");
    assert!(files(&home.dir.join(".agents/sessions")).is_empty());
    for path in files_under(&home.dir).into_iter().filter(|p| p.starts_with(home.dir.join(".agents")) && p.is_file()) {
        let contents = std::fs::read_to_string(&path).unwrap_or_default();
        for secret in ["oracle", PIXEL, "orchard.txt", "pear.png"] {
            assert!(!contents.contains(secret), "private content in {}", path.display());
        }
    }
}

#[test]
fn a_failed_final_save_keeps_the_form_and_the_original_tickets_until_retry() {
    let home = temporary_repository("qfull");
    let api = ask();
    let server = start(&home, &api, &["--ask"]);
    let (mut owner, opening) = Window::extended(&server.socket, "question_attachments");
    let id = opening[1]["session"].as_str().unwrap();
    let dir = home.dir.join(format!(".agents/sessions/{id}/answers"));
    let request = pending(&mut owner, false);
    let part = upload(&request, 4, "YWJjZA==");
    let first = accepted(&mut owner, part.clone());
    let one = files(&dir).pop().unwrap();
    let mut binary = upload(&request, 4, "AP+A/w==");
    binary["name"] = json!("report.bin");
    binary["mimeType"] = json!("application/octet-stream");
    let second = accepted(&mut owner, binary);
    let two = files(&dir).into_iter().find(|path| *path != one).unwrap();
    let elsewhere = home.dir.join("elsewhere");
    let answer = submit(&request, json!([{"question":0,"ticket":first["ticket"]},{"question":1,"ticket":second["ticket"]}]));
    std::fs::rename(&two, &elsewhere).unwrap();
    refused(&mut owner, answer.clone());
    assert_eq!(files(&dir), [one]);
    std::fs::rename(&elsewhere, &two).unwrap();
    let (mut other, events) = Window::extended(&server.socket, "question_attachments");
    assert!(events.iter().any(|e| e["request"]["id"] == request));
    assert!(!events.iter().any(|e| e["resolved"] == request));
    let mut invalid = answer.clone();
    invalid["result"]["content"]["path"] = json!("tracked.txt");
    refused(&mut owner, invalid);
    assert_eq!(accepted(&mut owner, answer), json!({"answered":true}));
    let events = other.until(|e| e["turn"] == "end");
    assert_eq!(events.iter().filter(|e| e["resolved"] == request).count(), 1);
    assert_eq!(files(&dir).len(), 2);
    let file = files(&dir).into_iter().find(|p| p.extension().is_some_and(|e| e == "bin")).unwrap();
    assert_eq!(std::fs::read(file).unwrap(), [0, 255, 128, 255]);
}

#[test]
fn limits_count_both_questions_and_all_staged_uploads_before_allocation() {
    let home = temporary_repository("qlimits");
    let api = ask();
    let server = start(&home, &api, &["--ask"]);
    let (mut window, _) = Window::extended(&server.socket, "question_attachments");
    let request = pending(&mut window, false);
    let mut large = image(&request);
    large["size"] = json!((10 << 20) + 1);
    refused(&mut window, large);
    let mut removed = Vec::new();
    for index in 0..5 {
        let mut item = upload(&request, 50 << 20, "YQ==");
        item["id"] = json!(20 + index);
        removed.push(accepted(&mut window, item)["ticket"].clone());
    }
    refused(&mut window, upload(&request, (6 << 20) + 1, "YQ=="));
    for ticket in removed {
        accepted(&mut window, json!({"method":"question_remove","id":9,"request":request,"ticket":ticket}));
    }
    let mut images = Vec::new();
    for index in 0..8 {
        let mut item = image(&request);
        item["size"] = json!(10 << 20);
        item["id"] = json!(40 + index);
        images.push(accepted(&mut window, item)["ticket"].clone());
    }
    refused(&mut window, image(&request));
    for ticket in images {
        accepted(&mut window, json!({"method":"question_remove","id":9,"request":request,"ticket":ticket}));
    }
    let mut tickets = Vec::new();
    for index in 0..100 {
        let mut item = upload(&request, 0, "");
        item["id"] = json!(100 + index);
        item["name"] = json!(format!("file-{index}.txt"));
        let reply = accepted(&mut window, item);
        tickets.push(json!({"question":index%2,"ticket":reply["ticket"]}));
    }
    refused(&mut window, upload(&request, 0, ""));
    assert_eq!(accepted(&mut window, submit(&request, json!(tickets))), json!({"answered":true}));
    window.until(|line| line["turn"] == "end");
    api.requests.recv_timeout(WAIT).unwrap();
    let sent = api.requests.recv_timeout(WAIT).unwrap()["messages"].to_string();
    assert_eq!(sent.matches("[Question attachment ").count(), 100);
}

#[test]
fn closing_the_client_or_answering_in_the_terminal_disposes_all_unsubmitted_files() {
    let home = temporary_repository("qterm");
    let api = ask();
    let server = start(&home, &api, &["--ask"]);
    let (mut first, opening) = Window::extended(&server.socket, "question_attachments");
    let id = opening[1]["session"].as_str().unwrap();
    let dir = home.dir.join(format!(".agents/sessions/{id}/answers"));
    let request = pending(&mut first, false);
    let ticket = accepted(&mut first, upload(&request, 6, "YWJjZA=="));
    drop(first);
    let (mut next, _) = Window::extended(&server.socket, "question_attachments");
    refused(&mut next, submit(&request, json!([{"question":1,"ticket":ticket["ticket"]}])));
    let current = accepted(&mut next, upload(&request, 4, "YWJjZA=="));
    let mut terminal = Window::terminal(&server.socket);
    for index in 0..2 {
        if index == 1 {
            terminal.send(&json!({"input":{"type":"key","char":" ","kind":"press","mods":0,"state":0}}));
        }
        terminal.send(&json!({"input":{"type":"key","code":"Enter","kind":"press","mods":0,"state":0}}));
    }
    // The review step after the last question submits on Enter.
    terminal.send(&json!({"input":{"type":"key","code":"Enter","kind":"press","mods":0,"state":0}}));
    let finished = next.until(|line| line["turn"] == "end");
    assert_eq!(finished.iter().filter(|line| line["resolved"] == request).count(), 1);
    refused(&mut next, submit(&request, json!([{"question":1,"ticket":current["ticket"]}])));
    assert!(files(&dir).is_empty());
    api.requests.recv_timeout(WAIT).unwrap();
    let sent = api.requests.recv_timeout(WAIT).unwrap()["messages"].to_string();
    assert!(sent.contains("Apple") && !sent.contains("orchard.txt"), "{sent}");
}

#[test]
fn plan_approval_does_not_offer_uploads_and_still_accepts_plain_forms() {
    let home = temporary_repository("qplan");
    let api = fake_api(vec![reply(&[tool_use("toolu_plan", "EnterPlanMode", json!({}))], "tool_use"), reply(&[text("No plan.")], "end_turn")]);
    let server = start(&home, &api, &["--ask"]);
    let (mut owner, _) = Window::extended(&server.socket, "question_attachments");
    owner.send(&json!({"prompt":[text("Check whether to plan.")],"id":1}));
    let ask = owner.until(|line| line["request"].is_object() || line["turn"] == "end");
    let requested = &ask.last().unwrap()["request"];
    assert_eq!(requested["method"], "elicitation/create", "{ask:?}");
    assert!(requested["params"]["requestedSchema"]["_meta"]["agent"]["questionAttachments"].is_null());
    refused(&mut owner, upload(&requested["id"], 4, "YWJjZA=="));
    owner.send(&json!({"answer":{"id":requested["id"],"result":{"action":"accept","content":{"q0":"No, start implementing"}}}}));
    let end = owner.until(|line| line["turn"] == "end");
    assert_eq!(end.iter().filter(|line| line["resolved"] == requested["id"]).count(), 1);
    api.requests.recv_timeout(WAIT).unwrap();
    assert!(api.requests.recv_timeout(WAIT).unwrap()["messages"].to_string().contains("User declined to enter plan mode."));
}

#[test]
fn the_host_refuses_changed_files_and_cleans_unfinished_uploads_after_restart() {
    let home = temporary_repository("qswap");
    let api = ask();
    let server = start(&home, &api, &["--ask"]);
    let (mut owner, opening) = Window::extended(&server.socket, "question_attachments");
    let id = opening[1]["session"].as_str().unwrap();
    let dir = home.dir.join(format!(".agents/sessions/{id}/answers"));
    let request = pending(&mut owner, false);
    let ticket = accepted(&mut owner, upload(&request, 4, "YWJjZA=="));
    let path = files(&dir).pop().unwrap();
    std::fs::write(&path, "same").unwrap();
    refused(&mut owner, submit(&request, json!([{"question":1,"ticket":ticket["ticket"]}])));
    let mut unfinished = upload(&request, 50 << 20, "YWJjZA==");
    unfinished["name"] = json!("partial.txt");
    accepted(&mut owner, unfinished);
    assert_eq!(files(&dir).len(), 2);
    drop(server);
    let fabricated = dir.join("manual-notes.txt");
    std::fs::write(&fabricated, "keep").unwrap();
    let _resumed = start(&home, &api, &["--ask", "--resume", id]);
    assert_eq!(files(&dir), [fabricated]);
}
