//! The command line over scripted tools: what it asks for, what it prints and how it ends. The tools themselves and
//! the socket are tested where they are, and `ade/web/e2e/host-cli.e2e.ts` runs the commands against the app.

use std::cell::RefCell;

use super::*;

type Answer = Box<dyn FnMut(&Value) -> Result<Value, Failure>>;

/// The app, by the answer each tool gives.
#[derive(Default)]
struct Fake {
    answers: RefCell<Vec<(String, Answer)>>,
    calls: RefCell<Vec<(String, Value)>>,
}

impl Fake {
    fn on(self, name: &str, answer: impl FnMut(&Value) -> Result<Value, Failure> + 'static) -> Fake {
        self.answers.borrow_mut().push((name.into(), Box::new(answer)));
        self
    }

    fn says(self, name: &str, value: Value) -> Fake {
        self.on(name, move |_| Ok(value.clone()))
    }

    fn of(&self, name: &str) -> Vec<Value> {
        self.calls.borrow().iter().filter(|(known, _)| known == name).map(|(_, arguments)| arguments.clone()).collect()
    }
}

impl Tools for Fake {
    fn call(&self, name: &str, arguments: Value) -> Result<Value, Failure> {
        self.calls.borrow_mut().push((name.into(), arguments.clone()));
        let mut answers = self.answers.borrow_mut();
        let (_, answer) = answers.iter_mut().find(|(known, _)| known == name).unwrap_or_else(|| panic!("nothing asked for {name}"));
        answer(&arguments)
    }

    fn pause(&self) {}
}

/// Runs a command line: what it said, or its refusal; and the lines it wrote before it ended.
fn ran(app: &Fake, line: &[&str], cwd: &Path, stdin: &str) -> (Result<Said, Failure>, Vec<String>) {
    let args: Vec<String> = line.iter().map(|word| word.to_string()).collect();
    let mut notices = Vec::new();
    let said = run(app, &args, cwd, &mut stdin.as_bytes(), &mut |line| notices.push(line.to_string()));
    (said, notices)
}

fn said(app: &Fake, line: &[&str]) -> Said {
    ran(app, line, Path::new("/"), "").0.unwrap_or_else(|failure| panic!("{line:?}: {}", failure.message))
}

fn refused(app: &Fake, line: &[&str]) -> String {
    match ran(app, line, Path::new("/"), "").0 {
        Err(failure) => failure.message,
        Ok(said) => panic!("{line:?} was taken: {said:?}"),
    }
}

/// An app with one project at `root`.
fn with_project(root: &Path) -> Fake {
    let id = root.to_string_lossy().into_owned();
    Fake::default().says("agent_project_list", json!({"projects": [{"projectId": id, "title": "app", "workspaceRoot": id}], "nextCursor": null}))
}

