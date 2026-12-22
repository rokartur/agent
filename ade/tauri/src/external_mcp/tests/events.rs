//! EXT-03: the Events extension (SEP-3415) by poll and by push. A client's feed is the milestone stream the gate
//! gives that client, kept here up to a thousand deep.

use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::*;

pub fn turn_end() -> Value {
    json!({"type": "turn_end", "stop_reason": "end_turn"})
}

pub fn poll(bench: &Bench, token: &str, params: Value) -> Value {
    let answer = bench.rpc(token, "events/poll", params);
    assert!(answer.get("error").is_none(), "{answer}");
    answer["result"].clone()
}

/// The cursor of "from now", which also opens the client's feed.
pub fn start(bench: &Bench, token: &str, name: &str) -> String {
    let first = poll(bench, token, json!({"name": name, "cursor": null}));
    assert_eq!((first["events"].clone(), first["truncated"].as_bool(), first["hasMore"].as_bool()), (json!([]), Some(false), Some(false)));
    first["cursor"].as_str().unwrap().to_string()
}

/// Polls until `count` events arrived since `cursor`.
pub fn settled(bench: &Bench, token: &str, name: &str, cursor: &str, count: usize) -> Value {
    eventually("the events reach the feed", || {
        Some(poll(bench, token, json!({"name": name, "cursor": cursor, "maxEvents": 1000}))).filter(|polled| polled["events"].as_array().unwrap().len() >= count)
    })
}

#[test]
fn the_event_types_are_listed_with_how_each_is_delivered() {
    let bench = bench();
    let token = bench.fake.paired(READ);
    let listed = bench.rpc(&token, "events/list", json!({}))["result"].clone();
    let events = listed["events"].as_array().unwrap();
    assert_eq!(events.iter().map(|event| event["name"].as_str().unwrap()).collect::<Vec<_>>(), ["thread.run_settled", "thread.needs_input", "thread.input_resolved"]);
    for event in events {
        assert_eq!(event["delivery"], json!(["poll", "push"]), "no webhook until the owner allows one");
        assert_eq!(event["inputSchema"]["type"], "object");
        assert_eq!(event["payloadSchema"]["type"], "object");
        assert!(event["description"].as_str().unwrap().len() > 10);
    }
    assert_eq!(listed["resultType"], "complete");
    bench.shared.set_webhooks(true).unwrap();
    assert_eq!(bench.rpc(&token, "events/list", json!({}))["result"]["events"][0]["delivery"], json!(["poll", "push", "webhook"]));
}

#[test]
fn a_poll_from_now_returns_a_cursor_and_the_next_returns_what_happened_since() {
    let bench = bench();
    let token = bench.fake.paired(READ);
    let cursor = start(&bench, &token, "thread.run_settled");
    bench.fake.publish("s1", 7, turn_end());
    bench.fake.publish("s1", 8, json!({"type": "title", "title": "Not a milestone of this kind"}));
    let polled = settled(&bench, &token, "thread.run_settled", &cursor, 1);
    let events = polled["events"].as_array().unwrap();
    assert_eq!(events.len(), 1);
    let id = "s1:7:thread.run_settled";
    assert_eq!(events[0]["eventId"], format!("evt_{}", &base64url(&sha256(id))[..22]), "the same id in every delivery mode");
    assert_eq!(events[0]["name"], "thread.run_settled");
    assert_eq!(events[0]["timestamp"], "2027-01-15T08:00:00.000Z");
    assert_eq!(
        events[0]["data"],
        json!({"id": id, "type": "thread.run_settled", "occurredAt": "2027-01-15T08:00:00.000Z", "projectId": null, "threadId": "s1", "parentThreadId": null, "isSubagentChild": false, "outcome": "completed", "stopReason": "end_turn"})
    );
    assert_eq!((polled["truncated"].as_bool(), polled["hasMore"].as_bool(), polled["nextPollMs"].as_u64()), (Some(false), Some(false), Some(5000)));
    let next = polled["cursor"].as_str().unwrap();
    assert_eq!(events[0]["cursor"], next, "an event's cursor is where the next poll starts");
    assert_ne!(next, cursor);
    // Nothing new: the same cursor comes back, and nothing is said twice.
    let quiet = poll(&bench, &token, json!({"name": "thread.run_settled", "cursor": next}));
    assert_eq!((quiet["events"].clone(), quiet["cursor"].as_str()), (json!([]), Some(next)));
    assert_eq!(bench.fake.feeds(), 1, "one stream of the gate per client, however often it polls");
    // An outcome is the turn's: a cancelled turn, and one a crash left open.
    bench.fake.publish("s2", 3, json!({"type": "turn_end", "stop_reason": "cancelled"}));
    bench.fake.publish("s2", 9, json!({"type": "turn_end", "stop_reason": "aborted"}));
    let more = settled(&bench, &token, "thread.run_settled", next, 2);
    assert_eq!(more["events"].as_array().unwrap().iter().map(|event| event["data"]["outcome"].as_str().unwrap()).collect::<Vec<_>>(), ["cancelled", "failed"]);
}

