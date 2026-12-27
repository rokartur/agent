//! `thread.test.ts`.

use std::rc::Rc;

use serde_json::{Value, json};

use super::*;

pub fn event(value: Value) -> Event {
    serde_json::from_value(value.clone()).unwrap_or_else(|error| panic!("{error}: {value}"))
}

pub fn records(events: &[Value]) -> Vec<Record> {
    events.iter().enumerate().map(|(ix, value)| Record { seq: ix as u64, at: ix as u64, event: event(value.clone()) }).collect()
}

pub fn fold(events: &[Value]) -> Vec<Rc<Row>> {
    let mut thread = Thread::default();
    thread.apply(&records(events));
    thread.rows
}

fn fixture(name: &str) -> Vec<Value> {
    let path = format!("{}/tests/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(path).unwrap().lines().filter(|line| !line.is_empty()).map(|line| serde_json::from_str(line).unwrap()).collect()
}

fn with(mut value: Value, more: Value) -> Value {
    value.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    value
}

pub fn user(text: &str) -> Value {
    json!({"type": "user", "text": text, "attachments": []})
}

pub fn text(text: &str) -> Value {
    json!({"type": "agent_text", "text": text})
}

pub fn call(id: &str, more: Value) -> Value {
    with(json!({"type": "tool_call", "id": id, "title": id, "kind": "execute", "status": "pending", "input": {}, "content": [], "locations": []}), more)
}

pub fn update(id: &str, more: Value) -> Value {
    with(json!({"type": "tool_update", "id": id, "status": null, "title": null, "content": null, "output": null, "input": null}), more)
}

pub fn start() -> Value {
    json!({"type": "turn_start"})
}

pub fn end(reason: &str) -> Value {
    json!({"type": "turn_end", "stop_reason": reason, "tokens": null})
}

fn started(resumed: bool) -> Value {
    json!({"type": "started", "agent_session": "s", "resumed": resumed, "version": ""})
}

/// Each row as one line.
fn shown(rows: &[Rc<Row>]) -> Vec<String> {
    let line = |row: &Rc<Row>| match &row.body {
        Body::User { text, .. } => format!("user: {text}"),
        Body::Text(text) => format!("text: {text}"),
        Body::Sent { text, .. } => format!("sent: {text}"),
        Body::Note(text) => format!("note: {text}"),
        Body::Divider(text) => format!("divider: {text}"),
        Body::Tools { calls, .. } => format!("tools: {}", calls.iter().map(|call| format!("{} ({})", call.title, call.status)).collect::<Vec<_>>().join(", ")),
        Body::Footer(footer) => format!("footer: {}", footer.ended.as_ref().map_or("running", |end| end.reason.as_str())),
        _ => kind(row).into(),
    };
    rows.iter().map(line).collect()
}

pub fn kind(row: &Row) -> &'static str {
    match &row.body {
        Body::User { .. } => "user",
        Body::Text(_) => "text",
        Body::Sent { .. } => "sent",
        Body::Thought(_) => "thought",
        Body::Image { .. } => "image",
        Body::Tools { .. } => "tools",
        Body::Subagent { .. } => "subagent",
        Body::Report { .. } => "report",
        Body::Trigger { .. } => "trigger",
        Body::LinkRequest { .. } => "link_request",
        Body::Gate { .. } => "gate",
        Body::Plan(_) => "plan",
        Body::Permission(_) => "permission",
        Body::Question(_) => "question",
        Body::Divider(_) => "divider",
        Body::Note(_) => "note",
        Body::Banner { .. } => "banner",
        Body::Html { .. } => "html",
        Body::Footer(_) => "footer",
    }
}

fn kinds(rows: &[Rc<Row>]) -> Vec<&'static str> {
    rows.iter().map(|row| kind(row)).collect()
}

