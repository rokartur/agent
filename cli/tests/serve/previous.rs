use super::*;
use std::fs;

fn previous(window: &mut Window) -> Value {
    let reply = window.control(json!({"id":34,"method":"previous"}));
    assert!(!reply.last().unwrap()["seq"].is_number());
    reply.last().unwrap()["control"].clone()
}

#[test]
fn previous_is_a_bounded_private_view_of_the_snapshot_when_clear_was_confirmed() {
    let home = temporary_repository("previous");
    let api = fake_api(vec![reply(&[text("The first answer.")], "end_turn"), reply(&[text("A later answer.")], "end_turn"), reply(&[text("A separate answer.")], "end_turn")]);
    let server = start(&home, &api, &["--ask", "--title", "Original"]);
    let (mut owner, first) = Window::extended(&server.socket, "previous_history");
    assert_eq!(previous(&mut owner)["result"], json!({"previous":null}));
    let id = first[1]["session"].as_str().unwrap();
    owner.send(&json!({"id":1,"prompt":[{"type":"text","text":"Hidden source context","_meta":{"adeContext":true}},text("Remember the orchard.\nAPI_KEY=never-return-this")]}));
    owner.until(|line| line["turn"] == "end");
    api.requests.recv_timeout(WAIT).unwrap();
    let question = owner.command("/clear");
    let result = owner.command(question["choices"][0]["command"].as_str().unwrap());
    assert_eq!(result["previous"], json!({"session":id,"cwd":home.project().canonicalize().unwrap()}));
    let new_id = result["session"].as_str().unwrap();
    let sessions = home.dir.join(".agents/sessions");
    let old = sessions.join(format!("{id}.jsonl"));
    let new = sessions.join(format!("{new_id}.jsonl"));
    for file in [&new, &new.with_extension("previous")] {
        let text = fs::read_to_string(file).unwrap();
        assert!(!text.contains("orchard") && !text.contains("first answer") && !text.contains("never-return-this"));
    }
    owner.send(&json!({"id":2,"prompt":[text("After the separator.")]}));
    owner.until(|line| line["turn"] == "end");
    api.requests.recv_timeout(WAIT).unwrap();
    drop(server);
    let unchanged = fs::read(&old).unwrap();
    let server = start(&home, &api, &["--ask", "--resume", new_id, "--title", "New"]);
    let (mut next, hello) = Window::extended(&server.socket, "previous_history");
    for event in hello {
        assert!(!event.to_string().contains("orchard"));
    }
    let (mut other, _) = Window::managed(&server.socket, None);
    assert!(previous(&mut other)["error"].is_string());
    let response = previous(&mut next);
    let view = &response["result"]["previous"];
    assert_eq!(view["session"], id, "{response}");
    assert_eq!(view["rows"], json!([{"role":"user","text":"Remember the orchard.\n[secret]"},{"role":"assistant","text":"The first answer."}]));
    assert_eq!(view["truncated"], false);
    assert_eq!(fs::read(&old).unwrap(), unchanged);
    let events = other.control(json!({"id":35,"method":"command","text":"/session"}));
    assert!(!json!(events).to_string().contains("orchard"));
    next.send(&json!({"id":3,"prompt":[text("Start from here.")]}));
    next.until(|line| line["turn"] == "end" || line["request"].is_object());
    let messages = api.requests.recv_timeout(WAIT).unwrap()["messages"].to_string();
    assert!(messages.contains("Start from here.") && !messages.contains("orchard") && !messages.contains("first answer"));
    let redirected = next.control(json!({"id":41,"method":"previous","session":"another","path":"../other.jsonl"}));
    assert!(redirected.last().unwrap()["control"]["error"].is_string());
    let mut changed = String::from_utf8(unchanged).unwrap();
    changed = changed.replace("orchard", "redwood");
    fs::write(&old, changed).unwrap();
    assert!(previous(&mut next)["error"].is_string());
}

#[test]
fn private_clear_and_unnegotiated_clear_create_no_previous_file() {
    let home = temporary_repository("no-previous");
    let api = fake_api(vec![]);
    let server = start(&home, &api, &["--ask"]);
    let (mut owner, _) = Window::managed(&server.socket, None);
    let question = owner.command("/clear");
    let created = owner.command(question["choices"][0]["command"].as_str().unwrap());
    assert!(created.get("previous").is_none());
    drop(server);
    let server = start(&home, &api, &["--ask", "--no-session"]);
    let (mut owner, _) = Window::extended(&server.socket, "previous_history");
    let question = owner.command("/clear");
    let result = owner.command(question["choices"][0]["command"].as_str().unwrap());
    assert!(result.get("previous").is_none());
    assert_eq!(previous(&mut owner)["result"], json!({"previous":null}));
    assert!(!fs::read_dir(home.dir.join(".agents/sessions")).unwrap().flatten().any(|entry| entry.path().extension().is_some_and(|ext| ext == "previous")));
}

#[test]
fn previous_changes_come_from_saved_trees_even_after_the_working_file_changes() {
    let home = temporary_repository("old-diff");
    let api = fake_api(vec![reply(&[tool_use("write", "Write", json!({"file_path":"tracked.txt","content":"after tool\n"}))], "tool_use"), reply(&[text("Edited.")], "end_turn")]);
    let server = start(&home, &api, &["--auto", "--title", "Old changes"]);
    let (mut owner, _) = Window::extended(&server.socket, "previous_history");
    owner.send(&json!({"id":1,"prompt":[text("Make the change.")]}));
    owner.until(|line| line["turn"] == "end");
    let question = owner.command("/clear");
    let created = owner.command(question["choices"][0]["command"].as_str().unwrap());
    let new_id = created["session"].as_str().unwrap();
    let file = home.project().join("tracked.txt");
    assert_eq!(fs::read_to_string(&file).unwrap(), "after tool\n");
    fs::write(&file, "after boundary\n").unwrap();
    drop(server);
    let server = start(&home, &api, &["--auto", "--title", "New", "--resume", new_id]);
    let (mut next, _) = Window::extended(&server.socket, "previous_history");
    let view = previous(&mut next);
    let changes = &view["result"]["previous"]["changes"];
    let diff = changes["text"].as_str().expect("historical diff");
    assert!(diff.contains("tracked.txt") && diff.contains("-before") && diff.contains("+after tool") && !diff.contains("after boundary"), "{diff}");
    assert_eq!(changes["truncated"], false);
    assert_eq!(fs::read_to_string(&file).unwrap(), "after boundary\n");
    fs::rename(home.dir.join(".agents/snapshots"), home.dir.join("expired")).unwrap();
    let expired = previous(&mut next);
    assert_eq!(expired["result"]["previous"]["changes"]["truncated"], true);
    assert_eq!(expired["result"]["previous"]["rows"][0]["text"], "Make the change.");
    assert!(!home.dir.join(".agents/snapshots").exists());
}