#[test]
fn a_buffer_that_overflowed_says_so() {
    // EXT-03's edge: the feed keeps a thousand milestones, and a reader who fell further behind is told.
    let bench = bench();
    let token = bench.fake.paired(READ);
    let cursor = start(&bench, &token, "thread.run_settled");
    for n in 0..1005 {
        bench.fake.publish(&format!("t{n}"), 1, turn_end());
    }
    let late = eventually("the feed took all of them", || {
        Some(poll(&bench, &token, json!({"name": "thread.run_settled", "cursor": cursor, "maxEvents": 1000})))
            .filter(|polled| polled["events"].as_array().unwrap().last().is_some_and(|event| event["data"]["threadId"] == "t1004"))
    });
    assert_eq!(late["truncated"], true, "five were dropped, and the answer says events are missing");
    let events = late["events"].as_array().unwrap();
    assert_eq!((events.len(), events[0]["data"]["threadId"].as_str()), (1000, Some("t5")), "what is still kept is replayed");
    // A reader that keeps up is not told anything is missing, and reads a page at a time.
    let page = poll(&bench, &token, json!({"name": "thread.run_settled", "cursor": events[899]["cursor"], "maxEvents": 60}));
    assert_eq!((page["truncated"].as_bool(), page["events"].as_array().unwrap().len(), page["hasMore"].as_bool()), (Some(false), 60, Some(true)));
    let rest = poll(&bench, &token, json!({"name": "thread.run_settled", "cursor": page["cursor"]}));
    assert_eq!((rest["events"].as_array().unwrap().len(), rest["hasMore"].as_bool()), (40, Some(false)));
    assert_eq!(poll(&bench, &token, json!({"name": "thread.run_settled", "cursor": cursor}))["events"].as_array().unwrap().len(), 100, "a hundred at a time unless more are asked for");
    // Negative: a cursor of another start of the app, or one that is no cursor, is not trusted to mean "nothing missed".
    for stale in ["zzzz.3", "nonsense", "", &format!("{}.999999", cursor.split_once('.').unwrap().0)] {
        let polled = poll(&bench, &token, json!({"name": "thread.run_settled", "cursor": stale, "maxEvents": 1000}));
        assert_eq!((polled["truncated"].as_bool(), polled["events"].as_array().unwrap().len()), (Some(true), 1000), "{stale}");
    }
}

#[test]
fn a_feed_the_gate_ended_for_falling_behind_is_reopened_and_says_events_are_missing() {
    let bench = bench();
    let token = bench.fake.paired(READ);
    let cursor = start(&bench, &token, "thread.run_settled");
    bench.fake.publish("s1", 1, turn_end());
    let cursor = settled(&bench, &token, "thread.run_settled", &cursor, 1)["cursor"].as_str().unwrap().to_string();
    bench.fake.lag();
    // The feed can end while a poll is being answered. That poll tells of the gap, and the next one opens the feed again.
    let after = eventually("the gap is told and the feed is open again", || {
        let polled = poll(&bench, &token, json!({"name": "thread.run_settled", "cursor": cursor}));
        (polled["truncated"] == true && bench.fake.feeds() == 1).then_some(polled)
    });
    assert_eq!(after["events"], json!([]));
    bench.fake.publish("s1", 5, turn_end());
    let next = settled(&bench, &token, "thread.run_settled", after["cursor"].as_str().unwrap(), 1);
    assert_eq!(next["truncated"], false, "told once, at the gap");
}