#[test]
fn a_full_server_replay_clears_stale_status_and_configuration_as_well_as_messages() {
    let mut live = LiveThread::default();
    live.append(&records(&[
        start(),
        json!({"type": "usage", "cost": 9, "used": 23, "size": 50}),
        json!({"type": "commands", "transcript": null, "commands": [{"name": "test", "description": "", "hint": "", "wait_for_turn": null}]}),
        json!({"type": "replay"}),
    ]));
    assert!(!live.working && !live.thread.failed);
    assert!(live.thread.rows.is_empty() && live.thread.commands.is_empty());
    assert_eq!((live.thread.cost, live.thread.usage), (None, None));
}

#[test]
fn agent_acp_calls_share_one_row_the_plan_keeps_one_card_and_the_reply_is_one_text() {
    let rows = fold(&fixture("acp-events.jsonl"));
    assert_eq!(kinds(&rows), ["tools", "plan", "tools", "permission", "tools", "text"]);
    let Body::Plan(entries) = &rows[1].body else { unreachable!() };
    assert!(entries.len() == 2 && entries.iter().all(|entry| entry.status == "completed"));
    let Body::Permission(permission) = &rows[3].body else { unreachable!() };
    assert_eq!(permission.answer, None);
}

#[test]
fn chunks_join_in_the_text_row_they_continue() {
    let rows = fold(&fixture("claude-acp-events.jsonl"));
    assert_eq!(kinds(&rows), ["tools", "permission", "text"]);
    let Body::Text(reply) = &rows[2].body else { unreachable!() };
    assert!(reply.starts_with("I created `plan.txt`") && reply.ends_with("\n\ndone"));

    let events = fixture("codex-events.jsonl");
    let streamed: String = events.iter().filter(|event| event["type"] == "agent_text").filter_map(|event| event["text"].as_str()).collect();
    let texts: String = fold(&events).iter().filter_map(|row| if let Body::Text(text) = &row.body { Some(text.clone()) } else { None }).collect();
    assert_eq!(texts, streamed);
}

#[test]
fn the_visit_line_sits_before_the_first_shown_event_after_the_seen_one() {
    let records = records(&[user("one"), text("a"), json!({"type": "usage", "used": 1, "size": 2, "cost": null}), user("two")]);
    let rows = |seen| shown(&LiveThread::stored(&records, seen, false).thread.rows);
    assert_eq!(rows(Some(1)), ["user: one", "text: a", "divider: New since your last visit", "user: two"]);
    assert_eq!(rows(Some(3)).len(), 3);
    assert_eq!(rows(None).len(), 3);
}

#[test]
fn find_lists_each_match_by_its_row_and_its_place_in_the_row_in_either_case() {
    let rows = fold(&[user("Fix the Build"), call("cargo build", json!({})), text("The build passes; build again later.")]);
    let found: Vec<(usize, usize)> = find_matches(&rows, "BUILD").iter().map(|found| (found.row, found.nth)).collect();
    assert_eq!(found, [(0, 0), (1, 0), (2, 0), (2, 1)]);
    assert!(find_matches(&rows, "").is_empty());
}

#[test]
fn rows_a_record_leaves_alone_stay_the_same_so_their_view_skips_the_render() {
    let mut thread = Thread::default();
    thread.apply(&records(&[user("hi"), text("a")]));
    let first = thread.rows.clone();
    thread.apply(&records(&[text("b")]));
    assert!(Rc::ptr_eq(&thread.rows[0], &first[0]) && !Rc::ptr_eq(&thread.rows[1], &first[1]));
    assert_eq!((&thread.rows[1].body, &first[1].body), (&Body::Text("ab".into()), &Body::Text("a".into())));
}

#[test]
fn the_turn_row_sits_under_the_reply_while_it_runs_and_heads_the_turn_once_it_ends() {
    let mut events = vec![user("go"), start(), text("working on it")];
    assert_eq!(shown(&fold(&events)), ["user: go", "text: working on it", "footer: running"]);
    events.push(end("end_turn"));
    let rows = fold(&events);
    assert_eq!(shown(&rows), ["user: go", "footer: end_turn", "text: working on it"]);
    let footer = rows[1].footer().unwrap();
    assert_eq!(footer.ended.as_ref().unwrap().at - footer.started, 2);
}

