//! The commands over an app that answers from a list, in order.

use std::cell::RefCell;

use super::*;
use crate::linked_hosts::owner::Command;

#[derive(Default)]
struct Fake {
    answers: RefCell<Vec<(&'static str, Value)>>,
    asked: RefCell<Vec<(String, Value)>>,
}

impl Fake {
    fn new(answers: impl IntoIterator<Item = (&'static str, Value)>) -> Fake {
        Fake { answers: RefCell::new(answers.into_iter().collect()), ..Fake::default() }
    }

    fn asked(&self, name: &str) -> Value {
        self.asked.borrow().iter().find(|(asked, _)| asked == name).map(|(_, arguments)| arguments.clone()).unwrap_or_else(|| panic!("{name} was not asked"))
    }
}

impl Tools for Fake {
    fn call(&self, name: &str, arguments: Value) -> Result<Value, Failure> {
        self.asked.borrow_mut().push((name.into(), arguments));
        let mut answers = self.answers.borrow_mut();
        let at = answers.iter().position(|(known, _)| *known == name).unwrap_or_else(|| panic!("no answer to {name}"));
        Ok(answers.remove(at).1)
    }

    fn pause(&self) {}
}

fn ran(tools: &Fake, args: &[&str]) -> Result<Said, Failure> {
    let args: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
    run(tools, &args, Path::new("/nowhere"), &mut std::io::empty(), &mut |_| {})
}

fn projects() -> (&'static str, Value) {
    ("agent_project_list", json!({"projects": [{"projectId": "/p", "workspaceRoot": "/p"}], "nextCursor": null}))
}

#[test]
fn local_works_in_the_project_folder_and_not_with_a_worktree() {
    let launched = || [projects(), ("agent_thread_launch", json!({"threadId": "t1", "runId": "r1"}))];
    let app = Fake::new(launched());
    assert_eq!(ran(&app, &["thread", "start", "/p", "Go", "--local"]), Ok(Said::out("t1")));
    assert_eq!(app.asked("agent_thread_launch")["workspaceStrategy"], json!({"type": "root"}));
    let app = Fake::new(launched());
    ran(&app, &["thread", "start", "/p", "Go"]).unwrap();
    assert!(app.asked("agent_thread_launch").get("workspaceStrategy").is_none(), "without it, as the defaults say");
    let app = Fake::default();
    assert_eq!(ran(&app, &["thread", "start", "/p", "Go", "--local", "--worktree", "main"]).unwrap_err().message, "--local can't be combined with --worktree.");
    assert!(app.asked.borrow().is_empty());
}

#[test]
fn a_thread_is_settled_and_taken_back() {
    for (command, text, settled) in [("settle", "Settled.", true), ("unsettle", "Unsettled.", false)] {
        let app = Fake::new([("agent_thread_organize", json!({"status": "done"})), ("agent_thread_organize", json!({"status": "done"}))]);
        assert_eq!(ran(&app, &["thread", command, "t1"]), Ok(Said::out(text)));
        assert_eq!(app.asked("agent_thread_organize"), json!({"threadId": "t1", "action": command}));
        assert_eq!(ran(&app, &["thread", command, "t1", "--json"]), Ok(Said::out(json!({"threadId": "t1", "settled": settled}).to_string())));
    }
}

#[test]
fn show_says_which_thread_sent_a_message() {
    let item = |position: u64, kind: &str, more: Value| {
        let mut item = json!({"itemId": position.to_string(), "type": kind, "text": format!("text {position}")});
        item.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        item
    };
    let page = json!({"thread": {"title": "T"}, "earlierPosition": null, "items": [
        item(3, "assistant", json!({})),
        item(2, "user", json!({"createdBy": "agent", "senderThreadId": "t9"})),
        item(1, "user", json!({"createdBy": "user", "senderThreadId": null})),
    ]});
    let app = Fake::new([("agent_thread_read", page.clone()), ("agent_thread_read", page)]);
    let text = ran(&app, &["thread", "show", "t1"]).unwrap().out;
    assert!(text.ends_with("You:\ntext 1\n\nThread t9:\ntext 2\n\nAgent:\ntext 3"), "{text}");
    let shown: Value = serde_json::from_str(&ran(&app, &["thread", "show", "t1", "--json"]).unwrap().out).unwrap();
    assert_eq!((&shown["messages"][0]["createdBy"], &shown["messages"][0]["senderThreadId"]), (&json!("user"), &Value::Null));
    assert_eq!((&shown["messages"][1]["createdBy"], &shown["messages"][1]["senderThreadId"]), (&json!("agent"), &json!("t9")));
}

#[test]
fn a_result_asked_for_is_printed_as_data_and_a_turn_without_it_fails() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("schema.json");
    std::fs::write(&file, r#"{"type":"object"}"#).unwrap();
    let file = file.to_str().unwrap();
    let reply = || ("agent_thread_read", json!({"items": [{"type": "assistant", "text": "Done."}]}));
    let started = |ended: Value| Fake::new([projects(), ("agent_thread_launch", json!({"threadId": "t1", "runId": "r1"})), ("agent_thread_wait", ended), reply()]);
    let with = |app: &Fake, more: &[&str]| ran(app, &[&["thread", "start", "/p", "Go", "--output-schema", file, "--wait"][..], more].concat()).unwrap();

    let ended = || json!({"status": "idle", "stopReason": "end_turn", "output": {"ok": true}});
    let app = started(ended());
    let said = with(&app, &["--json"]);
    let json: Value = serde_json::from_str(&said.out).unwrap();
    assert_eq!((said.code, &json["status"], &json["output"], &json["reply"]), (0, &json!("completed"), &json!({"ok": true}), &json!("Done.")));
    assert_eq!(app.asked("agent_thread_launch")["outputSchema"], json!({"type": "object"}));
    assert_eq!(with(&started(ended()), &[]), Said::out(r#"{"ok":true}"#));

    let without = json!({"status": "idle", "stopReason": "end_turn", "message": "The turn ended without the result it was asked for."});
    let said = with(&started(without), &["--json"]);
    let json: Value = serde_json::from_str(&said.out).unwrap();
    assert_eq!((said.code, &json["status"], &json["error"]), (1, &json!("failed"), &json!("The turn ended without the result it was asked for.")));
    assert!(json.get("output").is_none() && said.err.contains("without the result"), "{said:?}");
}

#[test]
fn a_message_sent_with_a_schema_asks_for_the_result_and_an_answer_to_a_question_cannot() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("schema.json");
    std::fs::write(&file, r#"{"type":"object"}"#).unwrap();
    let file = file.to_str().unwrap();
    let send = |app: &Fake, file: &str| ran(app, &["thread", "send", "t1", "Go", "--output-schema", file]);
    let app = Fake::new([("agent_pending_request", json!({"requestIds": []})), ("agent_thread_send", json!({"delivery": "started"}))]);
    assert_eq!(send(&app, file), Ok(Said::out("Sent.")));
    assert_eq!(app.asked("agent_thread_send")["outputSchema"], json!({"type": "object"}));
    let app = Fake::new([("agent_pending_request", json!({"requestIds": ["q1"]}))]);
    assert!(send(&app, file).unwrap_err().message.contains("takes no --output-schema"));
    std::fs::write(file, "[]").unwrap();
    for file in [file, "missing.json"] {
        assert_eq!(send(&Fake::default(), file).unwrap_err().message, format!("{file} does not hold a JSON Schema object."));
    }
}

const CODE: &str = "ABCD-EFGH-JKMN";

/// Runs `environment …` over an app that answers `answer`; what it was asked, as it goes over the socket.
fn environment(answer: Result<Value, &str>, root: &Path, args: &[&str], stdin: &str) -> (Result<Said, Failure>, Vec<Value>) {
    let asked = RefCell::new(Vec::new());
    let owner = |command: Command| {
        asked.borrow_mut().push(serde_json::to_value(command).unwrap());
        answer.clone().map_err(str::to_string)
    };
    let args: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
    let said = environment::run(&owner, &args, root, root, &mut stdin.as_bytes(), &mut |_| {});
    (said, asked.into_inner())
}

#[test]
fn a_pairing_code_is_read_from_stdin_and_never_from_the_command_line() {
    let root = tempfile::tempdir().unwrap();
    let linked = json!({"id": "l1", "environmentId": "e1", "label": "Studio", "access": "auto", "expiresAt": "2027-02-01T00:00:00Z"});
    let run = |args: &[&str], stdin: &str| environment(Ok(linked.clone()), root.path(), args, stdin);
    let (said, asked) = run(&["link", "https://studio:4000", "--access", "auto"], &format!("{CODE}\nmore"));
    assert_eq!(said, Ok(Said::out("Linked Studio (e1) with auto access, until 2027-02-01T00:00:00Z.")));
    assert_eq!(asked, [json!({"action": "link", "address": "https://studio:4000", "code": CODE, "access": "auto"})]);
    assert_eq!(run(&["link", "https://studio:4000", "--json"], CODE).0, Ok(Said::out(linked.to_string())));
    for args in [&["link", "https://studio:4000", CODE][..], &["link", CODE], &["link", "https://studio:4000", "--pairing-code", CODE], &["link", "https://studio:4000", "--pairing-code=abcdefghjkmn"]]
    {
        let (said, asked) = run(args, "");
        let message = said.unwrap_err().message;
        assert!(message.contains("does not go on the command line") && !message.to_uppercase().contains("EFGH"), "{message}");
        assert!(asked.is_empty());
    }
    assert!(run(&["link", "https://studio:4000"], "").0.is_err());
}

#[test]
fn several_environments_come_from_a_file_and_one_that_failed_fails_the_command() {
    let root = tempfile::tempdir().unwrap();
    let text = format!("https://a:1 {CODE}\n");
    std::fs::write(root.path().join("links"), &text).unwrap();
    let report = json!({"ok": false, "summary": "0 of 1 linked.", "reports": [{"line": 1, "outcome": "code-refused"}]});
    let (said, asked) = environment(Ok(report.clone()), root.path(), &["link", "--from", "links"], "");
    assert_eq!(said, Ok(Said { out: "Line 1: code-refused\n0 of 1 linked.".into(), code: 1, ..Said::default() }));
    assert_eq!(asked, [json!({"action": "link-several", "text": text, "access": "ask"})]);
    assert_eq!(environment(Ok(report.clone()), root.path(), &["link", "--from", "-", "--json"], &text).0.unwrap().out, report.to_string());
}

#[test]
fn environments_are_listed_with_how_they_answer_unlinked_and_named() {
    let root = tempfile::tempdir().unwrap();
    let links = json!([{"id": "l1", "environmentId": "e1", "label": "Studio", "status": "unreachable", "access": "ask", "urls": ["https://a:1", "https://b:1"], "expiresAt": "2027-02-01T00:00:00Z", "lastError": "It did not answer."}]);
    let run = |answer: &Value, args: &[&str]| environment(Ok(answer.clone()), root.path(), args, "").0.unwrap().out;
    assert_eq!(run(&links, &["list"]), "Studio (e1)\n  unreachable, access ask, expires 2027-02-01T00:00:00Z\n  https://a:1, https://b:1\n  last error: It did not answer.");
    assert_eq!(run(&links, &["list", "--json"]), links.to_string());
    assert_eq!(run(&json!([]), &["list"]), "No linked environments.");
    let gone = json!({"id": "l1", "label": "Studio", "there": "ended"});
    assert_eq!(run(&gone, &["unlink", "Studio"]), "Forgot Studio and ended the link there.");
    assert_eq!(run(&gone, &["unlink", "Studio", "--json"]), gone.to_string());
    assert_eq!(run(&Value::Null, &["name", "Render box"]), "Renamed this environment to Render box.");
    assert_eq!(run(&Value::Null, &["name"]), "Render box");
    assert_eq!(run(&Value::Null, &["name", "--json"]), json!({"name": "Render box", "custom": true}).to_string());
    assert!(environment(Ok(Value::Null), root.path(), &["name", "X", "--reset"], "").0.is_err());
    let refused = environment(Err("The policy turns linked environments off on this computer."), root.path(), &["link", "https://a:1"], CODE).0;
    assert_eq!(refused.unwrap_err().message, "The policy turns linked environments off on this computer.");
}