#[test]
fn a_question_or_an_approval_is_an_event_and_so_is_its_answer() {
    let bench = bench();
    let token = bench.fake.paired(READ);
    let (asked, resolved) = (start(&bench, &token, "thread.needs_input"), start(&bench, &token, "thread.input_resolved"));
    bench.fake.publish("s1", 2, json!({"type": "permission", "request": 41, "title": "Run rm -rf build", "options": [], "tool": {"command": "rm -rf build"}}));
    bench.fake.publish("s1", 3, json!({"type": "question", "request": "q1", "message": "Which branch holds the secret plan?", "schema": {}}));
    bench.fake.publish("s1", 4, json!({"type": "answered", "request": 41, "answer": {"id": "allow"}}));
    bench.fake.publish("s1", 5, json!({"type": "answered", "request": "q1", "answer": null}));
    let needs = settled(&bench, &token, "thread.needs_input", &asked, 2);
    let needs: Vec<&Value> = needs["events"].as_array().unwrap().iter().map(|event| &event["data"]).collect();
    assert_eq!((needs[0]["kind"].as_str(), needs[0]["requestId"].as_str()), (Some("approval"), Some("41")));
    assert_eq!((needs[1]["kind"].as_str(), needs[1]["requestId"].as_str()), (Some("user_input"), Some("q1")));
    let text = needs[0].to_string() + &needs[1].to_string();
    assert!(!text.contains("rm -rf") && !text.contains("secret plan"), "an event says that something waits, never what it says: {text}");
    let done = settled(&bench, &token, "thread.input_resolved", &resolved, 2);
    let done: Vec<&Value> = done["events"].as_array().unwrap().iter().map(|event| &event["data"]).collect();
    assert_eq!((done[0]["kind"].as_str(), done[0]["resolution"].as_str()), (Some("approval"), Some("resolved")));
    assert_eq!((done[1]["kind"].as_str(), done[1]["resolution"].as_str()), (Some("user_input"), Some("cancelled")));
}