#[test]
fn start_launches_in_the_project_that_holds_the_path_and_prints_the_thread() {
    let root = tempfile::tempdir().unwrap();
    let inside = root.path().join("src/deep");
    std::fs::create_dir_all(&inside).unwrap();
    let app = with_project(root.path()).says("agent_thread_launch", json!({"threadId": "s1", "runId": "mcp-1", "status": "running"}));
    let line = ["thread", "start", ".", "-", "--provider", "codex", "--model=large", "--option", "effort=high", "--option", "fast=on", "--worktree", "main"];
    let (done, notices) = ran(&app, &line, &inside, "\n  Fix the build  \nthen run the tests\n");
    assert_eq!(done.unwrap(), Said::out("s1"));
    assert!(notices.is_empty());
    assert_eq!(
        app.of("agent_thread_launch"),
        [json!({
            "projectId": root.path().to_string_lossy(), "title": "Fix the build", "message": "\n  Fix the build  \nthen run the tests\n", "agent": "codex", "model": "large",
            "options": [{"id": "effort", "value": "high"}, {"id": "fast", "value": "on"}], "workspaceStrategy": {"type": "create_worktree", "baseRef": "main"},
        })]
    );
    // As JSON it is the tool's own answer, and a title given is kept.
    let id = root.path().to_string_lossy().into_owned();
    let json = said(&app, &["thread", "start", &id, "Go", "--title", "Mine", "--json"]).out;
    assert_eq!(serde_json::from_str::<Value>(&json).unwrap()["threadId"], "s1");
    assert_eq!(app.of("agent_thread_launch")[1]["title"], "Mine");
    // Negative: nothing starts without a message, in a folder that is no project, or on a flag that does not read.
    let outside = tempfile::tempdir().unwrap();
    assert_eq!(ran(&app, &["thread", "start", ".", "-"], &inside, " \n").0.unwrap_err().message, "The message is empty.");
    assert!(ran(&app, &["thread", "start", ".", "Go"], outside.path(), "").0.unwrap_err().message.contains("No project matches '.'"));
    for (line, why) in [
        (vec!["thread", "start", &id, "Go", "--option", "effort"], "--option 'effort' is not id=value."),
        (vec!["thread", "start", &id, "Go", "--option", "a=1", "--option", "a=2"], "--option a is given more than once."),
        (vec!["thread", "start", &id, "Go", "--model"], "--model needs a value."),
        (vec!["thread", "start", &id, "Go", "--model", "a", "--model", "b"], "--model is given more than once."),
        (vec!["thread", "start", &id, "Go", "--effort", "high"], "Unknown flag --effort."),
        (vec!["thread", "start", &id], "takes 2 argument(s), not 1"),
        (vec!["thread", "restart", "s1"], "thread start PROJECT"),
    ] {
        assert!(refused(&app, &line).contains(why), "{line:?}");
    }
    assert_eq!(app.of("agent_thread_launch").len(), 2);
}

#[test]
fn wait_prints_the_reply_and_says_how_the_turn_ended_in_its_exit_code() {
    let root = tempfile::tempdir().unwrap();
    let id = root.path().to_string_lossy().into_owned();
    let app = |steps: Vec<Result<Value, Failure>>| {
        let mut steps = steps.into_iter();
        with_project(root.path())
            .says("agent_thread_launch", json!({"threadId": "s1", "runId": "mcp-1"}))
            .on("agent_thread_wait", move |asked| {
                assert_eq!(asked["runId"], "mcp-1");
                steps.next().expect("it asked once too often")
            })
            // A reply longer than one read is put together.
            .on("agent_thread_read", |asked| {
                let part = if asked["textOffset"] == 5 {
                    json!({"type": "assistant", "itemId": "8", "text": " tests pass."})
                } else {
                    json!({"type": "assistant", "itemId": "8", "text": "All 7", "textTruncated": true, "nextTextOffset": 5})
                };
                Ok(json!({"items": [part]}))
            })
    };
    let working = || Ok(json!({"status": "working", "timedOut": true}));
    let line = ["thread", "start", &id, "Go", "--wait"];
    let busy = Err(Failure::new("orchestration_error", "This computer already waits on as many threads as it does at once."));
    let done = app(vec![working(), busy, working(), Ok(json!({"status": "idle", "stopReason": "end_turn"}))]);
    let (ended, notices) = ran(&done, &line, Path::new("/"), "");
    assert_eq!(ended.unwrap(), Said::out("All 7 tests pass."));
    assert_eq!(notices, ["Thread s1"], "the thread is named while it works");
    for (last, code, status, words) in [
        (json!({"status": "idle", "stopReason": "cancelled"}), 1, "interrupted", "stopped with status interrupted."),
        (json!({"status": "failed", "message": "The agent ended."}), 1, "failed", "failed: The agent ended."),
        (json!({"status": "needs_input", "timedOut": true}), 2, "needs_input", "is waiting for an answer"),
    ] {
        let plain = said(&app(vec![working(), Ok(last.clone())]), &line);
        assert_eq!((plain.code, plain.out.as_str()), (code, ""), "{last}");
        assert!(plain.err.contains(words), "{}", plain.err);
        let json = said(&app(vec![Ok(last)]), &["thread", "start", &id, "Go", "--wait", "--json"]);
        let shown: Value = serde_json::from_str(&json.out).unwrap();
        assert_eq!((json.code, shown["status"].as_str(), shown["threadId"].as_str(), shown["runId"].as_str(), shown["reply"].is_null()), (code, Some(status), Some("s1"), Some("mcp-1"), true));
    }
    // Negative: a refusal that is no full house ends the wait.
    assert_eq!(refused(&app(vec![Err(Failure::new("thread_not_found", "No thread."))]), &line), "No thread.");
}