#[test]
fn a_sent_message_shows_as_the_agents_words_and_stays_after_the_turn_and_on_a_rejoin() {
    let mut events = vec![
        user("go"),
        start(),
        call("ls", json!({})),
        call("s1", json!({"title": "mcp__ade__send_to_user", "input": {"message": "**Halfway** there"}})),
        update("s1", json!({"status": "completed"})),
        text("done"),
    ];
    assert_eq!(shown(&fold(&events)), ["user: go", "tools: ls (pending)", "sent: **Halfway** there", "text: done", "footer: running"]);
    events.push(end("end_turn"));
    let stored = LiveThread::stored(&records(&events), None, false).thread.rows;
    assert_eq!(shown(&stored), ["user: go", "footer: end_turn", "tools: ls (pending)", "sent: **Halfway** there", "text: done"]);
    assert_eq!(find_matches(&stored, "halfway"), [Match { row: 3, nth: 0 }]);
}

#[test]
fn a_message_that_comes_late_fills_its_row_and_a_failed_send_is_a_failed_call() {
    let rows = fold(&[
        call("s1", json!({"title": "send_to_user", "input": null})),
        update("s1", json!({"input": {"message": "late"}})),
        call("s2", json!({"title": "t3-code.send_to_user", "input": {"message": "lost"}})),
        update("s2", json!({"status": "failed"})),
        call("s3", json!({"title": "send_to_user_draft", "input": {"message": "not a send"}})),
    ]);
    assert_eq!(shown(&rows), ["sent: late", "tools: t3-code.send_to_user (failed), send_to_user_draft (pending)"]);
}

#[test]
fn the_compaction_status_ends_with_success_failure_or_cancellation_and_keeps_other_rows() {
    let notice = |text: &str| json!({"type": "notice", "text": text});
    let begun = [user("Compacting context..."), start(), notice("Compacting context..."), notice("Another notice.")];
    let after = |event: Option<Value>| shown(&fold(&begun.iter().cloned().chain(event).collect::<Vec<_>>()));
    assert!(after(None).contains(&"note: Compacting context...".to_string()));
    assert_eq!(after(Some(json!({"type": "compacted"}))), ["user: Compacting context...", "note: Another notice.", "divider: Compacted the conversation", "footer: running"]);
    for reason in ["error", "cancelled", "end_turn"] {
        assert_eq!(after(Some(end(reason))), ["user: Compacting context...".to_string(), format!("footer: {reason}"), "note: Another notice.".into()]);
    }
}

#[test]
fn the_worktree_steps_share_one_line_until_the_first_prompt() {
    let notice = |text: &str| json!({"type": "notice", "text": text});
    let rows = fold(&[notice("Creating the worktree"), notice("Running setup"), user("go"), notice("Compacting"), notice("Compacted")]);
    assert_eq!(shown(&rows), ["note: Running setup", "user: go", "note: Compacting", "note: Compacted"]);
}

#[test]
fn a_subagent_shows_as_one_card_whose_steps_hold_its_calls() {
    let rows = fold(&[
        call("agent", json!({"kind": "subagent", "title": "Count files in directory"})),
        call("ls", json!({"title": "ls /tmp/ade-m9-sub", "parent": "agent"})),
        call("back", json!({"title": "SubagentHandback", "kind": "other", "input": {"message": "2 files"}, "parent": "agent"})),
        update("agent", json!({"status": "completed"})),
    ]);
    assert_eq!(rows.len(), 1);
    let Body::Subagent { call, steps } = &rows[0].body else { panic!("a subagent card") };
    assert!(call.completed());
    assert_eq!(steps.iter().map(|step| step.title.as_str()).collect::<Vec<_>>(), ["ls /tmp/ade-m9-sub", "SubagentHandback"]);
}

