//! EXT-05 and EXT-06: the tools an outside client gets, each a call of the gate's closed table and nothing else.

use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Value, json};

use super::*;
use crate::client_access::{Reply, Response, Scope};

fn names(bench: &Bench, token: &str, headers: &[(&str, &str)]) -> Vec<String> {
    let listed = json_of(&bench.rpc_raw(token, headers, &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"})));
    listed["result"]["tools"].as_array().unwrap().iter().map(|tool| tool["name"].as_str().unwrap().to_string()).collect()
}

fn row(id: &str, title: &str, status: &str, project: &str, section: &str, nested: bool) -> Value {
    json!({"id": id, "title": title, "cwd": project, "project": project, "project_label": "repo", "monogram": null, "ago": "5m", "status": status, "state": "", "agent": "claude", "section": section, "archived": false, "coordinator": false, "nested": nested, "children": 0})
}

fn sidebar(rows: Vec<Value>) -> Value {
    json!({"groups": [{"title": "Active", "kind": {"kind": "section", "section": "active"}, "rows": rows}], "notices": []})
}

fn transcript(working: bool, records: Vec<Value>) -> Value {
    json!({"records": records, "seen": null, "draft": "", "draft_attachments": [], "worktree_setup": [], "setup_status": null, "unallowed_agent": null, "served": false, "working": working, "enter_sends": true, "command": ["claude"]})
}

fn record(seq: u64, event: Value) -> Value {
    json!({"seq": seq, "at": NOW + seq, "event": event})
}

/// `session_records` as the app answers it: all the records, or those after `after`.
fn serve_transcript(bench: &Bench, working: bool, records: Vec<Value>) {
    bench.fake.can("session_records", move |params| {
        if params["id"] == "gone" {
            return Err(Response::error(404, "not_found", "no session gone"));
        }
        let after = params.get("after").and_then(Value::as_u64);
        let kept: Vec<Value> = records.iter().filter(|record| after.is_none_or(|after| record["seq"].as_u64().unwrap() > after)).cloned().collect();
        Ok(Reply::Json(transcript(working, kept)))
    });
}

#[test]
fn the_tools_listed_follow_what_the_client_was_paired_for() {
    let bench = bench();
    let (reader, operator) = (bench.fake.paired(READ), bench.fake.paired(OPERATE));
    let read = names(&bench, &reader, &[]);
    assert_eq!(
        read,
        [
            "agent_theme_read",
            "agent_thread_list",
            "agent_thread_read",
            "agent_thread_search",
            "agent_thread_wait",
            "agent_pending_request",
            "agent_thread_configure",
            "agent_project_list",
            "agent_project_read",
            "agent_worktree_list",
            "agent_queue",
            "agent_thread_transfer",
            "agent_environment_read"
        ]
    );
    let operate = names(&bench, &operator, &[]);
    for name in
        ["agent_thread_launch", "agent_thread_send", "agent_thread_interrupt", "agent_thread_update", "agent_thread_organize", "agent_attachment_prepare_upload", "agent_thread_send_attachments"]
    {
        assert!(operate.contains(&name.to_string()) && !read.contains(&name.to_string()), "{name} needs the permission to operate");
    }
    // Negative: nothing that acts as a thread inside the app, opens a page or a device, or asks for a secret.
    for name in &operate {
        for hidden in ["delegate", "secret", "html", "preview", "device", "worktree_status", "handoff", "submit_output", "schedule", "task_"] {
            assert!(!name.contains(hidden), "{name}");
        }
    }
    assert!(!operate.iter().any(|name| name == "tool_search" || name == "tool_call"), "a client that lists everything needs no search");
    assert!(!operate.iter().any(|name| name.contains("feedback")), "the app's feedback tool is listed only when the app has one");
    let listed = bench.rpc(&operator, "tools/list", json!({}));
    for tool in listed["result"]["tools"].as_array().unwrap() {
        assert_eq!(tool["inputSchema"]["type"], "object", "{}", tool["name"]);
        assert_eq!(tool["inputSchema"]["additionalProperties"], false, "{}: an argument this server does not read is refused, not dropped", tool["name"]);
        assert!(tool["description"].as_str().unwrap().len() > 20 && tool["title"].is_string());
        assert!(tool["annotations"]["readOnlyHint"].is_boolean() && tool["annotations"]["destructiveHint"].is_boolean());
    }
    let read_only = |name: &str| listed["result"]["tools"].as_array().unwrap().iter().find(|tool| tool["name"] == name).unwrap()["annotations"]["readOnlyHint"] == true;
    assert!(read_only("agent_thread_list") && !read_only("agent_thread_send"));
}

#[test]
fn a_tool_past_the_clients_scopes_is_refused_before_the_app_hears_of_it() {
    let bench = bench();
    let reader = bench.fake.paired(READ);
    for (name, arguments) in [
        ("agent_thread_send", json!({"threadId": "s1", "message": "hi"})),
        ("agent_thread_launch", json!({"title": "T", "scratch": true})),
        ("agent_thread_interrupt", json!({"threadId": "s1"})),
        ("agent_thread_organize", json!({"threadId": "s1", "action": "archive"})),
        ("agent_pending_request", json!({"threadId": "s1", "action": "respond", "requestId": "q1", "answers": {}})),
        ("agent_thread_configure", json!({"threadId": "s1", "option": {"id": "model", "value": "opus"}})),
        ("agent_thread_configure", json!({"threadId": "s1", "agent": "codex"})),
        ("agent_queue", json!({"threadId": "s1", "action": "cancel", "queuedRunId": "message-1"})),
        ("agent_thread_transfer", json!({"threadId": "s1", "action": "fork"})),
        ("agent_thread_force_stop", json!({"threadId": "s1"})),
        ("agent_attachment_discard", json!({"attachment": "/blobs/up/a.png"})),
        ("agent_project_create", json!({"workspaceRoot": "/work/new"})),
        ("agent_environment_preferences_update", json!({"newWorktreesStartFromOrigin": true})),
    ] {
        let (failure, is_error) = bench.tool(&reader, name, arguments);
        assert!(is_error, "{name}");
        assert_eq!(failure["code"], "capability_denied", "{name}: {failure}");
        assert!(failure["message"].as_str().unwrap().contains("Operate tasks"), "{name} names the permission to pair with");
    }
    assert!(bench.fake.calls().is_empty(), "the app was not asked");
}

#[test]
fn tools_that_act_as_a_thread_inside_the_app_do_not_exist_here() {
    // EXT-05's edge.
    let bench = bench();
    let operator = bench.fake.paired(&["orchestration:read", "orchestration:operate", "diagnostics:read", "filesystem:read"]);
    for name in [
        "delegate_task",
        "task_status",
        "task_cancel",
        "request_secret",
        "html_render",
        "html_preview",
        "preview_open",
        "preview_act",
        "device_open",
        "device_list",
        "create_threads",
        "schedule_task",
        "t3_worktree_handoff",
        "agent_worktree_handoff",
        "agent_worktree_status",
        "agent_thread_handoff",
        "agent_submit_output",
        "agent_thread_import",
        "t3_thread_list",
        "unknown",
    ] {
        let answer = bench.rpc(&operator, "tools/call", json!({"name": name, "arguments": {}}));
        assert_eq!(answer["error"]["code"], -32602, "{name}: {answer}");
        let through = bench.rpc(&operator, "tools/call", json!({"name": "tool_call", "arguments": {"name": name, "arguments": {}}}));
        assert_eq!(through["error"]["code"], -32602, "{name} through tool_call: {through}");
    }
    assert!(bench.fake.calls().is_empty());
    for bad in [json!({}), json!({"name": 4}), json!({"name": "agent_thread_list", "arguments": []})] {
        assert_eq!(bench.rpc(&operator, "tools/call", bad.clone())["error"]["code"], -32602, "{bad}");
    }
}

#[test]
fn thread_list_is_the_sidebar_a_client_may_see() {
    let bench = bench();
    let token = bench.fake.paired(READ);
    bench.fake.answers(
        "sidebar",
        sidebar(vec![
            row("s1", "Fix the build", "working", "/work/app", "active", false),
            row("s2", "Crew member", "idle", "/work/app", "active", true),
            row("s3", "Write docs", "needs_you", "/work/site", "pinned", false),
            row("s4", "Old", "done", "/work/site", "settled", false),
        ]),
    );
    let (listed, is_error) = bench.tool(&token, "agent_thread_list", json!({}));
    assert!(!is_error, "{listed}");
    assert_eq!(listed["total"], 3, "a row nested under another is a subagent's, listed only when asked");
    assert_eq!(
        listed["threads"][0],
        json!({"threadId": "s1", "projectId": "/work/app", "title": "Fix the build", "status": "working", "state": "", "agent": "claude", "section": "active", "archived": false, "updated": "5m", "isSubagent": false, "childCount": 0})
    );
    assert_eq!(listed["nextCursor"], Value::Null);
    let view = &bench.fake.calls_of("sidebar")[0]["view"];
    assert_eq!((view["by_project"].as_bool(), view["show_hidden"].as_bool(), view["show_archived"].as_bool()), (Some(false), Some(true), Some(false)));
    let (all, _) = bench.tool(&token, "agent_thread_list", json!({"includeSubagents": true, "limit": 2}));
    assert_eq!((all["total"].as_u64(), all["threads"].as_array().unwrap().len(), all["nextCursor"].as_u64()), (Some(4), 2, Some(2)));
    let (rest, _) = bench.tool(&token, "agent_thread_list", json!({"includeSubagents": true, "limit": 2, "cursor": 2}));
    assert_eq!((rest["threads"][0]["threadId"].as_str(), rest["nextCursor"].is_null()), (Some("s3"), true));
    let (some, _) = bench.tool(&token, "agent_thread_list", json!({"statuses": ["needs_you", "done"], "settled": false}));
    assert_eq!(some["threads"].as_array().unwrap().iter().map(|thread| thread["threadId"].as_str().unwrap()).collect::<Vec<_>>(), ["s3"]);
    // The filters the app applies itself are passed to it.
    bench.tool(&token, "agent_thread_list", json!({"projectId": "/work/site", "titleContains": "docs", "archived": true}));
    let view = bench.fake.calls_of("sidebar").last().unwrap()["view"].clone();
    assert_eq!((view["project"].as_str(), view["query"].as_str(), view["show_archived"].as_bool()), (Some("/work/site"), Some("docs"), Some(true)));
    // Negative: an argument that is not read is refused, as is a limit of nothing.
    for bad in [json!({"limit": 0}), json!({"unknown": 1}), json!({"statuses": ["sleeping"]}), json!({"cursor": -1})] {
        let (failure, is_error) = bench.tool(&token, "agent_thread_list", bad.clone());
        assert!(is_error && failure["code"] == "invalid_request", "{bad}: {failure}");
    }
    let (clamped, _) = bench.tool(&token, "agent_thread_list", json!({"limit": 5000}));
    assert_eq!(clamped["total"], 3, "a limit past the maximum is the maximum");
}

#[test]
fn thread_read_pages_the_transcript_and_cuts_long_text() {
    let bench = bench();
    let token = bench.fake.paired(READ);
    bench.fake.answers("sidebar", sidebar(vec![row("s1", "Fix the build", "done", "/work/app", "active", false)]));
    let long = "é".repeat(5000);
    serve_transcript(
        &bench,
        false,
        vec![
            record(1, json!({"type": "user", "text": "Fix the build", "attachments": []})),
            record(2, json!({"type": "turn_start"})),
            record(3, json!({"type": "thought", "text": "Looking"})),
            record(
                4,
                json!({"type": "tool_call", "id": "t1", "title": "cargo build", "kind": "execute", "status": "completed", "input": {"command": "cargo build"}, "content": [{"secret": "output"}]}),
            ),
            record(5, json!({"type": "agent_text", "text": "It was "})),
            record(6, json!({"type": "agent_text", "text": "a missing import."})),
            record(7, json!({"type": "turn_end", "stop_reason": "end_turn"})),
            record(8, json!({"type": "user", "text": long, "attachments": ["/blobs/a.png"]})),
        ],
    );
    let (read, is_error) = bench.tool(&token, "agent_thread_read", json!({"threadId": "s1"}));
    assert!(!is_error, "{read}");
    assert_eq!(read["thread"], json!({"threadId": "s1", "projectId": "/work/app", "title": "Fix the build", "status": "done", "working": false, "agent": "claude", "itemCount": 3}));
    let items = read["items"].as_array().unwrap();
    assert_eq!(items.iter().map(|item| item["position"].as_u64().unwrap()).collect::<Vec<_>>(), [8, 6, 1], "newest first, an answer sent in pieces is one item");
    assert_eq!((items[1]["type"].as_str(), items[1]["text"].as_str()), (Some("assistant"), Some("It was a missing import.")));
    assert_eq!((items[0]["textTruncated"].as_bool(), items[0]["text"].as_str().unwrap().chars().count(), items[0]["nextTextOffset"].as_u64()), (Some(true), 4000, Some(4000)));
    assert_eq!(items[0]["attachments"], json!(["a.png"]), "the name of a file, not where this computer keeps it");
    assert_eq!((read["hasMore"].as_bool(), read["earlierPosition"].is_null()), (Some(false), true));
    // The rest of a text that was cut.
    let (rest, _) = bench.tool(&token, "agent_thread_read", json!({"threadId": "s1", "itemId": "8", "textOffset": 4000, "maxCharsPerItem": 20000}));
    assert_eq!((rest["items"][0]["text"].as_str().unwrap().chars().count(), rest["items"][0]["textTruncated"].as_bool()), (1000, Some(false)));
    // Everything that happened, from the start, a page at a time.
    let (activity, _) = bench.tool(&token, "agent_thread_read", json!({"threadId": "s1", "view": "activity", "afterPosition": -1, "limit": 4}));
    let kinds: Vec<&str> = activity["items"].as_array().unwrap().iter().map(|item| item["type"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["user", "turn_start", "thought", "tool_call"]);
    assert_eq!((activity["hasMore"].as_bool(), activity["nextPosition"].as_u64()), (Some(true), Some(4)));
    assert_eq!(
        activity["items"][3],
        json!({"position": 4, "itemId": "4", "type": "tool_call", "at": NOW + 4, "title": "cargo build", "kind": "execute", "status": "completed", "text": null, "textTruncated": false}),
        "what a tool was, not what it read or wrote"
    );
    let (older, _) = bench.tool(&token, "agent_thread_read", json!({"threadId": "s1", "beforePosition": 6, "limit": 1}));
    assert_eq!((older["items"][0]["position"].as_u64(), older["earlierPosition"].is_null()), (Some(1), true));
    // Negative: a session a client may not see reads as one that does not exist.
    let (missing, is_error) = bench.tool(&token, "agent_thread_read", json!({"threadId": "gone"}));
    assert!(is_error);
    assert_eq!(missing["code"], "thread_not_found");
    for bad in [
        json!({}),
        json!({"threadId": ""}),
        json!({"threadId": "../x"}),
        json!({"threadId": "s1", "view": "raw"}),
        json!({"threadId": "s1", "afterPosition": -2}),
        json!({"threadId": "s1", "itemId": "x"}),
    ] {
        let (failure, is_error) = bench.tool(&token, "agent_thread_read", bad.clone());
        assert!(is_error && failure["code"] == "invalid_request", "{bad}: {failure}");
    }
}

#[test]
fn thread_send_starts_an_idle_session_and_steers_or_queues_a_working_one() {
    let bench = bench();
    let token = bench.fake.paired(OPERATE);
    let (sent, is_error) = bench.tool(&token, "agent_thread_send", json!({"threadId": "s1", "message": "Run the tests", "clientRequestId": "retry me once"}));
    assert!(!is_error, "{sent}");
    assert_eq!((sent["threadId"].as_str(), sent["delivery"].as_str(), sent["status"].as_str()), (Some("s1"), Some("started"), Some("running")));
    let prompt = bench.fake.calls_of("send_prompt")[0].clone();
    let key = prompt["key"].as_str().unwrap().to_string();
    assert_eq!(prompt, json!({"id": "s1", "text": "Run the tests", "key": key}));
    assert!(key.starts_with("mcp-") && key.len() <= 64 && key.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-'), "{key}");
    assert_eq!(sent["runId"], key);
    // The same request again is the same prompt: the gate runs it once.
    let (again, _) = bench.tool(&token, "agent_thread_send", json!({"threadId": "s1", "message": "Run the tests", "clientRequestId": "retry me once"}));
    assert_eq!(again["runId"], key);
    assert_eq!(bench.fake.calls_of("send_prompt")[1]["key"], key);
    // A turn is running: the gate says busy, and the message steers it instead.
    bench.fake.can("send_prompt", |_| Err(Response::error(409, "busy", "A turn runs in the session.")));
    let (steered, _) = bench.tool(&token, "agent_thread_send", json!({"threadId": "s1", "message": "Also lint"}));
    assert_eq!(steered["delivery"], "steered");
    assert_eq!(
        bench.fake.calls_of("session_action"),
        [json!({"id": "s1", "action": "steer", "text": "Also lint", "key": bench.fake.calls_of("send_prompt")[2]["key"]})],
        "under the name the prompt had"
    );
    // Queued, it waits on this computer under the name the client gets back.
    bench.fake.can("queue_add", |params| Ok(Reply::Json(json!({"key": params["message"], "session": "s1", "state": "queued", "held": false}))));
    let (queued, _) = bench.tool(&token, "agent_thread_send", json!({"threadId": "s1", "message": "Then commit", "mode": "queue"}));
    assert_eq!((queued["delivery"].as_str(), queued["status"].as_str()), (Some("queued"), Some("queued")));
    assert_eq!(bench.fake.calls_of("queue_add"), [json!({"id": "s1", "message": queued["runId"], "text": "Then commit"})]);
    assert_eq!(bench.fake.calls_of("session_action").len(), 1);
    // An agent that takes no message while it works gets it after the turn; asked to steer it, the app says why not.
    bench.fake.can("session_action", |_| Err(Response::error(409, "conflict", "This action requires an Agent CLI session.")));
    let (after, _) = bench.tool(&token, "agent_thread_send", json!({"threadId": "s1", "message": "Later"}));
    assert_eq!(after["delivery"], "queued");
    let (steer, is_error) = bench.tool(&token, "agent_thread_send", json!({"threadId": "s1", "message": "Now", "mode": "steer"}));
    assert!(is_error && steer["code"] == "conflict", "{steer}");
    // Negative: nothing but a message for the agent goes this way.
    let calls = bench.fake.calls().len();
    for bad in [
        json!({"threadId": "s1"}),
        json!({"threadId": "s1", "message": ""}),
        json!({"threadId": "s1", "message": "x", "mode": "restart"}),
        json!({"threadId": "s1", "message": "x", "mode": "command"}),
        json!({"threadId": "s1", "message": "x".repeat(120_001)}),
        json!({"threadId": "s1", "message": "x", "freshContext": true}),
    ] {
        let (failure, is_error) = bench.tool(&token, "agent_thread_send", bad);
        assert!(is_error && failure["code"] == "invalid_request", "{failure}");
    }
    assert_eq!(bench.fake.calls().len(), calls);
    bench.fake.can("send_prompt", |_| Err(Response::error(404, "not_found", "no session s9")));
    let (missing, is_error) = bench.tool(&token, "agent_thread_send", json!({"threadId": "s9", "message": "hi"}));
    assert!(is_error && missing["code"] == "thread_not_found", "{missing}");
}

#[test]
fn thread_launch_starts_one_session_for_one_client_request_id() {
    // EXT-06's edge.
    let bench = bench();
    let token = bench.fake.paired(OPERATE);
    bench.fake.answers("projects", json!([{"name": "app", "path": "/work/app"}]));
    bench.fake.answers("agents_on_path", json!([{"name": "claude", "command": ["claude-agent-acp"]}, {"name": "codex", "command": ["codex", "acp"]}]));
    let launch = json!({"projectId": "/work/app", "title": "Fix the build", "message": "Start with cargo check", "agent": "codex", "clientRequestId": "launch-2026-12-20/1"});
    let (first, is_error) = bench.tool(&token, "agent_thread_launch", launch.clone());
    assert!(!is_error, "{first}");
    assert_eq!((first["threadId"].as_str(), first["projectId"].as_str(), first["status"].as_str()), (Some("session-1"), Some("/work/app"), Some("running")));
    let (again, _) = bench.tool(&token, "agent_thread_launch", launch.clone());
    // The gate knows the message by its name, though the session's records do not have it: a session server's thread
    // reads as empty until the app is attached to it, which after a restart it is not.
    assert_eq!(again["threadId"], "session-1", "a retry finds the session it started");
    assert_eq!(again["runId"], first["runId"]);
    let starts = bench.fake.calls_of("start_session");
    assert_eq!(starts.len(), 2);
    assert_eq!(starts[0], starts[1], "the gate hears the same request and starts one session");
    let request = starts[0]["requestId"].as_str().unwrap();
    assert_eq!(starts[0], json!({"command": ["codex", "acp"], "cwd": "/work/app", "requestId": request, "title": "Fix the build"}));
    assert!((8..=64).contains(&request.len()) && request.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'), "{request}");
    let prompts = bench.fake.calls_of("send_prompt");
    assert_eq!(prompts, [json!({"id": "session-1", "text": "Start with cargo check", "key": request})], "and is sent one message");
    assert_eq!(bench.fake.calls_of("rename_session").len(), 0, "a title its owner gave it since is not written over");
    // Once the thread has a message, a retry only names it, whatever the gate remembers.
    bench.fake.answers("prompt_status", json!({"key": request, "session": "session-1", "state": "started"}));
    serve_transcript(&bench, false, vec![record(1, json!({"type": "user", "text": "Start with cargo check"}))]);
    let (late, _) = bench.tool(&token, "agent_thread_launch", launch.clone());
    assert_eq!((late["threadId"].as_str(), late["status"].as_str(), late["runId"].as_str()), (Some("session-1"), Some("idle"), Some(request)));
    assert_eq!(bench.fake.calls_of("send_prompt").len(), 1);
    serve_transcript(&bench, false, vec![]);
    // Negative: the thread is there without its message, as when Agent quit in between. Then the retry sends it.
    let (unsent, _) = bench.tool(&token, "agent_thread_launch", launch);
    assert_eq!((unsent["threadId"].as_str(), unsent["status"].as_str()), (Some("session-1"), Some("running")));
    assert_eq!(bench.fake.calls_of("send_prompt").len(), 2);
    bench.fake.forget("prompt_status");
    // The list finds the launch by the same id.
    bench.fake.answers("sidebar", sidebar(vec![row("session-1", "Fix the build", "working", "/work/app", "active", false), row("s9", "Other", "idle", "/work/app", "active", false)]));
    let (found, _) = bench.tool(&token, "agent_thread_list", json!({"clientRequestId": "launch-2026-12-20/1"}));
    assert_eq!(found["threads"].as_array().unwrap().iter().map(|thread| thread["threadId"].as_str().unwrap()).collect::<Vec<_>>(), ["session-1"]);
    let (none, _) = bench.tool(&token, "agent_thread_list", json!({"clientRequestId": "never launched"}));
    assert_eq!(none["total"], 0);
    // Another id is another session; a scratch session names no folder and runs the app's own agent.
    let (other, _) = bench.tool(&token, "agent_thread_launch", json!({"scratch": true, "title": "Scratch", "clientRequestId": "another"}));
    assert_eq!(other["threadId"], "session-2");
    let scratch = bench.fake.calls_of("start_session").last().unwrap().clone();
    assert_eq!((scratch["command"].clone(), scratch["cwd"].as_str()), (json!([]), Some("")));
    assert_eq!((other["runId"].is_null(), other["status"].as_str()), (true, Some("idle")), "no message, no turn");
    // Negative: a folder that is no project here, an agent that is not installed, a folder and scratch at once, neither.
    let calls = bench.fake.calls_of("start_session").len();
    for (bad, code) in [
        (json!({"projectId": "/etc", "title": "T"}), "invalid_request"),
        (json!({"projectId": "/work/app", "title": "T", "agent": "rm -rf"}), "provider_unavailable"),
        (json!({"projectId": "/work/app", "scratch": true, "title": "T"}), "invalid_request"),
        (json!({"title": "T"}), "target_required"),
        (json!({"scratch": true}), "invalid_request"),
        (json!({"scratch": true, "title": "T", "workspaceStrategy": {"type": "root"}}), "invalid_request"),
        (json!({"projectId": "/work/app", "title": "T", "workspaceStrategy": {"type": "worktree"}}), "invalid_request"),
        (json!({"projectId": "/work/app", "title": "T", "workspaceStrategy": {"type": "existing_worktree"}}), "invalid_request"),
        (json!({"projectId": "/work/app", "title": "T", "workspaceStrategy": {"type": "root", "baseRef": "main"}}), "invalid_request"),
        (json!({"projectId": "/work/app", "title": "T", "options": [{"id": "effort", "value": "low"}, {"id": "effort", "value": "high"}]}), "invalid_request"),
        (json!({"scratch": true, "title": "T", "runtimeMode": "full-access"}), "invalid_request"),
    ] {
        let (failure, is_error) = bench.tool(&token, "agent_thread_launch", bad.clone());
        assert!(is_error && failure["code"] == code, "{bad}: {failure}");
    }
    assert_eq!(bench.fake.calls_of("start_session").len(), calls, "nothing was started");
}

#[test]
fn pending_request_answers_a_question_and_never_approves_an_action() {
    let bench = bench();
    let token = bench.fake.paired(OPERATE);
    serve_transcript(
        &bench,
        true,
        vec![
            record(1, json!({"type": "question", "request": "q0", "message": "Old?", "schema": {}})),
            record(2, json!({"type": "answered", "request": "q0", "answer": {"choice": "yes"}})),
            record(3, json!({"type": "permission", "request": 41, "title": "Run rm -rf build", "options": [{"id": "allow", "name": "Allow"}], "tool": {"command": "rm -rf build"}})),
            record(4, json!({"type": "question", "request": "q1", "message": "Which branch?", "schema": {"type": "object", "properties": {"branch": {"type": "string"}}}})),
        ],
    );
    let (listed, _) = bench.tool(&token, "agent_pending_request", json!({"threadId": "s1", "action": "list"}));
    assert_eq!(listed, json!({"requestIds": ["q1"]}), "an approval is not listed, an answered question is over");
    let (read, _) = bench.tool(&token, "agent_pending_request", json!({"threadId": "s1", "action": "read", "requestId": "q1"}));
    assert_eq!(read, json!({"requestId": "q1", "message": "Which branch?", "schema": {"type": "object", "properties": {"branch": {"type": "string"}}}}));
    // Negative: the approval's id answers as an unknown one, whatever it is called with, and the app hears nothing.
    for request in ["41", "q0", "nope"] {
        for action in ["read", "respond"] {
            let (failure, is_error) = bench.tool(&token, "agent_pending_request", json!({"threadId": "s1", "action": action, "requestId": request, "answers": {"id": "allow"}}));
            assert!(is_error && failure["code"] == "invalid_request", "{request} {action}: {failure}");
        }
    }
    assert!(bench.fake.calls_of("answer").is_empty(), "no approval was given from outside");
    let (answered, is_error) = bench.tool(&token, "agent_pending_request", json!({"threadId": "s1", "action": "respond", "requestId": "q1", "answers": {"branch": "main"}}));
    assert!(!is_error, "{answered}");
    assert_eq!(bench.fake.calls_of("answer"), [json!({"id": "s1", "request": "q1", "answer": {"branch": "main"}})]);
    let (missing, is_error) = bench.tool(&token, "agent_pending_request", json!({"threadId": "s1", "action": "respond", "requestId": "q1"}));
    assert!(is_error && missing["code"] == "invalid_request", "an answer is required: {missing}");
}

#[test]
fn thread_configure_shows_the_options_and_never_sets_a_mode() {
    let bench = bench();
    let token = bench.fake.paired(OPERATE);
    let model =
        json!({"id": "model", "name": "Model", "category": "model", "current": "sonnet", "choices": [{"value": "sonnet", "name": "Sonnet"}, {"value": "opus", "name": "Opus"}], "via_mode": false});
    let mode = json!({"id": "mode", "name": "Mode", "category": "mode", "current": "default", "choices": [{"value": "default", "name": "Default"}, {"value": "bypassPermissions", "name": "Bypass"}], "via_mode": true});
    serve_transcript(
        &bench,
        false,
        vec![
            record(1, json!({"type": "config", "options": [{"id": "model", "category": "model", "current": "haiku", "choices": []}]})),
            record(2, json!({"type": "config", "options": [model, mode]})),
        ],
    );
    let (read, _) = bench.tool(&token, "agent_thread_configure", json!({"threadId": "s1"}));
    assert_eq!(read["command"], json!(["claude"]));
    assert_eq!(read["options"][0], json!({"id": "model", "name": "Model", "category": "model", "current": "sonnet", "choices": ["sonnet", "opus"], "settable": true}), "the latest the agent reported");
    assert_eq!(read["options"][1]["settable"], false);
    let (set, is_error) = bench.tool(&token, "agent_thread_configure", json!({"threadId": "s1", "option": {"id": "model", "value": "opus"}}));
    assert!(!is_error, "{set}");
    let sent = bench.fake.calls_of("set_option")[0].clone();
    assert_eq!((sent["id"].as_str(), sent["value"].as_str(), sent["option"]["id"].as_str()), (Some("s1"), Some("opus"), Some("model")));
    assert!(sent.get("confirmed").is_none(), "nothing is confirmed on the owner's behalf");
    // Negative: the permission mode is the owner's to choose, an unknown option or value is not passed on.
    for (option, word) in [(json!({"id": "mode", "value": "bypassPermissions"}), "mode"), (json!({"id": "model", "value": "gpt"}), "value"), (json!({"id": "effort", "value": "high"}), "option")] {
        let (failure, is_error) = bench.tool(&token, "agent_thread_configure", json!({"threadId": "s1", "option": option}));
        assert!(is_error && failure["code"] == "invalid_request" && failure["message"].as_str().unwrap().contains(word), "{failure}");
    }
    assert_eq!(bench.fake.calls_of("set_option").len(), 1);
}

#[test]
fn organize_update_and_interrupt_are_the_apps_own_actions() {
    let bench = bench();
    let token = bench.fake.paired(OPERATE);
    let filed = |action: &str| {
        let (done, is_error) = bench.tool(&token, "agent_thread_organize", json!({"threadId": "s1", "action": action}));
        assert!(!is_error, "{action}: {done}");
        bench.fake.calls_of("file_sessions").last().cloned()
    };
    assert_eq!(filed("pin").unwrap(), json!({"ids": ["s1"], "section": "pinned", "archived": false}));
    assert_eq!(filed("unpin").unwrap(), json!({"ids": ["s1"], "section": "active", "archived": false}));
    assert_eq!(filed("settle").unwrap(), json!({"ids": ["s1"], "section": "settled", "archived": false}));
    assert_eq!(filed("snooze").unwrap(), json!({"ids": ["s1"], "section": "snoozed", "archived": false}));
    assert_eq!(filed("archive").unwrap(), json!({"ids": ["s1"], "section": null, "archived": true}));
    assert_eq!(filed("unarchive").unwrap(), json!({"ids": ["s1"], "section": null, "archived": false}));
    bench.tool(&token, "agent_thread_organize", json!({"threadId": "s1", "action": "mark_unread"}));
    assert_eq!(bench.fake.calls_of("set_unread"), [json!({"ids": ["s1"], "unread": true})]);
    let (bad, is_error) = bench.tool(&token, "agent_thread_organize", json!({"threadId": "s1", "action": "delete"}));
    assert!(is_error && bad["code"] == "invalid_request");
    let (snooze, is_error) = bench.tool(&token, "agent_thread_organize", json!({"threadId": "s1", "action": "snooze", "snoozedUntil": "2027-01-01T00:00:00Z"}));
    assert!(is_error && snooze["code"] == "invalid_request", "a wake time is not something the app keeps: {snooze}");
    // Rename.
    let (renamed, _) = bench.tool(&token, "agent_thread_update", json!({"threadId": "s1", "action": "rename", "title": "  New title  "}));
    assert_eq!(renamed, json!({"threadId": "s1", "title": "New title"}));
    assert_eq!(bench.fake.calls_of("rename_session"), [json!({"id": "s1", "title": "New title"})]);
    let (bad, is_error) = bench.tool(&token, "agent_thread_update", json!({"threadId": "s1", "action": "regenerate_title"}));
    assert!(is_error && bad["code"] == "invalid_request");
    // Interrupt only what runs.
    serve_transcript(&bench, false, vec![]);
    let (idle, _) = bench.tool(&token, "agent_thread_interrupt", json!({"threadId": "s1"}));
    assert_eq!(idle, json!({"threadId": "s1", "status": "no_active_run"}));
    assert!(bench.fake.calls_of("cancel_turn").is_empty());
    serve_transcript(&bench, true, vec![]);
    let (stopped, _) = bench.tool(&token, "agent_thread_interrupt", json!({"threadId": "s1"}));
    assert_eq!(stopped["status"], "interrupt_requested");
    assert_eq!(bench.fake.calls_of("cancel_turn"), [json!({"id": "s1"})]);
}

#[test]
fn thread_wait_returns_when_the_turn_ends_or_the_time_is_up() {
    let bench = bench();
    let token = bench.fake.paired(READ);
    // The turn ends on the third look; each look moves the clock a second.
    let (clock, mut looks) = (bench.fake.clock.clone(), 0);
    bench.fake.can("session_records", move |_| {
        looks += 1;
        clock.fetch_add(1000, Ordering::SeqCst);
        let records = if looks >= 3 { vec![record(9, json!({"type": "turn_end", "stop_reason": "end_turn"}))] } else { vec![] };
        Ok(Reply::Json(transcript(looks < 3, records)))
    });
    let (done, is_error) = bench.tool(&token, "agent_thread_wait", json!({"threadId": "s1"}));
    assert!(!is_error, "{done}");
    assert_eq!(done, json!({"threadId": "s1", "runId": null, "status": "idle", "timedOut": false, "stopReason": "end_turn"}));
    // Negative: a turn that does not end is not waited on past the limit, which is capped.
    let clock = bench.fake.clock.clone();
    bench.fake.can("session_records", move |_| {
        clock.fetch_add(10_000, Ordering::SeqCst);
        Ok(Reply::Json(transcript(true, vec![record(3, json!({"type": "question", "request": "q1", "message": "?", "schema": {}}))])))
    });
    let before = bench.fake.now();
    let (waiting, _) = bench.tool(&token, "agent_thread_wait", json!({"threadId": "s1", "timeoutMs": 600_000}));
    assert_eq!((waiting["timedOut"].as_bool(), waiting["status"].as_str()), (Some(true), Some("needs_input")));
    assert_eq!(waiting["pendingQuestionRequestIds"], json!(["q1"]));
    assert!(bench.fake.now() - before <= 60_000, "45 seconds at most, whatever was asked");
    // With the run a send returned, the gate says how that prompt ended.
    serve_transcript(&bench, false, vec![]);
    bench.fake.answers("prompt_status", json!({"key": "mcp-abc", "session": "s1", "state": "failed", "message": "The agent ended."}));
    let (failed, _) = bench.tool(&token, "agent_thread_wait", json!({"threadId": "s1", "runId": "mcp-abc"}));
    assert_eq!((failed["status"].as_str(), failed["runId"].as_str(), failed["message"].as_str()), (Some("failed"), Some("mcp-abc"), Some("The agent ended.")));
}

#[test]
fn project_tools_read_the_projects_and_change_one_only_when_the_gate_offers_that() {
    let bench = bench();
    let token = bench.fake.paired(OPERATE);
    bench.fake.answers("projects", json!([{"name": "app", "path": "/work/app"}, {"name": "site", "path": "/work/site"}]));
    let (listed, _) = bench.tool(&token, "agent_project_list", json!({"limit": 1}));
    assert_eq!(listed, json!({"projects": [{"projectId": "/work/app", "title": "app", "workspaceRoot": "/work/app"}], "nextCursor": 1}));
    let (one, _) = bench.tool(&token, "agent_project_read", json!({"projectId": "/work/site"}));
    assert_eq!(one["title"], "site");
    let (missing, is_error) = bench.tool(&token, "agent_project_read", json!({"projectId": "/etc"}));
    assert!(is_error && missing["code"] == "invalid_request");
    // How a clone stands comes with the project it fetches.
    bench.fake.answers("project_clones", json!([{"path": "/work/site", "remote_url": "https://example.com/site.git", "phase": "running", "stage": "receiving", "percent": 40, "error": null}]));
    let (cloning, _) = bench.tool(&token, "agent_project_read", json!({"projectId": "/work/site"}));
    assert_eq!(cloning["clone"], json!({"status": "running", "stage": "receiving", "percent": 40, "error": null, "remoteUrl": "https://example.com/site.git"}));
    // Negative: what changes projects is not there for an app below full access, and says why when it is called.
    let changing = ["agent_project_create", "agent_project_update", "agent_project_delete", "agent_project_clone", "agent_environment_preferences_update"];
    let listed = names(&bench, &token, &[]);
    for name in changing {
        assert!(!listed.contains(&name.to_string()), "{name}");
        let (denied, is_error) = bench.tool(&token, name, json!({"projectId": "/work/app"}));
        assert!(is_error && denied["code"] == "capability_denied" && denied["message"].as_str().unwrap().contains("Full access"), "{name}: {denied}");
        let (found, _) = bench.tool(&token, "tool_search", json!({"query": name}));
        assert!(!found["tools"].as_array().unwrap().iter().any(|tool| tool["name"] == name), "{name} is found");
    }
    let full = bench.fake.paired_full();
    let listed = names(&bench, &full, &[]);
    assert!(changing.iter().all(|name| listed.contains(&name.to_string())), "{listed:?}");
    // A method the gate keeps back takes its tool with it.
    bench.fake.withhold("project_clone_start");
    assert_eq!(bench.rpc(&full, "tools/call", json!({"name": "agent_project_clone", "arguments": {}}))["error"]["code"], -32602);
}

#[test]
fn an_app_with_full_access_adds_renames_removes_and_clones_projects_and_sets_the_defaults() {
    let bench = bench();
    let token = bench.fake.paired_full();
    let done = |name: &str, arguments: Value| {
        let (value, is_error) = bench.tool(&token, name, arguments);
        assert!(!is_error, "{name}: {value}");
        value
    };
    bench.fake.answers("add_project", json!({"path": "/work/new", "created": true}));
    assert_eq!(
        done("agent_project_create", json!({"workspaceRoot": "/work/new", "createWorkspaceRootIfMissing": true, "title": "New"})),
        json!({"projectId": "/work/new", "workspaceRoot": "/work/new", "created": true})
    );
    assert_eq!(bench.fake.calls_of("add_project"), [json!({"path": "/work/new", "create": true, "title": "New"})]);
    bench.fake.answers("create_project", json!({"path": "/home/projects/my-app", "commit_error": null}));
    assert_eq!(done("agent_project_create", json!({"title": "My App"}))["projectId"], "/home/projects/my-app");
    assert_eq!(bench.fake.calls_of("create_project"), [json!({"title": "My App"})]);
    done("agent_project_update", json!({"projectId": "/work/new", "title": " Renamed ", "pinned": true}));
    assert_eq!(bench.fake.calls_of("set_project"), [json!({"path": "/work/new", "title": "Renamed", "pinned": true})]);
    bench.fake.answers("project_clone_start", json!({"path": "/work/lib", "remote_url": "https://example.com/lib.git", "phase": "running", "stage": "starting", "percent": null, "error": null}));
    let cloning = done("agent_project_clone", json!({"remoteUrl": "https://example.com/lib.git", "destination": "/work/lib"}));
    assert_eq!((cloning["projectId"].as_str(), cloning["clone"]["status"].as_str()), (Some("/work/lib"), Some("running")));
    // One with threads needs force, in the app's own words.
    bench
        .fake
        .can("remove_project", |params| if params["force"] == true { Ok(Reply::Json(Value::Null)) } else { Err(Response::error(409, "refused", "The project is not empty: it has 2 thread(s).")) });
    let (kept, is_error) = bench.tool(&token, "agent_project_delete", json!({"projectId": "/work/new"}));
    assert!(is_error && kept["code"] == "conflict" && kept["message"].as_str().unwrap().contains("not empty"), "{kept}");
    assert_eq!(done("agent_project_delete", json!({"projectId": "/work/new", "force": true})), json!({"projectId": "/work/new", "status": "removed"}));
    bench.fake.can("remove_project", |_| Err(Response::error(404, "not_found", "That project is not in the list.")));
    let (missing, is_error) = bench.tool(&token, "agent_project_delete", json!({"projectId": "/etc"}));
    assert!(is_error && missing["code"] == "invalid_request" && missing["message"].as_str().unwrap().contains("No project"), "{missing}");
    // The defaults: what is left out is not sent, and the answer is how they stand.
    bench
        .fake
        .answers("preferences_set", json!({"default_thread_env_mode": "worktree", "new_worktrees_start_from_origin": true, "background_activity": "balanced", "writing_style": "repo_conventions"}));
    let set = done("agent_environment_preferences_update", json!({"defaultThreadEnvMode": "worktree"}));
    assert_eq!(set, json!({"defaultThreadEnvMode": "worktree", "newWorktreesStartFromOrigin": true, "backgroundActivity": "balanced", "sourceControlWritingStyle": "repo_conventions"}));
    assert_eq!(bench.fake.calls_of("preferences_set"), [json!({"default_thread_env_mode": "worktree"})]);
    for (name, arguments) in [
        ("agent_project_create", json!({})),
        ("agent_project_update", json!({"projectId": "/work/new"})),
        ("agent_environment_preferences_update", json!({})),
        ("agent_project_delete", json!({"projectId": "/work/new", "force": "yes"})),
    ] {
        let (failure, is_error) = bench.tool(&token, name, arguments);
        assert!(is_error && failure["code"] == "invalid_request", "{name}: {failure}");
    }
}

#[test]
fn the_queue_tool_lists_reads_and_changes_what_waits() {
    let bench = bench();
    let (reader, token) = (bench.fake.paired(READ), bench.fake.paired(OPERATE));
    let long = "x".repeat(17_000);
    bench.fake.answers(
        "queue_list",
        json!([{"id": "message-1", "text": long, "at": NOW, "held": false, "error": ""}, {"id": "message-2", "text": "Then lint", "at": NOW, "held": true, "error": "The agent stopped."}]),
    );
    let (page, is_error) = bench.tool(&reader, "agent_queue", json!({"threadId": "s1", "action": "list", "limit": 1}));
    assert!(!is_error, "{page}");
    assert_eq!((page["nextCursor"].as_u64(), page["items"][0]["queuedRunId"].as_str(), page["items"][0]["truncated"].as_bool()), (Some(1), Some("message-1"), Some(true)));
    let (rest, _) = bench.tool(&reader, "agent_queue", json!({"threadId": "s1", "action": "list", "cursor": 1}));
    assert_eq!(rest, json!({"items": [{"queuedRunId": "message-2", "text": "Then lint", "truncated": false, "held": true, "error": "The agent stopped."}], "nextCursor": null}));
    let (read, _) = bench.tool(&reader, "agent_queue", json!({"threadId": "s1", "action": "read", "queuedRunId": "message-1"}));
    assert_eq!((read["text"].as_str().unwrap().len(), read["truncated"].as_bool()), (16_000, Some(true)));
    let act = |arguments: Value| {
        let (value, is_error) = bench.tool(&token, "agent_queue", arguments);
        assert!(!is_error, "{value}");
        value
    };
    act(json!({"threadId": "s1", "action": "edit", "queuedRunId": "message-1", "text": "Shorter"}));
    act(json!({"threadId": "s1", "action": "reorder", "queuedRunId": "message-2", "beforeRunId": "message-1"}));
    act(json!({"threadId": "s1", "action": "reorder", "queuedRunId": "message-2"}));
    act(json!({"threadId": "s1", "action": "cancel", "queuedRunId": "message-1"}));
    bench.fake.answers("queue_send", json!({"steered": true}));
    assert_eq!(act(json!({"threadId": "s1", "action": "promote_to_steer", "queuedRunId": "message-2"}))["status"], "steered");
    assert_eq!(bench.fake.calls_of("queue_edit"), [json!({"id": "s1", "message": "message-1", "text": "Shorter"})]);
    assert_eq!(bench.fake.calls_of("queue_move"), [json!({"id": "s1", "message": "message-2", "before": "message-1"}), json!({"id": "s1", "message": "message-2", "before": null})]);
    assert_eq!(bench.fake.calls_of("queue_cancel"), [json!({"id": "s1", "message": "message-1"})]);
    // Negative: one that left the queue, and a call that does not say which.
    bench.fake.can("queue_cancel", |_| Err(Response::error(409, "conflict", "That message is no longer in this thread's queue.")));
    for (arguments, code) in [
        (json!({"threadId": "s1", "action": "cancel", "queuedRunId": "message-1"}), "conflict"),
        (json!({"threadId": "s1", "action": "read", "queuedRunId": "message-9"}), "conflict"),
        (json!({"threadId": "s1", "action": "cancel"}), "invalid_request"),
        (json!({"threadId": "s1", "action": "edit", "queuedRunId": "message-1"}), "invalid_request"),
        (json!({"threadId": "s1", "action": "drop"}), "invalid_request"),
    ] {
        let (failure, is_error) = bench.tool(&token, "agent_queue", arguments.clone());
        assert!(is_error && failure["code"] == code, "{arguments}: {failure}");
    }
    // A wait on a message that waits goes on until its turn, and ends at once when nothing will send it.
    let mut looks = 0;
    bench.fake.can("prompt_status", move |_| {
        looks += 1;
        Ok(Reply::Json(json!({"key": "message-2", "session": "s1", "state": "queued", "held": looks > 2})))
    });
    let (held, _) = bench.tool(&reader, "agent_thread_wait", json!({"threadId": "s1", "runId": "message-2"}));
    assert_eq!((held["status"].as_str(), held["held"].as_bool(), held["timedOut"].as_bool()), (Some("queued"), Some(true), Some(false)));
}

#[test]
fn worktrees_forks_force_stop_and_discard_are_one_call_each() {
    let bench = bench();
    let token = bench.fake.paired(OPERATE);
    bench.fake.answers("projects", json!([{"name": "app", "path": "/work/app"}]));
    bench.fake.answers(
        "worktrees",
        json!({"repository": "/work/app", "unavailable": null, "start_from": "main", "default_mode": "local",
            "refs": [{"name": "main", "kind": "local", "current": true}, {"name": "fix/build", "kind": "local", "current": false}],
            "worktrees": [{"path": "/trees/a", "branch": "fix/build", "made_by_agent": true, "dirty": 2, "in_use": false, "prunable": false, "modified": 5}]}),
    );
    let (listed, is_error) = bench.tool(&token, "agent_worktree_list", json!({"projectId": "/work/app", "query": "FIX"}));
    assert!(!is_error, "{listed}");
    assert_eq!(listed["worktrees"], json!([{"path": "/trees/a", "branch": "fix/build", "madeByAgent": true, "changedFiles": 2, "inUse": false, "missing": false}]));
    assert_eq!((listed["defaultBaseRef"].as_str(), listed["refs"].as_array().unwrap().len(), listed["totalRefs"].as_u64()), (Some("main"), 1, Some(1)));
    let (missing, is_error) = bench.tool(&token, "agent_worktree_list", json!({"projectId": "/etc"}));
    assert!(is_error && missing["code"] == "invalid_request" && bench.fake.calls_of("worktrees").len() == 1, "{missing}");

    // A thread starts where it is told to.
    for (strategy, workspace) in [
        (json!({"type": "root"}), json!({"mode": "root"})),
        (json!({"type": "existing_worktree", "worktreePath": "/trees/a"}), json!({"mode": "existing", "path": "/trees/a"})),
        (json!({"type": "create_worktree", "baseRef": "main"}), json!({"mode": "new", "start_from": "main"})),
        (json!({"type": "create_worktree"}), json!({"mode": "new", "start_from": null})),
    ] {
        let (_, is_error) = bench.tool(&token, "agent_thread_launch", json!({"projectId": "/work/app", "title": "T", "workspaceStrategy": strategy}));
        assert!(!is_error);
        assert_eq!(bench.fake.calls_of("start_session").last().unwrap()["workspace"], workspace);
    }

    bench.fake.answers("fork_session", json!({"id": "s7", "title": "Copy", "worktree": "", "turns": 2, "note": null}));
    let (fork, _) = bench.tool(&token, "agent_thread_transfer", json!({"threadId": "s1", "action": "fork", "turns": 2, "title": "Copy"}));
    assert_eq!((fork["targetThreadId"].as_str(), fork["status"].as_str()), (Some("s7"), Some("idle")));
    assert_eq!(bench.fake.calls_of("fork_session"), [json!({"id": "s1", "turns": 2, "title": "Copy"})]);
    bench.fake.answers("session_relations", json!({"context": null, "side_chats": [], "forks": [{"id": "s7", "title": "Copy", "kind": "fork", "archived": false, "missing": false}]}));
    let (status, _) = bench.tool(&token, "agent_thread_transfer", json!({"threadId": "s1", "action": "status"}));
    assert_eq!(status["transfers"], json!([{"sourceThreadId": "s1", "targetThreadId": "s7", "kind": "fork", "title": "Copy", "archived": false, "missing": false}]));
    let (merge, is_error) = bench.tool(&token, "agent_thread_transfer", json!({"threadId": "s1", "action": "merge_back"}));
    assert!(is_error && merge["code"] == "invalid_request");

    // Without the turn's name a force stop stops nothing.
    bench.fake.answers("force_stop", json!({"turn": "turn-4"}));
    let (named, _) = bench.tool(&token, "agent_thread_force_stop", json!({"threadId": "s1"}));
    assert_eq!(named, json!({"threadId": "s1", "runId": "turn-4", "status": "running"}));
    let (stopped, _) = bench.tool(&token, "agent_thread_force_stop", json!({"threadId": "s1", "runId": "turn-4"}));
    assert_eq!(stopped["status"], "stopped");
    assert_eq!(bench.fake.calls_of("force_stop"), [json!({"id": "s1", "turn": null}), json!({"id": "s1", "turn": "turn-4"})]);
    let (discarded, _) = bench.tool(&token, "agent_attachment_discard", json!({"attachment": "/blobs/up/a.png"}));
    assert_eq!(discarded["status"], "discarded");
    assert_eq!(bench.fake.calls_of("discard_attachment"), [json!({"path": "/blobs/up/a.png"})]);
}

#[test]
fn a_launch_and_configure_pick_the_agent_its_model_and_options_and_never_during_a_turn() {
    let bench = bench();
    let token = bench.fake.paired(OPERATE);
    bench.fake.answers("agents_on_path", json!([{"name": "claude", "command": ["claude"]}, {"name": "codex", "command": ["codex", "acp"]}]));
    let option = |id: &str, category: &str, current: &str, values: &[&str]| json!({"id": id, "name": id, "category": category, "current": current, "choices": values.iter().map(|value| json!({"value": value, "name": value})).collect::<Vec<_>>()});
    // The agent says its options once it ran, and offers an effort only with the larger model. Both are on record a few
    // reads after the call that brought them has returned.
    let warm = Arc::new(Mutex::new((false, "small".to_string(), 0_u32)));
    let (woken, seen, chosen) = (warm.clone(), warm.clone(), warm.clone());
    bench.fake.can("warm_session", move |_| {
        let mut state = woken.lock().unwrap();
        if !state.0 {
            (state.0, state.2) = (true, 3);
        }
        Ok(Reply::Json(Value::Null))
    });
    bench.fake.can("set_option", move |params| {
        if params["option"]["id"] == "model" {
            let mut state = chosen.lock().unwrap();
            (state.1, state.2) = (params["value"].as_str().unwrap().to_string(), 3);
        }
        Ok(Reply::Json(Value::Null))
    });
    bench.fake.can("session_records", move |_| {
        let mut state = seen.lock().unwrap();
        let (warm, model, late) = state.clone();
        state.2 = late.saturating_sub(1);
        let mut options = vec![option("model", "model", &model, &["small", "large"])];
        if model == "large" && late == 0 {
            options.push(option("effort", "thought_level", "low", &["low", "high"]));
        }
        Ok(Reply::Json(transcript(false, if warm && (late == 0 || model == "large") { vec![record(1, json!({"type": "config", "options": options}))] } else { vec![] })))
    });
    let (launched, is_error) =
        bench.tool(&token, "agent_thread_launch", json!({"scratch": true, "title": "T", "agent": "codex", "model": "large", "options": [{"id": "effort", "value": "high"}], "message": "Go"}));
    assert!(!is_error, "{launched}");
    let order: Vec<String> = bench.fake.calls().into_iter().map(|(method, _)| method).filter(|method| method != "session_records" && method != "agents_on_path").collect();
    assert_eq!(order, ["start_session", "prompt_status", "warm_session", "set_option", "set_option", "send_prompt"], "the message goes once the thread is set up");
    let set: Vec<(String, String)> = bench.fake.calls_of("set_option").iter().map(|params| (params["option"]["id"].as_str().unwrap().into(), params["value"].as_str().unwrap().into())).collect();
    assert_eq!(set, [("model".to_string(), "large".to_string()), ("effort".to_string(), "high".to_string())]);
    // Negative: a model the agent does not have sends nothing, and says which thread is there.
    let sent = bench.fake.calls_of("send_prompt").len();
    let (wrong, is_error) = bench.tool(&token, "agent_thread_launch", json!({"scratch": true, "title": "T", "model": "gpt", "message": "Go"}));
    assert!(is_error && wrong["code"] == "invalid_request", "{wrong}");
    let said = wrong["message"].as_str().unwrap();
    assert!(said.contains("small, large") && said.contains("session-") && said.contains("no message yet"), "{said}");
    assert_eq!(bench.fake.calls_of("send_prompt").len(), sent);

    // Another agent for the thread, between turns, then its model.
    let (configured, is_error) = bench.tool(&token, "agent_thread_configure", json!({"threadId": "s1", "agent": "codex", "model": "small"}));
    assert!(!is_error, "{configured}");
    assert_eq!(bench.fake.calls_of("switch_agent"), [json!({"id": "s1", "command": ["codex", "acp"]})]);
    assert_eq!(configured["options"], json!([{"id": "model", "value": "small"}]));
    // The agent it has is no change.
    let (same, is_error) = bench.tool(&token, "agent_thread_configure", json!({"threadId": "s1", "agent": "claude"}));
    assert!(!is_error, "{same}");
    assert_eq!(bench.fake.calls_of("switch_agent").len(), 1);
    // EXT-04's edge, said by the tool the command line calls: while a turn runs the agent stays.
    serve_transcript(&bench, true, vec![]);
    let (busy, is_error) = bench.tool(&token, "agent_thread_configure", json!({"threadId": "s1", "agent": "codex"}));
    assert!(is_error && busy["code"] == "thread_busy" && busy["message"].as_str().unwrap().contains("once the turn ends"), "{busy}");
    assert_eq!(bench.fake.calls_of("switch_agent").len(), 1);
}

#[test]
fn configure_starts_the_agent_to_read_its_options_or_says_why_there_are_none() {
    // EXT-04 after a restart of Agent: no window opened the thread, so its agent has not named its options.
    let bench = bench();
    let (reader, token) = (bench.fake.paired(READ), bench.fake.paired(OPERATE));
    let running = Arc::new(AtomicBool::new(false));
    let (woken, seen) = (running.clone(), running.clone());
    bench.fake.can("warm_session", move |_| {
        woken.store(true, Ordering::SeqCst);
        Ok(Reply::Json(Value::Null))
    });
    bench.fake.can("session_records", move |_| {
        let options = json!([{"id": "model", "name": "Model", "category": "model", "current": "large", "choices": [{"value": "large", "name": "Large"}]}]);
        Ok(Reply::Json(transcript(false, if seen.load(Ordering::SeqCst) { vec![record(1, json!({"type": "config", "options": options}))] } else { vec![] })))
    });
    // Negative: a client that only reads starts nothing, and is told why it sees no options.
    let (blind, is_error) = bench.tool(&reader, "agent_thread_configure", json!({"threadId": "s1"}));
    assert!(!is_error && blind["options"] == json!([]) && blind["unavailable"].as_str().unwrap().contains("not running"), "{blind}");
    assert_eq!(bench.fake.calls_of("warm_session").len(), 0);
    assert_eq!(bench.fake.calls_of("session_records")[0], json!({"id": "s1", "current": false}));
    let (read, _) = bench.tool(&token, "agent_thread_configure", json!({"threadId": "s1"}));
    assert_eq!((read["options"][0]["current"].as_str(), read.get("unavailable")), (Some("large"), None));
    assert_eq!(bench.fake.calls_of("session_records")[1], json!({"id": "s1", "current": true}), "what was open before Agent started is asked of the session's server");
    // Negative: an agent that does not start says so instead of an empty list.
    running.store(false, Ordering::SeqCst);
    bench.fake.can("warm_session", |_| Err(Response::error(409, "conflict", "The agent is not signed in.")));
    let (failed, is_error) = bench.tool(&token, "agent_thread_configure", json!({"threadId": "s1"}));
    assert!(!is_error && failed["unavailable"] == "The agent is not signed in.", "{failed}");
}

#[test]
fn a_client_that_defers_its_tools_searches_and_calls_through_two() {
    // EXT-05: deferred discovery.
    let bench = bench();
    let token = bench.fake.paired(OPERATE);
    let deferred = [("agent-tool-exposure", "deferred-proxy")];
    assert_eq!(names(&bench, &token, &deferred), ["tool_search", "tool_call"]);
    let (found, is_error) = bench.tool(&token, "tool_search", json!({"query": "list threads of a project"}));
    assert!(!is_error, "{found}");
    let tools = found["tools"].as_array().unwrap();
    assert!((1..=10).contains(&tools.len()));
    assert_eq!(tools[0]["name"], "agent_thread_list");
    assert_eq!(tools[0]["inputSchema"]["type"], "object", "the schema comes with the match, to call it at once");
    assert!(found.to_string().len() <= 8000, "an answer a client with a small tool budget can read whole");
    assert!(!tools.iter().any(|tool| tool["name"] == "tool_search" || tool["name"] == "tool_call"));
    let (exact, _) = bench.tool(&token, "tool_search", json!({"query": "agent_thread_send"}));
    assert_eq!(exact["tools"][0]["name"], "agent_thread_send");
    let (nothing, _) = bench.tool(&token, "tool_search", json!({"query": "zzzz"}));
    assert_eq!(nothing["tools"], json!([]));
    // A call through `tool_call` is the tool's own call: same result, same refusals.
    bench.fake.answers("projects", json!([{"name": "app", "path": "/work/app"}]));
    let (listed, _) = bench.tool(&token, "tool_call", json!({"name": "agent_project_list", "arguments": {}}));
    assert_eq!(listed["projects"][0]["projectId"], "/work/app");
    let reader = bench.fake.paired(READ);
    let (found, _) = bench.tool(&reader, "tool_search", json!({"query": "send message"}));
    assert!(!found["tools"].as_array().unwrap().iter().any(|tool| tool["name"] == "agent_thread_send"), "a search finds what the client may call");
    let (denied, is_error) = bench.tool(&reader, "tool_call", json!({"name": "agent_thread_send", "arguments": {"threadId": "s1", "message": "hi"}}));
    assert!(is_error && denied["code"] == "capability_denied");
    assert_eq!(bench.rpc(&token, "tools/call", json!({"name": "tool_call", "arguments": {"name": "tool_call", "arguments": {}}}))["error"]["code"], -32602, "it does not call itself");
    let (bad, is_error) = bench.tool(&token, "tool_search", json!({"query": "x".repeat(501)}));
    assert!(is_error && bad["code"] == "invalid_request");
    // Negative: an exposure mode this server does not know lists everything rather than nothing.
    assert!(names(&bench, &token, &[("agent-tool-exposure", "other")]).len() > 10);
}

#[test]
fn search_environment_and_attachments_stay_inside_the_table() {
    let bench = bench();
    let token = bench.fake.paired(OPERATE);
    bench.fake.answers("search_sessions", json!([{"id": "s1", "line": "the build failed"}, {"id": "s2", "line": "build ok"}]));
    let (found, _) = bench.tool(&token, "agent_thread_search", json!({"query": "build", "limit": 1}));
    assert_eq!(found, json!({"matches": [{"threadId": "s1", "snippet": "the build failed"}], "total": 2}));
    assert_eq!(bench.fake.calls_of("search_sessions"), [json!({"query": "build"})]);
    bench.fake.answers("agents_on_path", json!([{"name": "claude", "command": ["claude-agent-acp"]}]));
    let (environment, _) = bench.tool(&token, "agent_environment_read", json!({}));
    assert_eq!(environment["serverVersion"], env!("CARGO_PKG_VERSION"));
    assert_eq!(environment["agents"], json!(["claude"]), "which agents are installed, not how each is started");
    assert_eq!(environment["scopes"], json!(["orchestration:read", "orchestration:operate"]));
    assert_eq!(environment["access"], "ask", "an app is told how far its threads may go");
    assert!(environment["preferences"].get("defaultThreadEnvMode").is_some());
    // A file is sent to the gate's own upload address with the client's own token; the tool only says where.
    let (upload, _) = bench.tool(&token, "agent_attachment_prepare_upload", json!({"threadId": "s1", "name": "ścieżka.png"}));
    assert_eq!((upload["uploadUrl"].as_str(), upload["method"].as_str()), (Some("http://127.0.0.1:41234/client/v1/attachments"), Some("POST")));
    assert_eq!(upload["headers"]["X-Agent-Session"], "s1");
    assert!(upload["headers"]["X-Name-Base64"].is_string() && upload["headers"].get("Authorization").is_none(), "the token is never repeated back");
    assert!(bench.fake.calls().iter().all(|(method, _)| method != "send_prompt"));
    let (sent, _) = bench.tool(&token, "agent_thread_send_attachments", json!({"threadId": "s1", "attachments": ["/blobs/up/a.png"], "message": "See this"}));
    assert_eq!(sent["delivery"], "started");
    let prompt = bench.fake.calls_of("send_prompt")[0].clone();
    assert_eq!((prompt["attachments"].clone(), prompt["text"].as_str()), (json!(["/blobs/up/a.png"]), Some("See this")));
    for bad in
        [json!({"threadId": "s1", "attachments": []}), json!({"threadId": "s1", "attachments": (0..9).map(|n| format!("/b/{n}")).collect::<Vec<_>>()}), json!({"threadId": "s1", "name": "../x"})]
    {
        let name = if bad.get("name").is_some() { "agent_attachment_prepare_upload" } else { "agent_thread_send_attachments" };
        let (failure, is_error) = bench.tool(&token, name, bad.clone());
        assert!(is_error && failure["code"] == "invalid_request", "{bad}: {failure}");
    }
}

/// The schema of the app's feedback tool, as `diagnostics::feedback::tool_schema` writes it.
fn feedback_tool() -> AppTool {
    AppTool {
        name: "agent_feedback".into(),
        description: "Report a problem with Agent itself to the people who make it. The person at the computer decides whether it is sent.".into(),
        schema: json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["kind", "subject", "expected", "actual"],
            "properties": {
                "kind": {"type": "string", "enum": ["bug", "confusing", "missing_capability", "wrong_docs", "other"]},
                "subject": {"type": "string"},
                "expected": {"type": "string"},
                "actual": {"type": "string"},
                "workaround": {"type": "string"},
                "userRequested": {"type": "boolean"},
                "turns": {"type": "integer"},
            },
        }),
    }
}

#[test]
fn the_apps_feedback_tool_is_passed_on_to_a_client_that_may_operate_and_to_no_other() {
    let bench = bench();
    let (reader, operator) = (bench.fake.paired(READ), bench.fake.paired(OPERATE));
    let report = json!({"kind": "bug", "subject": "Wait never returns", "expected": "It returns when the turn ends", "actual": "It times out"});
    // Negative: an app without the tool offers none, by any way of calling it.
    assert!(!names(&bench, &operator, &[]).contains(&"agent_feedback".to_string()));
    assert_eq!(bench.rpc(&operator, "tools/call", json!({"name": "agent_feedback", "arguments": report}))["error"]["code"], -32602);
    bench.fake.offer_feedback(feedback_tool());
    let listed = bench.rpc(&operator, "tools/list", json!({}));
    let tool = listed["result"]["tools"].as_array().unwrap().iter().find(|tool| tool["name"] == "agent_feedback").expect("listed for a client that may operate").clone();
    assert_eq!(tool["description"], feedback_tool().description, "the app's own words");
    assert_eq!(tool["inputSchema"]["required"], json!(["kind", "subject", "expected", "actual"]), "the app's own schema");
    assert_eq!((tool["inputSchema"]["type"].as_str(), tool["inputSchema"]["additionalProperties"].as_bool()), (Some("object"), Some(false)));
    assert_eq!(tool["inputSchema"]["properties"]["kind"]["enum"][0], "bug");
    assert_eq!(tool["inputSchema"]["properties"]["threadId"]["type"], "string", "beside the app's arguments: the thread a report is about");
    assert_eq!((tool["annotations"]["readOnlyHint"].as_bool(), tool["annotations"]["destructiveHint"].as_bool()), (Some(false), Some(false)));
    assert_eq!(names(&bench, &operator, &[]).last().map(String::as_str), Some("agent_feedback"), "after this endpoint's own tools");
    // Negative: a client paired to read neither sees it nor reaches the app with it. No new permission exists for it.
    assert!(!names(&bench, &reader, &[]).contains(&"agent_feedback".to_string()));
    let (denied, is_error) = bench.tool(&reader, "agent_feedback", report.clone());
    assert!(is_error && denied["code"] == "capability_denied" && denied["message"].as_str().unwrap().contains("Operate tasks"), "{denied}");
    let (through, is_error) = bench.tool(&reader, "tool_call", json!({"name": "agent_feedback", "arguments": report}));
    assert!(is_error && through["code"] == "capability_denied", "{through}");
    assert!(bench.fake.reports().is_empty() && bench.fake.calls().is_empty(), "the app heard nothing");
    // A client that defers its tools finds it by what it does.
    let (found, _) = bench.tool(&operator, "tool_search", json!({"query": "report a problem with Agent feedback"}));
    assert_eq!(found["tools"][0]["name"], "agent_feedback", "{found}");
    let (hidden, _) = bench.tool(&reader, "tool_search", json!({"query": "agent_feedback"}));
    assert!(!hidden["tools"].as_array().unwrap().iter().any(|tool| tool["name"] == "agent_feedback"));
}

#[test]
fn a_feedback_report_reaches_the_app_only_about_a_thread_the_client_may_see() {
    let bench = bench();
    let operator = bench.fake.paired(OPERATE);
    bench.fake.offer_feedback(feedback_tool());
    serve_transcript(&bench, false, vec![record(1, json!({"type": "turn_start"})), record(2, json!({"type": "turn_end", "stop_reason": "end_turn"}))]);
    let report = json!({"kind": "confusing", "subject": "Launch", "expected": "A running thread", "actual": "An idle one", "userRequested": true, "turns": 2});
    let with = |thread: &str| {
        let mut arguments = report.clone();
        arguments["threadId"] = json!(thread);
        arguments
    };
    // The gate is asked whether the client may see the thread; then the app gets the report, with the thread beside
    // it and not in it, and the names of the tools this client has.
    let (answer, is_error) = bench.tool(&operator, "agent_feedback", with("s1"));
    assert!(!is_error, "{answer}");
    assert_eq!(answer["status"], "awaiting_approval", "the app's own answer, as it gave it");
    let reports = bench.fake.reports();
    assert_eq!(reports.len(), 1);
    assert_eq!((reports[0].0.as_deref(), &reports[0].1), (Some("s1"), &report));
    assert!(
        reports[0].2.contains(&"agent_thread_send".to_string()) && reports[0].2.contains(&"agent_feedback".to_string()) && !reports[0].2.contains(&"agent_project_delete".to_string()),
        "{:?}",
        reports[0].2
    );
    let asked = bench.fake.calls_of("session_records");
    assert_eq!((asked.len(), asked[0]["id"].as_str(), asked[0]["after"].is_u64()), (1, Some("s1"), true), "asked for the thread alone, not for its records");
    // A report about no thread is the app's to judge.
    let (_, is_error) = bench.tool(&operator, "tool_call", json!({"name": "agent_feedback", "arguments": report}));
    assert!(!is_error);
    assert_eq!((bench.fake.reports().len(), bench.fake.reports()[1].0.clone()), (2, None));
    // Negative: a thread the gate does not show this client is not found, and the app never hears the report. A
    // private session and one that does not exist answer alike.
    let (missing, is_error) = bench.tool(&operator, "agent_feedback", with("gone"));
    assert!(is_error && missing["code"] == "thread_not_found", "{missing}");
    // Negative: what the app's schema does not name, or lacks, is refused here.
    for bad in [json!({"kind": "bug"}), json!({"kind": "bug", "subject": "s", "expected": "e", "actual": "a", "session": "s1"}), with("../../etc"), with("")] {
        let (failure, is_error) = bench.tool(&operator, "agent_feedback", bad.clone());
        assert!(is_error && failure["code"] == "invalid_request", "{bad}: {failure}");
    }
    assert_eq!(bench.fake.reports().len(), 2);
    // The app's own refusal, in its own words: feedback is off, the session is private, too many reports.
    bench.fake.refuse_feedback("Feedback is turned off on this computer.");
    let (refused, is_error) = bench.tool(&operator, "agent_feedback", report.clone());
    assert!(is_error && refused["code"] == "feedback_refused" && refused["message"] == "Feedback is turned off on this computer.", "{refused}");
}

#[test]
fn an_action_the_table_keeps_from_outside_apps_is_refused_while_reading_still_works() {
    // Client access may narrow what a client of kind "agent" calls. A tool that reads and acts keeps its reading.
    let bench = bench();
    let operator = bench.fake.paired(OPERATE);
    bench.fake.withhold("answer");
    bench.fake.withhold("set_option");
    let model =
        json!({"id": "model", "name": "Model", "category": "model", "current": "sonnet", "choices": [{"value": "sonnet", "name": "Sonnet"}, {"value": "opus", "name": "Opus"}], "via_mode": false});
    serve_transcript(&bench, true, vec![record(1, json!({"type": "question", "request": "q1", "message": "Which branch?", "schema": {}})), record(2, json!({"type": "config", "options": [model]}))]);
    let listed = names(&bench, &operator, &[]);
    assert!(listed.contains(&"agent_pending_request".to_string()) && listed.contains(&"agent_thread_configure".to_string()), "{listed:?}");
    let (open, is_error) = bench.tool(&operator, "agent_pending_request", json!({"threadId": "s1", "action": "list"}));
    assert!(!is_error && open == json!({"requestIds": ["q1"]}), "{open}");
    let (options, is_error) = bench.tool(&operator, "agent_thread_configure", json!({"threadId": "s1"}));
    assert!(!is_error && options["options"][0]["id"] == "model", "{options}");
    // Negative: the acting half says the computer does not allow it, and the app is not asked.
    let (answer, is_error) = bench.tool(&operator, "agent_pending_request", json!({"threadId": "s1", "action": "respond", "requestId": "q1", "answers": {"branch": "main"}}));
    assert!(is_error && answer["code"] == "capability_denied", "{answer}");
    let (set, is_error) = bench.tool(&operator, "agent_thread_configure", json!({"threadId": "s1", "option": {"id": "model", "value": "opus"}}));
    assert!(is_error && set["code"] == "capability_denied", "{set}");
    assert!(bench.fake.calls_of("answer").is_empty() && bench.fake.calls_of("set_option").is_empty());
    // A tool that only acts is not listed without its method, and neither is the one that only prepares for it.
    bench.fake.withhold("send_prompt");
    let listed = names(&bench, &operator, &[]);
    for hidden in ["agent_thread_send", "agent_thread_send_attachments", "agent_attachment_prepare_upload", "agent_thread_launch"] {
        assert!(!listed.contains(&hidden.to_string()), "{hidden} is listed without send_prompt: {listed:?}");
    }
    let prepared = bench.rpc(&operator, "tools/call", json!({"name": "agent_attachment_prepare_upload", "arguments": {"threadId": "s1", "name": "notes.txt"}}));
    assert_eq!(prepared["error"]["code"], -32602, "a tool that is not listed is not called either: {prepared}");
}

#[test]
fn settings_mark_a_tool_as_offered_only_when_client_access_lets_an_outside_app_call_it() {
    let bench = bench();
    let all = bench.shared.view_with(NOW, &|_| true, "");
    assert_eq!(all.tools.len(), 31);
    let full: Vec<&str> = all.tools.iter().filter(|tool| tool.full).map(|tool| tool.name.as_str()).collect();
    assert_eq!(full, ["agent_project_create", "agent_project_update", "agent_project_delete", "agent_project_clone", "agent_environment_preferences_update"]);
    assert!(all.tools.iter().all(|tool| tool.offered && !tool.limited));
    let narrowed = bench.shared.view_with(NOW, &|method| !["send_prompt", "answer", "add_project"].contains(&method), "");
    let offered = |name: &str| narrowed.tools.iter().find(|tool| tool.name == name).unwrap_or_else(|| panic!("{name} is not in the list")).offered;
    // Negative: what calls a withheld method is marked as not offered, and what only reads stays.
    for name in ["agent_thread_send", "agent_thread_send_attachments", "agent_attachment_prepare_upload", "agent_thread_launch", "agent_project_create"] {
        assert!(!offered(name), "{name}");
    }
    for name in ["agent_thread_list", "agent_thread_read", "agent_pending_request", "agent_thread_interrupt", "agent_project_update"] {
        assert!(offered(name), "{name}");
    }
    // A tool that reads and acts stays, and says its acting half is kept back; no other tool says so.
    let limited: Vec<&str> = narrowed.tools.iter().filter(|tool| tool.limited).map(|tool| tool.name.as_str()).collect();
    assert_eq!(limited, ["agent_pending_request"]);
    // Negative: without the owner's flag client access has no widget method for an outside app, and Settings say so.
    let plain = bench.shared.view_with(NOW, &|method| !method.contains("widget"), "");
    let widgets: Vec<(&str, &str, bool)> = plain.tools.iter().filter(|tool| tool.name.contains("widget")).map(|tool| (tool.name.as_str(), tool.scope.as_str(), tool.offered)).collect();
    assert_eq!(widgets, [("agent_widget_list", "orchestration:read", false), ("agent_widget_set", "orchestration:operate", false), ("agent_widget_delete", "orchestration:operate", false)]);
    assert_eq!(plain.tools.iter().filter(|tool| tool.offered).count(), 28);
}

/// The three Home Screen widget methods, as client access's table has them for an outside app once the owner turned
/// the widgets on: listing with the permission to read, setting and deleting with the one to operate.
fn offer_widgets(bench: &Bench) {
    bench.fake.offer_as("widgets_list", Scope::Read);
    bench.fake.offer("widget_set");
    bench.fake.offer("widget_delete");
}

const WIDGET_TOOLS: [&str; 3] = ["agent_widget_list", "agent_widget_set", "agent_widget_delete"];

#[test]
fn widget_tools_exist_only_while_client_access_gives_an_outside_app_their_methods() {
    // MOB-07 and MOB-08 through EXT-05.
    let bench = bench();
    let (reader, operator) = (bench.fake.paired(READ), bench.fake.paired(OPERATE));
    let widget = json!({"title": "Build", "elements": [{"type": "text", "text": "Green"}]});
    let calls = [("agent_widget_list", json!({})), ("agent_widget_set", widget.clone()), ("agent_widget_delete", json!({"id": "home-widget:w1"}))];
    // Negative: without the owner's flag the table has no widget method for an outside app, so there is no tool to
    // list, to find or to call, whatever the client was paired for.
    for token in [&reader, &operator] {
        let listed = names(&bench, token, &[]);
        assert!(!listed.iter().any(|name| name.contains("widget")), "{listed:?}");
        for (name, arguments) in &calls {
            assert_eq!(bench.rpc(token, "tools/call", json!({"name": name, "arguments": arguments}))["error"]["code"], -32602, "{name}");
            assert_eq!(bench.rpc(token, "tools/call", json!({"name": "tool_call", "arguments": {"name": name, "arguments": arguments}}))["error"]["code"], -32602, "{name} through tool_call");
        }
        let (found, _) = bench.tool(token, "tool_search", json!({"query": "home screen widget"}));
        assert!(!found.to_string().contains("widget"), "{found}");
    }
    assert!(bench.fake.calls().is_empty(), "the app was not asked");

    offer_widgets(&bench);
    // A client that reads lists widgets. It neither sets nor deletes one, and the app is not asked.
    let read = names(&bench, &reader, &[]);
    assert_eq!(read.iter().filter(|name| name.contains("widget")).collect::<Vec<_>>(), ["agent_widget_list"]);
    for (name, arguments) in &calls[1..] {
        let (failure, is_error) = bench.tool(&reader, name, arguments.clone());
        assert!(is_error && failure["code"] == "capability_denied", "{name}: {failure}");
        assert!(failure["message"].as_str().unwrap().contains("Operate tasks"), "{name} names the permission to pair with");
    }
    assert!(bench.fake.calls().is_empty(), "the app was not asked");
    let operate = names(&bench, &operator, &[]);
    assert_eq!(operate.iter().filter(|name| name.contains("widget")).collect::<Vec<_>>(), WIDGET_TOOLS);
    let listed = bench.rpc(&operator, "tools/list", json!({}));
    let hints = |name: &str| {
        let tool = listed["result"]["tools"].as_array().unwrap().iter().find(|tool| tool["name"] == name).unwrap_or_else(|| panic!("{name} is not listed"));
        (tool["annotations"]["readOnlyHint"] == true, tool["annotations"]["destructiveHint"] == true)
    };
    assert_eq!((hints("agent_widget_list"), hints("agent_widget_set"), hints("agent_widget_delete")), ((true, false), (false, false), (false, true)));
    // A search finds them, each with its schema, in an answer a client with a small tool budget reads whole.
    let (found, _) = bench.tool(&operator, "tool_search", json!({"query": "home screen widget"}));
    let mut matched: Vec<&str> = found["tools"].as_array().unwrap().iter().map(|tool| tool["name"].as_str().unwrap()).collect();
    matched.sort_unstable();
    assert_eq!(matched, ["agent_widget_delete", "agent_widget_list", "agent_widget_set"]);
    assert!(found.to_string().len() <= 8000, "{} bytes", found.to_string().len());
    // Negative: a method client access keeps back takes its tool with it, and no other.
    bench.fake.withhold("widget_set");
    let narrowed = names(&bench, &operator, &[]);
    assert_eq!(narrowed.iter().filter(|name| name.contains("widget")).collect::<Vec<_>>(), ["agent_widget_list", "agent_widget_delete"]);
    assert_eq!(bench.rpc(&operator, "tools/call", json!({"name": "agent_widget_set", "arguments": widget}))["error"]["code"], -32602);
    assert!(bench.fake.calls_of("widget_set").is_empty());
}

#[test]
fn a_widget_tool_is_one_call_of_its_method_as_the_client_and_hands_back_what_the_method_said() {
    let bench = bench();
    offer_widgets(&bench);
    let operator = bench.fake.paired(OPERATE);
    let elements = json!([
        {"type": "text", "text": "Green", "style": "metric"},
        {"type": "row", "items": [{"type": "gauge", "label": "Tests", "value": 0.5}, {"type": "button", "label": "Open", "action": {"type": "url", "url": "https://ci.example.com/run/1"}}]},
    ]);
    let widget = json!({"id": "home-widget:w1", "title": "Build", "elements": elements, "createdAt": 1, "updatedAt": 2});
    let made = json!({"widget": widget, "placement": "Saved."});
    bench.fake.answers("widget_set", made.clone());
    let (set, is_error) = bench.tool(&operator, "agent_widget_set", json!({"title": "Build", "elements": elements}));
    assert!(!is_error, "{set}");
    assert_eq!(set, made, "the method's answer, unchanged");
    let (updated, is_error) = bench.tool(&operator, "agent_widget_set", json!({"id": "home-widget:w1", "title": "Build", "elements": elements}));
    assert!(!is_error && updated == made, "{updated}");
    // A null id is no id: the method is not handed one.
    let (again, is_error) = bench.tool(&operator, "tool_call", json!({"name": "agent_widget_set", "arguments": {"id": null, "title": "Build", "elements": elements}}));
    assert!(!is_error && again == made, "{again}");
    assert_eq!(
        bench.fake.calls_of("widget_set"),
        [json!({"title": "Build", "elements": elements}), json!({"id": "home-widget:w1", "title": "Build", "elements": elements}), json!({"title": "Build", "elements": elements})],
        "the title, the elements and the id, as sent, and nothing beside them"
    );

    bench.fake.answers("widgets_list", json!({"widgets": [widget]}));
    let (listed, is_error) = bench.tool(&operator, "agent_widget_list", json!({}));
    assert!(!is_error && listed == json!({"widgets": [widget]}), "{listed}");
    let (read, is_error) = bench.tool(&bench.fake.paired(READ), "agent_widget_list", json!({}));
    assert!(!is_error && read == json!({"widgets": [widget]}), "a client that reads lists them too: {read}");
    assert_eq!(bench.fake.calls_of("widgets_list"), [json!({}), json!({})]);

    bench.fake.answers("widget_delete", json!({"id": "home-widget:w1"}));
    let (deleted, is_error) = bench.tool(&operator, "agent_widget_delete", json!({"id": "home-widget:w1"}));
    assert!(!is_error && deleted == json!({"id": "home-widget:w1"}), "{deleted}");
    assert_eq!(bench.fake.calls_of("widget_delete"), [json!({"id": "home-widget:w1"})]);
    // Nothing else of the app was called: no session was read, started or sent to.
    let mut called: Vec<String> = bench.fake.calls().into_iter().map(|(method, _)| method).collect();
    called.sort_unstable();
    called.dedup();
    assert_eq!(called, ["widget_delete", "widget_set", "widgets_list"]);
}

#[test]
fn a_widget_tool_takes_no_thread_and_no_client_from_an_app_and_refuses_in_the_methods_words() {
    let bench = bench();
    offer_widgets(&bench);
    let operator = bench.fake.paired(OPERATE);
    let elements = json!([{"type": "text", "text": "x"}]);
    // Negative: whose widget it is comes from the paired client the gate sees. An argument that names a thread, a
    // client or a kind is refused, and so is a missing or mistyped one; the app hears of none of them.
    for extra in ["threadId", "sessionId", "clientId", "kind", "owner"] {
        let mut set = json!({"title": "T", "elements": elements});
        set[extra] = json!("s1");
        let mut delete = json!({"id": "home-widget:w1"});
        delete[extra] = json!("s1");
        let mut list = json!({});
        list[extra] = json!("s1");
        for (name, arguments) in [("agent_widget_set", set), ("agent_widget_delete", delete), ("agent_widget_list", list)] {
            let (failure, is_error) = bench.tool(&operator, name, arguments);
            assert!(is_error && failure["code"] == "invalid_request", "{name} with {extra}: {failure}");
            assert!(failure["message"].as_str().unwrap().contains(extra), "{failure}");
        }
    }
    for arguments in [
        json!({}),
        json!({"title": "T"}),
        json!({"elements": elements}),
        json!({"title": 5, "elements": elements}),
        json!({"title": " ", "elements": elements}),
        json!({"title": "T", "elements": "x"}),
        json!({"title": "T", "elements": {"type": "text"}}),
        json!({"id": 7, "title": "T", "elements": elements}),
        json!({"id": "", "title": "T", "elements": elements}),
    ] {
        let (failure, is_error) = bench.tool(&operator, "agent_widget_set", arguments.clone());
        assert!(is_error && failure["code"] == "invalid_request", "{arguments}: {failure}");
    }
    for arguments in [json!({}), json!({"id": 7}), json!({"id": ""}), json!({"id": "x".repeat(201)})] {
        let (failure, is_error) = bench.tool(&operator, "agent_widget_delete", arguments.clone());
        assert!(is_error && failure["code"] == "invalid_request", "{arguments}: {failure}");
    }
    assert!(bench.fake.calls().is_empty(), "the app was not asked");

    // What the method refuses is the tool's refusal, in the method's words: a button that sends a prompt or runs a
    // task, a widget another client set, a store that is full or cannot be written.
    bench.fake.can("widget_set", |_| Err(Response::error(400, "invalid", "A widget an app sets has buttons that open a page, nothing else.")));
    let prompt = json!([{"type": "button", "label": "Go", "action": {"type": "prompt", "prompt": "deploy"}}]);
    let (refused, is_error) = bench.tool(&operator, "agent_widget_set", json!({"title": "T", "elements": prompt}));
    assert!(is_error, "{refused}");
    assert_eq!(refused, json!({"code": "invalid_request", "message": "A widget an app sets has buttons that open a page, nothing else."}));
    bench.fake.can("widget_delete", |_| Err(Response::error(400, "invalid", "No Home Screen widget has id home-widget:w9. Call agent_widget_list.")));
    let (missing, is_error) = bench.tool(&operator, "agent_widget_delete", json!({"id": "home-widget:w9"}));
    assert!(is_error, "{missing}");
    assert_eq!(missing, json!({"code": "invalid_request", "message": "No Home Screen widget has id home-widget:w9. Call agent_widget_list."}));
    bench.fake.can("widgets_list", |_| Err(Response::error(409, "refused", "The widgets of this computer were saved by a newer Agent.")));
    let (newer, is_error) = bench.tool(&operator, "agent_widget_list", json!({}));
    assert!(is_error && newer["code"] == "conflict" && newer["message"] == "The widgets of this computer were saved by a newer Agent.", "{newer}");
    // The gate itself says no once the owner turns the widgets off between the listing and the call.
    bench.fake.can("widget_set", |_| Err(Response::error(403, "kind", "This computer does not let an outside app do that.")));
    let (kept, is_error) = bench.tool(&operator, "agent_widget_set", json!({"title": "T", "elements": elements}));
    assert!(is_error && kept["code"] == "capability_denied", "{kept}");
}