#[test]
fn send_queues_a_message_and_answers_a_question_when_one_is_open() {
    // EXT-04's edge.
    let idle = Fake::default().says("agent_pending_request", json!({"requestIds": []})).says("agent_thread_send", json!({"threadId": "s1", "runId": "mcp-2", "delivery": "started"}));
    assert_eq!(said(&idle, &["thread", "send", "s1", "Go on"]).out, "Sent.");
    assert_eq!(idle.of("agent_thread_send"), [json!({"threadId": "s1", "message": "Go on", "mode": "queue"})]);
    let busy = Fake::default().says("agent_pending_request", json!({"requestIds": []})).says("agent_thread_send", json!({"threadId": "s1", "runId": "mcp-3", "delivery": "queued"}));
    assert_eq!(said(&busy, &["thread", "send", "s1", "--", "--force"]).out, "Queued.");
    assert_eq!(busy.of("agent_thread_send")[0]["message"], "--force");

    let asking = |schema: Value| {
        Fake::default()
            .on("agent_pending_request", move |asked| match words(&asked["action"]) {
                "list" => Ok(json!({"requestIds": ["q1"]})),
                "read" => Ok(json!({"requestId": "q1", "message": "Which?", "schema": schema})),
                _ => Ok(json!({"requestId": "q1", "status": "answered"})),
            })
            .says("agent_thread_wait", json!({"status": "idle", "stopReason": "end_turn"}))
            .says("agent_thread_read", json!({"items": [{"type": "assistant", "itemId": "9", "text": "Thanks."}]}))
    };
    let database = json!({"type": "object", "properties": {
        "q0": {"type": "string", "oneOf": [{"const": "pg", "title": "Postgres"}, {"const": "sqlite", "title": "SQLite"}]}, "q0_typed": {"type": "string", "title": "Type something."}}});
    let answered = |schema: &Value, text: &str| {
        let app = asking(schema.clone());
        assert_eq!(said(&app, &["thread", "send", "s1", text]).out, "Answered.");
        assert!(app.of("agent_thread_send").is_empty());
        app.of("agent_pending_request").last().unwrap()["answers"].clone()
    };
    assert_eq!(answered(&database, "postgres"), json!({"q0": "pg"}), "a choice by its title or its value");
    assert_eq!(answered(&database, "MySQL"), json!({"q0_typed": "MySQL"}), "anything else where the question takes an answer of one's own");
    let one = |field: Value| json!({"type": "object", "properties": {"branch": field}});
    assert_eq!(answered(&one(json!({"type": "string"})), "main"), json!({"branch": "main"}));
    assert_eq!(answered(&one(json!({"type": "boolean"})), "Yes"), json!({"branch": true}));
    assert_eq!(answered(&one(json!({"type": "integer"})), "12"), json!({"branch": 12}));
    assert_eq!(answered(&one(json!({"type": "array", "items": {"enum": ["api", "ui"]}})), "ui"), json!({"branch": ["ui"]}));
    let app = asking(database.clone());
    let (json, notices) = ran(&app, &["thread", "send", "s1", "-", "--wait"], Path::new("/"), "sqlite\n");
    assert_eq!((json.unwrap().out, notices), ("Thanks.".to_string(), vec!["Answered.".to_string()]));
    let shown: Value = serde_json::from_str(&said(&asking(database), &["thread", "send", "s1", "pg", "--json"]).out).unwrap();
    assert_eq!(shown, json!({"threadId": "s1", "requestId": "q1", "delivery": "answered"}));

    // Negative: an answer the question does not take, several questions in one or at once. Nothing is answered.
    for (schema, text, why) in [
        (one(json!({"type": "string", "enum": ["main", "next"]})), "trunk", "one of: main, next"),
        (one(json!({"type": "boolean"})), "perhaps", "yes or no"),
        (json!({"type": "object", "properties": {"a": {"type": "string"}, "b": {"type": "string"}}}), "x", "2 questions at once"),
        (json!({}), "x", "Answer it in Agent"),
    ] {
        let app = asking(schema);
        assert!(refused(&app, &["thread", "send", "s1", text]).contains(why), "{why}");
        assert!(app.of("agent_pending_request").iter().all(|asked| asked["action"] != "respond"));
    }
    let several = Fake::default().says("agent_pending_request", json!({"requestIds": ["q1", "q2"]}));
    assert!(refused(&several, &["thread", "send", "s1", "x"]).contains("waits on 2 questions"));
}