#[test]
fn a_late_input_reaches_its_call_and_the_agents_own_mode_change_gets_a_divider() {
    let choices: Vec<Value> = ["plan", "ask"].iter().map(|value| json!({"value": value, "name": value, "description": ""})).collect();
    let mode = json!({"id": "mode", "name": "Mode", "category": "mode", "current": "plan", "via_mode": true, "choices": choices});
    let rows = fold(&[json!({"type": "config", "options": [mode]}), call("t1", json!({})), update("t1", json!({"input": {"command": "ls"}})), json!({"type": "mode", "id": "ask"})]);
    let Body::Tools { calls, .. } = &rows[0].body else { panic!("a call") };
    assert_eq!(calls[0].input, json!({"command": "ls"}));
    assert_eq!(shown(&rows)[1..], ["divider: Mode: ask"]);
}

#[test]
fn clear_puts_new_session_where_another_handoff_names_its_agents() {
    let rows = fold(&[
        json!({"type": "app_context", "call": "c1", "text": "Row 2 is picked"}),
        json!({"type": "handoff", "from": "Codex", "to": "Codex"}),
        json!({"type": "handoff", "from": "Codex", "to": "Codex", "fresh": true}),
    ]);
    assert_eq!(shown(&rows), ["divider: Handed off from Codex to Codex", "divider: New session"]);
}

#[test]
fn the_agents_replay_replaces_the_prompts_typed_into_a_tui() {
    let rows = fold(&[user("typed"), json!({"type": "replay"}), user("replayed"), started(true)]);
    assert_eq!(shown(&rows), ["user: replayed", "divider: Resumed the agent's session"]);
}

#[test]
fn interactive_resources_keep_the_result_of_their_own_call() {
    let content = json!([{"type": "content", "content": {"type": "resource", "resource": {"uri": "ui://server/chart", "mimeType": "text/html;profile=mcp-app", "text": "<p>Chart</p>"}}}]);
    let rows = fold(&[
        call("one", json!({"input": {"filter": 1}, "content": content})),
        update("one", json!({"status": "completed", "output": "42"})),
        call("two", json!({"input": {"filter": 2}, "content": content})),
        update("two", json!({"status": "failed", "content": content, "output": "offline"})),
    ]);
    let apps: Vec<_> = rows
        .iter()
        .filter_map(|row| if let Body::Html { app: Some(app), .. } = &row.body { Some((app.key.as_str(), app.input.clone(), app.result.clone().unwrap(), app.html.as_str())) } else { None })
        .collect();
    let block = |text: &str| json!([{"type": "text", "text": text}]);
    assert_eq!(apps[0], ("one:ui://server/chart", json!({"filter": 1}), json!({"content": block("42")}), "<p>Chart</p>"));
    assert_eq!(apps[1], ("two:ui://server/chart", json!({"filter": 2}), json!({"content": block("offline"), "isError": true}), "<p>Chart</p>"));
    assert_eq!(apps.len(), 2);
}

#[test]
fn an_answer_marks_its_permission_with_the_name_of_the_picked_option() {
    let options = json!([{"id": "acceptForSession", "name": "Allow this command for the session", "kind": "allow_always"}]);
    let picked = |id: &str| json!({"outcome": {"outcome": "selected", "optionId": id}});
    let named: Vec<PermissionOption> = serde_json::from_value(options.clone()).unwrap();
    assert_eq!(answer_label(&picked("acceptForSession"), &named), "Allow this command for the session");
    assert_eq!(answer_label(&picked("allow_once"), &named), "allow once");
    let rows = fold(&[
        json!({"type": "permission", "request": {"id": 7}, "title": "Run ls", "options": options, "tool": {}}),
        json!({"type": "answered", "request": {"id": 7}, "answer": picked("acceptForSession")}),
    ]);
    let Body::Permission(permission) = &rows[0].body else { panic!("a permission") };
    assert_eq!(permission.answer.as_deref(), Some("Allow this command for the session"));
}

#[test]
fn a_plan_question_is_one_choice_with_titles() {
    let schema = json!({"properties": {"plan": {"oneOf": [{"const": "yes", "title": "Implement"}, {"const": "no", "title": "Keep planning"}]}}});
    let pair = |value: &str, title: &str| (value.to_string(), title.to_string());
    assert_eq!(single_choice(&schema), Some(("plan".into(), vec![pair("yes", "Implement"), pair("no", "Keep planning")])));
    assert_eq!(single_choice(&json!({"properties": {"a": {"enum": ["x"]}, "b": {"enum": ["y"]}}})), None);
}