#[test]
fn a_poll_is_narrowed_by_thread_project_and_age() {
    let bench = bench();
    let token = bench.fake.paired(READ);
    let cursor = start(&bench, &token, "thread.run_settled");
    bench.fake.publish("s1", 1, turn_end());
    bench.fake.advance(120_000);
    bench.fake.publish("s2", 1, turn_end());
    bench.fake.publish("s3", 1, turn_end());
    settled(&bench, &token, "thread.run_settled", &cursor, 3);
    let threads = |polled: &Value| polled["events"].as_array().unwrap().iter().map(|event| event["data"]["threadId"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    let named = poll(&bench, &token, json!({"name": "thread.run_settled", "cursor": cursor, "arguments": {"threadIds": ["s1", "s3"]}}));
    assert_eq!((threads(&named), named["truncated"].as_bool()), (vec!["s1".to_string(), "s3".to_string()], Some(false)));
    bench.fake.answers("sidebar", json!({"groups": [{"title": "/work/app", "kind": {"kind": "project", "label": "app", "monogram": null, "pinned": false, "hidden": false}, "rows": [{"id": "s2", "project": "/work/app"}, {"id": "s3", "project": "/work/site"}]}], "notices": []}));
    let project = poll(&bench, &token, json!({"name": "thread.run_settled", "cursor": cursor, "arguments": {"projectIds": ["/work/app"]}}));
    assert_eq!(threads(&project), ["s2"]);
    assert_eq!(project["events"][0]["data"]["projectId"], "/work/app");
    // What is older than asked for is left out, and the answer says events were left out.
    let recent = poll(&bench, &token, json!({"name": "thread.run_settled", "cursor": cursor, "maxAgeMs": 60_000}));
    assert_eq!((threads(&recent), recent["truncated"].as_bool()), (vec!["s2".to_string(), "s3".to_string()], Some(true)));
    // Negative: arguments that are not read, a name that is no event, a limit past the buffer.
    for (params, code) in [
        (json!({"name": "thread.run_settled", "arguments": {"unknown": 1}}), -32602),
        (json!({"name": "thread.run_settled", "arguments": {"threadIds": "s1"}}), -32602),
        (json!({"name": "thread.run_settled", "maxEvents": 0}), -32602),
        (json!({"name": "thread.run_settled", "maxEvents": 1001}), -32602),
        (json!({"name": "thread.run_settled", "cursor": 4}), -32602),
        (json!({}), -32602),
        (json!({"name": "workflow.run_started"}), -32023),
        (json!({"name": "thread.guest_request"}), -32023),
    ] {
        let answer = bench.rpc(&token, "events/poll", params.clone());
        assert_eq!(answer["error"]["code"], code, "{params}: {answer}");
        if code == -32023 {
            assert_eq!(answer["error"]["data"]["kind"], "event");
        }
    }
    let mismatch = bench.rpc_raw(&token, &[("mcp-name", "thread.needs_input")], &json!({"jsonrpc": "2.0", "id": 1, "method": "events/poll", "params": {"name": "thread.run_settled"}}));
    assert_eq!((mismatch.status, json_of(&mismatch)["error"]["code"].as_i64()), (400, Some(-32020)));
}

#[test]
fn events_need_the_permission_to_read_and_end_with_the_client() {
    let bench = bench();
    let nobody = bench.fake.paired(&["diagnostics:read"]);
    let refused = bench.rpc(&nobody, "events/poll", json!({"name": "thread.run_settled"}));
    assert_eq!(refused["error"]["code"], -32024, "{refused}");
    assert_eq!(bench.fake.feeds(), 0);
    let token = bench.fake.paired(READ);
    let cursor = start(&bench, &token, "thread.run_settled");
    bench.fake.revoke(&token);
    let gone = bench.rpc_raw(&token, &[], &json!({"jsonrpc": "2.0", "id": 1, "method": "events/poll", "params": {"name": "thread.run_settled", "cursor": cursor}}));
    assert_eq!(gone.status, 401, "revoked with the call");
    eventually("the feed is dropped", || (bench.shared.view(bench.fake.now()).feeds == 0).then_some(()));
}

/// A connection the stream is written to.
#[derive(Clone, Default)]
struct Pipe {
    written: Arc<Mutex<Vec<u8>>>,
    closed: Arc<AtomicBool>,
}

impl Write for Pipe {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(std::io::ErrorKind::BrokenPipe.into());
        }
        self.written.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Pipe {
    /// The JSON-RPC messages written so far.
    fn messages(&self) -> Vec<Value> {
        let text = String::from_utf8(self.written.lock().unwrap().clone()).unwrap();
        text.split("\n\n").filter_map(|frame| frame.lines().find_map(|line| line.strip_prefix("data: "))).map(|data| serde_json::from_str(data).unwrap()).collect()
    }

    fn until(&self, what: &str, count: usize) -> Vec<Value> {
        eventually(what, || Some(self.messages()).filter(|messages| messages.len() >= count))
    }
}

fn stream(bench: &Bench, token: &str, params: Value) -> (Pipe, std::thread::JoinHandle<()>) {
    let bearer = format!("Bearer {token}");
    let message = json!({"jsonrpc": "2.0", "id": "sub-1", "method": "events/stream", "params": params});
    let answer = bench.send("POST", "/mcp", &[("authorization", &bearer), ("accept", "text/event-stream")], message.to_string().as_bytes());
    let Answer::Stream { content_type, write, .. } = answer else { panic!("not a stream") };
    assert_eq!(content_type, "text/event-stream");
    let pipe = Pipe::default();
    let mut out = pipe.clone();
    (pipe, std::thread::spawn(move || write(&mut out)))
}

#[test]
fn a_stream_says_it_is_active_then_sends_events_and_heartbeats_until_the_client_is_revoked() {
    let bench = bench();
    let token = bench.fake.paired(READ);
    let (pipe, writer) = stream(&bench, &token, json!({"name": "thread.run_settled", "cursor": null, "heartbeatMs": 10}));
    let active = pipe.until("active", 1)[0].clone();
    assert_eq!(active["method"], "notifications/events/active");
    assert_eq!((active["params"]["truncated"].as_bool(), active["params"]["heartbeatMs"].as_u64()), (Some(false), Some(1000)), "a heartbeat is at least a second apart");
    assert_eq!(active["params"]["_meta"]["io.modelcontextprotocol/subscriptionId"], "sub-1");
    assert!(active.get("id").is_none(), "a notification");
    bench.fake.publish("s1", 7, turn_end());
    let event = pipe.until("the event", 2)[1].clone();
    assert_eq!(event["method"], "notifications/events/event");
    assert_eq!((event["params"]["name"].as_str(), event["params"]["data"]["threadId"].as_str()), (Some("thread.run_settled"), Some("s1")));
    assert_eq!(event["params"]["_meta"]["io.modelcontextprotocol/subscriptionId"], "sub-1");
    // Quiet for a heartbeat's time: the stream says where it stands.
    bench.fake.advance(1000);
    let beat = pipe.until("a heartbeat", 3)[2].clone();
    assert_eq!((beat["method"].as_str(), beat["params"]["cursor"].as_str()), (Some("notifications/events/heartbeat"), event["params"]["cursor"].as_str()));
    // The owner revokes the client: the stream ends, and says why.
    bench.fake.revoke(&token);
    let last = pipe.until("the end", 5);
    assert_eq!(last[3]["method"], "notifications/events/terminated");
    assert_eq!((last[3]["params"]["error"]["code"].as_i64(), last[3]["params"]["error"]["message"].as_str()), (Some(-32024), Some("Access revoked")));
    assert_eq!((last[4]["id"].as_str(), last[4]["result"]["resultType"].as_str()), (Some("sub-1"), Some("complete")), "the request is answered last");
    writer.join().unwrap();
}

#[test]
fn a_stream_resumes_from_a_cursor_reports_a_gap_and_ends_when_the_client_leaves() {
    let bench = bench();
    let token = bench.fake.paired(READ);
    let cursor = start(&bench, &token, "thread.run_settled");
    for n in 0..3 {
        bench.fake.publish(&format!("s{n}"), 1, turn_end());
    }
    settled(&bench, &token, "thread.run_settled", &cursor, 3);
    let (pipe, writer) = stream(&bench, &token, json!({"name": "thread.run_settled", "cursor": cursor, "arguments": {"threadIds": ["s0", "s2"]}}));
    let replayed = pipe.until("what was missed", 3);
    assert_eq!(replayed[0]["params"]["truncated"], false);
    assert_eq!(replayed[1..].iter().map(|message| message["params"]["data"]["threadId"].as_str().unwrap()).collect::<Vec<_>>(), ["s0", "s2"]);
    // The gate ends a feed that fell behind: the stream says events are missing rather than going quiet.
    bench.fake.lag();
    let gap = pipe.until("the gap", 4)[3].clone();
    assert_eq!((gap["method"].as_str(), gap["params"]["truncated"].as_bool()), (Some("notifications/events/active"), Some(true)));
    // The client closes the connection: the writer stops at its next write and takes no slot.
    pipe.closed.store(true, Ordering::SeqCst);
    bench.fake.advance(30_000);
    writer.join().unwrap();
    assert_eq!(bench.shared.view(bench.fake.now()).streams, 0);
    // Negative: a client holds two streams at most, and a stale cursor starts with a truncated notice.
    let (first, a) = stream(&bench, &token, json!({"name": "thread.needs_input"}));
    let (second, b) = stream(&bench, &token, json!({"name": "thread.needs_input", "cursor": "zzzz.1"}));
    first.until("active", 1);
    assert_eq!(second.until("active", 1)[0]["params"]["truncated"], true);
    let third = bench.rpc(&token, "events/stream", json!({"name": "thread.needs_input"}));
    assert_eq!((third["error"]["code"].as_i64(), third["error"]["data"]["limit"].as_str()), (Some(-32025), Some("streams")));
    for pipe in [&first, &second] {
        pipe.closed.store(true, Ordering::SeqCst);
    }
    bench.fake.advance(30_000);
    a.join().unwrap();
    b.join().unwrap();
}