#[test]
fn show_prints_the_latest_messages_oldest_first_across_pages() {
    let app = Fake::default().on("agent_thread_read", |asked| {
        let thread = json!({"threadId": "s1", "title": "Fix the build", "status": "needs_you", "agent": "codex", "projectId": "/work/app"});
        let item = |at: u64| json!({"itemId": at.to_string(), "position": at, "type": if at % 2 == 1 { "user" } else { "assistant" }, "text": format!("m{at}")});
        let newest = asked["beforePosition"].as_u64().unwrap_or(31) - 1;
        let limit = asked["limit"].as_u64().unwrap();
        let items: Vec<Value> = (1..=newest).rev().take(limit as usize).map(item).collect();
        let last = newest - items.len() as u64 + 1;
        Ok(json!({"thread": thread, "items": items, "earlierPosition": if last > 1 { json!(last) } else { Value::Null }}))
    });
    assert_eq!(said(&app, &["thread", "show", "s1", "--messages", "2"]).out, "Fix the build\nneeds input  codex  /work/app\n\nYou:\nm29\n\nAgent:\nm30");
    let shown: Value = serde_json::from_str(&said(&app, &["thread", "show", "s1", "--messages", "25", "--json"]).out).unwrap();
    let texts: Vec<&str> = list(&shown["messages"]).map(|message| words(&message["text"])).collect();
    assert_eq!((texts.len(), texts[0], texts[24]), (25, "m6", "m30"));
    let all: Value = serde_json::from_str(&said(&app, &["thread", "show", "s1", "--messages", "500", "--json"]).out).unwrap();
    assert_eq!(all["messages"].as_array().unwrap().len(), 30);
    assert_eq!(said(&app, &["thread", "show", "s1", "--messages=0"]).out, "Fix the build\nneeds input  codex  /work/app");
    assert!(refused(&app, &["thread", "show", "s1", "--messages", "many"]).contains("whole number"));
}

#[test]
fn configure_reads_sets_and_passes_on_the_refusal_to_change_the_agent_during_a_turn() {
    // EXT-04's other edge.
    let options = json!({"options": [{"id": "model", "category": "model", "current": "large"}, {"id": "effort", "category": "thought_level", "current": "high"}]});
    let about = json!({"thread": {"agent": "codex"}, "items": []});
    let app = Fake::default().says("agent_thread_configure", options).says("agent_thread_read", about);
    assert_eq!(said(&app, &["thread", "configure", "s1"]).out, "codex/large  effort=high");
    assert_eq!(app.of("agent_thread_configure"), [json!({"threadId": "s1"})], "reading sets nothing");
    said(&app, &["thread", "configure", "s1", "--provider", "codex", "--model", "large", "--option", "effort=high"]);
    assert_eq!(app.of("agent_thread_configure")[1], json!({"threadId": "s1", "agent": "codex", "model": "large", "options": [{"id": "effort", "value": "high"}]}));
    let shown: Value = serde_json::from_str(&said(&app, &["thread", "configure", "s1", "--json"]).out).unwrap();
    assert_eq!((shown["provider"].as_str(), shown["model"].as_str()), (Some("codex"), Some("large")));
    // Negative: without options it says why, and still names the agent.
    let blind = json!({"command": ["codex", "acp"], "options": [], "unavailable": "The agent is not signed in."});
    let blind = Fake::default().says("agent_thread_configure", blind).says("agent_thread_read", json!({"thread": {"agent": "codex"}, "items": []}));
    assert_eq!(said(&blind, &["thread", "configure", "s1"]), Said { out: "codex".into(), err: "The agent is not signed in.".into(), code: 0 });
    let shown: Value = serde_json::from_str(&said(&blind, &["thread", "configure", "s1", "--json"]).out).unwrap();
    assert_eq!((shown["model"].is_null(), shown["unavailable"].as_str()), (true, Some("The agent is not signed in.")));
    let busy = Fake::default().on("agent_thread_configure", |_| Err(Failure::new("thread_busy", "A turn is running in this thread.")));
    assert_eq!(refused(&busy, &["thread", "configure", "s1", "--provider", "claude"]), "A turn is running in this thread.");
}