fn marked(lines: &[(char, &str)]) -> Vec<DiffLine> {
    lines.iter().map(|(mark, line)| (*mark, line.to_string())).collect()
}

#[test]
fn a_diff_preview_keeps_the_changed_lines_and_two_around_them() {
    let old = "1\n2\n3\n4\n5\n6\n7\n";
    assert_eq!(diff_lines(old, "1\n2\n3\nfour\n5\n6\n7\n"), marked(&[(' ', "2"), (' ', "3"), ('-', "4"), ('+', "four"), (' ', "5"), (' ', "6")]));
    assert!(diff_lines(old, old).is_empty());
}

#[test]
fn an_edits_output_is_a_diff_only_when_every_row_has_a_mark_and_an_anchor() {
    let output = " ...\n aBcD│2\n-eFgH│3\n+iJkL│three\n ...\n\n[1 error in pears.ts]\n- fix it";
    assert_eq!(output_diff(output), marked(&[(' ', "..."), (' ', "2"), ('-', "3"), ('+', "three"), (' ', "...")]));
    assert_eq!(output_diff("-aBcD│a\u{2028}b\n+eFgH│a\rb"), marked(&[('-', "a\u{2028}b"), ('+', "a\rb")]));
    for other in ["", "- one\n- two", " aBcD│2", "+aBcD│2\nWrote 1 line"] {
        assert!(output_diff(other).is_empty(), "{other}");
    }
}

#[test]
fn mentions_are_files_skills_and_session_links() {
    let found = mentions("look at @src/main.rs, and @ade/Cargo.toml @opus with $review-pr, see ade://session/abc. Costs $5");
    assert_eq!(found, [Mention::File("src/main.rs".into()), Mention::File("ade/Cargo.toml".into()), Mention::Skill("review-pr".into()), Mention::Session("abc".into())]);
}

#[test]
fn a_prompt_from_diff_comments_reads_back_as_its_comments() {
    let prompt = "Review comments on your changes. Address each one:\n\n- a.rs (removed line 1): why: gone?\n- b.rs:3: name it\n  - and\n  test it";
    let pair = |anchor: &str, text: &str| (anchor.to_string(), text.to_string());
    assert_eq!(prompt_comments(prompt), Some(vec![pair("a.rs (removed line 1)", "why: gone?"), pair("b.rs:3", "name it\n- and\ntest it")]));
    assert_eq!(prompt_comments("fix the build"), None);
}

#[test]
fn a_turns_bounds_set_working_and_the_turns_of_a_replay_ended_before() {
    let mut live = LiveThread::stored(&records(&[user("go")]), None, false);
    live.append(&records(&[start()]));
    assert!(live.working);
    live.append(&records(&[text("done")]));
    live.append(&records(&[end("end_turn")]));
    assert_eq!((live.working, live.ended), (false, 1));
    assert_eq!(shown(&live.thread.rows), ["user: go", "footer: end_turn", "text: done"]);
    // One that ends in a later batch may still be of the replay.
    live.append(&records(&[json!({"type": "replay"}), start(), end("end_turn")]));
    live.append(&records(&[start(), end("end_turn")]));
    assert_eq!(live.ended, 1);
    // A session server is up after its history: what ends then was shown.
    live.append(&records(&[json!({"type": "link", "up": true}), start(), end("end_turn")]));
    assert_eq!(live.ended, 2);
}

#[test]
fn the_rows_of_a_replay_are_told_from_the_ones_after_it() {
    let replayed = |events: &[Value], stored: usize| -> Vec<bool> {
        let records = records(events);
        let mut live = LiveThread::stored(&records[..stored], None, false);
        live.append(&records[stored..]);
        live.thread.rows.iter().filter(|row| row.is_user()).map(|row| row.id < live.thread.replayed_to).collect()
    };
    // A session server names the session first and is up once its history is sent.
    let served = [json!({"type": "replay"}), started(false), user("old"), user("older"), json!({"type": "link", "up": true}), user("new")];
    assert_eq!(replayed(&served[..4], 0), [true, true]);
    for stored in [0, 3] {
        assert_eq!(replayed(&served, stored), [true, true, false]);
    }
    // An agent that loads its session starts after the history.
    assert_eq!(replayed(&[json!({"type": "replay"}), user("old"), started(true), user("new")], 0), [true, false]);
    assert_eq!(replayed(&[started(false), user("new")], 0), [false]);
}

