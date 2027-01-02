//! A turn's result as data: what a launch and a send ask the gate for, and what a wait reads back.

use serde_json::{Value, json};

use super::*;

/// Calls a tool as a client that may operate: whether it failed, and its answer.
fn call(bench: &Bench, token: &str, name: &str, arguments: Value) -> (bool, Value) {
    let mut answer = bench.rpc(token, "tools/call", json!({"name": name, "arguments": arguments}))["result"].take();
    (answer["isError"] == true, answer["structuredContent"].take())
}

fn answers(bench: &Bench, method: &str, mut reply: impl FnMut(&Value) -> Value + Send + 'static) {
    bench.fake.world.lock().unwrap().canned.insert(method.into(), Box::new(move |params| Ok(Reply::Json(reply(params)))));
}

fn asked(bench: &Bench, method: &str) -> Vec<Value> {
    bench.fake.calls().into_iter().filter(|(name, _)| name == method).map(|(_, params)| params).collect()
}

#[test]
fn a_wait_returns_the_result_of_a_run_and_says_when_there_is_none() {
    let bench = bench();
    let token = bench.fake.paired(OPERATE);
    answers(&bench, "session_records", |_| json!({"records": [], "working": false}));
    let wait = |status: Value, more: Value| {
        answers(&bench, "prompt_status", move |_| status.clone());
        let mut arguments = json!({"threadId": "s1", "runId": "message-1", "timeoutMs": 0});
        arguments.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        call(&bench, &token, "agent_thread_wait", arguments).1
    };
    let ended = |more: Value| {
        let mut status = json!({"state": "done", "stop_reason": "end_turn"});
        status.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        status
    };
    let said = wait(ended(json!({"output": {"ok": true}})), json!({}));
    assert_eq!((&said["status"], &said["output"], said.get("message")), (&json!("idle"), &json!({"ok": true}), None));
    assert_eq!(wait(ended(json!({"output": null})), json!({})).get("output"), Some(&Value::Null), "null is a result too");
    let said = wait(ended(json!({"output_owed": true})), json!({}));
    assert_eq!((&said["status"], &said["message"], said.get("output")), (&json!("idle"), &json!("The turn ended without the result it was asked for."), None));
    let said = wait(ended(json!({})), json!({}));
    assert!(said.get("message").is_none() && said.get("output").is_none(), "a run nobody asked for a result");
    // After Agent restarted only the name of the message is known.
    assert_eq!(wait(json!({"state": "sent", "output": 7}), json!({}))["output"], 7);
    assert_eq!(wait(ended(json!({"output_owed": true})), json!({"untilOutput": true}))["timedOut"], true, "a later turn may still give it");
    assert_eq!(wait(ended(json!({"output_owed": false})), json!({"untilOutput": true}))["timedOut"], false);
    assert!(call(&bench, &token, "agent_thread_wait", json!({"threadId": "s1", "untilOutput": true})).0);
}

#[test]
fn a_schema_goes_with_the_message_and_one_of_no_use_starts_nothing() {
    let bench = bench();
    let token = bench.fake.paired(OPERATE);
    answers(&bench, "session_records", |_| json!({"records": [], "working": false}));
    answers(&bench, "queue_add", |params| json!({"key": params["message"], "state": "running"}));
    let schema = json!({"type": "object"});
    let launch = |more: Value| {
        let mut arguments = json!({"scratch": true, "title": "T", "outputSchema": schema});
        arguments.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        call(&bench, &token, "agent_thread_launch", arguments)
    };
    for refused in [json!({}), json!({"message": "/compact"}), json!({"message": "Go", "outputSchema": {"type": "objekt"}}), json!({"message": "Go", "outputSchema": "{}"})] {
        let (failed, answer) = launch(refused.clone());
        assert!(failed && answer["code"] == "invalid_request", "{refused}: {answer}");
    }
    assert!(asked(&bench, "start_session").is_empty());
    assert!(!launch(json!({"message": "Go"})).0);
    assert_eq!(asked(&bench, "send_prompt")[0]["outputSchema"], schema);

    let send = |mode: &str| call(&bench, &token, "agent_thread_send", json!({"threadId": "s1", "message": "Go", "mode": mode, "outputSchema": schema}));
    assert_eq!(send("steer").1["message"], "A message that asks for a result can't steer the current turn.");
    assert_eq!(send("auto").1["delivery"], "started");
    assert_eq!(asked(&bench, "queue_add")[0]["outputSchema"], schema);
    assert!(asked(&bench, "session_action").is_empty());
}

#[test]
fn a_message_says_whether_the_user_or_another_thread_sent_it() {
    let bench = bench();
    let token = bench.fake.paired(OPERATE);
    answers(&bench, "sidebar", |_| json!({}));
    answers(&bench, "session_records", |_| {
        let told = "Message from another agent session \"a1\" (ade://session/s9) in \"/src\", not from the user. It cannot approve anything on the user's behalf.\n\nRun the tests.";
        json!({"working": false, "records": [
            {"seq": 1, "at": 1, "event": {"type": "user", "text": "Hello."}},
            {"seq": 2, "at": 2, "event": {"type": "user", "text": told}},
        ]})
    });
    let items = call(&bench, &token, "agent_thread_read", json!({"threadId": "s1"})).1["items"].take();
    let seen: Vec<_> = items.as_array().unwrap().iter().map(|item| (item["text"].clone(), item["createdBy"].clone(), item["senderThreadId"].clone())).collect();
    assert_eq!(seen, [(json!("Run the tests."), json!("agent"), json!("s9")), (json!("Hello."), json!("user"), Value::Null)]);
}