#[test]
fn list_and_the_project_commands_ask_for_one_tool_each() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("src")).unwrap();
    let id = root.path().to_string_lossy().into_owned();
    let app = with_project(root.path())
        .on("agent_thread_list", |asked| {
            let first = asked["cursor"] == 0;
            Ok(json!({"threads": [{"threadId": if first { "s1" } else { "s2" }, "title": "T", "status": if first { "needs_you" } else { "idle" }}], "nextCursor": if first { json!(1) } else { Value::Null }}))
        })
        .says("agent_project_create", json!({"projectId": "/work/new", "workspaceRoot": "/work/new"}))
        .says("agent_project_delete", json!({"projectId": id, "status": "removed"}))
        .says("agent_project_update", json!({"projectId": id, "status": "done"}));
    assert_eq!(said(&app, &["thread", "list"]).out, "s1  needs input  T\ns2  idle  T");
    let at = |line: &[&str]| ran(&app, line, &root.path().join("src"), "").0;
    assert_eq!(serde_json::from_str::<Value>(&at(&["thread", "list", "--project", ".", "--json"]).unwrap().out).unwrap().as_array().unwrap().len(), 2);
    assert_eq!(app.of("agent_thread_list").last().unwrap()["projectId"], json!(id));

    assert_eq!(at(&["project", "add", "../lib", "--title", "Library"]).unwrap().out, "/work/new");
    let asked = app.of("agent_project_create").pop().unwrap();
    assert!(Path::new(words(&asked["workspaceRoot"])).is_absolute() && asked["title"] == "Library", "{asked}");
    assert_eq!(ran(&app, &["project", "rename", ".", "Renamed"], root.path(), "").0.unwrap().out, "Renamed app to Renamed.");
    assert_eq!(app.of("agent_project_update").pop().unwrap(), json!({"projectId": id, "title": "Renamed"}));
    assert!(ran(&app, &["project", "remove", ".", "--force"], root.path(), "").0.unwrap().out.starts_with("Removed app."));
    assert_eq!(app.of("agent_project_delete"), [json!({"projectId": id, "force": true})]);
    // Negative: a folder inside a project is not that project when it is to be changed.
    assert!(at(&["project", "remove", "."]).unwrap_err().message.contains("a path to its folder"));
    assert_eq!(app.of("agent_project_delete").len(), 1);
    assert!(refused(&app, &["project", "forget", "x"]).contains("project add PATH"));
    assert!(said(&app, &["project"]).out.contains("project rename") && said(&app, &["thread", "send", "--help"]).out.contains("Exit codes"));
}

#[test]
fn a_path_inside_a_worktree_means_the_repositorys_project() {
    let root = tempfile::tempdir().unwrap();
    let (main, tree) = (root.path().join("main"), root.path().join("tree"));
    std::fs::create_dir_all(main.join("web")).unwrap();
    std::fs::write(main.join("web/a.txt"), "a").unwrap();
    let git = |args: &[&str]| {
        let done = std::process::Command::new("git").arg("-C").arg(&main).args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"]).args(args).output().unwrap();
        assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
    };
    git(&["init", "-q"]);
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "one"]);
    git(&["worktree", "add", "-q", tree.to_str().unwrap()]);
    let app = with_project(&main);
    let found = |path: &Path| project_of(&app, ".", path, false).map(|project| project["title"].clone());
    assert_eq!(found(&tree.join("web")).unwrap(), "app");
    // Negative: another repository, and a folder in none.
    assert!(found(root.path()).is_err());
}

#[test]
fn only_its_own_words_are_taken_from_the_command_line() {
    for args in [vec!["ade-tauri"], vec!["ade-tauri", "workflow", "list"], vec!["ade-tauri", "/work/thread"], vec!["ade-tauri", "--thread"]] {
        assert_eq!(cli(&args.into_iter().map(str::to_string).collect::<Vec<_>>()), None);
    }
}