#[test]
fn a_whole_turn_that_comes_at_once_has_the_usage_limits_read_again() {
    let mut live = LiveThread::default();
    live.append(&records(&[start(), end("end_turn")]));
    assert!(!live.working && live.thread.limits_revision != 0);
}

#[test]
fn the_last_usage_report_is_the_context_window() {
    let mut thread = Thread::default();
    thread.apply(&records(&[json!({"type": "usage", "used": 1000, "size": 200000, "cost": 0.5}), json!({"type": "usage", "used": 9000, "size": 200000, "cost": null})]));
    assert_eq!((thread.usage, thread.cost), (Some((9000, 200000)), Some(0.5)));
}

#[test]
fn cancelled_questions_stay_closed_when_a_new_turn_arrives() {
    let question = json!({"type": "question", "request": "q1", "message": "Ready?", "schema": {"properties": {"ready": {"type": "boolean"}}}});
    assert!(open_request(&fold(&[start(), question.clone(), end("cancelled"), start()])).is_none());
    assert!(open_request(&fold(&[start(), question])).is_some_and(|row| kind(row) == "question"));
}

#[test]
fn a_prompts_seq_names_its_turn_and_a_turn_start_only_one_no_prompt_began() {
    let rows = fold(&[user("Build"), start(), end("end_turn"), start()]);
    let turns: Vec<Option<u64>> = rows.iter().filter_map(|row| row.footer()).map(|footer| footer.turn).collect();
    assert_eq!(turns, [None, Some(3)]);
    assert!(matches!(rows[0].body, Body::User { seq: Some(0), at: Some(0), .. }));
}

#[test]
fn only_successful_visual_calls_recover_flattened_content() {
    let html = "<h1>Test</h1>";
    let render = json!({"title": "mcp__ade-visual__html_render preview", "input": {"html": html}});
    let flat = json!([{"type": "content", "content": {"type": "text", "text": html}}]);
    for event in [
        call("pending", render.clone()),
        call("failed", with(render.clone(), json!({"status": "failed"}))),
        call("other", json!({"title": "other", "input": {"html": html}, "status": "completed", "content": flat})),
    ] {
        assert!(!kinds(&fold(&[event])).contains(&"html"));
    }
    let rows = fold(&[call("render", render), update("render", json!({"status": "completed", "content": flat}))]);
    let shown: Vec<&str> = rows.iter().filter_map(|row| if let Body::Html { html, app: None } = &row.body { Some(&**html) } else { None }).collect();
    assert_eq!(shown, [html]);
}

#[test]
fn permission_cards_follow_the_exact_parent_or_step_in_this_turn_only() {
    let permission = |request: &str, tool: Value| json!({"type": "permission", "request": request, "tool": tool, "title": "Check", "options": []});
    let rows = fold(&[
        start(),
        call("one", json!({"kind": "subagent", "title": "A"})),
        call("step", json!({"parent": "one"})),
        call("two", json!({"kind": "subagent", "title": "B"})),
        permission("step-request", json!({"toolCallId": "step"})),
        permission("direct", json!({"_meta": {"claudeCode": {"parentToolUseId": "two"}}})),
        permission("unknown", json!({"toolCallId": "missing"})),
        end("end_turn"),
        start(),
        permission("next", json!({"toolCallId": "step"})),
    ]);
    let asking: Vec<Option<&str>> = rows.iter().filter_map(|row| if let Body::Permission(permission) = &row.body { Some(permission.subagent.as_deref()) } else { None }).collect();
    assert_eq!(asking, [Some("A"), Some("B"), None, None]);
}
