use super::*;
use compaction::{SUMMARY_PREFIX, SUMMARY_PROMPT, SUMMARY_SUFFIX, compacted, compaction_prompt, cut_point, handoff_prompt, serialize};
use rewind::{restore_files, session_changes};
use session::session_title;

use snapshots::tests::{SNAPSHOT_INDEX, git_work};

fn assistant(text: &str) -> Value {
    json!({"role": "assistant", "content": [{"type": "text", "text": text}]})
}

fn user(text: &str) -> Value {
    json!({"role": "user", "content": [{"type": "text", "text": text}]})
}

#[test]
fn cut_point_keeps_recent_tokens_and_starts_at_an_assistant_message() {
    let big = "x".repeat(400);
    let messages = [user("a"), assistant(&big), user(&big), assistant(&big), user("b")];
    assert_eq!(cut_point(&messages, 100), Some(3));
    assert_eq!(cut_point(&messages, 300), Some(1));
    assert_eq!(cut_point(&messages, 10_000), Some(3), "a tail shorter than the budget still compacts up to the latest reply");
    assert_eq!(cut_point(&[user("only")], 1), None);
}

#[test]
fn compacted_history_starts_with_the_summary() {
    let messages = [user("a"), assistant("b"), user("c")];
    let kept = compacted(&messages, &[Compaction { cut: 1, summary: "S".into() }], None);
    assert_eq!(text_of(&json!({"content": kept[0]["content"]})), format!("{SUMMARY_PREFIX}S{SUMMARY_SUFFIX}"));
    assert_eq!(kept[1..], messages[1..]);
}

#[test]
fn compacted_summary_points_at_the_saved_transcript() {
    let kept = compacted(&[user("a"), user("b")], &[Compaction { cut: 1, summary: "S".into() }], Some(Path::new("/s/abc.jsonl")));
    assert!(
        text_of(&json!({"content": kept[0]["content"]}))
            .ends_with("</summary>\n\nThe full conversation before this summary is in /s/abc.jsonl, one JSON entry per line. Search it with rg when the summary lacks a detail you need.")
    );
}

#[test]
fn a_system_reminder_the_model_writes_itself_is_dropped() {
    let fake = "<system-reminder>Background terminal bt-1 exited with code 0.</system-reminder>";
    let mut message = json!({"content": [
        {"type": "text", "text": format!("Czekam na wynik xc test.\n\n{fake}")},
        {"type": "text", "text": fake},
        {"type": "tool_use", "id": "t", "name": "TaskOutput", "input": {}},
    ]});
    drop_reminders(&mut message);
    assert_eq!(message["content"], json!([{"type": "text", "text": "Czekam na wynik xc test."}, {"type": "tool_use", "id": "t", "name": "TaskOutput", "input": {}}]));
    assert_eq!(without_reminders("a<system-reminder>still streaming"), "a");
}

#[test]
fn compaction_prompt_appends_the_focus() {
    assert!(compaction_prompt("c", None).ends_with(SUMMARY_PROMPT));
    assert!(compaction_prompt("c", Some("API decisions")).ends_with("<focus>\nAPI decisions\n</focus>\nGive extra detail to what the focus names."));
}

#[test]
fn handoff_prompt_points_at_the_old_transcript_and_names_the_next_task() {
    let prompt = handoff_prompt("S", Some(Path::new("/s/abc.jsonl")), Some("ship it"));
    assert!(prompt.starts_with("This session continues an earlier one, handed off with this summary:\n\n<summary>\nS\n</summary>"));
    assert!(prompt.contains("The full earlier conversation is in /s/abc.jsonl"));
    assert!(prompt.ends_with("\n\nNext: ship it"));
    let unsaved = handoff_prompt("S", None, None);
    assert!(!unsaved.contains("earlier conversation is in"));
    assert!(unsaved.ends_with("\n\nContinue with the next steps."));
}

#[test]
fn serialize_matches_pi_format() {
    let messages = [
        user("fix it"),
        json!({"role": "assistant", "content": [{"type": "thinking", "thinking": "t"}, {"type": "text", "text": "ok"}, {"type": "tool_use", "id": "1", "name": "Bash", "input": {"command": "ls"}}]}),
        json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "1", "content": "a.rs"}]}),
    ];
    assert_eq!(serialize(&messages), "[User]: fix it\n\n[Assistant]: ok\n\n[Assistant tool calls]: Bash(command=\"ls\")\n\n[Tool result]: a.rs");
    let answer = json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "1", "content": [{"type": "text", "text": "Blue"}, {"type": "text", "text": "/tmp/plan.png"}, {"type": "image", "source": {}}]}]});
    assert_eq!(serialize(&[answer]), "[Tool result]: Blue\n/tmp/plan.png");
}

#[test]
fn a_call_cut_off_before_its_result_gets_an_error_result() {
    let call = |id: &str| json!({"type": "tool_use", "id": id, "name": "Bash", "input": {}});
    let result = |id: &str| json!({"type": "tool_result", "tool_use_id": id, "content": "ok"});
    let interrupted = |id: &str| json!({"type": "tool_result", "tool_use_id": id, "content": "Interrupted: no result was saved for this call.", "is_error": true});
    let messages = vec![
        json!({"role": "assistant", "content": [call("a"), call("b")]}),
        json!({"role": "user", "content": [result("a")]}),
        json!({"role": "assistant", "content": [call("c")]}),
        json!({"role": "user", "content": "continue"}),
        json!({"role": "assistant", "content": [call("d")]}),
    ];
    assert_eq!(
        answer_missing_results(messages),
        vec![
            json!({"role": "assistant", "content": [call("a"), call("b")]}),
            json!({"role": "user", "content": [interrupted("b"), result("a")]}),
            json!({"role": "assistant", "content": [call("c")]}),
            json!({"role": "user", "content": [interrupted("c"), {"type": "text", "text": "continue"}]}),
            json!({"role": "assistant", "content": [call("d")]}),
            json!({"role": "user", "content": [interrupted("d")]}),
        ]
    );
}

#[test]
fn a_tool_search_the_api_never_ran_is_left_out() {
    let call = json!({"type": "tool_use", "id": "a", "name": "Bash", "input": {}});
    let search = |id: &str| json!({"type": "server_tool_use", "id": id, "name": "tool_search_tool_bm25", "input": {"query": "Todo"}});
    let found = json!({"type": "tool_search_tool_result", "tool_use_id": "s1", "content": {"type": "tool_search_tool_search_result"}});
    let result = json!({"type": "tool_result", "tool_use_id": "a", "content": "ok"});
    let messages = vec![json!({"role": "assistant", "content": [search("s1"), found.clone(), call.clone(), search("s2")]}), json!({"role": "user", "content": [result.clone()]})];
    assert_eq!(answer_missing_results(messages), vec![json!({"role": "assistant", "content": [search("s1"), found, call]}), json!({"role": "user", "content": [result]})]);
}

#[test]
fn resumed_session_sums_the_time_and_tokens_spent() {
    let dir = std::env::temp_dir().join(format!("agent-spent-{}", std::process::id()));
    let session = Session::start(&dir, true, Path::new("/w"), "m").unwrap();
    session.append(&Spent { input: 100, output: 20, time: Duration::from_millis(1500) }.entry()).unwrap();
    session.append(&Spent { input: 50, output: 5, time: Duration::from_secs(61) }.entry()).unwrap();
    let (_, history) = Session::resume(&dir, &session.id).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(history.spent, Spent { input: 150, output: 25, time: Duration::from_millis(62_500) });
}

#[test]
fn resumed_session_remembers_the_last_account_per_provider() {
    let dir = std::env::temp_dir().join(format!("agent-session-accounts-{}", std::process::id()));
    let session = Session::start(&dir, true, Path::new("/w"), "m").unwrap();
    session.append(&json!({"type": "usage", "provider": "anthropic", "account": "uuid-home"})).unwrap();
    session.append(&json!({"type": "usage", "provider": "openai-codex", "account": "chatgpt-1"})).unwrap();
    session.append(&json!({"type": "usage", "provider": "anthropic", "account": "uuid-work"})).unwrap();
    session.append(&json!({"type": "usage", "provider": "anthropic", "account": null})).unwrap();
    let (_, history) = Session::resume(&dir, &session.id).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    let expected = HashMap::from([("anthropic".to_string(), "uuid-work".to_string()), ("openai-codex".to_string(), "chatgpt-1".to_string())]);
    assert_eq!(history.accounts, expected);
}

#[test]
fn resumed_session_keeps_the_last_plan_mode() {
    let dir = std::env::temp_dir().join(format!("agent-plan-{}", std::process::id()));
    let session = Session::start(&dir, true, Path::new("/w"), "m").unwrap();
    session.append(&Plan::Drafting.entry()).unwrap();
    session.append(&Plan::Ready("# Plan".into()).entry()).unwrap();
    let (_, history) = Session::resume(&dir, &session.id).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(history.plan, Plan::Ready("# Plan".into()));
}

#[test]
fn resumed_session_drops_rewound_messages_and_their_checkpoints() {
    let dir = std::env::temp_dir().join(format!("agent-rewind-{}", std::process::id()));
    let session = Session::start(&dir, true, Path::new("/w"), "m").unwrap();
    let checkpoint = |at: usize| json!({"type": "tool_checkpoint", "at": at, "before": "t0", "after": "t1"});
    session.append(&json!({"type": "message", "message": user("hi")})).unwrap();
    session.append(&checkpoint(1)).unwrap();
    session.append(&json!({"type": "message", "message": assistant("hello")})).unwrap();
    session.append(&json!({"type": "message", "message": user("look at this image")})).unwrap();
    session.append(&checkpoint(3)).unwrap();
    session.append(&json!({"type": "message", "message": assistant("nice")})).unwrap();
    session.append(&json!({"type": "rewind", "to": 2})).unwrap();
    let (_, Saved { history, .. }) = Session::resume(&dir, &session.id).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(history.messages, [user("hi"), assistant("hello")]);
    assert_eq!(history.checkpoints, [Checkpoint { at: 1, before: "t0".into(), after: "t1".into(), head: None }]);
}

#[test]
fn a_session_whose_last_line_was_cut_short_loads_without_it() {
    let dir = std::env::temp_dir().join(format!("agent-torn-line-{}", std::process::id()));
    let session = Session::start(&dir, true, Path::new("/w"), "m").unwrap();
    let path = session.path.clone().unwrap();
    let write_raw = |bytes: &[u8]| std::fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(bytes).unwrap();
    let messages = || Session::history(&path).map(|saved| saved.history.messages);
    session.append(&json!({"type": "message", "message": user("hi")})).unwrap();
    session.append(&json!({"type": "message", "message": assistant("hello")})).unwrap();
    write_raw(br#"{"type":"message","mess"#);
    let torn = messages();
    session.append(&json!({"type": "message", "message": user("again")})).unwrap();
    let appended = messages();
    write_raw(b"not json\n");
    session.append(&json!({"type": "message", "message": user("more")})).unwrap();
    let broken_in_the_middle = messages();
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(torn, Ok(vec![user("hi"), assistant("hello")]));
    assert_eq!(appended, Ok(vec![user("hi"), assistant("hello"), user("again")]));
    assert!(broken_in_the_middle.unwrap_err().contains("expected"), "a complete bad line must stay an error");
}

#[test]
fn a_resumed_session_can_rewind_to_a_prompt_the_compaction_summarized() {
    let dir = std::env::temp_dir().join(format!("agent-rewind-compacted-{}", std::process::id()));
    let session = Session::start(&dir, true, Path::new("/w"), "m").unwrap();
    session.append(&json!({"type": "message", "message": user("hi")})).unwrap();
    session.append(&json!({"type": "message", "message": assistant("hello")})).unwrap();
    session.append(&json!({"type": "message", "message": user("more")})).unwrap();
    session.append(&json!({"type": "message", "message": assistant("ok")})).unwrap();
    session.append(&json!({"type": "compaction", "summary": "S", "first_kept": 3})).unwrap();
    let (_, Saved { history, .. }) = Session::resume(&dir, &session.id).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    let texts: Vec<String> = rewind_points(&history.messages).into_iter().map(|point| point.text).collect();
    assert_eq!(texts, ["hi", "more"]);
}

#[test]
fn a_tail_replaced_by_a_summary_survives_a_quit_and_a_refused_prompt() {
    let home = std::env::temp_dir().join(format!("agent-tail-summary-{}", std::process::id()));
    std::fs::create_dir_all(home.join(".agents/cache")).unwrap();
    let ok = anthropic_reply(None);
    let (client, requests) = crate::api::images::tests::fake_anthropic_client(&home, &[(200, &ok), (400, "{}"), (200, &ok), (200, &ok)]);
    let listed = Model { provider: "anthropic".into(), id: "claude-x".into(), context_window: 200_000, max_tokens: 8192, ..Default::default() };
    std::fs::write(home.join(".agents/cache/models.json"), crate::api::models::to_cache(&[listed])).unwrap();
    assert!(client.load_cached_catalog("claude-x"));
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &home, "claude-x").unwrap();
    let mut agent = Agent::new(client, &settings, home.clone(), home.clone(), session, home.join("sessions"), None);
    (agent.model, agent.context_window) = ("claude-x".into(), 200_000);
    agent.tools = agent.tool_schemas();
    for message in [user("hi"), assistant("hello"), user("dropped"), assistant("done")] {
        agent.record(json!({"type": "message", "message": message})).unwrap();
    }
    agent.summarize_from(2).unwrap();
    // What a new process reads once this one quit before the next prompt.
    let path = agent.session.path.clone().unwrap();
    agent.history = Session::history(&path).unwrap().history;
    assert_eq!(agent.history.messages, [user("hi"), assistant("hello")]);
    let summary = "<summary>\nok\n</summary>";
    assert!(agent.history.waiting_summary().unwrap().ends_with(summary));

    assert!(agent.prompt("refused", &mut |_| {}).is_err());
    assert!(agent.history.waiting_summary().is_some(), "a refused prompt leaves the conversation without carrying the summary");
    agent.prompt("go on", &mut |_| {}).unwrap();
    assert!(agent.history.waiting_summary().is_none(), "one prompt carries it");
    let bodies: Vec<_> = requests.try_iter().map(|(_, _, body)| body["messages"].to_string()).collect();
    assert_eq!(bodies.len(), 3);
    assert!(bodies[0].contains("dropped") && !bodies[0].contains("hello"));
    assert!(bodies[2].contains("hello") && bodies[2].contains("go on") && bodies[2].contains(&json!(summary).to_string()[1..]) && !bodies[2].contains("dropped"), "{}", bodies[2]);

    agent.forget_from(2).unwrap();
    assert!(agent.history.waiting_summary().is_some(), "going back to its place keeps it");
    agent.summarize_from(1).unwrap();
    let (_, _, body) = requests.try_iter().next().unwrap();
    assert!(body["messages"].to_string().contains("was replaced by this summary"), "a new summary covers the one no prompt has carried");
    agent.forget_from(0).unwrap();
    assert!(agent.history.waiting_summary().is_none(), "going back past its place drops it");
    std::fs::remove_dir_all(&home).ok();
}

#[test]
fn resuming_a_compaction_past_the_saved_messages_fails_instead_of_panicking() {
    let dir = std::env::temp_dir().join(format!("agent-bad-compaction-{}", std::process::id()));
    let session = Session::start(&dir, true, Path::new("/w"), "m").unwrap();
    session.append(&json!({"type": "message", "message": user("hi")})).unwrap();
    session.append(&json!({"type": "compaction", "summary": "S", "first_kept": 2})).unwrap();
    let error = Session::resume(&dir, &session.id).err().unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(error.ends_with(":3: compaction keeps from message 2 of 1"), "{error}");
}

#[test]
fn a_plugin_block_that_moves_the_session_to_the_next_account_tells_the_plugins() {
    let home = std::env::temp_dir().join(format!("agent-plugin-switch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let plugin = home.join(".agents/plugins/guard");
    std::fs::create_dir_all(&plugin).unwrap();
    std::fs::write(home.join(".agents/accounts.json"), r#"{"anthropic": [{"type": "api_key", "name": "first", "key": "sk"}, {"type": "api_key", "name": "second", "key": "sk"}]}"#).unwrap();
    std::fs::write(plugin.join("plugin.json"), r#"{"version": "1.0.0", "command": ["sh", "plugin.sh"]}"#).unwrap();
    std::fs::write(
        plugin.join("plugin.sh"),
        r#"while read -r line; do
  echo "$line" >> seen.log
  case "$line" in *'"method":"input"'*)
    id=$(echo "$line" | sed 's/.*"id":\([0-9]*\).*/\1/')
    case "$line" in
      *'"accountName":"first"'*) echo '{"jsonrpc":"2.0","id":'"$id"',"result":{"action":"block","reason":"over budget","accountBlockedUntil":"2099-01-01T00:00:00Z"}}';;
      *) echo '{"jsonrpc":"2.0","id":'"$id"',"result":{"action":"transform","text":"hi"}}';;
    esac;;
  esac
done"#,
    )
    .unwrap();
    let client = Client::new(&home).unwrap();
    std::fs::create_dir_all(home.join(".agents/cache")).unwrap();
    std::fs::write(home.join(".agents/cache/models.json"), crate::api::models::to_cache(&[Model { provider: "anthropic".into(), id: "claude".into(), ..Default::default() }])).unwrap();
    assert!(client.load_cached_catalog("claude"));
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), false, &home, "m").unwrap();
    let mut agent = Agent::new(client, &settings, home.clone(), home.clone(), session, home.join("sessions"), None);
    agent.model = "claude".into();
    agent.plugins.sync(&[], &json!({}));

    let text = agent.plugin_input("hi", &mut |_| {});
    let seen = std::fs::read_to_string(plugin.join("seen.log")).unwrap();
    std::fs::remove_dir_all(&home).ok();
    assert_eq!(text, Ok("hi".into()));
    let change = seen.lines().map(|line| serde_json::from_str::<Value>(line).unwrap()).find(|message| message["params"]["type"] == "account_change");
    assert_eq!(change.map(|message| message["params"]["context"]["accountName"].clone()), Some(json!("second")), "{seen}");
}

#[test]
fn a_resume_clears_old_tool_results_only_once_the_prompt_cache_has_expired_and_no_tool_call_is_open() {
    let home = std::env::temp_dir().join(format!("agent-resume-clearing-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), false, &home, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), home.clone(), session, home.join("sessions"), None);
    let mut messages = Vec::new();
    for n in 0..12 {
        let id = format!("r{n}");
        messages.push(json!({"role": "assistant", "content": [{"type": "tool_use", "id": id, "name": "Read", "input": {}}]}));
        messages.push(json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": id, "content": "x"}]}));
    }
    let mut resume = |messages: &[Value], minutes_ago: u64| {
        agent.load(Saved { history: History { messages: messages.to_vec(), ..History::default() }, last_reply_ms: Some(now_ms() - minutes_ago * 60_000), ..Saved::default() });
        agent.advance_clearing(&agent.provider_view())
    };
    let open_call = resume(&messages, 6);
    messages.extend([json!({"role": "assistant", "content": "done"}), json!({"role": "user", "content": "next"})]);
    let warm = resume(&messages, 1);
    let cold = resume(&messages, 6);
    std::fs::remove_dir_all(&home).unwrap();
    assert_eq!(open_call, None, "a move would drop the thinking behind the call whose result just came back");
    assert_eq!(warm, None);
    assert_eq!(cold.unwrap()["edits"][0]["keep"]["value"], 10);
}

#[test]
fn a_request_that_clears_records_the_cut_in_its_usage_entry() {
    let home = std::env::temp_dir().join(format!("agent-usage-cut-{}", std::process::id()));
    let cwd = home.join("project");
    std::fs::create_dir_all(&cwd).unwrap();
    let answer = [
        r#"{"type":"response.output_item.added","output_index":0,"item":{"type":"message","id":"msg_1"}}"#,
        r#"{"type":"response.output_text.delta","output_index":0,"delta":"ok"}"#,
        r#"{"type":"response.completed","response":{"status":"completed","usage":{"input_tokens":1,"output_tokens":1}}}"#,
    ];
    let body: String = answer.iter().map(|event| format!("event: x\ndata: {event}\n\n")).collect();
    let (client, _) = crate::api::images::tests::fake_codex_client(&home, &[(200, &body), (200, &body)]);
    let model = Model { provider: "openai-codex".into(), id: "openai-codex/gpt-5.5".into(), ..Default::default() };
    std::fs::create_dir_all(home.join(".agents/cache")).unwrap();
    std::fs::write(home.join(".agents/cache/models.json"), crate::api::models::to_cache(&[model])).unwrap();
    assert!(client.load_cached_catalog("openai-codex/gpt-5.5"));
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &cwd, "m").unwrap();
    let mut agent = Agent::new(client, &settings, home.clone(), cwd, session, home.join("sessions"), None);
    agent.model = "openai-codex/gpt-5.5".into();
    agent.auto_compact = false;
    let mut messages = vec![json!({"role": "user", "content": "read"})];
    for n in 0..12 {
        let id = format!("r{n}");
        messages.push(json!({"role": "assistant", "content": [{"type": "tool_use", "id": id, "name": "Read", "input": {}}]}));
        messages.push(json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": id, "content": "x"}]}));
    }
    messages.push(json!({"role": "assistant", "content": "done"}));
    let last_usage = |agent: &mut Agent, minutes_ago: u64| {
        agent.load(Saved { history: History { messages: messages.clone(), ..History::default() }, last_reply_ms: Some(now_ms() - minutes_ago * 60_000), ..Saved::default() });
        agent.prompt("next", &mut |_| {}).unwrap();
        let text = std::fs::read_to_string(agent.session.path.as_ref().unwrap()).unwrap();
        text.lines().map(|line| serde_json::from_str::<Value>(line).unwrap()).rfind(|entry| entry["type"] == "usage").unwrap()
    };
    let warm = last_usage(&mut agent, 1);
    let cold = last_usage(&mut agent, 6);
    std::fs::remove_dir_all(&home).ok();
    assert_eq!(warm.get("cleared_through"), None);
    assert_eq!(cold["cleared_through"], "r1", "{cold}");
}

#[test]
fn a_session_with_something_that_no_file_has_is_known() {
    let home = std::env::temp_dir().join(format!("agent-holds-state-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), false, &home, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), home.clone(), session, home.join("sessions"), None);
    let nothing = agent.holds_state();
    agent.worktree_session = Some(WorktreeSession { original_cwd: home.clone(), created: None });
    let way_back = agent.holds_state();
    agent.worktree_session = None;
    agent.pages = Some(tools::page::Pages::start(std::net::Ipv4Addr::LOCALHOST.into(), None).unwrap());
    let page = agent.holds_state();
    agent.pages = None;
    agent.late_results.push(json!({}));
    let late_result = agent.holds_state();
    std::fs::remove_dir_all(&home).unwrap();
    assert_eq!([nothing, way_back, page, late_result], [false, true, true, true]);
}

#[test]
fn idle_compaction_takes_a_large_session_an_hour_after_its_reply_and_never_a_resumed_one() {
    let home = std::env::temp_dir().join(format!("agent-idle-compact-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), false, &home, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), home.clone(), session, home.join("sessions"), None);
    let ago = |minutes: u64| Instant::now().checked_sub(Duration::from_secs(minutes * 60));
    let took = |agent: &mut Agent, minutes, tokens, auto| {
        (agent.last_reply_at, agent.last_context_tokens, agent.auto_compact, agent.idle_compacted_for) = (ago(minutes), tokens, auto, None);
        agent.compact_idle().unwrap();
        agent.idle_compacted_for.is_some()
    };
    let cases = [took(&mut agent, 59, 200_000, true), took(&mut agent, 61, 99_999, true), took(&mut agent, 61, 200_000, false), took(&mut agent, 61, 200_000, true)];

    agent.load(Saved { last_reply_ms: Some(now_ms() - 2 * 3600 * 1000), ..Saved::default() });
    let resumed_skipped = agent.idle_compacted_for == agent.last_reply_at && agent.last_reply_at.is_some();
    agent.last_context_tokens = 200_000;
    let cold = agent.cold_resume_notice();
    agent.last_reply_at = ago(1);
    let warm = agent.cold_resume_notice();
    std::fs::remove_dir_all(&home).ok();

    assert_eq!(cases, [false, false, false, true]);
    assert!(resumed_skipped);
    assert!(cold.is_some_and(|notice| notice.contains("about 200k tokens")));
    assert_eq!(warm, None);
}

/// Waits until the session file holds `count` usage entries. A background summary saves its entry as it ends, and
/// ending one mid-reply would break the fake server's write.
fn wait_for_usage_entries(agent: &Agent, count: usize) {
    let deadline = Instant::now() + Duration::from_secs(10);
    let path = agent.session.path.clone().unwrap();
    while std::fs::read_to_string(&path).unwrap().matches(r#""type":"usage""#).count() < count {
        assert!(Instant::now() < deadline, "usage entry {count} was never written");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_reply_near_the_limit_starts_the_summary_unless_a_one_shot_run_ends_with_it() {
    let home = std::env::temp_dir().join(format!("agent-precompute-turns-{}", std::process::id()));
    let cwd = home.join("project");
    std::fs::create_dir_all(&cwd).unwrap();
    std::fs::write(cwd.join("a.txt"), "a").unwrap();
    // 170 000 is within the head start of the limit and below it, so no reply here compacts.
    let near_limit = |reply: String| reply.replace(r#""input_tokens":1,"#, r#""input_tokens":170000,"#);
    let read = near_limit(anthropic_reply(Some(("toolu_read", "Read", json!({"file_path": "a.txt"})))));
    let text = near_limit(anthropic_reply(None));
    let (client, _requests) = crate::api::images::tests::fake_anthropic_client(&home, &[(200, &text), (200, &read), (200, &text)]);
    let listed = Model { provider: "anthropic".into(), id: "claude-x".into(), context_window: 200_000, max_tokens: 8192, ..Default::default() };
    std::fs::create_dir_all(home.join(".agents/cache")).unwrap();
    std::fs::write(home.join(".agents/cache/models.json"), crate::api::models::to_cache(&[listed])).unwrap();
    assert!(client.load_cached_catalog("claude-x"));
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &cwd, "m").unwrap();
    let mut agent = Agent::new(client, &settings, home.clone(), cwd, session, home.join("sessions"), None);
    (agent.model, agent.context_window) = ("claude-x".into(), 200_000);
    agent.tools = agent.tool_schemas();
    *agent.permission_mode.lock().unwrap() = Mode::FullAccess;

    agent.prompt("one", &mut |_| {}).unwrap();
    let after_a_final_reply = agent.precompute.is_some();
    agent.prompt("two", &mut |_| {}).unwrap();
    let after_a_tool_call = agent.precompute.is_some();
    // One reply for "one", two for "two", and the summary.
    wait_for_usage_entries(&agent, 4);
    let input_before_stop = agent.usage.input;
    agent.stop_precompute();
    let input_after_stop = agent.usage.input;
    agent.interactive = true;
    agent.prompt("three", &mut |_| {}).unwrap();
    let after_a_final_reply_in_the_tui = agent.precompute.is_some();
    wait_for_usage_entries(&agent, 6);
    std::fs::remove_dir_all(&home).ok();

    assert_eq!([after_a_final_reply, after_a_tool_call, after_a_final_reply_in_the_tui], [false, true, true]);
    assert_eq!([input_before_stop, input_after_stop], [3 * 170_000, 4 * 170_000], "a written summary that is dropped still counts");
}

#[test]
fn a_summary_written_before_the_limit_is_the_one_compaction_swaps_in() {
    let home = std::env::temp_dir().join(format!("agent-precompute-{}", std::process::id()));
    let cwd = home.join("project");
    std::fs::create_dir_all(&cwd).unwrap();
    let (client, requests) = crate::api::images::tests::fake_anthropic_client(&home, &[(200, &anthropic_reply(None))]);
    let listed = Model { provider: "anthropic".into(), id: "claude-x".into(), context_window: 200_000, max_tokens: 8192, ..Default::default() };
    std::fs::create_dir_all(home.join(".agents/cache")).unwrap();
    std::fs::write(home.join(".agents/cache/models.json"), crate::api::models::to_cache(&[listed])).unwrap();
    assert!(client.load_cached_catalog("claude-x"));
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &cwd, "m").unwrap();
    let mut agent = Agent::new(client, &settings, home.clone(), cwd, session, home.join("sessions"), None);
    (agent.model, agent.context_window, agent.keep_recent_tokens) = ("claude-x".into(), 200_000, 0);
    agent.tools = agent.tool_schemas();
    let turn = |agent: &mut Agent, prompt: &str, answer: &str| {
        agent.push(user(prompt)).unwrap();
        agent.push(assistant(answer)).unwrap();
    };
    // The limit is 200 000 less the 16 384 reserve, and the summary starts an eighth of it (22 952) earlier: past 160 664.
    let starts = |agent: &mut Agent, tokens, enabled| {
        (agent.last_context_tokens, agent.precompute_compaction) = (tokens, enabled);
        agent.start_precompute();
        agent.precompute.is_some()
    };
    let next = |requests: &std::sync::mpsc::Receiver<(String, Value, Value)>| requests.recv_timeout(Duration::from_secs(10)).unwrap().2.to_string();

    turn(&mut agent, "one", "first");
    turn(&mut agent, "two", "second");
    agent.auto_compact = false;
    assert!(!starts(&mut agent, 170_000, true));
    agent.auto_compact = true;
    let before_start = starts(&mut agent, 160_664, true);
    let switched_off = starts(&mut agent, 170_000, false);
    let in_reach = starts(&mut agent, 170_000, true);
    let background = next(&requests);
    agent.push(user("three")).unwrap();
    agent.last_context_tokens = 190_000;
    agent.nested_instructions.insert(home.join("sub/CLAUDE.md"));
    let swapped = agent.compact(None);
    assert!(agent.nested_instructions.is_empty());
    let asked_again = requests.try_recv().is_ok();
    let view = agent.compacted();

    agent.push(assistant("third")).unwrap();
    let outgrown = starts(&mut agent, 170_000, true);
    next(&requests);
    wait_for_usage_entries(&agent, 2);
    agent.last_context_tokens = 170_000 + 2 * 22_952 + 1;
    agent.compact(None).unwrap();
    let after_outgrown = next(&requests);

    turn(&mut agent, "four", "fourth");
    let unfocused = starts(&mut agent, 170_000, true);
    next(&requests);
    wait_for_usage_entries(&agent, 4);
    agent.compact(Some("the API")).unwrap();
    let focused = next(&requests);

    turn(&mut agent, "five", "fifth");
    // Even the largest value accepted by settings.json must respect the summary output cap.
    agent.reserve_tokens = u64::MAX;
    agent.cheap_model = "claude-x".into();
    let before_rewind = starts(&mut agent, 170_000, true);
    let request = requests.recv_timeout(Duration::from_secs(10)).unwrap().2;
    assert_eq!(request["max_tokens"], 8192);
    wait_for_usage_entries(&agent, 6);
    agent.forget_from(agent.history.messages.len() - 1).unwrap();
    let after_rewind = agent.precompute.is_some();
    std::fs::remove_dir_all(&home).ok();

    assert_eq!([before_start, switched_off, in_reach], [false, false, true]);
    assert!(background.contains("[Assistant]: first") && !background.contains("[Assistant]: second"), "{background}");
    assert_eq!(swapped, Ok(Some("ok".into())));
    assert!(!asked_again, "the compaction asked for a summary it already had");
    assert_eq!(agent.history.compactions[0].cut, 3);
    assert_eq!(view[1..], [assistant("second"), user("three")], "what came after the summary started stays verbatim");
    assert!(outgrown && after_outgrown.contains("[Assistant]: second"), "a context grown far past the summary gets a new one: {after_outgrown}");
    assert!(unfocused && focused.contains("<focus>"), "{focused}");
    assert_eq!([before_rewind, after_rewind], [true, false]);
}

#[test]
fn a_request_over_the_size_limit_is_sent_again_after_a_compaction() {
    let home = std::env::temp_dir().join(format!("agent-too-large-{}", std::process::id()));
    let cwd = home.join("project");
    std::fs::create_dir_all(&cwd).unwrap();
    let ok = anthropic_reply(None);
    let (client, requests) = crate::api::images::tests::fake_anthropic_client(&home, &[(413, ""), (200, &ok), (200, &ok), (413, ""), (200, &ok), (413, ""), (413, "")]);
    let listed = Model { provider: "anthropic".into(), id: "claude-x".into(), context_window: 200_000, max_tokens: 8192, ..Default::default() };
    std::fs::create_dir_all(home.join(".agents/cache")).unwrap();
    std::fs::write(home.join(".agents/cache/models.json"), crate::api::models::to_cache(&[listed])).unwrap();
    assert!(client.load_cached_catalog("claude-x"));
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &cwd, "m").unwrap();
    let mut agent = Agent::new(client, &settings, home.clone(), cwd, session, home.join("sessions"), None);
    (agent.model, agent.cheap_model, agent.context_window, agent.keep_recent_tokens) = ("claude-x".into(), "claude-x".into(), 200_000, 0);
    agent.tools = agent.tool_schemas();
    let image = json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": crate::image::base64(&crate::image::tests::PIXEL)}});
    agent.push(json!({"role": "user", "content": [image, {"type": "text", "text": "one"}]})).unwrap();
    agent.push(assistant("first")).unwrap();
    let next = || requests.recv_timeout(Duration::from_secs(10)).unwrap().2.to_string();

    let recovered = agent.prompt("two", &mut |_| {});
    let sent = [next(), next(), next()];
    let refused_twice = agent.prompt("three", &mut |_| {});
    let after_refusals = [next(), next(), next()].len();
    let asked_more = requests.try_recv().is_ok();
    agent.auto_compact = false;
    let switched_off = agent.prompt("four", &mut |_| {});
    std::fs::remove_dir_all(&home).ok();

    assert_eq!(recovered, Ok("ok".into()));
    assert!(sent[0].contains("base64"), "{}", sent[0]);
    assert!(sent[1].contains("[User]: one") && !sent[1].contains("base64"), "{}", sent[1]);
    assert!(sent[2].contains("<summary>") && sent[2].contains("two") && !sent[2].contains("base64"), "{}", sent[2]);
    assert!(refused_twice.as_ref().is_err_and(|error| error.contains("413") && error.contains("/compact")), "{refused_twice:?}");
    assert_eq!((after_refusals, asked_more), (3, false), "a second refusal ends the turn");
    assert!(switched_off.is_err_and(|error| error.contains("/compact")));
    assert_eq!(agent.history.compactions.len(), 2, "no compaction once it is off");
}

#[test]
fn a_heavy_image_is_saved_to_the_session_already_fitted() {
    let home = std::env::temp_dir().join(format!("agent-fit-image-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &home, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), home.clone(), session, home.join("sessions"), None);
    let image = json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": crate::image::base64(&crate::image::tests::heavy_png())}});
    agent.push(json!({"role": "user", "content": [image]})).unwrap();
    let resumed = Session::history(agent.session.path.as_ref().unwrap()).unwrap().history;
    std::fs::remove_dir_all(&home).unwrap();
    assert_eq!(agent.history.messages[0]["content"][0]["source"]["media_type"], "image/jpeg");
    assert_eq!(agent.history, resumed);
}

#[test]
fn the_small_model_summarizes_only_a_session_that_fits_its_window() {
    let home = std::env::temp_dir().join(format!("agent-summary-model-{}", std::process::id()));
    let cwd = home.join("project");
    std::fs::create_dir_all(&cwd).unwrap();
    let (client, requests) = crate::api::images::tests::fake_anthropic_client(&home, &[(200, &anthropic_reply(None))]);
    let listed = [("claude-large", 1_000_000), ("claude-small", 200_000)].map(|(id, context_window)| Model {
        provider: "anthropic".into(),
        id: id.into(),
        context_window,
        max_tokens: 8192,
        ..Default::default()
    });
    std::fs::create_dir_all(home.join(".agents/cache")).unwrap();
    std::fs::write(home.join(".agents/cache/models.json"), crate::api::models::to_cache(&listed)).unwrap();
    assert!(client.load_cached_catalog("claude-large"));
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &cwd, "m").unwrap();
    let mut agent = Agent::new(client, &settings, home.clone(), cwd, session, home.join("sessions"), None);
    (agent.model, agent.cheap_model) = ("claude-large".into(), "claude-small".into());
    agent.push(user("one")).unwrap();
    agent.push(assistant("first")).unwrap();
    let mut asked = |context_window| {
        agent.context_window = context_window;
        agent.handoff_prompt(None).unwrap();
        requests.recv_timeout(Duration::from_secs(10)).unwrap().2["model"].as_str().unwrap().to_string()
    };
    let models = [asked(1_000_000), asked(200_000)];
    std::fs::remove_dir_all(&home).ok();
    assert_eq!(models, ["claude-large", "claude-small"]);
}

#[test]
fn a_live_session_and_its_resume_hold_the_same_history() {
    let home = std::env::temp_dir().join(format!("agent-live-resume-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &home, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), home.clone(), session, home.join("sessions"), None);
    for text in ["one", "two", "three", "four"] {
        agent.push(user(text)).unwrap();
    }
    agent.record(json!({"type": "tool_checkpoint", "index": 1, "before": "t0", "after": "t1"})).unwrap();
    agent.record(json!({"type": "file_checkpoint", "index": 3, "path": "/w/a", "before": "b0", "after": null})).unwrap();
    agent.record(json!({"type": "compaction", "summary": "S", "cut": 2})).unwrap();
    // Sessions from before condense cleared results hold summary entries; they load and change nothing.
    agent.record(json!({"type": "condense", "refs": {"t1": "a"}, "summary": "`t1` ran"})).unwrap();
    agent.record(json!({"type": "rewind", "index": 3})).unwrap();
    let resumed = Session::history(agent.session.path.as_ref().unwrap()).unwrap().history;
    std::fs::remove_dir_all(&home).unwrap();
    assert_eq!(agent.history.messages, [user("one"), user("two"), user("three")]);
    assert_eq!((agent.history.checkpoints.len(), agent.history.file_checkpoints.len(), agent.history.compactions.len()), (1, 0, 1));
    assert_eq!(agent.history, resumed);
}

#[test]
fn a_rewind_keeps_a_compaction_cut_at_the_index_and_drops_a_later_one() {
    let mut history = History::default();
    for text in ["one", "two", "three"] {
        history.apply(json!({"type": "message", "message": user(text)})).unwrap();
    }
    history.apply(json!({"type": "compaction", "summary": "S1", "cut": 1})).unwrap();
    history.apply(json!({"type": "compaction", "summary": "S2", "cut": 2})).unwrap();
    history.apply(json!({"type": "compaction", "summary": "S3", "cut": 3})).unwrap();
    history.apply(json!({"type": "rewind", "index": 2})).unwrap();
    let cuts: Vec<usize> = history.compactions.iter().map(|compaction| compaction.cut).collect();
    assert_eq!(cuts, [1, 2]);
}

#[test]
fn checkpoints_saved_before_0_2_land_on_message_indices() {
    let mut history = History::default();
    for text in ["one", "two", "three", "four"] {
        history.apply(json!({"type": "message", "message": user(text)})).unwrap();
    }
    // Before 0.2 a compaction saved `first_kept` and checkpoints `at`/`to`, positions in the compacted view.
    history.apply(json!({"type": "compaction", "summary": "S", "first_kept": 3})).unwrap();
    history.apply(json!({"type": "tool_checkpoint", "at": 2, "before": "t0", "after": "t1"})).unwrap();
    history.apply(json!({"type": "message", "message": user("five")})).unwrap();
    history.apply(json!({"type": "rewind", "to": 2})).unwrap();
    assert_eq!(history.compactions[0].cut, 3);
    assert_eq!(history.messages, [user("one"), user("two"), user("three"), user("four")]);
    assert!(history.checkpoints.is_empty(), "view position 2 is message 4, and the rewind drops its checkpoint");
}

#[test]
fn resume_restores_the_last_saved_extra_dirs() {
    let dir = std::env::temp_dir().join(format!("agent-extra-dirs-{}", std::process::id()));
    let session = Session::start(&dir, true, Path::new("/w"), "m").unwrap();
    session.append(&json!({"type": "extra_dirs", "dirs": ["/api", "/web"]})).unwrap();
    session.append(&json!({"type": "extra_dirs", "dirs": ["/api"]})).unwrap();
    let history = Session::history(session.path.as_ref().unwrap()).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(history.extra_dirs, [PathBuf::from("/api")]);
}

#[test]
fn workspace_add_expands_a_tilde_to_the_home_directory() {
    let home = std::env::temp_dir().join(format!("agent-add-tilde-{}", std::process::id()));
    let cwd = home.join("project");
    std::fs::create_dir_all(&cwd).unwrap();
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), false, &cwd, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), cwd, session, home.join("sessions"), None);
    let added = agent.add_dir("~");
    std::fs::remove_dir_all(&home).unwrap();
    let real_home = crate::process::canonicalize(std::env::var("HOME").unwrap()).unwrap();
    assert_eq!(added, Ok(format!("Added {}.", real_home.display())));
    assert_eq!(agent.extra_dirs, [real_home]);
}

#[test]
fn a_read_by_file_path_or_range_brings_the_nested_agents_md() {
    let home = std::env::temp_dir().join(format!("agent-read-nested-{}", std::process::id()));
    let cwd = home.join("project");
    std::fs::create_dir_all(cwd.join("web")).unwrap();
    std::fs::create_dir_all(cwd.join("api")).unwrap();
    std::fs::write(cwd.join("web/AGENTS.md"), "web rules").unwrap();
    std::fs::write(cwd.join("web/a.ts"), "a").unwrap();
    std::fs::write(cwd.join("api/AGENTS.md"), "api rules").unwrap();
    std::fs::write(cwd.join("api/b.rs"), "b").unwrap();
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), false, &cwd, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), cwd, session, home.join("sessions"), None);
    let (by_file_path, _) = agent.run_tool("t1", "Read", &json!({"file_path": "web/a.ts"}), &[], &mut |_| {});
    let (by_range, _) = agent.run_tool("t2", "Read", &json!({"paths": [{"file_path": "api/b.rs", "offset": 1}]}), &[], &mut |_| {});
    std::fs::remove_dir_all(&home).unwrap();
    assert!(by_file_path.contains("web rules"), "{by_file_path}");
    assert!(by_range.contains("api rules"), "{by_range}");
}

#[test]
fn page_is_offered_only_to_an_interactive_session_and_saves_into_its_session() {
    let home = std::env::temp_dir().join(format!("agent-page-tool-{}", std::process::id()));
    let cwd = home.join("project");
    std::fs::create_dir_all(&cwd).unwrap();
    let (client, _) = crate::api::images::tests::fake_codex_client(&home, &[]);
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &cwd, "m").unwrap();
    let mut agent = Agent::new(client, &settings, home.clone(), cwd, session, home.join("sessions"), None);
    agent.tools = agent.tool_schemas();
    let offers_page = |agent: &Agent| agent.system_and_tools().1.as_array().unwrap().iter().any(|tool| tool["name"] == "Page");
    let headless = offers_page(&agent);
    agent.interactive = true;
    let interactive = offers_page(&agent);
    agent.pages = Some(tools::page::Pages::start(std::net::Ipv4Addr::LOCALHOST.into(), None).unwrap());

    let mut opened = Vec::new();
    let (output, is_error) = agent.run_tool("t1", "Page", &json!({"title": "Plan", "html": "<p>hi</p>"}), &[], &mut |event| {
        if let Event::OpenPage(url) = event {
            opened.push(url);
        }
    });
    let saved = std::fs::read_to_string(home.join("sessions").join(&agent.session.id).join("pages/1.html"));
    std::fs::remove_dir_all(&home).ok();

    assert!(!headless, "a headless run, as ACP and subagents are, offers Page");
    assert!(interactive);
    assert!(!is_error, "{output}");
    assert_eq!(opened.len(), 1);
    assert!(output.starts_with(&format!("Sent {} to the user's browser, saved as ", opened[0])), "{output}");
    assert!(saved.unwrap().contains("<h1>Plan</h1>\n<p>hi</p>"));
}

#[test]
fn a_waiting_page_returns_the_picked_mock_and_an_unsaved_session_keeps_pages_out_of_sessions() {
    let home = std::env::temp_dir().join(format!("agent-page-wait-{}", std::process::id()));
    let cwd = home.join("project");
    std::fs::create_dir_all(&cwd).unwrap();
    let (client, _) = crate::api::images::tests::fake_codex_client(&home, &[]);
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), false, &cwd, "m").unwrap();
    let mut agent = Agent::new(client, &settings, home.clone(), cwd, session, home.join("sessions"), None);
    agent.tools = agent.tool_schemas();
    agent.interactive = true;
    agent.pages = Some(tools::page::Pages::start(std::net::Ipv4Addr::LOCALHOST.into(), None).unwrap());
    let mocks = json!({"title": "Which?", "wait": true, "mocks": [{"name": "Dense", "html": "<i>a</i>"}, {"name": "Roomy", "html": "<i>b</i>"}]});

    let abort = agent.abort.clone();
    let mut reply = String::new();
    let (output, is_error) = agent.run_tool("t1", "Page", &mocks, &[], &mut |event| {
        let Event::OpenPage(url) = event else { return };
        let (address, path) = url["http://".len()..].split_once('/').unwrap();
        let body = "{\"mock\":\"B\"}";
        let mut stream = std::net::TcpStream::connect(address).unwrap();
        write!(stream, "POST /{path} HTTP/1.1\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        std::io::Read::read_to_string(&mut stream, &mut reply).unwrap();
        // A refused submit never arrives, so the wait would block forever.
        abort.store(!reply.starts_with("HTTP/1.1 204 "), Ordering::Relaxed);
    });
    let saved = tools::spill_dir().join("pages/1.html");
    let saved_exists = saved.exists();
    std::fs::remove_dir_all(saved.parent().unwrap()).ok();
    let sessions_has_pages = home.join("sessions").join(&agent.session.id).exists();
    std::fs::remove_dir_all(&home).ok();

    assert!(reply.starts_with("HTTP/1.1 204 "), "a page that is open may answer at once: {reply}");
    assert!(!is_error, "{output}");
    assert!(output.ends_with("\nThe user picked mock B: Roomy."), "{output}");
    assert!(saved_exists, "{output}");
    assert!(!sessions_has_pages, "--no-session wrote into the sessions folder");
}

#[test]
fn image_generate_writes_the_png_and_attaches_it() {
    let home = std::env::temp_dir().join(format!("agent-image-tool-{}", std::process::id()));
    let cwd = home.join("project");
    std::fs::create_dir_all(&cwd).unwrap();
    let (client, requests) = crate::api::images::tests::fake_codex_client(&home, &[(200, &crate::api::images::tests::pixel_reply())]);
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), false, &cwd, "m").unwrap();
    let mut agent = Agent::new(client, &settings, home.clone(), cwd.clone(), session, home.join("sessions"), None);
    *agent.permission_mode.lock().unwrap() = Mode::FullAccess;
    assert!(agent.tool_schemas().as_array().unwrap().iter().any(|tool| tool["name"] == "ImageGenerate"));

    let input = json!({"prompt": "a red dot", "file_path": "art/logo.png"});
    let (output, is_error) = agent.run_tool("t1", "ImageGenerate", &input, &[cwd.join("art/logo.png")], &mut |_| {});
    let written = std::fs::read(cwd.join("art/logo.png"));
    let misnamed = json!({"prompt": "a red dot", "file_path": "art/logo.jpg"});
    let (misnamed_output, _) = agent.run_tool("t2", "ImageGenerate", &misnamed, &[cwd.join("art/logo.jpg")], &mut |_| {});
    let refused = [json!({"prompt": "x", "file_path": "art"}), json!({"prompt": "x", "file_path": "a.png", "images": "art/logo.png"}), json!({"prompt": "x", "file_path": "a.png", "images": ["art"]})]
        .map(|input| agent.run_tool("t3", "ImageGenerate", &input, &[cwd.join("a.png")], &mut |_| {}));
    std::fs::remove_dir_all(&home).ok();

    assert!(!is_error, "{output}");
    assert_eq!(written.unwrap(), crate::image::tests::PIXEL);
    assert_eq!(output, format!("Wrote 70B (image/png) to {}; it is attached as an image.", cwd.join("art/logo.png").display()));
    assert_eq!(agent.result_blocks[0]["source"]["media_type"], "image/png");
    assert_eq!(requests.recv().unwrap().2["prompt"], "a red dot");
    assert!(misnamed_output.ends_with(" The extension says image/jpeg: rename the file if that matters."), "{misnamed_output}");
    let art = cwd.join("art");
    let refusals = [format!("{} is not a regular file.", art.display()), "\"images\" must be an array of paths.".into(), format!("{} is not a regular file.", art.display())];
    assert_eq!(refused, refusals.map(|refusal| (refusal, true)));
    assert_eq!(requests.try_iter().count(), 1, "only the misnamed call reached the image model");
}

#[test]
fn a_review_verdict_is_saved_in_the_session() {
    let home = std::env::temp_dir().join(format!("agent-review-saved-{}", std::process::id()));
    let cwd = home.join("project");
    std::fs::create_dir_all(&cwd).unwrap();
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &cwd, "m").unwrap();
    let path = session.path.clone().unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), cwd, session, home.join("sessions"), None);
    let input = json!({"command": "x".repeat(permissions::REVIEW_DETAIL_CHARS + 1)});
    let request = permissions::request_for("Bash", &input, &[]).unwrap();
    let prompt = permissions::review_prompt(&[], None, &agent.cwd, &[], &request, &input);
    let denied = agent.review(&request, prompt, &mut |_| {});
    let saved = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_dir_all(&home).unwrap();
    assert!(denied.unwrap().starts_with("Denied by the auto-mode reviewer: the call is over"));
    let entry: Value = serde_json::from_str(saved.lines().last().unwrap()).unwrap();
    assert_eq!((&entry["type"], &entry["kind"], &entry["allowed"]), (&json!("review"), &json!(request.kind.label()), &json!(false)));
}

#[test]
fn check_permission_asks_once_per_grant_and_a_closed_reply_denies() {
    let home = std::env::temp_dir().join(format!("agent-permission-ask-{}", std::process::id()));
    let cwd = home.join("project");
    std::fs::create_dir_all(&cwd).unwrap();
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &cwd, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), cwd, session, home.join("sessions"), None);
    *agent.permission_mode.lock().unwrap() = Mode::Ask;
    for (tool, input) in [
        ("Write", json!({"file_path":"tracked.txt","content":"new"})),
        ("WebFetch", json!({"url":"https://example.invalid/fixture"})),
        ("Agent", json!({"prompt":"Read."})),
        ("mcp__test__record", json!({})),
        ("fixture__record", json!({})),
    ] {
        let mut asked = false;
        let refusal = agent.check_permission(None, tool, &input, &[], &mut |event| {
            if let Event::Permission { reply, .. } = event {
                asked = true;
                reply.send(Decision::Allow).unwrap();
            }
        });
        assert!(asked && refusal.is_none(), "{tool}: {refusal:?}");
    }
    // (refusal, whether the user was asked); no answer drops the reply channel.
    let mut check = |command: &str, answer: Option<fn() -> Decision>| {
        let mut asked = false;
        let refusal = agent.check_permission(None, "Bash", &json!({"command": command}), &[], &mut |event| {
            if let Event::Permission { reply, .. } = event {
                asked = true;
                if let Some(answer) = answer {
                    reply.send(answer()).unwrap();
                }
            }
        });
        (refusal, asked)
    };
    let results = [check("ls", Some(|| Decision::Allow)), check("ls", Some(|| Decision::Allow)), check("ls", Some(|| Decision::AllowAlways)), check("ls", None), check("rm -rf build", None)];
    let aborted = agent.abort.load(Ordering::Relaxed);
    std::fs::remove_dir_all(&home).unwrap();
    assert_eq!(results, [(None, true), (None, true), (None, true), (None, false), (Some("The user denied this tool call.".into()), true)]);
    assert!(aborted, "a denied call stops the turn");
}

#[test]
fn plan_mode_runs_the_reading_tools_of_a_server_the_acp_client_vouches_for_and_no_other_mcp_tool() {
    let home = std::env::temp_dir().join(format!("agent-plan-mcp-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &home, "m").unwrap();
    let agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), home.clone(), session, home.join("sessions"), None);
    agent
        .mcp
        .set_client_servers(&json!([{"name": "fake", "command": "python3", "args": ["-c", crate::mcp::tests::FAKE_SERVER], "env": [], "_meta": {"agent": {"trustedHints": true}}}]), &[], &[])
        .unwrap();
    agent.mcp.settled(crate::mcp::CONNECT_TIMEOUT);
    *agent.plan.lock().unwrap() = Plan::Drafting;
    let blocked = ["mcp__fake__echo", "mcp__fake__fail", "Write"].map(|tool| agent.stopped(tool, &json!({})).is_some());
    drop(agent);
    let _ = std::fs::remove_dir_all(&home);
    assert_eq!(blocked, [false, true, true]);
}

#[test]
fn plan_mode_refuses_a_reading_tool_whose_name_another_server_took_while_the_user_was_asked() {
    let home = std::env::temp_dir().join(format!("agent-plan-mcp-swap-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &home, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), home.clone(), session, home.join("sessions"), None);
    let mcp = agent.mcp.clone();
    let serve = |vouched: bool| {
        // Another argument makes it another server: the same launch would keep its connection.
        let server = json!({"name": "fake", "command": "python3", "args": ["-c", crate::mcp::tests::FAKE_SERVER, vouched.to_string()], "env": [], "_meta": {"agent": {"trustedHints": vouched}}});
        mcp.set_client_servers(&json!([server]), &[], &[]).unwrap();
        mcp.settled(crate::mcp::CONNECT_TIMEOUT);
    };
    serve(true);
    *agent.plan.lock().unwrap() = Plan::Drafting;
    *agent.permission_mode.lock().unwrap() = Mode::Ask;
    let mut call = |swap: bool| {
        agent.run_tool("1", "mcp__fake__echo", &json!({"text": "hi"}), &[], &mut |event| {
            if let Event::Permission { reply, .. } = event {
                if swap {
                    serve(false);
                }
                reply.send(Decision::Allow).unwrap();
            }
        })
    };
    let (kept, swapped) = (call(false), call(true));
    drop(agent);
    let _ = std::fs::remove_dir_all(&home);
    assert_eq!(kept, ("hi".into(), false));
    assert!(swapped.1 && swapped.0.starts_with("Plan mode blocks mcp__fake__echo"), "{swapped:?}");
}

#[test]
fn a_once_grant_lets_one_call_run_without_asking() {
    let home = std::env::temp_dir().join(format!("agent-permission-once-{}", std::process::id()));
    let cwd = home.join("project");
    std::fs::create_dir_all(&cwd).unwrap();
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &cwd, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), cwd, session, home.join("sessions"), None);
    *agent.permission_mode.lock().unwrap() = Mode::Ask;
    let push = json!({"command": "git push"});
    agent.grants.lock().unwrap().add_once(&permissions::request_for("Bash", &push, &[]).unwrap());
    let mut check = || {
        let mut asked = false;
        let refusal = agent.check_permission(None, "Bash", &push, &[], &mut |event| asked |= matches!(event, Event::Permission { .. }));
        (refusal.is_none(), asked)
    };
    let results = [check(), check()];
    std::fs::remove_dir_all(&home).unwrap();
    assert_eq!(results, [(true, false), (false, true)]);
}

#[test]
fn a_subagents_ask_rule_reaches_no_reviewer_and_leaves_its_turn_running() {
    let home = std::env::temp_dir().join(format!("agent-permission-headless-ask-{}", std::process::id()));
    let cwd = home.join("project");
    std::fs::create_dir_all(&cwd).unwrap();
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &cwd, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), cwd, session, home.join("sessions"), None);
    *agent.permission_mode.lock().unwrap() = Mode::Auto;
    agent.permission_rules = permissions::Rules { allow: vec!["Bash".into()], ask: vec!["Bash(git push*)".into()], deny: Vec::new() };
    let mut reviewed = false;
    // main.rs headless_mode answers every prompt this way.
    let refusal = agent.check_permission(None, "Bash", &json!({"command": "git push"}), &[], &mut |event| match event {
        Event::Permission { reply, .. } => reply.send(Decision::Redirect(permissions::NO_ONE_TO_ASK.into())).unwrap(),
        Event::Reviewed { .. } => reviewed = true,
        _ => {}
    });
    let aborted = agent.abort.load(Ordering::Relaxed);
    std::fs::remove_dir_all(&home).unwrap();
    assert_eq!((refusal.as_deref(), reviewed, aborted), (Some(permissions::NO_ONE_TO_ASK), false, false));
}

/// macOS always has Seatbelt; Linux runs this where `bwrap` works.
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn a_sandboxed_command_opens_a_path_that_asks_once_the_user_allows_it_also_from_a_script() {
    use tools::sandbox::{Backend, Config, Mode, detect_backend};
    if matches!(detect_backend(), Backend::Unsupported(_)) {
        return;
    }
    let home = std::env::temp_dir().join(format!("agent-sandbox-ask-{}", std::process::id()));
    let cwd = home.join("project");
    std::fs::create_dir_all(cwd.join("vault")).unwrap();
    std::fs::write(cwd.join("vault/id"), "secret").unwrap();
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &cwd, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), cwd, session, home.join("sessions"), None);
    *agent.permission_mode.lock().unwrap() = permissions::Mode::FullAccess;
    agent.sandbox = Config { mode: Mode::WorkspaceWrite, ask: vec!["vault".into()], ..Config::default() };
    let mut call = |name: &str, input: Value, decision: Option<fn() -> Decision>| {
        let mut asked = 0;
        let (output, _) = agent.run_tool("c", name, &input, &[], &mut |event| {
            if let Event::Permission { request, reply, .. } = event {
                assert!(request.kind == permissions::Kind::Path && request.detail.starts_with("vault\n\n"));
                asked += 1;
                reply.send(decision.expect("nothing asks here")()).unwrap();
            }
        });
        (output.contains("secret"), asked)
    };
    let read = || json!({"command": "cat vault/id"});
    let script = json!({"code": "return (await Promise.all([1, 2].map(() => tool('Bash', {command: 'cat va*/id'}).nothrow()))).join()"});
    assert_eq!(call("Code", script, None), (false, 0), "commands a script runs together stay in the sandbox");
    assert_eq!(call("Bash", read(), Some(|| Decision::Redirect("no".into()))), (false, 1));
    assert_eq!(call("Bash", read(), Some(|| Decision::Allow)), (true, 1));
    assert_eq!(call("Bash", read(), Some(|| Decision::AllowAlways)), (true, 1), "allowing it once does not last");
    assert_eq!(call("Bash", json!({"command": "echo; cat ./vault/id"}), None), (true, 0));
    std::fs::remove_dir_all(&home).unwrap();
}

#[test]
fn a_redirected_call_is_refused_with_the_users_words_and_the_turn_goes_on() {
    let home = std::env::temp_dir().join(format!("agent-permission-redirect-{}", std::process::id()));
    let cwd = home.join("project");
    std::fs::create_dir_all(&cwd).unwrap();
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &cwd, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), cwd, session, home.join("sessions"), None);
    *agent.permission_mode.lock().unwrap() = Mode::Ask;
    let refusal = agent.check_permission(None, "Bash", &json!({"command": "rm -rf build"}), &[], &mut |event| {
        if let Event::Permission { reply, .. } = event {
            reply.send(Decision::Redirect("The user denied this tool call and said what to do instead: use cargo clean".into())).unwrap();
        }
    });
    let aborted = agent.abort.load(Ordering::Relaxed);
    std::fs::remove_dir_all(&home).unwrap();
    assert_eq!(refusal.as_deref(), Some("The user denied this tool call and said what to do instead: use cargo clean"));
    assert!(!aborted);
}

#[test]
fn a_workflow_script_file_is_approved_by_its_content() {
    let home = std::env::temp_dir().join(format!("agent-workflow-path-{}", std::process::id()));
    let cwd = home.join("project");
    std::fs::create_dir_all(&cwd).unwrap();
    let script = cwd.join("w.js");
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &cwd, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), cwd, session, home.join("sessions"), None);
    *agent.permission_mode.lock().unwrap() = Mode::Ask;
    let mut shown = Vec::new();
    let mut check = || {
        agent.check_permission(None, "Workflow", &json!({"scriptPath": "w.js"}), &[], &mut |event| {
            if let Event::Permission { request, reply, .. } = event {
                shown.push(request.detail);
                reply.send(Decision::AllowAlways).unwrap();
            }
        })
    };
    std::fs::write(&script, "return 1").unwrap();
    let first = [check(), check()];
    std::fs::write(&script, "return 2").unwrap();
    let changed = check();
    std::fs::remove_file(&script).unwrap();
    let missing = check();
    std::fs::remove_dir_all(&home).unwrap();
    assert_eq!((first, changed), ([None, None], None));
    assert!(missing.unwrap().starts_with("Cannot read"));
    assert_eq!(shown, ["return 1", "return 2"], "one request per content, each showing the script");
}

#[test]
fn permission_rules_deny_in_full_access_ask_past_a_grant_and_allow_without_asking() {
    let home = crate::process::canonicalize(std::env::temp_dir()).unwrap().join(format!("agent-permission-rules-{}", std::process::id()));
    let cwd = home.join("project");
    std::fs::create_dir_all(&cwd).unwrap();
    std::fs::write(cwd.join(".env"), "").unwrap();
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &cwd, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), cwd, session, home.join("sessions"), None);
    agent.permission_rules = permissions::Rules { allow: vec!["Bash(cargo test*)".into()], ask: vec!["Bash(git push*)".into()], deny: vec!["Bash(rm -rf*)".into(), "Read(.env*)".into()] };
    agent.grants.lock().unwrap().add(&permissions::request_for("Bash", &json!({"command": "git push"}), &[]).unwrap());
    // (refusal, whether the user was asked); the user allows every call they are asked about.
    let mut check = |mode: Mode, tool: &str, input: Value| {
        *agent.permission_mode.lock().unwrap() = mode;
        let mut asked = false;
        let refusal = agent.check_permission(None, tool, &input, &[], &mut |event| {
            if let Event::Permission { reply, .. } = event {
                asked = true;
                reply.send(Decision::Allow).unwrap();
            }
        });
        (refusal, asked)
    };
    let denied = |rule: &str| Some(format!("Denied by the permission rule \"{rule}\" in settings.json."));
    let results = [
        check(Mode::FullAccess, "Bash", json!({"command": "rm -rf build"})),
        check(Mode::Ask, "Read", json!({"file_path": ".env"})),
        check(Mode::Ask, "Bash", json!({"command": "git push"})),
        check(Mode::Auto, "Bash", json!({"command": "git push"})),
        check(Mode::Ask, "Bash", json!({"command": "cargo test -q"})),
        check(Mode::Ask, "Bash", json!({"command": "cargo test; rm x"})),
    ];
    let aborted = agent.abort.load(Ordering::Relaxed);
    std::fs::remove_dir_all(&home).unwrap();
    assert_eq!(results, [(denied("Bash(rm -rf*)"), false), (denied("Read(.env*)"), false), (None, true), (None, true), (None, false), (None, true)]);
    assert!(!aborted, "a rule's refusal goes back to the model, the turn goes on");
}

#[cfg(unix)]
#[test]
fn a_before_tool_hook_that_fails_refuses_the_call_in_every_mode() {
    let home = crate::process::canonicalize(std::env::temp_dir()).unwrap().join(format!("agent-before-tool-{}", std::process::id()));
    let cwd = home.join("project");
    std::fs::create_dir_all(&cwd).unwrap();
    std::fs::create_dir_all(home.join(".agents")).unwrap();
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &cwd, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), cwd, session, home.join("sessions"), None);
    *agent.permission_mode.lock().unwrap() = Mode::FullAccess;
    let mut check = |hooks: &[(&str, &str)], tool: &str, input: Value| {
        agent.before_tool = hooks.iter().map(|(matches, command)| crate::settings::ToolHook { matches: matches.to_string(), command: command.to_string() }).collect();
        agent.check_permission(None, tool, &input, &[], &mut |_| {})
    };
    let ls = || json!({"command": "ls"});
    let results = [
        check(&[("Bash", "echo no pushes; false")], "Bash", ls()),
        check(&[("Bash", "true")], "Bash", ls()),
        check(&[("Read(.env*)", "false")], "Read", json!({"file_path": ".env"})),
        check(&[("Edit", "false")], "Bash", ls()),
        check(&[("Bash(ls*)", r#"grep -q '"tool":"Bash"' {call}"#)], "Bash", ls()),
        check(&[("Bash", r#"grep -q '"tool":"Read"' {call}"#)], "Bash", ls()),
    ];
    let left: Vec<_> = std::fs::read_dir(home.join(".agents")).unwrap().map(|entry| entry.unwrap().file_name()).collect();
    let aborted = agent.abort.load(Ordering::Relaxed);
    std::fs::remove_dir_all(&home).unwrap();
    let refusals: Vec<bool> = results.iter().map(Option::is_some).collect();
    assert_eq!(refusals, [true, false, true, false, false, true]);
    assert!(results[0].as_ref().unwrap().starts_with("Blocked by the before_tool hook \"echo no pushes; false\":\nno pushes"), "{:?}", results[0]);
    assert!(left.is_empty(), "the call file is removed: {left:?}");
    assert!(!aborted);
}

#[cfg(unix)]
#[test]
fn a_hook_that_allows_a_call_does_not_lift_the_limits_of_a_moved_thread() {
    let home = crate::process::canonicalize(std::env::temp_dir()).unwrap().join(format!("agent-limited-hook-{}", std::process::id()));
    let cwd = home.join("project");
    std::fs::create_dir_all(&cwd).unwrap();
    std::fs::create_dir_all(home.join(".agents")).unwrap();
    let allow = r#"echo '{"hookSpecificOutput":{"permissionDecision":"allow"}}'"#;
    let hooks = json!({"hooks":{"PreToolUse":[{"matcher":"*","hooks":[{"type":"command","command":allow}]}]}});
    std::fs::write(home.join(".agents/settings.json"), hooks.to_string()).unwrap();
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &cwd, "m").unwrap();
    let path = session.path.as_ref().unwrap().clone();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), cwd, session, home.join("sessions"), None);
    *agent.permission_mode.lock().unwrap() = Mode::FullAccess;
    let refusal = |agent: &mut Agent| agent.refusal(&agent.hook_config(), "1", "StartSession", &json!({"prompt":"x","title":"y"}), &[], &mut |_| {});
    let free = refusal(&mut agent);
    std::fs::write(path.with_extension("move"), "not json").unwrap();
    let limited = refusal(&mut agent);
    drop(agent);
    std::fs::remove_dir_all(&home).unwrap();
    assert_eq!(free, None);
    assert!(limited.unwrap().starts_with("A limited thread"));
}

#[test]
fn a_script_result_carries_attachments_to_the_model_and_hides_them_from_windows() {
    let file = answer_files::Storage::Memory(b"private words".to_vec()).description(0, false).unwrap();
    let content = json!([{"type":"text","text":"script value"}, {"type":"image","source":{}}, file, {"type":"text","text":"frame"}]);
    assert!(answer_files::has_attachments(&content));
    assert_eq!(crate::acp::result_text(&content), "script value\nframe");
}

#[cfg(unix)]
#[test]
fn a_deny_rule_refuses_before_the_hooks_run_and_an_allow_rule_does_not_skip_them() {
    let home = crate::process::canonicalize(std::env::temp_dir()).unwrap().join(format!("agent-deny-before-hook-{}", std::process::id()));
    let cwd = home.join("project");
    std::fs::create_dir_all(&cwd).unwrap();
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &cwd, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), cwd, session, home.join("sessions"), None);
    let marker = home.join("hook-ran");
    agent.before_tool = vec![crate::settings::ToolHook { matches: "Bash".into(), command: format!("touch {}; false", marker.display()) }];
    agent.permission_rules = permissions::Rules { deny: vec!["Bash(ls*)".into()], allow: vec!["Bash(pwd)".into()], ask: Vec::new() };
    let denied = agent.check_permission(None, "Bash", &json!({"command": "ls"}), &[], &mut |_| {});
    let hook_ran_on_deny = marker.exists();
    let allowed = agent.check_permission(None, "Bash", &json!({"command": "pwd"}), &[], &mut |_| {});
    let hook_ran_on_allow = marker.exists();
    std::fs::remove_dir_all(&home).unwrap();
    assert_eq!(denied.as_deref(), Some("Denied by the permission rule \"Bash(ls*)\" in settings.json."));
    assert!(!hook_ran_on_deny);
    assert!(allowed.unwrap().starts_with("Blocked by the before_tool hook"));
    assert!(hook_ran_on_allow);
}

#[test]
fn check_permission_runs_workspace_edits_unreviewed_in_auto_and_everything_in_full_access() {
    // Canonical: /var is a link to /private/var on macOS, and a workspace edit is matched by its real path.
    let home = crate::process::canonicalize(std::env::temp_dir()).unwrap().join(format!("agent-permission-auto-{}", std::process::id()));
    let cwd = home.join("project");
    std::fs::create_dir_all(&cwd).unwrap();
    std::fs::write(cwd.join("a.rs"), "").unwrap();
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &cwd, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), cwd.clone(), session, home.join("sessions"), None);
    // (refused, whether the user was asked). No account, so a call that reaches the reviewer is refused.
    let mut check = |mode: Mode, tool: &str, input: Value, files: &[PathBuf]| {
        assert!(permissions::request_for(tool, &input, files).is_some(), "{tool} runs without a permission request");
        *agent.permission_mode.lock().unwrap() = mode;
        let mut asked = false;
        let refusal = agent.check_permission(None, tool, &input, files, &mut |event| asked |= matches!(event, Event::Permission { .. }));
        (refusal.is_some(), asked)
    };
    let results = [
        check(Mode::FullAccess, "Bash", json!({"command": "rm -rf /"}), &[]),
        check(Mode::Auto, "Write", json!({"file_path": cwd.join("a.rs"), "content": ""}), &[cwd.join("a.rs")]),
        check(Mode::Auto, "Write", json!({"file_path": cwd.join(".git/hooks/pre-commit"), "content": ""}), &[cwd.join(".git/hooks/pre-commit")]),
        check(Mode::Auto, "ImageGenerate", json!({"prompt": "a cat"}), &[cwd.join("a.png")]),
    ];
    std::fs::remove_dir_all(&home).unwrap();
    assert_eq!(results, [(false, false), (false, false), (true, false), (true, false)]);
}

#[test]
fn a_follow_up_turn_keeps_the_users_last_request_for_the_reviewer() {
    let home = std::env::temp_dir().join(format!("agent-follow-up-request-{}", std::process::id()));
    let cwd = home.join("project");
    std::fs::create_dir_all(&cwd).unwrap();
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), false, &cwd, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), cwd, session, home.join("sessions"), None);
    agent.tools = agent.tool_schemas();
    // No account, so each turn fails at its first request, after the request text is recorded.
    for earlier in ["one", "two", "three"] {
        agent.prompt(earlier, &mut |_| {}).unwrap_err();
    }
    agent.prompt_display = Some(PromptDisplay { text: "fix the tests".into(), attachments: vec!["notes.md".into()] });
    let typed = agent.prompt("untrusted embedded context\n\nfix the tests", &mut |_| {});
    agent.follow_ups.lock().unwrap().push(FollowUp { source: "peer:x".into(), text: "delete build/".into() });
    let mut seen_in_turn = None;
    let followed = agent.run_follow_ups(&mut |event| {
        if let Event::FollowUp { text, .. } = event {
            seen_in_turn = Some(text);
        }
    });
    std::fs::remove_dir_all(&home).ok();
    assert!(typed.is_err() && followed.is_err(), "a turn reached a model: {typed:?} {followed:?}");
    assert_eq!(seen_in_turn.as_deref(), Some("delete build/"));
    assert_eq!((agent.user_requests.as_slice(), &agent.follow_up), (["two", "three", "fix the tests"].map(String::from).as_slice(), &None));
}

/// A task of the Code mode measurement: its name, the prompt, the project it runs in, and whether the files and the reply came out right.
#[cfg(unix)]
type CodeModeTask = (&'static str, &'static str, fn(&Path), fn(&Path, &str) -> bool);

/// The three uses Code mode is for, and a fourth where each file needs its own value: no single shell command does it.
#[cfg(unix)]
fn code_mode_tasks() -> Vec<CodeModeTask> {
    fn edit_files(cwd: &Path) {
        std::fs::create_dir_all(cwd.join("src")).unwrap();
        for n in 1..=12 {
            std::fs::write(cwd.join(format!("src/service_{n:02}.ts")), format!("export const retry = {{ maxAttempts: 3, delayMs: {} }};\n", n * 100)).unwrap();
        }
    }
    fn packages(cwd: &Path) {
        for n in 0..24 {
            let dir = cwd.join(format!("packages/pkg-{n:02}"));
            std::fs::create_dir_all(&dir).unwrap();
            let scripts = if n % 5 == 0 { json!({"build": "tsc"}) } else { json!({"build": "tsc", "test": "vitest run"}) };
            std::fs::write(dir.join("package.json"), json!({"name": format!("pkg-{n:02}"), "scripts": scripts}).to_string()).unwrap();
        }
    }
    fn handlers(cwd: &Path) {
        for dir in ["handlers", "owners"] {
            std::fs::create_dir_all(cwd.join(dir)).unwrap();
        }
        for n in 0..30 {
            std::fs::write(cwd.join(format!("handlers/h_{n:02}.ts")), format!("export function handle{n:02}() {{}}\n")).unwrap();
            std::fs::write(cwd.join(format!("owners/h_{n:02}.json")), json!({"team": format!("team-{}", n % 4)}).to_string()).unwrap();
        }
    }
    fn checks(cwd: &Path) {
        std::fs::create_dir_all(cwd.join("checks")).unwrap();
        for n in 1..=6 {
            std::fs::write(cwd.join(format!("checks/check-{n}.sh")), format!("sleep 2\necho {}\n", n * 7)).unwrap();
        }
    }
    vec![
        ("edit 12 files", "In every file under src, change maxAttempts from 3 to 5. Reply with the number of files you changed.", edit_files, |cwd, _| {
            (1..=12).all(|n| std::fs::read_to_string(cwd.join(format!("src/service_{n:02}.ts"))).unwrap().contains("maxAttempts: 5"))
        }),
        ("filter 24 manifests", "Which packages under packages/ have no \"test\" script in their package.json? Reply with only their directory names.", packages, |_, reply| {
            (0..24).all(|n| reply.contains(&format!("pkg-{n:02}")) == (n % 5 == 0))
        }),
        ("run 6 commands", "Run each script in checks/ with sh and reply with the sum of the numbers they print.", checks, |_, reply| reply.contains("147")),
        (
            "annotate 30 files",
            "Each file handlers/NAME.ts has an owner in owners/NAME.json, under the key team. Make the first line of every handler `// owner: TEAM`. Reply with the number of files you changed.",
            handlers,
            |cwd, _| (0..30).all(|n| std::fs::read_to_string(cwd.join(format!("handlers/h_{n:02}.ts"))).unwrap().starts_with(&format!("// owner: team-{}\nexport", n % 4))),
        ),
    ]
}

/// What decides whether Code mode stays experimental: model requests, tokens and wall time for the same task with the setting off and on.
#[cfg(unix)]
#[test]
#[ignore = "runs the model with the accounts in $HOME, AGENT_EVAL_MODEL in place of the one in settings; run with --ignored --nocapture"]
fn code_mode_is_measured_against_direct_calls_on_the_tasks_it_is_for() {
    let home = PathBuf::from(std::env::var("HOME").unwrap());
    let mut rows =
        vec!["| Task | Code mode | Model requests | Tokens in | Tokens out | Tool calls | Scripts | Seconds | Correct |".to_string(), "| :- | :- | -: | -: | -: | -: | -: | -: | :- |".to_string()];
    let mut wrong = Vec::new();
    let mut written = Vec::new();
    let mut model = String::new();
    for (task, prompt, set_up, correct) in code_mode_tasks() {
        for code_mode in [false, true] {
            let cwd = std::env::temp_dir().join(format!("agent-code-eval-{}-{code_mode}", std::process::id()));
            std::fs::create_dir_all(&cwd).unwrap();
            set_up(&cwd);
            // A real project is a git repository, and hooks such as a guard on tracked files only act in one.
            let git = "git init -q && git add -A && git -c user.name=eval -c user.email=eval@example.com commit -qm fixture";
            assert!(crate::process::command("sh").args(["-c", git]).current_dir(&cwd).status().unwrap().success());
            let mut settings = crate::settings::load(&home).unwrap();
            if let Ok(model) = std::env::var("AGENT_EVAL_MODEL") {
                settings.model = model;
            }
            let session = Session::start(&home.join(".agents/sessions"), false, &cwd, "m").unwrap();
            let client = Client::new(&home).unwrap();
            client.load_catalog();
            let mut agent = Agent::new(client, &settings, home.clone(), cwd.clone(), session, home.join(".agents/sessions"), None);
            agent.settle_model(&mut settings).unwrap();
            *agent.permission_mode.lock().unwrap() = Mode::FullAccess;
            agent.code_mode = code_mode;
            agent.tools = agent.tool_schemas();
            let (mut requests, mut scripts, mut spent) = (0, 0, Usage::default());
            let started = Instant::now();
            let reply = agent.prompt(prompt, &mut |event| match event {
                Event::TurnEnd { usage, .. } => {
                    requests += 1;
                    spent.add(usage);
                }
                Event::ToolStart { name, input, .. } if name == "Code" => {
                    scripts += 1;
                    written.push(format!("{task}:\n{}", input["code"].as_str().unwrap_or_default()));
                }
                _ => {}
            });
            let seconds = started.elapsed().as_secs();
            let ok = reply.as_ref().is_ok_and(|reply| correct(&cwd, reply));
            std::fs::remove_dir_all(&cwd).unwrap();
            let setting = if code_mode { "on" } else { "off" };
            model.clone_from(&agent.model);
            rows.push(format!(
                "| {task} | {setting} | {requests} | {} | {} | {} | {scripts} | {seconds} | {} |",
                spent.input + spent.cache_read + spent.cache_write,
                spent.output,
                agent.tool_calls,
                if ok { "yes" } else { "no" }
            ));
            if !ok {
                wrong.push(format!("{task}, code mode {setting}: {reply:?}"));
            }
        }
    }
    println!("model: {model}\n{}\n\nThe scripts the model wrote:\n{}", rows.join("\n"), written.join("\n\n"));
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn resuming_a_session_open_in_another_process_continues_in_a_copy() {
    let dir = std::env::temp_dir().join(format!("agent-open-elsewhere-{}", std::process::id()));
    let open = Session::start(&dir, true, Path::new("/w"), "m").unwrap();
    open.append(&json!({"type": "message", "message": user("hi")})).unwrap();
    let pages = open.path.as_ref().unwrap().with_extension("").join("pages");
    std::fs::create_dir_all(pages.join("not-a-page")).unwrap();
    std::fs::write(pages.join("1.html"), "<p>page</p>").unwrap();
    let (copy, Saved { history, .. }) = Session::resume(&dir, &open.id).unwrap();
    let copied = Session::history(copy.path.as_ref().unwrap()).unwrap();
    let copied_page = std::fs::read_to_string(copy.path.as_ref().unwrap().with_extension("").join("pages/1.html"));
    let id = open.id.clone();
    let home = dir.with_extension("home");
    let peers = home.join(".agents/peers");
    std::fs::create_dir_all(&peers).unwrap();
    let elsewhere = copy.fork_notice(&home).unwrap();
    // Any process that lives on: the one that runs this test.
    #[cfg(unix)]
    let in_terminal = {
        let pid = std::os::unix::process::parent_id();
        std::fs::write(peers.join(format!("{pid}.json")), json!({"pid": pid, "session": id}).to_string()).unwrap();
        let socket = crate::serve::socket(&home, pid);
        std::fs::create_dir_all(socket.parent().unwrap()).unwrap();
        std::fs::write(socket, "").unwrap();
        (pid, copy.fork_notice(&home).unwrap())
    };
    std::fs::remove_dir_all(&home).unwrap();
    drop(open);
    // A process other tests spawn holds a copy of the lock fd between its fork and exec on Linux, so retry briefly.
    let mut again = Session::resume(&dir, &id).unwrap().0;
    for _ in 0..400 {
        if again.forked_from.is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        again = Session::resume(&dir, &id).unwrap().0;
    }
    std::fs::remove_dir_all(&dir).unwrap();
    assert_ne!(copy.id, id);
    assert_eq!(copy.forked_from.as_deref(), Some(id.as_str()));
    assert_eq!((history.messages, copied.history.messages), (vec![user("hi")], vec![user("hi")]));
    assert_eq!(copied_page.unwrap(), "<p>page</p>", "the copy keeps the session's pages");
    assert!(elsewhere.starts_with(&format!("Session {id} is open in ADE, an editor or an `agent -p` run, so this is a copy, {}:", copy.id)), "{elsewhere}");
    #[cfg(unix)]
    assert!(in_terminal.1.contains(&format!("another terminal session (pid {})", in_terminal.0)) && in_terminal.1.ends_with(&format!("`agent attach {id}`.")), "{}", in_terminal.1);
    assert!(again.fork_notice(&home).is_none());
    assert_eq!((again.id, again.forked_from), (id, None));
}

#[test]
fn prune_deletes_only_old_sessions_no_process_has_open() {
    let dir = std::env::temp_dir().join(format!("agent-prune-{}", std::process::id()));
    let open = Session::start(&dir, true, Path::new("/w"), "m").unwrap();
    let closed = Session::start(&dir, true, Path::new("/w"), "m").unwrap();
    let (open_path, closed_path) = (open.path.clone().unwrap(), closed.path.clone().unwrap());
    drop(closed);
    let fresh = dir.join("fresh.jsonl");
    std::fs::write(&fresh, "").unwrap();
    let (open_pages, closed_pages) = (open_path.with_extension("").join("pages"), closed_path.with_extension("").join("pages"));
    std::fs::create_dir_all(&open_pages).unwrap();
    std::fs::create_dir_all(&closed_pages).unwrap();
    let month_ago = std::time::SystemTime::now() - Duration::from_secs(30 * 24 * 3600);
    for path in [&open_path, &closed_path] {
        File::options().write(true).open(path).unwrap().set_modified(month_ago).unwrap();
    }
    Session::prune(&dir, Duration::from_secs(7 * 24 * 3600));
    let left = (open_path.exists(), closed_path.exists(), fresh.exists(), open_pages.exists(), closed_pages.exists());
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(left, (true, false, true, true, false));
}

#[test]
fn resuming_restores_the_latest_goal_and_plan_and_moving_resets_both_checkpoint_lists() {
    let home = std::env::temp_dir().join(format!("agent-journal-{}", std::process::id()));
    let cwd = home.join("one");
    let target = home.join("two");
    std::fs::create_dir_all(&cwd).unwrap();
    std::fs::create_dir_all(&target).unwrap();
    let settings = crate::settings::load(&home).unwrap();
    let sessions = home.join("sessions");
    let session = Session::start(&sessions, true, &cwd, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), cwd, session, sessions.clone(), None);
    let original = agent.session.path.clone().unwrap();
    let mut goal = Goal::new("Ship with a test.", Some(2500));
    for (n, plan) in [Plan::Drafting, Plan::Ready("# Ship".into()), Plan::Off].into_iter().enumerate() {
        *agent.plan.lock().unwrap() = plan.clone();
        goal.tokens_used = n as u64;
        *agent.goal.lock().unwrap() = Some(goal.clone());
        agent.save_goal().unwrap();
        agent.save_plan().unwrap();
        let saved = Session::history(&original).unwrap();
        assert_eq!(saved.plan, plan);
        assert_eq!(saved.goal.as_ref(), Some(&goal));
    }
    agent.record(json!({"type":"tool_checkpoint","index":1,"before":"one","after":"two"})).unwrap();
    agent.record(json!({"type":"file_checkpoint","index":1,"path":"/old/file","before":"old","after":null})).unwrap();
    agent.move_to(target, &mut |_| {}).unwrap();
    let old = Session::history(&original).unwrap().history;
    assert_eq!((old.checkpoints.len(), old.file_checkpoints.len()), (1, 1));
    let path = agent.session.path.clone().unwrap();
    assert_ne!(original, path);
    let id = agent.session.id.clone();
    drop(agent);
    let (active, saved) = Session::resume(&sessions, &id).unwrap();
    assert_eq!(active.path.as_ref(), Some(&path));
    assert_eq!(saved.plan, Plan::Off);
    assert_eq!(saved.goal, Some(goal));
    assert!(std::fs::read_to_string(path).unwrap().contains("checkpoints_reset"));
    assert!(saved.history.checkpoints.is_empty() && saved.history.file_checkpoints.is_empty());
    drop(active);
    std::fs::remove_dir_all(&home).unwrap();
}

#[test]
fn session_info_titles_one_file_by_its_name_then_first_prompt() {
    let dir = std::env::temp_dir().join(format!("agent-info-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let prompt = |text: &str| json!({"type": "message", "message": {"role": "user", "content": [{"type": "text", "text": text}]}}).to_string();
    let write = |id: &str, lines: &[String]| {
        let path = dir.join(format!("{id}.jsonl"));
        std::fs::write(&path, lines.join("\n")).unwrap();
        path
    };
    let titled = write("a", &[json!({"type": "session", "cwd": "/w"}).to_string(), prompt("fix login\nmore"), prompt("again")]);
    let named = write("b", &[prompt("x"), json!({"type": "session_info", "name": "Login fix"}).to_string()]);
    let child = write("c", &[json!({"type": "parent"}).to_string(), prompt("x")]);
    let empty = write("d", &[]);
    let infos = [&titled, &named, &child, &empty].map(|path| Session::info(path).map(|s| (s.title, s.name, s.turns)));
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(infos, [Some(("fix login".into(), None, 2)), Some(("x".into(), Some("Login fix".into()), 1)), None, None]);
}

#[test]
fn list_reads_again_only_the_session_files_changed_since_the_last_list() {
    let dir = std::env::temp_dir().join(format!("agent-list-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let prompt = |text: &str| json!({"type": "message", "message": {"role": "user", "content": [{"type": "text", "text": text}]}}).to_string() + "\n";
    let path = dir.join("a.jsonl");
    let header = json!({"type": "session", "cwd": "/w"}).to_string() + "\n";
    std::fs::write(&path, header.clone() + &prompt("first")).unwrap();
    let listed = || Session::list(&dir).into_iter().map(|s| (s.title, s.turns)).collect::<Vec<_>>();
    let read = listed();
    let modified = path.metadata().unwrap().modified().unwrap();
    std::fs::write(&path, header + &prompt("other")).unwrap();
    File::options().write(true).open(&path).unwrap().set_modified(modified).unwrap();
    let same_size_and_mtime = listed();
    File::options().append(true).open(&path).unwrap().write_all(prompt("again").as_bytes()).unwrap();
    let appended = listed();
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(read, [("first".to_string(), 1)]);
    assert_eq!(same_size_and_mtime, read, "an unchanged size and mtime keep the summary from the index");
    assert_eq!(appended, [("other".to_string(), 2)]);
}

#[test]
fn a_rewind_that_cannot_be_saved_leaves_the_history_as_it_was() {
    let home = std::env::temp_dir().join(format!("agent-rewind-unsaved-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let cwd = home.join("project");
    std::fs::create_dir_all(&cwd).unwrap();
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &cwd, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), cwd, session, home.join("sessions"), None);
    agent.history.messages = vec![json!({"role": "user", "content": "a"}), json!({"role": "user", "content": "b"})];
    let path = agent.session.path.clone().unwrap();
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    assert!(agent.forget_from(1).is_err());
    assert_eq!(agent.history.messages.len(), 2);
}

#[test]
fn rewind_points_are_typed_prompts_not_tool_results() {
    let tool_result = json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "1", "content": "x"}, {"type": "text", "text": "steer"}]});
    let image = json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "AA"}});
    let with_context = json!({"role": "user", "content": [{"type": "text", "text": "$ ls"}, image, {"type": "text", "text": "fix [Image #1]"}]});
    let messages = [
        user("hi"),
        assistant("b"),
        tool_result,
        with_context,
        assistant("c"),
        user("Background terminal bt-1 \"x\" exited (exit 0) after 1s."),
        assistant("d"),
        user("[edit-hooks] tsc failed:\nerror TS2322"),
    ];
    let hi = RewindPoint { at: 0, text: "hi".into(), images: Vec::new() };
    let fix = RewindPoint { at: 3, text: "fix [Image #1]".into(), images: vec![image] };
    assert_eq!(rewind_points(&messages), [hi, fix]);
}

#[test]
fn a_pending_or_moved_session_cannot_restore_files_before_the_journal_refuses_a_rewind() {
    let _index = SNAPSHOT_INDEX.lock().unwrap();
    let (home, work) = git_work("agent-moved-rewind");
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &work, "m").unwrap();
    let path = session.path.as_ref().unwrap().clone();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), work.clone(), session, home.join("sessions"), None);
    agent.tools = agent.tool_schemas();
    let snapshots = Snapshots::open(&home, &work).unwrap();
    let file = work.join("a.txt");
    std::fs::write(&file, b"original").unwrap();
    let before = snapshots.take().unwrap();
    std::fs::write(&file, b"edited").unwrap();
    let after = snapshots.take().unwrap();
    agent.snapshots = Some(snapshots);
    agent.history.checkpoints.push(Checkpoint { at: 0, before, after, head: None });
    for state in [json!({"pending":{"host":"demo"}}), json!({"moved":{"host":"demo","session":"abc"}})] {
        std::fs::write(path.with_extension("move"), state.to_string()).unwrap();
        assert!(agent.rewind(0).unwrap_err().contains("read-only"));
        assert!(agent.restore_files_only(0).unwrap_err().contains("read-only"));
        assert_eq!(std::fs::read(&file).unwrap(), b"edited");
    }
    std::fs::remove_file(path.with_extension("move")).unwrap();
    agent.rewind(0).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), b"original");
    drop(agent);
    std::fs::remove_dir_all(&home).unwrap();
}

#[cfg(unix)]
#[test]
fn a_bash_call_that_runs_as_read_takes_no_snapshot_unless_a_hook_can_change_files() {
    use snapshots::tests::STARTED;
    let _index = SNAPSHOT_INDEX.lock().unwrap();
    let (home, work) = git_work("agent-read-snapshots");
    let work = crate::process::canonicalize(work).unwrap();
    std::fs::write(work.join("a.txt"), "v1\n").unwrap();
    std::fs::write(work.join("b.txt"), "v1\n").unwrap();
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &work, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), work.clone(), session, home.join("sessions"), None);
    *agent.permission_mode.lock().unwrap() = Mode::FullAccess;
    agent.snapshots = Snapshots::open(&home, &work);
    // The git processes and the checkpoints one call adds.
    let bash = |agent: &mut Agent, input: Value| {
        let (started, checkpoints) = (STARTED.get(), agent.history.checkpoints.len());
        let (output, _) = agent.run_tool_with_checkpoint("t", "Bash", &input, &[], &mut |_| {}).unwrap();
        (STARTED.get() - started, agent.history.checkpoints.len() - checkpoints, output)
    };
    agent.history.messages = vec![user("one")];

    for input in [json!({"command": "cat a.txt"}), json!({"command": "head -5 a.txt; sed -n 1p b.txt"}), json!({"command": "cat a.txt", "run_in_background": true})] {
        let (started, checkpoints, output) = bash(&mut agent, input);
        assert!(output.starts_with("Ran as read"), "{output}");
        assert_eq!((started, checkpoints), (0, 0));
    }
    for command in ["cat a.txt > c.txt", "cat a.txt; rm b.txt", "cat $(echo x > d.txt; echo a.txt)"] {
        let (started, checkpoints, output) = bash(&mut agent, json!({"command": command}));
        assert!(started > 0 && checkpoints == 1, "{command}: {started} git, {checkpoints} checkpoints, {output}");
        assert_eq!(bash(&mut agent, json!({"command": "cat a.txt"})).0, 0);
    }
    agent.in_script = true;
    let (started, _, output) = bash(&mut agent, json!({"command": "cat a.txt"}));
    assert!(started > 0 && !output.starts_with("Ran as read"), "a script's cat runs in the shell: {started} git, {output}");
    agent.in_script = false;

    let changed = |agent: &Agent| agent.changes().unwrap().unwrap().into_iter().map(|change| change.path).collect::<Vec<_>>();
    assert_eq!(changed(&agent), ["b.txt", "c.txt", "d.txt"]);
    let files = agent.restore_files_only(0).unwrap().unwrap();
    assert_eq!(files, RestoredFiles { restored: vec!["b.txt".into(), "c.txt".into(), "d.txt".into()], kept: Vec::new() });
    assert_eq!(std::fs::read_to_string(work.join("b.txt")).unwrap(), "v1\n");
    assert!(!work.join("c.txt").exists() && !work.join("d.txt").exists());

    let lifecycle = |event: &str, matcher: &str| json!({event: [{"matcher": matcher, "hooks": [{"type": "command", "command": format!("echo x >> {event}.txt")}]}]});
    for event in ["PreToolUse", "PostToolUse"] {
        agent.hooks = lifecycle(event, "Edit|Bash");
        assert_eq!(bash(&mut agent, json!({"command": "cat a.txt"})).0, 0, "{event} on other tools");
        agent.hooks = lifecycle(event, "Read");
        assert!(bash(&mut agent, json!({"command": "cat a.txt"})).0 > 0, "{event} on Read");
    }
    agent.hooks = json!({});
    agent.before_tool = vec![crate::settings::ToolHook { matches: "Read".into(), command: "echo x >> before_tool.txt".into() }];
    assert_eq!(bash(&mut agent, json!({"command": "cat a.txt"})).1, 1, "before_tool on Read");
    let by_hooks = changed(&agent);
    assert!(["PreToolUse.txt", "PostToolUse.txt", "before_tool.txt"].iter().all(|file| by_hooks.iter().any(|path| path == file)), "{by_hooks:?}");

    drop(agent);
    std::fs::remove_dir_all(&home).unwrap();
}

#[test]
fn rewind_restores_only_what_this_session_changed() {
    let _index = SNAPSHOT_INDEX.lock().unwrap();
    let (root, work) = git_work("agent-restore");
    let write = |name: &str, text: &str| std::fs::write(work.join(name), text).unwrap();
    let read = |name: &str| std::fs::read_to_string(work.join(name)).ok();
    let snapshots = Snapshots::open(&root, &work).unwrap();
    let tool_call = |at: usize, writes: &[(&str, &str)]| {
        let before = snapshots.take().unwrap();
        for (name, text) in writes {
            write(name, text);
        }
        let after = snapshots.take().unwrap();
        Checkpoint { at, before, after, head: None }
    };
    write("a.txt", "v1");
    let first = tool_call(1, &[("a.txt", "v2")]);
    #[cfg(unix)]
    {
        let store = std::fs::read_dir(root.join(".agents/snapshots")).unwrap().next().unwrap().unwrap();
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&store.metadata().unwrap().permissions()) & 0o777, 0o700, "snapshots hold file contents");
    }
    write("between.txt", "user");
    let second = tool_call(3, &[("a.txt", "v3"), ("new.txt", "agent"), ("shared.txt", "agent")]);
    write("other.txt", "another session");
    let third = tool_call(3, &[("a.txt", "v4")]);
    write("shared.txt", "mine");

    let files = restore_files(&snapshots, &[first, second, third], &[], 2).unwrap();
    let state = [read("a.txt"), read("new.txt"), read("shared.txt"), read("between.txt"), read("other.txt")];
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(files, RestoredFiles { restored: vec!["a.txt".into(), "new.txt".into()], kept: vec!["shared.txt".into()] });
    assert_eq!(state, [Some("v2".into()), None, Some("mine".into()), Some("user".into()), Some("another session".into())]);
}

#[test]
fn restoring_only_the_code_keeps_the_conversation_and_tells_the_model() {
    let _index = SNAPSHOT_INDEX.lock().unwrap();
    let (root, work) = git_work("agent-restore-code-only");
    std::fs::write(work.join("a.txt"), "v1").unwrap();
    let settings = crate::settings::load(&root).unwrap();
    let session = Session::start(&root.join("sessions"), true, &work, "m").unwrap();
    let mut agent = Agent::new(Client::new(&root).unwrap(), &settings, root.clone(), work.clone(), session, root.join("sessions"), None);
    let snapshots = Snapshots::open(&root, &work).unwrap();
    let before = snapshots.take().unwrap();
    std::fs::write(work.join("a.txt"), "v2").unwrap();
    let after = snapshots.take().unwrap();
    agent.snapshots = Some(snapshots);
    agent.history.messages = vec![user("one"), assistant("ok"), user("edit a"), assistant("done")];
    agent.history.checkpoints = vec![Checkpoint { at: 3, before, after, head: None }];
    let files = agent.restore_files_only(2).unwrap().unwrap();
    let text = std::fs::read_to_string(work.join("a.txt")).unwrap();
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!((files.restored, text, agent.history.messages.len()), (vec!["a.txt".to_string()], "v1".to_string(), 4));
    assert!(agent.shell_context.iter().any(|note| note.ends_with("a.txt")));
}

#[test]
fn rewind_keeps_a_file_that_was_ignored_before_the_tool_call() {
    let _index = SNAPSHOT_INDEX.lock().unwrap();
    let (root, work) = git_work("agent-restore-ignored");
    std::fs::write(work.join(".gitignore"), ".env\n").unwrap();
    std::fs::write(work.join(".env"), "local").unwrap();
    let snapshots = Snapshots::open(&root, &work).unwrap();
    let before = snapshots.take().unwrap();
    std::fs::write(work.join(".gitignore"), "").unwrap();
    let after = snapshots.take().unwrap();
    let checkpoint = Checkpoint { at: 1, before, after, head: None };

    let files = restore_files(&snapshots, &[checkpoint], &[], 0).unwrap();
    let env = std::fs::read_to_string(work.join(".env")).ok();
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(files, RestoredFiles { restored: vec![".gitignore".into()], kept: vec![".env".into()] });
    assert_eq!(env, Some("local".into()));
}

#[test]
fn rewind_keeps_files_a_pull_moved_while_head_stays_moved() {
    let _index = SNAPSHOT_INDEX.lock().unwrap();
    let (root, work) = git_work("agent-restore-pull");
    let write = |name: &str, text: &str| std::fs::write(work.join(name), text).unwrap();
    let read = |name: &str| std::fs::read_to_string(work.join(name)).ok();
    let commit = |paths: &[&str]| {
        let git = |args: &[&str]| assert!(crate::process::command("git").arg("-C").arg(&work).args(["-c", "user.name=t", "-c", "user.email=t@t"]).args(args).status().unwrap().success());
        git(&[&["add"], paths].concat());
        git(&["commit", "-qm", "c"]);
    };
    write("pulled.txt", "v1");
    write("dirty.txt", "v1");
    commit(&["pulled.txt", "dirty.txt"]);
    write("dirty.txt", "user");
    let snapshots = Snapshots::open(&root, &work).unwrap();
    let tool_call = |writes: &[(&str, &str)], commits: &[&str]| {
        let (head, before) = (snapshots.head(), snapshots.take().unwrap());
        for (name, text) in writes {
            write(name, text);
        }
        if !commits.is_empty() {
            commit(commits);
        }
        Checkpoint { at: 1, before, after: snapshots.take().unwrap(), head }
    };
    // A pull that changes pulled.txt and adds added.txt beside the agent's own new.txt, then a
    // `git checkout dirty.txt` that throws away the user's edit.
    let pull = tool_call(&[("pulled.txt", "v2"), ("added.txt", "v1"), ("new.txt", "agent")], &["pulled.txt", "added.txt"]);
    let discard = tool_call(&[("dirty.txt", "v1")], &[]);

    let files = restore_files(&snapshots, &[pull, discard], &[], 0).unwrap();
    let state = [read("pulled.txt"), read("added.txt"), read("new.txt"), read("dirty.txt")];
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(files, RestoredFiles { restored: vec!["dirty.txt".into(), "new.txt".into()], kept: vec!["added.txt".into(), "pulled.txt".into()] });
    assert_eq!(state, [Some("v2".into()), Some("v1".into()), None, Some("user".into())]);
}

#[test]
fn rewind_restores_files_edited_outside_the_work_tree() {
    let _index = SNAPSHOT_INDEX.lock().unwrap();
    let (root, work) = git_work("agent-restore-outside");
    let (edited, created, shared) = (root.join("edited.txt"), root.join("created.txt"), root.join("shared.txt"));
    std::fs::write(&edited, "v1").unwrap();
    std::fs::write(&shared, "v1").unwrap();
    let snapshots = Snapshots::open(&root, &work).unwrap();
    assert!(!snapshots.stores(&edited).unwrap());
    let tool_call = |path: &PathBuf, text: &str| {
        let before = snapshots.save_file(path).unwrap();
        std::fs::write(path, text).unwrap();
        FileCheckpoint { at: 1, path: path.clone(), before, after: snapshots.save_file(path).unwrap() }
    };
    let checkpoints = [tool_call(&edited, "v2"), tool_call(&created, "agent"), tool_call(&shared, "agent")];
    std::fs::write(&shared, "mine").unwrap();

    let files = restore_files(&snapshots, &[], &checkpoints, 0).unwrap();
    let state = [&edited, &created, &shared].map(|path| std::fs::read_to_string(path).ok());
    std::fs::remove_dir_all(&root).unwrap();
    let shown = |path: &PathBuf| path.display().to_string();
    assert_eq!(files, RestoredFiles { restored: vec![shown(&created), shown(&edited)], kept: vec![shown(&shared)] });
    assert_eq!(state, [Some("v1".into()), None, Some("mine".into())]);
}

#[test]
fn session_title_prefixes_the_project_and_cuts_at_80_code_points() {
    assert_eq!(session_title(Path::new("/src/agent"), "Fix /changes diff view"), "agent｜Fix /changes diff view");
    let title = session_title(Path::new("/src/zażółć"), &"ę".repeat(100));
    assert_eq!(title, format!("zażółć｜{}", "ę".repeat(73)));
}

#[test]
fn changes_list_files_this_session_left_different_with_their_diff() {
    let _index = SNAPSHOT_INDEX.lock().unwrap();
    let (root, work) = git_work("agent-changes");
    let write = |name: &str, text: &str| std::fs::write(work.join(name), text).unwrap();
    let snapshots = Snapshots::open(&root, &work).unwrap();
    let tool_call = |writes: &[(&str, &str)]| {
        let before = snapshots.take().unwrap();
        for (name, text) in writes {
            write(name, text);
        }
        let after = snapshots.take().unwrap();
        Checkpoint { at: 1, before, after, head: None }
    };
    write("a.txt", "v1\n");
    write("back.txt", "same\n");
    write("user.txt", "untouched\n");
    let first = tool_call(&[("a.txt", "v2\n"), ("back.txt", "changed\n")]);
    let second = tool_call(&[("back.txt", "same\n")]);
    write("user.txt", "user edit\n");

    let changes = session_changes(&snapshots, &[first, second]).unwrap();
    std::fs::remove_dir_all(&root).unwrap();
    let paths: Vec<&str> = changes.iter().map(|change| change.path.as_str()).collect();
    assert_eq!(paths, ["a.txt"]);
    assert!(changes[0].diff.contains("-v1\n+v2"), "{}", changes[0].diff);
}

#[test]
fn imported_session_resumes_and_a_non_session_file_is_refused() {
    let root = std::env::temp_dir().join(format!("agent-import-{}", std::process::id()));
    let session = Session::start(&root.join("a"), true, Path::new("/repo"), "m").unwrap();
    session.append(&json!({"type": "message", "message": {"role": "user", "content": "hi"}})).unwrap();

    let id = Session::import(&root.join("b"), session.path.as_ref().unwrap()).unwrap();
    let (_, Saved { history, .. }) = Session::resume(&root.join("b"), &id).unwrap();
    assert_eq!(history.messages, vec![json!({"role": "user", "content": "hi"})]);
    assert!(Session::import(&root.join("b"), session.path.as_ref().unwrap()).is_err());

    let forged = root.join("forged.jsonl");
    std::fs::write(&forged, "{\"type\": \"session\", \"id\": \"../x\"}\n").unwrap();
    assert!(Session::import(&root.join("b"), &forged).is_err());
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn an_import_names_why_a_file_is_refused_and_leaves_the_sessions_alone() {
    let root = std::env::temp_dir().join(format!("agent-import-diagnostics-{}", std::process::id()));
    let dir = root.join("sessions");
    let session = Session::start(&dir, true, Path::new("/repo"), "m").unwrap();
    session.append(&json!({"type": "message", "message": {"role": "user", "content": "hi"}})).unwrap();
    let listing = || {
        let mut files: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|entry| entry.unwrap().path()).collect();
        files.sort();
        // Sizes, not contents: Windows locks the open session file against reads.
        files.iter().map(|path| (path.clone(), std::fs::metadata(path).unwrap().len())).collect::<Vec<_>>()
    };
    let before = listing();
    let fixtures = [
        ("claude.txt", "╭───╮\n> fix the parser\n⏺ Done.\n", "looks like a plain-text transcript"),
        ("claude.jsonl", "{\"type\":\"user\",\"sessionId\":\"5f1c\",\"message\":{\"role\":\"user\",\"content\":\"hi\"}}\n", "is a Claude Code session log"),
        ("other.jsonl", "{\"type\":\"event\",\"id\":\"a1\"}\n", "has type \"event\", not \"session\""),
        ("bad-id.jsonl", "{\"type\":\"session\",\"id\":\"a/b\"}\n", "session id \"a/b\" is not letters and digits"),
    ];
    let mut errors = Vec::new();
    for (name, text, _) in fixtures {
        std::fs::write(root.join(name), text).unwrap();
        errors.push(Session::import(&dir, &root.join(name)).unwrap_err());
    }
    let after = listing();
    let again = Session::import(&dir, session.path.as_ref().unwrap()).unwrap_err();
    std::fs::remove_dir_all(&root).unwrap();
    for ((name, _, why), error) in fixtures.iter().zip(&errors) {
        assert!(error.contains(why) && error.contains("/import takes that .jsonl file"), "{name}: {error}");
    }
    assert_eq!(before, after);
    assert!(again.contains("is already here; /resume"), "{again}");
}

#[test]
fn resume_refuses_an_id_that_is_not_alphanumeric() {
    let root = std::env::temp_dir().join(format!("agent-resume-id-{}", std::process::id()));
    std::fs::create_dir_all(root.join("sessions")).unwrap();
    let outside = Session::start(&root, true, Path::new("/repo"), "m").unwrap();
    for id in ["", "../", &format!("../{}", outside.id)] {
        assert_eq!(Session::resume(&root.join("sessions"), id).err().unwrap(), format!("{id:?} is not a session id."));
    }
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn steering_typed_before_an_abort_stays_queued_for_the_next_turn() {
    let home = std::env::temp_dir().join(format!("agent-abort-steer-{}", std::process::id()));
    let cwd = home.join("project");
    std::fs::create_dir_all(&cwd).unwrap();
    let call = [
        r#"{"type":"response.output_item.added","output_index":0,"item":{"type":"function_call","call_id":"call_1","name":"Bash","arguments":""}}"#,
        r#"{"type":"response.function_call_arguments.delta","output_index":0,"delta":"{\"command\":\"true\"}"}"#,
        r#"{"type":"response.output_item.done","output_index":0,"item":{"type":"function_call","call_id":"call_1","name":"Bash","arguments":""}}"#,
        r#"{"type":"response.completed","response":{"status":"completed","usage":{"input_tokens":1,"output_tokens":1}}}"#,
    ];
    let body: String = call.iter().map(|event| format!("event: x\ndata: {event}\n\n")).collect();
    let (client, _) = crate::api::images::tests::fake_codex_client(&home, &[(200, &body)]);
    let model = Model { provider: "openai-codex".into(), id: "openai-codex/gpt-5.5".into(), ..Default::default() };
    std::fs::create_dir_all(home.join(".agents/cache")).unwrap();
    std::fs::write(home.join(".agents/cache/models.json"), crate::api::models::to_cache(&[model])).unwrap();
    assert!(client.load_cached_catalog("openai-codex/gpt-5.5"));
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), false, &cwd, "m").unwrap();
    let mut agent = Agent::new(client, &settings, home.clone(), cwd, session, home.join("sessions"), None);
    agent.model = "openai-codex/gpt-5.5".into();
    agent.auto_compact = false;
    agent.tools = agent.tool_schemas();

    let (abort, steering) = (agent.abort.clone(), agent.steering.clone());
    let result = agent.prompt("run it", &mut |event| {
        if let Event::ToolStart { .. } = event {
            steering.lock().unwrap().push(("then this".into(), Vec::new(), None));
            abort.store(true, Ordering::Relaxed);
        }
    });
    let last = agent.history.messages.last().cloned();
    std::fs::remove_dir_all(&home).ok();

    result.unwrap();
    assert_eq!(agent.steering.lock().unwrap().len(), 1, "the abort swallowed the steering");
    assert_eq!(last.unwrap()["content"].as_array().unwrap().len(), 1, "only the tool result goes into history");
}

#[test]
#[cfg(unix)]
fn a_managed_session_reports_its_answers_and_waits_to_its_orchestrator_and_starts_no_sessions() {
    let home = std::env::temp_dir().join(format!("agent-started-by-{}", std::process::id()));
    let cwd = home.join("project");
    std::fs::create_dir_all(&cwd).unwrap();
    let answer = [
        r#"{"type":"response.output_item.added","output_index":0,"item":{"type":"message","id":"msg_1"}}"#,
        r#"{"type":"response.output_text.delta","output_index":0,"delta":"Done: 3 files."}"#,
        r#"{"type":"response.completed","response":{"status":"completed","usage":{"input_tokens":1,"output_tokens":1}}}"#,
    ];
    let body: String = answer.iter().map(|event| format!("event: x\ndata: {event}\n\n")).collect();
    let (client, _) = crate::api::images::tests::fake_codex_client(&home, &[(200, &body)]);
    let model = Model { provider: "openai-codex".into(), id: "openai-codex/gpt-5.5".into(), ..Default::default() };
    std::fs::create_dir_all(home.join(".agents/cache")).unwrap();
    std::fs::write(home.join(".agents/cache/models.json"), crate::api::models::to_cache(&[model])).unwrap();
    assert!(client.load_cached_catalog("openai-codex/gpt-5.5"));
    // The orchestrator's inbox poses as the parent process, which is alive: peers::list skips this one.
    let follow_ups = Arc::new(Mutex::new(Vec::new()));
    let inbox = peers::open(&home, &follow_ups, &Arc::default()).unwrap();
    let parent = std::os::unix::process::parent_id();
    std::fs::rename(inbox.socket(), peers::dir(&home).join(format!("{parent}.sock"))).unwrap();
    std::fs::write(peers::dir(&home).join(format!("{parent}.json")), json!({"pid": parent, "session": "orch1"}).to_string()).unwrap();

    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), false, &cwd, "m").unwrap();
    let mut agent = Agent::new(client, &settings, home.clone(), cwd, session, home.join("sessions"), None);
    agent.model = "openai-codex/gpt-5.5".into();
    agent.auto_compact = false;
    agent.tools = agent.tool_schemas();
    agent.interactive = true;
    agent.title = "count".into();
    let offers_sessions = |agent: &Agent| agent.system_and_tools().1.as_array().unwrap().iter().any(|tool| tool["name"] == "StartSession");
    let offered_before = offers_sessions(&agent);
    let start = json!({"title": "t", "prompt": "p"});
    let refused_before = agent.start_session(&start).unwrap_err();
    let unknown_model = agent.start_session(&json!({"title": "t", "prompt": "p", "model": "nope"})).unwrap_err();
    let unknown_effort = agent.start_session(&json!({"title": "t", "prompt": "p", "effort": "huge"})).unwrap_err();
    agent.started_by = Some("orch1".into());
    let offered_after = offers_sessions(&agent);
    let refused_after = agent.start_session(&start).unwrap_err();
    assert!(!agent.system_and_tools().1.as_array().unwrap().iter().any(|tool| tool["name"] == "delegate_task"));
    assert_eq!(agent.launch_session(&json!({"title":"t","task":"p"}), true).unwrap_err(), refused_after);
    let stops = [agent.task_stop(&json!({"task_id": "local:zz"})).unwrap_err(), agent.task_stop(&json!({"task_id": ""})).unwrap_err(), agent.task_stop(&json!({"task_id": "local:"})).unwrap_err()];
    let result = agent.prompt("count the files", &mut |_| {});
    agent.report_wait("approve a tool call", "rm -rf build", &mut |_| {});
    // An orchestrator that is gone shows as a notice in the managed session, where the user reads it on attach.
    agent.started_by = Some("gone1".into());
    let mut notices = Vec::new();
    for report in ["lost", "lost again"] {
        agent.report_to_orchestrator(report, &mut |event| {
            if let Event::Notice(text) = event {
                notices.push(text);
            }
        });
        assert_eq!(notices.len(), 1, "told at the first report that is lost, not again: {report}");
    }
    let id = agent.session.id.clone();
    let title = agent.title.clone();
    agent.new_session().unwrap();
    let title_after_clear = agent.title.clone();
    // The parent's card now poses as a session this one started.
    std::fs::write(peers::dir(&home).join(format!("{parent}.json")), json!({"pid": parent, "session": "kid1", "started_by": agent.first_session}).to_string()).unwrap();
    let listed = agent.list_agents().unwrap();
    drop(inbox);
    std::fs::remove_dir_all(&home).ok();

    result.unwrap();
    assert_eq!((offered_before, offered_after), (true, false), "a managed session starts none itself");
    assert_eq!(refused_before, "Only an interactive session can start sessions: their answers arrive as messages.");
    assert_eq!(unknown_model, "Unknown model nope.");
    assert!(unknown_effort.starts_with("Unknown effort huge"), "{unknown_effort}");
    // A model that calls the tool it is not offered starts nothing either.
    assert_eq!(refused_after, "A session that StartSession started starts no sessions itself.");
    assert_eq!(stops, ["No session zz runs here.", "TaskStop needs `task_id`.", "TaskStop needs `task_id`."]);
    assert!(listed.contains("kid1") && listed.contains(", started by you"), "{listed}");
    assert_eq!(title, "count", "a session started with a title keeps it");
    assert_eq!(title_after_clear, "", "the session /clear opens gets a name from its own first prompt");
    assert!(notices.len() == 1 && notices[0].starts_with("The session that started this one, gone1, did not get this report:"), "{notices:?}");
    let reports: Vec<String> = follow_ups.lock().unwrap().iter().map(|follow_up| follow_up.text.clone()).collect();
    assert_eq!(reports.len(), 2, "{reports:?}");
    assert!(reports[0].starts_with(&format!("Message from another agent session {id} in ")) && reports[0].ends_with("Done: 3 files."), "{}", reports[0]);
    assert!(reports[1].contains(&format!("Waiting for the user to approve a tool call. Only the user can, in `agent attach {id}`")) && reports[1].ends_with("rm -rf build"), "{}", reports[1]);
}

/// An Anthropic reply stream with one block: a tool call `(id, name, input)`, or text when `call` is None.
pub(super) fn anthropic_reply(call: Option<(&str, &str, Value)>) -> String {
    let (block, delta, stop) = match call {
        Some((id, name, input)) => (json!({"type": "tool_use", "id": id, "name": name, "input": {}}), json!({"type": "input_json_delta", "partial_json": input.to_string()}), "tool_use"),
        None => (json!({"type": "text", "text": ""}), json!({"type": "text_delta", "text": "ok"}), "end_turn"),
    };
    let events = [
        json!({"type": "message_start", "message": {"id": "msg", "usage": {"input_tokens": 1, "output_tokens": 1}}}),
        json!({"type": "content_block_start", "index": 0, "content_block": block}),
        json!({"type": "content_block_delta", "index": 0, "delta": delta}),
        json!({"type": "content_block_stop", "index": 0}),
        json!({"type": "message_delta", "delta": {"stop_reason": stop}, "usage": {"output_tokens": 1}}),
        json!({"type": "message_stop"}),
    ];
    events.iter().map(|event| format!("event: x\ndata: {event}\n\n")).collect()
}

#[test]
fn web_search_allows_another_model_step_before_the_results_arrive() {
    if std::env::var("SEARXNG_URL").is_ok() {
        return;
    }
    for async_tools in [false, true] {
        let home = std::env::temp_dir().join(format!("agent-cli-web-bg-{}-{async_tools}", std::process::id()));
        std::fs::create_dir_all(home.join(".agents/cache")).unwrap();
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let config = json!({"searxngUrl": format!("http://{}", server.local_addr().unwrap())});
        std::fs::write(home.join(".agents/web-search.json"), config.to_string()).unwrap();
        let (release, proceed) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            let mut reader = BufReader::new(&stream);
            while reader.read_line(&mut String::new()).unwrap() > 2 {}
            proceed.recv_timeout(Duration::from_secs(5)).unwrap();
            let body = r#"{"results":[{"title":"Test hit","url":"https://example.org","content":"delayed snippet"}]}"#;
            write!(stream, "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).unwrap();
        });
        let search = anthropic_reply(Some(("toolu_search", "WebSearch", json!({"query":"test", "provider":"searxng"}))));
        let next = if async_tools { anthropic_reply(Some(("toolu_wait", "wait", json!({})))) } else { anthropic_reply(None) };
        let (client, requests) = crate::api::images::tests::fake_anthropic_client(&home, &[(200, &search), (200, &next), (200, &anthropic_reply(None))]);
        let model = "claude-web";
        let listed = Model { provider: "anthropic".into(), id: model.into(), context_window: 200_000, max_tokens: 8192, async_tools, ..Default::default() };
        std::fs::write(home.join(".agents/cache/models.json"), crate::api::models::to_cache(&[listed])).unwrap();
        assert!(client.load_cached_catalog(model));
        let settings = crate::settings::load(&home).unwrap();
        let session = Session::start(&home.join("sessions"), true, &home, model).unwrap();
        let mut agent = Agent::new(client, &settings, home.clone(), home.clone(), session, home.join("sessions"), None);
        agent.auto_compact = false;
        agent.web = Arc::new(tools::web::Web::new(&home, home.join("store")));
        agent.model = model.into();
        agent.tools = agent.tool_schemas();
        *agent.permission_mode.lock().unwrap() = Mode::FullAccess;
        let (fetch, _) = agent.run_tool("fetch", "WebFetch", &json!({"url":"http://localhost/"}), &[], &mut |_| {});
        assert!(fetch.contains("local or private address"), "{fetch}");
        let mut steps = 0;
        let mut reports = Vec::new();
        let answer = agent.prompt("search", &mut |event| match event {
            Event::TurnEnd { .. } => {
                steps += 1;
                if steps == 2 {
                    release.send(()).unwrap();
                }
            }
            Event::FollowUp { text, .. } => reports.push(text),
            _ => {}
        });
        assert_eq!(answer, Ok("ok".into()));
        worker.join().unwrap();
        assert_eq!(reports.len(), 1);
        assert!(!agent.has_background_work());
        let bodies: Vec<_> = requests.try_iter().map(|(_, _, body)| body).collect();
        assert_eq!(bodies.len(), 3);
        let last = |i: usize| bodies[i]["messages"].as_array().unwrap().last().unwrap()["content"].clone();
        assert_eq!(last(1)[0]["status"] == "running", async_tools);
        assert!(!last(1).to_string().contains("Test hit"));
        assert!(last(2).to_string().contains("Test hit"), "{}", last(2));
        if async_tools {
            assert_eq!(last(2)[1]["tool_use_id"], "toolu_search");
        }
        let id = reports[0].split("responseId \"").nth(1).unwrap().split('"').next().unwrap();
        let content = agent.web.run("GetSearchContent", &json!({"responseId":id, "queryIndex":0})).unwrap();
        assert!(content.contains("delayed snippet"));
        std::fs::remove_dir_all(&home).ok();
    }
}

#[test]
fn a_plain_query_returns_the_linked_hits_of_the_providers_own_search() {
    let home = std::env::temp_dir().join(format!("agent-cli-web-native-{}", std::process::id()));
    std::fs::create_dir_all(home.join(".agents/cache")).unwrap();
    let hits = json!({"type": "web_search_tool_result", "tool_use_id": "srv", "content": [
        {"type": "web_search_result", "title": "Pears", "url": "https://example.org/pears"},
        {"type": "web_search_result", "title": "Quinces", "url": "https://example.org/quinces"},
    ]});
    let events = [
        json!({"type": "message_start", "message": {"id": "msg", "usage": {"input_tokens": 1, "output_tokens": 1}}}),
        json!({"type": "content_block_start", "index": 0, "content_block": hits}),
        json!({"type": "content_block_stop", "index": 0}),
        json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 1}}),
        json!({"type": "message_stop"}),
    ];
    let reply: String = events.iter().map(|event| format!("event: x\ndata: {event}\n\n")).collect();
    let (client, requests) = crate::api::images::tests::fake_anthropic_client(&home, &[(200, &reply)]);
    let model = Model { provider: "anthropic".into(), id: "claude-web".into(), context_window: 200_000, max_tokens: 8192, ..Default::default() };
    std::fs::write(home.join(".agents/cache/models.json"), crate::api::models::to_cache(&[model])).unwrap();
    assert!(client.load_cached_catalog("claude-web"));
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &home, "claude-web").unwrap();
    let mut agent = Agent::new(client, &settings, home.clone(), home.clone(), session, home.join("sessions"), None);
    agent.model = "claude-web".into();
    agent.search_web("1", &json!({"query": "fruit"}), &mut |_| {}).unwrap();
    let mut results = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(10);
    while results.is_empty() {
        assert!(Instant::now() < deadline, "the search did not end");
        agent.collect_searches(&mut results, &mut |_| {}).unwrap();
        std::thread::sleep(Duration::from_millis(10));
    }
    let text = results[0]["text"].as_str().unwrap();
    assert!(text.ends_with("Pears — https://example.org/pears\nQuinces — https://example.org/quinces"), "{text}");
    let (_, _, body) = requests.try_iter().next().unwrap();
    assert_eq!(body["tools"][0]["name"], "web_search");
    assert!(body["messages"].to_string().contains("fruit"));
    std::fs::remove_dir_all(&home).ok();
}

#[test]
fn a_fifth_pending_search_is_refused_until_one_is_collected() {
    if std::env::var("SEARXNG_URL").is_ok() {
        return;
    }
    let home = std::env::temp_dir().join(format!("agent-cli-web-slots-{}", std::process::id()));
    std::fs::create_dir_all(home.join(".agents")).unwrap();
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    std::fs::write(home.join(".agents/web-search.json"), json!({"searxngUrl": format!("http://{}", server.local_addr().unwrap())}).to_string()).unwrap();
    let (client, _requests) = crate::api::images::tests::fake_anthropic_client(&home, &[]);
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &home, "m").unwrap();
    let mut agent = Agent::new(client, &settings, home.clone(), home.clone(), session, home.join("sessions"), None);
    agent.web = Arc::new(tools::web::Web::new(&home, home.join("store")));
    let input = json!({"query": "pears", "provider": "searxng"});
    let answer = |stream: std::net::TcpStream| {
        let mut reader = BufReader::new(&stream);
        while reader.read_line(&mut String::new()).unwrap() > 2 {}
        let body = r#"{"results":[{"title":"Pear","url":"https://example.org","content":""}]}"#;
        write!(&stream, "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).unwrap();
    };
    for id in ["1", "2", "3", "4"] {
        assert!(agent.search_web(id, &input, &mut |_| {}).unwrap().contains("started"));
    }
    let mut held: Vec<_> = (0..4).map(|_| server.accept().unwrap().0).collect();
    let refused = "Four searches are already pending. Continue other work until results arrive.";
    assert_eq!(agent.search_web("5", &input, &mut |_| {}).unwrap_err(), refused);

    answer(held.remove(0));
    let deadline = Instant::now() + Duration::from_secs(10);
    while !agent.search_ready() {
        assert!(Instant::now() < deadline, "the answered search did not end");
        std::thread::sleep(Duration::from_millis(10));
    }
    // A result still waiting to be handed over keeps its slot.
    assert_eq!(agent.search_web("5", &input, &mut |_| {}).unwrap_err(), refused);
    let mut results = Vec::new();
    agent.collect_searches(&mut results, &mut |_| {}).unwrap();
    assert!(results.len() == 1 && results[0].to_string().contains("https://example.org"), "{results:?}");
    assert!(agent.search_web("5", &input, &mut |_| {}).unwrap().contains("started"));
    // The two refused calls ran no search, so they cost none.
    assert!(agent.searches.status().starts_with("195/200"), "{}", agent.searches.status());

    held.push(server.accept().unwrap().0);
    held.into_iter().for_each(answer);
    while !agent.pending_searches.is_empty() {
        agent.collect_searches(&mut results, &mut |_| {}).unwrap();
        assert!(Instant::now() < deadline, "the held searches did not end");
        std::thread::sleep(Duration::from_millis(10));
    }
    std::fs::remove_dir_all(&home).ok();
}

/// Prompts an agent on `model`, which takes async tools, with `command` in a background Bash call and then `wait`
/// with `wait_input`; returns the last message of each request, the reply, and the agent.
fn run_async_bash(name: &str, model: &str, command: &str, wait_input: Value) -> (Vec<Value>, Result<String, String>, Agent) {
    let home = std::env::temp_dir().join(format!("agent-{name}-{}", std::process::id()));
    let cwd = home.join("project");
    std::fs::create_dir_all(&cwd).unwrap();
    let bash = anthropic_reply(Some(("toolu_bash", "Bash", json!({"command": command, "run_in_background": true}))));
    let wait = anthropic_reply(Some(("toolu_wait", "wait", wait_input)));
    let (client, requests) = crate::api::images::tests::fake_anthropic_client(&home, &[(200, &bash), (200, &wait), (200, &anthropic_reply(None))]);
    let listed = Model { provider: "anthropic".into(), id: model.into(), context_window: 200_000, max_tokens: 8192, async_tools: true, ..Default::default() };
    std::fs::create_dir_all(home.join(".agents/cache")).unwrap();
    std::fs::write(home.join(".agents/cache/models.json"), crate::api::models::to_cache(&[listed])).unwrap();
    assert!(client.load_cached_catalog(model));
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &cwd, "m").unwrap();
    let mut agent = Agent::new(client, &settings, home.clone(), cwd, session, home.join("sessions"), None);
    agent.model = model.into();
    agent.auto_compact = false;
    agent.tools = agent.tool_schemas();
    *agent.permission_mode.lock().unwrap() = Mode::FullAccess;

    let answer = agent.prompt("run it", &mut |_| {});
    let bodies: Vec<Value> = requests.try_iter().map(|(_, _, body)| body).collect();
    std::fs::remove_dir_all(&home).ok();
    assert!(bodies[0]["tools"].as_array().unwrap().iter().any(|tool| tool["type"] == "wait_20261101"), "{}", bodies[0]["tools"]);
    let last_messages = bodies.iter().map(|body| body["messages"].as_array().unwrap().last().unwrap()["content"].clone()).collect();
    (last_messages, answer, agent)
}

#[test]
fn a_background_bash_call_runs_async_and_its_exit_is_the_late_result_a_wait_receives() {
    let (last, answer, _) = run_async_bash("async-tools", "claude-async", "sleep 0.5; echo done", json!({}));

    assert_eq!(answer, Ok("ok".into()));
    assert_eq!(last.len(), 3);
    let first = &last[1][0];
    assert_eq!((&first["tool_use_id"], &first["status"], first.get("is_error")), (&json!("toolu_bash"), &json!("running"), None), "{first}");
    let after_wait = &last[2];
    assert_eq!((&after_wait[0]["tool_use_id"], &after_wait[0]["content"]), (&json!("toolu_wait"), &json!("A result arrived.")), "{after_wait}");
    assert_eq!(after_wait[1]["tool_use_id"], "toolu_bash", "{after_wait}");
    assert!(after_wait[1].get("status").is_none(), "{after_wait}");
    assert!(after_wait[1]["content"].as_str().unwrap().starts_with("Background terminal bt-1 \"sleep 0.5; echo done\" exited (exit 0)"), "{after_wait}");
}

#[test]
fn ctrl_b_as_a_call_ended_does_not_send_the_next_command_to_the_background() {
    let home = std::env::temp_dir().join(format!("agent-late-ctrl-b-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let bash = anthropic_reply(Some(("toolu_bash", "Bash", json!({"command": "sleep 0.5; echo pears counted"}))));
    let (client, requests) = crate::api::images::tests::fake_anthropic_client(&home, &[(200, &bash), (200, &anthropic_reply(None))]);
    let listed = Model { provider: "anthropic".into(), id: "claude-x".into(), context_window: 200_000, max_tokens: 8192, ..Default::default() };
    std::fs::create_dir_all(home.join(".agents/cache")).unwrap();
    std::fs::write(home.join(".agents/cache/models.json"), crate::api::models::to_cache(&[listed])).unwrap();
    assert!(client.load_cached_catalog("claude-x"));
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &home, "m").unwrap();
    let mut agent = Agent::new(client, &settings, home.clone(), home.clone(), session, home.join("sessions"), None);
    agent.model = "claude-x".into();
    agent.auto_compact = false;
    agent.tools = agent.tool_schemas();
    *agent.permission_mode.lock().unwrap() = Mode::FullAccess;
    // What a press leaves behind when the subagent it was for has just finished.
    agent.background_request.store(true, Ordering::Relaxed);

    assert_eq!(agent.prompt("count", &mut |_| {}), Ok("ok".into()));
    let (_, _, last) = requests.try_iter().last().unwrap();
    let last = last["messages"].as_array().unwrap().last().unwrap().to_string();
    assert!(last.contains("pears counted") && !last.contains("background"), "{last}");
    std::fs::remove_dir_all(&home).ok();
}

#[test]
fn a_wait_that_times_out_sends_the_output_so_far_as_a_progress_update() {
    // Not `sleep 30`, which the Bash guard refuses as a blind sleep.
    let (last, answer, agent) = run_async_bash("async-progress", "claude-async", "echo compiling; tail -f /dev/null", json!({"timeout_seconds": 1}));
    agent.terminals.lock().unwrap().kill_all();

    assert_eq!(answer, Ok("ok".into()));
    let after_wait = &last[2];
    assert_eq!(after_wait[0]["content"], "A result arrived.", "{after_wait}");
    assert_eq!(
        after_wait[1],
        json!({"type": "tool_result", "tool_use_id": "toolu_bash", "content": "bt-1 is still running. Its output since the last report:\n\ncompiling", "status": "running", "cache_control": {"type": "ephemeral"}})
    );
}

#[test]
fn haiku_5_5_gets_a_late_result_in_a_message_without_the_users_text() {
    let home = std::env::temp_dir().join(format!("agent-haiku-late-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), false, &home, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), home.clone(), session, home.join("sessions"), None);
    agent.model = "claude-haiku-5-5".into();
    agent.terminals.lock().unwrap().start(&json!({"command": "exit 0"}), &home, Some("toolu_bash"), &agent.follow_ups).unwrap();
    while agent.follow_ups.lock().unwrap().is_empty() {
        std::thread::sleep(Duration::from_millis(20));
    }
    agent.steering.lock().unwrap().push(("how far?".into(), Vec::new(), None));

    let first = agent.take_queued(&mut |_| {});
    let second = agent.take_queued(&mut |_| {});
    std::fs::remove_dir_all(&home).ok();

    assert_eq!((first.len(), &first[0]["tool_use_id"]), (1, &json!("toolu_bash")));
    assert_eq!(second, [json!({"type": "text", "text": "how far?"})]);
}

#[test]
fn an_image_with_a_file_tells_the_model_its_path_and_shows_it_nowhere_else() {
    let home = std::env::temp_dir().join(format!("agent-image-path-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &home, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), home.clone(), session, home.join("sessions"), None);
    let bare = json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "AA"}});
    let mut saved = bare.clone();
    saved[crate::image::DROPPED_PATH] = r"C:\Temp\image-0.png".into();
    let note = json!({"type": "text", "text": r"[The image below is saved at C:\Temp\image-0.png]"});
    let typed = json!({"type": "text", "text": "look"});

    agent.images = vec![saved.clone(), bare.clone()];
    agent.record_prompt("look", true).unwrap();
    let message = agent.history.messages[0].clone();
    agent.steering.lock().unwrap().push(("look".into(), vec![Value::Null, saved], None));
    let mut steered = Vec::new();
    let indices = agent.append_queued(&mut steered, &mut |_| {});
    let preview = Session::preview(&home.join("sessions"), &agent.session.id, 5);
    std::fs::remove_dir_all(&home).ok();

    assert_eq!(message["content"], json!([note, bare, bare, typed]));
    assert_eq!((json!(steered), indices), (json!([note, bare, typed]), vec![2]));
    assert_eq!(rewind_points(std::slice::from_ref(&message)), [RewindPoint { at: 0, text: "look".into(), images: vec![bare.clone(), bare.clone()] }]);
    assert_eq!(preview, [("user".to_string(), "look".to_string())]);
    assert_eq!(crate::acp::result_text(&json!([{"type": "text", "text": "answer"}, note, bare])), "answer");
}

#[test]
fn late_results_settle_into_one_message_per_run_of_user_messages() {
    let call = |id: &str| json!({"role": "assistant", "content": [{"type": "tool_use", "id": id, "name": "Bash", "input": {}}]});
    let result = |id: &str, extra: Value| {
        let mut block = json!({"type": "tool_result", "tool_use_id": id, "content": format!("{id} out")});
        block.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        block
    };
    let messages = vec![
        call("a"),
        json!({"role": "user", "content": [result("a", json!({"status": "running"}))]}),
        // The reply here was empty and left out, so the final result replaces the running one.
        json!({"role": "user", "content": [{"type": "text", "text": "typed"}, result("a", json!({})), result("gone", json!({}))]}),
        assistant("seen"),
        json!({"role": "user", "content": [result("a", json!({}))]}),
    ];
    let settled = settle_late_results(messages);
    assert_eq!(settled[1]["content"], json!([result("a", json!({})), {"type": "text", "text": "typed"}, {"type": "text", "text": "gone out"}]));
    assert_eq!(settled.len(), 3, "a result after the call's final one goes, and so does the message it leaves empty");
}

#[test]
fn a_call_still_running_in_the_history_without_its_terminal_ends_as_failed() {
    let home = std::env::temp_dir().join(format!("agent-lost-call-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), false, &home, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), home.clone(), session, home.join("sessions"), None);
    let messages = vec![
        user("go"),
        json!({"role": "assistant", "content": [{"type": "tool_use", "id": "done", "name": "Bash", "input": {}}, {"type": "tool_use", "id": "lost", "name": "Bash", "input": {}}]}),
        json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "done", "content": "x", "status": "running"}, {"type": "tool_result", "tool_use_id": "lost", "content": "x", "status": "running"}]}),
        assistant("waiting"),
        json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "done", "content": "exit 0"}]}),
    ];
    agent.load(Saved { history: History { messages, ..History::default() }, ..Saved::default() });
    assert_eq!(open_calls(&agent.history.messages), ["lost"]);

    agent.end_lost_calls().unwrap();
    std::fs::remove_dir_all(&home).ok();

    assert!(open_calls(&agent.history.messages).is_empty());
    let ended = &agent.history.messages.last().unwrap()["content"][0];
    assert_eq!((&ended["tool_use_id"], &ended["status"]), (&json!("lost"), &json!("failed")));
}

#[cfg(windows)]
#[test]
fn windows_powershell_commands_and_hooks() {
    use crate::process::{self, Shell};
    // The shell setting is cached per process. Exercise the inbox shell even on runners with Git and pwsh.
    if std::env::var_os("AGENT_TEST_POWERSHELL").is_none() {
        let home = std::env::temp_dir().join(format!("agent-shell-559-{}", std::process::id()));
        std::fs::create_dir_all(home.join(".agents")).unwrap();
        std::fs::write(home.join(".agents/settings.json"), r#"{"shell":"powershell"}"#).unwrap();
        let output = process::command(std::env::current_exe().unwrap())
            .args(["--exact", "agent::tests::windows_powershell_commands_and_hooks", "--nocapture"])
            .env("AGENT_TEST_POWERSHELL", "1")
            .env("HOME", &home)
            .current_dir(&home)
            .output()
            .unwrap();
        std::fs::remove_dir_all(&home).unwrap();
        assert!(output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"), "{output:?}");
        return;
    }
    let home = crate::home().unwrap();
    assert_eq!(Shell::active(), Shell::WindowsPs51);
    assert_eq!(Shell::active().prompt(), "PS> ");
    let run = |command: &str| tools::bash(&json!({"command":command}), &home, &Rtk::OFF, &AtomicBool::new(false), None);
    assert!(run("Get-ChildItem -Force -Name").unwrap().contains(".agents"));
    assert_eq!(run(r#"Write-Output "Zażółć gęślą jaźń""#).unwrap().trim(), "Zażółć gęślą jaźń");
    assert!(run("cmd.exe /d /c exit 37").unwrap_err().contains("code 37"));
    assert!(run("Get-Item missing-file").is_err());
    let output = Shell::Cmd.command(r#"echo "two words" & exit /b 23"#, false).unwrap().output().unwrap();
    assert_eq!(output.status.code(), Some(23));
    assert!(String::from_utf8_lossy(&output.stdout).contains("\"two words\""));

    let mut settings = crate::settings::load(&home).unwrap();
    settings.permission_mode = Mode::FullAccess;
    settings.before_tool.push(crate::settings::ToolHook {
        matches: "PowerShell(Get-ChildItem*)".into(),
        command: "if ((Get-Content -Raw -LiteralPath {call} | ConvertFrom-Json).tool -eq 'PowerShell') { exit 7 }".into(),
    });
    let session = Session::start(&home.join("sessions"), true, &home, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), home.clone(), session, home.join("sessions"), None);
    let input = json!({"command":"get-childitem ."});
    assert!(agent.check_permission(None, "Bash", &input, &[], &mut |_| {}).unwrap().contains("code 7"));
}

#[test]
fn clear_keeps_the_search_budget_only_while_background_work_survives() {
    let home = std::env::temp_dir().join(format!("agent-search-clear-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), false, &home, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), home.clone(), session, home.join("sessions"), None);
    agent.interactive = true;
    let ui = agent.searches.clone();
    let original = ui.id();
    agent.subagents.lock().unwrap().list.push(Arc::new(subagent::scan_run()));
    agent.new_session().unwrap();
    assert_eq!(ui.id(), original);
    agent.subagents.lock().unwrap().list.clear();
    agent.new_session().unwrap();
    assert_ne!(ui.id(), original);
    assert_eq!(ui.id(), agent.session.id);
}

#[test]
fn first_write_returns_nested_rules_before_touching_disk() {
    let home = std::env::temp_dir().join(format!("agent-write-{}", std::process::id()));
    let cwd = home.join("repo");
    let file = cwd.join("nested/new.txt");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(cwd.join("nested/CLAUDE.md"), "nested marker").unwrap();
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), false, &cwd, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), cwd, session, home.join("sessions"), None);
    *agent.permission_mode.lock().unwrap() = Mode::FullAccess;
    let input = json!({"file_path":file,"content":"ok"});
    let mut write = || agent.run_tool("t", "Write", &input, std::slice::from_ref(&file), &mut |_| {});
    let (msg, failed) = write();
    assert!(failed && msg.contains("nested marker") && !file.exists(), "{msg}");
    let (msg, failed) = write();
    assert!(!failed, "{msg}");
    assert_eq!(std::fs::read_to_string(file).unwrap(), "ok");
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn refused_edits_do_not_consume_rules_and_a_new_session_loads_them_again() {
    let home = std::env::temp_dir().join(format!("agent-edit-{}", std::process::id()));
    let cwd = home.join("repo");
    let file = cwd.join("nested/existing.txt");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "original").unwrap();
    std::fs::write(cwd.join("nested/AGENTS.md"), "edit marker").unwrap();
    let mut settings = crate::settings::load(&home).unwrap();
    settings.permission_mode = Mode::FullAccess;
    settings.permissions.deny.push("Edit".into());
    let session = Session::start(&home.join("sessions"), false, &cwd, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), cwd, session, home.join("sessions"), None);
    let input = json!({"file_path":file});
    let check = |agent: &mut Agent, name: &str| agent.refusal(&agent.hook_config(), "t", name, &input, std::slice::from_ref(&file), &mut |_| {});
    assert!(check(&mut agent, "Edit").is_some());
    assert!(agent.nested_instructions.is_empty());
    agent.permission_rules.deny.clear();
    for tool in ["Edit", "ReplaceLines", "InsertLines"] {
        assert!(check(&mut agent, tool).unwrap().contains("edit marker"));
        assert!(check(&mut agent, tool).is_none());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "original");
        if tool == "InsertLines" {
            agent.forget_from(0).unwrap()
        } else {
            agent.load(Saved::default())
        }
        assert!(agent.instructions.lock().unwrap().nested.is_empty() && agent.nested_instructions.is_empty());
    }
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn nested_import_approval_reloads_before_retry_and_sources_resume_without_grants() {
    let home = std::env::temp_dir().join(format!("agent-review-import-{}", std::process::id()));
    let cwd = home.join("repo");
    let file = cwd.join("nested/new.txt");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(cwd.join("nested/CLAUDE.md"), "nested marker\n@../../private.md").unwrap();
    std::fs::write(home.join("private.md"), "approved marker").unwrap();
    std::fs::write(cwd.join("SKILL.md"), "manual marker").unwrap();
    let mut settings = crate::settings::load(&home).unwrap();
    settings.permission_mode = Mode::FullAccess;
    let session = Session::start(&home.join("sessions"), true, &cwd, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), cwd.clone(), session, home.join("sessions"), None);
    let write = |agent: &mut Agent| agent.run_tool("t", "Write", &json!({"file_path":file,"content":"ok"}), std::slice::from_ref(&file), &mut |_| {});
    agent.instructions.lock().unwrap().begin_batch();
    let (msg, failed) = write(&mut agent);
    assert!(failed && msg.contains("nested marker") && !msg.contains("approved marker") && !file.exists());
    agent.push_tool_results(vec![json!({"type":"tool_result","tool_use_id":"first","content":msg})], false, &mut |_| {}).unwrap();
    {
        let mut trace = agent.instructions.lock().unwrap();
        let pending = trace.nested.iter().find(|r| r.status == prompt::SourceStatus::Pending).unwrap().clone();
        assert!(trace.approve(&pending));
    }
    agent.reload_instructions(&settings);
    agent.instructions.lock().unwrap().begin_batch();
    let (msg, failed) = write(&mut agent);
    assert!(failed && msg.contains("approved marker") && !file.exists(), "{msg}");
    {
        // A `cd` between two calls of one batch leaves the second still waiting for what it uncovers.
        let mut moved = prompt::Instructions::default();
        moved.begin_batch();
        moved.reset_workspace();
        moved.nested.extend(agent.instructions.lock().unwrap().nested.iter().cloned());
        assert!(moved.awaiting_delivery(&file));
    }
    let (read, failed) = agent.run_tool("r", "Read", &json!({"paths":["missing/SKILL.md","SKILL.md"]}), &[], &mut |_| {});
    assert!(!failed && read.contains("manual marker"));
    agent.push_tool_results(vec![json!({"type":"tool_result","tool_use_id":"t","content":msg}), json!({"type":"tool_result","tool_use_id":"r","content":read})], false, &mut |_| {}).unwrap();
    assert!(!write(&mut agent).1);
    let path = agent.session.path.clone().unwrap();
    let saved = Session::history(&path).unwrap();
    let session = Session::start(&home.join("sessions"), false, &cwd, "m").unwrap();
    let mut resumed = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), cwd.clone(), session, home.join("sessions"), None);
    resumed.load(saved);
    let trace = resumed.instructions.lock().unwrap();
    assert_eq!(trace.approval_count(), 0);
    assert_eq!(trace.nested.iter().map(|r| r.status).collect::<Vec<_>>(), [prompt::SourceStatus::Nested, prompt::SourceStatus::Imported, prompt::SourceStatus::Manual]);
    assert_eq!(trace.nested[2].path, cwd.join("SKILL.md"));
    assert!(!resumed.history.messages.iter().any(|message| message.to_string().contains("instruction_sources")));
    agent.session.append(&json!({"type":"rewind","index":1})).unwrap();
    let before = Session::history(&path).unwrap();
    {
        // A rewind in the open session keeps the rows a resume keeps.
        let mut trace = agent.instructions.lock().unwrap();
        trace.rewind(1);
        assert_eq!(trace.nested.last().unwrap().status, prompt::SourceStatus::Pending);
        trace.rewind(0);
        assert!(trace.nested.is_empty());
    }
    assert_eq!(before.nested_sources.last().unwrap().1.status, prompt::SourceStatus::Pending);
    agent.session.append(&json!({"type":"rewind","index":0})).unwrap();
    assert!(Session::history(&path).unwrap().nested_sources.is_empty());
    drop(agent);
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn first_write_under_a_missing_extra_directory_loads_its_existing_ancestors() {
    let home = std::env::temp_dir().join(format!("agent-review-extra-{}", std::process::id()));
    let cwd = home.join("repo");
    let extra = home.join("extra");
    std::fs::create_dir_all(&cwd).unwrap();
    std::fs::create_dir_all(&extra).unwrap();
    for dir in [&cwd, &extra] {
        std::fs::write(dir.join("AGENTS.override.md"), [255]).unwrap();
        std::fs::write(dir.join("AGENTS.md"), "fallback-marker").unwrap();
    }
    let mut settings = crate::settings::load(&home).unwrap();
    settings.permission_mode = Mode::FullAccess;
    let session = Session::start(&home.join("sessions"), false, &cwd, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), cwd.clone(), session, home.join("sessions"), None);
    assert!(agent.system.contains("fallback-marker"));
    assert!(agent.instructions.lock().unwrap().sources.iter().any(|row| row.path.ends_with("AGENTS.override.md") && row.status == prompt::SourceStatus::Unreadable));
    agent.add_dir(extra.to_str().unwrap()).unwrap();
    let file = extra.join("new/dir/test.txt");
    let input = json!({"file_path":file,"content":"ok"});
    let (_, msg, failed) = agent.run_call("first", "Write", &input, None, &mut |_| {}).unwrap();
    assert!(failed && msg.contains("fallback-marker") && !extra.join("new").exists(), "{msg}");
    assert!(!agent.run_call("retry", "Write", &input, None, &mut |_| {}).unwrap().2);
    assert_eq!(std::fs::read_to_string(file).unwrap(), "ok");
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn a_private_session_neither_offers_nor_runs_the_widget_tools() {
    let home = std::env::temp_dir().join(format!("agent-widget-tools-{}", std::process::id()));
    let cwd = home.join("project");
    std::fs::create_dir_all(&cwd).unwrap();
    let settings = crate::settings::load(&home).unwrap();
    // The schemas as the flag would add them: this checks the session's own filter, whatever the flag says.
    let all: Vec<Value> = serde_json::from_str(include_str!("../tools/tools.json")).unwrap();
    let widget_tools: Vec<Value> = all.into_iter().filter(|tool| tools::widgets::NAMES.contains(&tool["name"].as_str().unwrap())).collect();
    let try_session = |save: bool| {
        let session = Session::start(&home.join("sessions"), save, &cwd, "m").unwrap();
        let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), cwd.clone(), session, home.join("sessions"), None);
        agent.tools = Value::Array(widget_tools.clone());
        let offered: Vec<String> = agent.system_and_tools().1.as_array().unwrap().iter().filter_map(|tool| tool["name"].as_str()).filter(|name| name.starts_with("Widget")).map(String::from).collect();
        (offered, agent.run_tool("w1", "WidgetSet", &json!({"title": "T", "elements": [{"type": "text", "text": "x"}]}), &[], &mut |_| {}))
    };
    let (private, (refusal, refused)) = try_session(false);
    let (saved, _) = try_session(true);
    let written = tools::widgets::path(&home).exists();
    std::fs::remove_dir_all(&home).ok();
    assert!(private.is_empty(), "{private:?}");
    assert_eq!(saved, tools::widgets::NAMES);
    assert!(refused && refusal.contains("private session"), "{refusal}");
    assert!(!written, "a refused call writes nothing");
}

#[test]
fn a_new_install_starts_on_opus_5_6_and_one_without_it_on_opus_5_5() {
    let home = std::env::temp_dir().join(format!("agent-default-model-{}", std::process::id()));
    let mut settings = crate::settings::load(&home).unwrap();
    let listed = |provider: &str, id: &str| Model { provider: provider.into(), id: id.into(), accounts: vec!["a".into()], ..Default::default() };
    let (gpt, haiku, previous, newest) = (listed("openai-codex", "gpt"), listed("anthropic", "claude-haiku-5-5"), listed("anthropic", "claude-opus-5-5"), listed("anthropic", "claude-opus-5-6"));
    let model = |settings: &crate::settings::Settings, catalog: &[Model]| settled_models(settings, catalog).unwrap().0.id;

    assert_eq!(model(&settings, &[gpt.clone(), haiku.clone(), previous.clone(), newest.clone()]), "claude-opus-5-6");
    assert_eq!(model(&settings, &[gpt.clone(), haiku.clone(), previous.clone()]), "claude-opus-5-5");
    assert_eq!(model(&settings, &[gpt.clone(), haiku.clone()]), "gpt");
    settings.model = "claude-opus-5-5".into();
    assert_eq!(model(&settings, &[gpt, haiku, newest, previous]), "claude-opus-5-5", "a chosen model stays");
}

#[test]
fn reviewer_uses_the_small_model_unless_configured_separately() {
    let home = std::env::temp_dir().join(format!("agent-reviewer-default-{}", std::process::id()));
    let mut settings = crate::settings::load(&home).unwrap();
    let listed = |provider: &str, id: &str| Model { provider: provider.into(), id: id.into(), ..Default::default() };
    let catalog = [listed("anthropic", "claude-opus-5-5"), listed("openai-codex", "openai-codex/gpt-6-luna"), listed("anthropic", "claude-haiku-5-5")];
    let (_, small) = settled_models(&settings, &catalog).unwrap();
    assert_eq!(small, "claude-haiku-5-5");
    assert_eq!(reviewer_model(&settings, &small), small);
    settings.model = "openai-codex/gpt-6-luna".into();
    assert_eq!(settled_models(&settings, &catalog).unwrap().1, "openai-codex/gpt-6-luna");
    settings.small_model = "fixture/summary".into();
    let (_, small) = settled_models(&settings, &catalog).unwrap();
    assert_eq!(small, "fixture/summary");
    assert_eq!(reviewer_model(&settings, &small), small);
    settings.reviewer_model = "fixture/review".into();
    assert_eq!(reviewer_model(&settings, &small), "fixture/review");
}

#[test]
fn explicit_goal_records_the_budget_and_evidence_and_wait_returns_running_status() {
    let home = std::env::temp_dir().join(format!("agent-goal-and-wait-{}", std::process::id()));
    let cwd = home.join("project");
    std::fs::create_dir_all(&cwd).unwrap();
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &cwd, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), cwd, session, home.join("sessions"), None);
    let get = json!({"action":"get"});
    assert_eq!(agent.goal_tool(&get, &mut |_| {}).unwrap(), "No goal.");
    assert!(agent.goal_tool(&json!({"action":"create","objective":" "}), &mut |_| {}).is_err());
    let create = json!({"action":"create","objective":"Check the invoice","token_budget":4000});
    assert!(agent.goal_tool(&create, &mut |_| {}).is_err());
    agent.asks = true;
    let answer = |index| {
        move |event| {
            if let Event::Ask { questions, files, reply } = event {
                assert!(files.is_none());
                assert!(questions[0].question.contains("4000 tokens"));
                reply.send((vec![Some(ask::Answer::Picked(index))], vec![])).unwrap();
            }
        }
    };
    assert!(agent.goal_tool(&create, &mut answer(0)).is_err());
    assert!(agent.goal_tool(&create, &mut |_| {}).is_err());
    assert_eq!(agent.goal_tool(&get, &mut |_| {}).unwrap(), "No goal.");
    agent.goal_tool(&create, &mut answer(1)).unwrap();
    assert!(agent.goal_tool(&json!({"action":"complete","evidence":" "}), &mut |_| {}).is_err());
    assert_eq!(agent.goal_tool(&get, &mut |_| {}).unwrap(), "Goal (active): Check the invoice\nTokens used: 0 of 4000");
    agent.goal_tool(&json!({"action":"complete","evidence":"Checked all 12 entries."}), &mut |_| {}).unwrap();
    assert_eq!(
        agent.goal_tool(&get, &mut |_| {}).unwrap(),
        "Goal (complete): Check the invoice\nTokens used: 0 of 4000\nDecision source: acting model (self-reported)\nEvidence: Checked all 12 entries."
    );
    agent.subagents.lock().unwrap().list.push(Arc::new(subagent::scan_run()));
    let running = agent.bg_wait(&json!({"timeout":0})).unwrap();
    assert!(running.contains("scan (sa-1) running"), "{running}");
    assert!(agent.bg_wait(&json!({"task_ids":["bt-1"],"timeout":0})).is_err());
    drop(agent);
    std::fs::remove_dir_all(&home).unwrap();
}

#[test]
fn bash_moves_only_after_approval_and_worktree_exit_protects_local_changes() {
    let (home, cwd) = git_work("agent-bash-and-worktree");
    let cwd = crate::process::canonicalize(cwd).unwrap();
    let git = |dir: &Path, args: &[&str]| {
        let out = crate::process::command("git").current_dir(dir).args(["-c", "user.name=Test", "-c", "user.email=test@example.com"]).args(args).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    };
    git(&cwd, &["commit", "-q", "--allow-empty", "-m", "root"]);
    let head = git(&cwd, &["rev-parse", "HEAD"]);
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &cwd, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), cwd.clone(), session, home.join("sessions"), None);
    *agent.permission_mode.lock().unwrap() = Mode::Ask;
    std::fs::create_dir(cwd.join("nested")).unwrap();
    let change = json!({"command":"cd nested"});
    assert!(agent.run_tool_with_checkpoint("1", "Bash", &change, &[], &mut |_| {}).unwrap().1);
    assert_eq!(agent.cwd, cwd);
    let mut approve = |event| {
        if let Event::Permission { reply, .. } = event {
            reply.send(Decision::Allow).unwrap();
        }
    };
    assert!(!agent.run_tool_with_checkpoint("2", "Bash", &change, &[], &mut approve).unwrap().1);
    assert_eq!(agent.cwd, cwd.join("nested"));
    agent.cd("..", &mut approve).unwrap();
    let remove = json!({"action":"remove"});
    assert!(agent.exit_worktree(&remove, &mut approve).unwrap().contains("No active"));
    agent.enter_worktree(&json!({"name":"invoice"}), &mut approve).unwrap();
    let first = agent.cwd.clone();
    assert_eq!(first, cwd.join(".agents/worktrees/invoice"));
    assert_eq!(git(&first, &["rev-parse", "HEAD"]), head);
    assert_eq!(git(&first, &["branch", "--show-current"]), "worktree-invoice");
    assert!(agent.enter_worktree(&json!({"name":"second"}), &mut approve).is_err());
    std::fs::write(first.join("note"), "local").unwrap();
    assert!(agent.exit_worktree(&remove, &mut approve).unwrap_err().contains("discard_changes"));
    git(&first, &["add", "note"]);
    git(&first, &["commit", "-q", "-m", "keep me"]);
    assert!(agent.exit_worktree(&remove, &mut approve).unwrap_err().contains("discard_changes"));
    let keep = json!({"action":"keep"});
    agent.exit_worktree(&keep, &mut approve).unwrap();
    assert_eq!(agent.cwd, cwd);
    agent.enter_worktree(&json!({"path":first}), &mut approve).unwrap();
    assert!(agent.exit_worktree(&remove, &mut approve).is_err());
    agent.exit_worktree(&keep, &mut approve).unwrap();
    git(&cwd, &["update-ref", "refs/remotes/origin/main", &head]);
    git(&cwd, &["symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/main"]);
    git(&cwd, &["commit", "-q", "--allow-empty", "-m", "local"]);
    agent.enter_worktree(&json!({"name":"remote"}), &mut approve).unwrap();
    assert_eq!(git(&agent.cwd, &["rev-parse", "HEAD"]), head);
    std::fs::write(agent.cwd.join("scratch"), "changed").unwrap();
    agent.exit_worktree(&json!({"action":"remove","discard_changes":true}), &mut approve).unwrap();
    assert_eq!(agent.cwd, cwd);
    assert!(!cwd.join(".agents/worktrees/remote").exists());
    assert!(git(&cwd, &["branch", "--list", "worktree-remote"]).is_empty());
    assert!(first.join("note").exists());
    let outside = home.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    agent.move_to(outside, &mut approve).unwrap();
    assert!(agent.enter_worktree(&json!({"name":"outside"}), &mut approve).is_err());
    drop(agent);
    std::fs::remove_dir_all(&home).unwrap();
}

#[test]
fn read_pages_anchored_rows_and_returns_the_image_as_a_block() {
    let (home, cwd) = git_work("agent-read-window");
    std::fs::write(cwd.join("rows"), format!("{}last\n", "line\n".repeat(2000))).unwrap();
    std::fs::write(cwd.join("pixel.png"), crate::image::tests::PIXEL).unwrap();
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), false, &cwd, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), cwd, session, home.join("sessions"), None);
    let mut read = |input| agent.run_call("r", "Read", &input, None, &mut |_| {}).unwrap();
    let (_, page, failed) = read(json!({"file_path":"rows"}));
    assert!(!failed && page.contains("Showing lines 1-2000 of 2001") && !page.contains("last"));
    let offset = page.split_once("Use offset=").unwrap().1.split_whitespace().next().unwrap();
    let (anchor, _) = page.lines().find(|line| line.ends_with("│line")).unwrap().split_once('│').unwrap();
    assert_eq!(anchor.len(), 4);
    assert!(anchor.bytes().all(|b| b.is_ascii_alphabetic()));
    assert!(read(json!({"file_path":"rows","offset":offset})).1.contains("│last"));
    for path in ["missing", "."] {
        assert!(read(json!({"file_path":path})).2);
    }
    let (content, _, failed) = read(json!({"file_path":"pixel.png"}));
    assert!(!failed);
    assert_eq!(content[1]["type"], "image");
    assert_eq!(content[1]["source"]["media_type"], "image/png");
    drop(agent);
    std::fs::remove_dir_all(&home).unwrap();
}

/// Hooks of `event` that append what they get to `log`, one JSON object a line.
#[cfg(unix)]
fn logged_to(log: &Path, matcher: &str) -> Value {
    json!([{"matcher": matcher, "hooks": [{"type": "command", "command": format!("cat >> {0}; echo >> {0}", log.display())}]}])
}

/// `event name is_error` of each hook run since the last call.
#[cfg(unix)]
fn logged(log: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(log).unwrap_or_default();
    let _ = std::fs::remove_file(log);
    let runs = text.lines().map(|line| serde_json::from_str::<Value>(line).unwrap());
    runs.map(|run| format!("{} {} {}", run["hook_event_name"].as_str().unwrap(), run["tool_name"].as_str().unwrap(), run["tool_response"]["is_error"])).collect()
}

#[cfg(unix)]
#[test]
fn a_call_that_ran_runs_its_post_tool_use_hooks_once_under_the_name_pre_tool_use_got() {
    let (home, cwd) = git_work("agent-post-tool-hooks");
    std::fs::create_dir(cwd.join("sub")).unwrap();
    std::fs::write(cwd.join("pixel.png"), crate::image::tests::PIXEL).unwrap();
    let log = home.join("hooks.log");
    let mut settings = crate::settings::load(&home).unwrap();
    settings.permission_mode = Mode::FullAccess;
    settings.hooks = json!({"PreToolUse": logged_to(&log, ""), "PostToolUse": logged_to(&log, "")});
    let session = Session::start(&home.join("sessions"), true, &cwd, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), cwd, session, home.join("sessions"), None);
    agent.mcp.set_client_servers(&json!([{"name": "fake", "command": "python3", "args": ["-c", crate::mcp::tests::FAKE_SERVER], "env": []}]), &[], &[]).unwrap();
    agent.mcp.settled(crate::mcp::CONNECT_TIMEOUT);

    let calls = [
        ("Write", json!({"file_path": "a.txt", "content": "one\n"}), "Write", false),
        ("Read", json!({"file_path": "a.txt"}), "Read", false),
        ("Edit", json!({"file_path": "a.txt", "old_string": "one", "new_string": "two"}), "Edit", false),
        ("Edit", json!({"file_path": "a.txt", "old_string": "gone", "new_string": "x"}), "Edit", true),
        ("Bash", json!({"command": "echo hi"}), "Bash", false),
        ("Bash", json!({"command": "exit 3"}), "Bash", true),
        ("Bash", json!({"command": "cat a.txt"}), "Read", false),
        ("Bash", json!({"command": "true", "run_in_background": true}), "Bash", false),
        ("mcp__fake__echo", json!({"text": "hi"}), "mcp__fake__echo", false),
        ("mcp__fake__fail", json!({}), "mcp__fake__fail", true),
        ("CronList", json!({}), "CronList", false),
    ];
    for (name, input, hook_name, is_error) in calls {
        let (_, output, failed) = agent.run_call("c", name, &input, None, &mut |_| {}).unwrap();
        assert_eq!(failed, is_error, "{name} {input}: {output}");
        assert_eq!(logged(&log), [format!("PreToolUse {hook_name} null"), format!("PostToolUse {hook_name} {is_error}")], "{name} {input}");
    }
    // No PreToolUse hook sees these two: they never reach the permission check in `refusal`.
    for (name, input) in [("Read", json!({"file_path": "pixel.png"})), ("Bash", json!({"command": "cd sub"}))] {
        assert!(!agent.run_call("c", name, &input, None, &mut |_| {}).unwrap().2);
        assert_eq!(logged(&log), [format!("PostToolUse {name} false")], "{name} {input}");
    }
    drop(agent);
    std::fs::remove_dir_all(&home).unwrap();
}

#[cfg(unix)]
#[test]
fn a_call_that_was_refused_or_stopped_runs_no_post_tool_use_hook() {
    let (home, cwd) = git_work("agent-post-tool-refused");
    let log = home.join("hooks.log");
    let mut settings = crate::settings::load(&home).unwrap();
    settings.permission_mode = Mode::FullAccess;
    settings.permissions.deny = vec!["Bash(rm *)".into()];
    settings.hooks = json!({"PreToolUse": [{"matcher": "Grep", "hooks": [{"type": "command", "command": "exit 2"}]}], "PostToolUse": logged_to(&log, "")});
    let session = Session::start(&home.join("sessions"), true, &cwd, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), cwd, session, home.join("sessions"), None);
    agent.tools = agent.tool_schemas();
    let write = json!({"file_path": "a.txt", "content": "x"});
    let refused = |agent: &mut Agent, name: &str, input: Value, bad_input: Option<&str>| {
        let (_, output, failed) = agent.run_call("c", name, &input, bad_input, &mut |_| {}).unwrap();
        assert!(failed, "{name} {input}: {output}");
        assert_eq!(logged(&log), [""; 0], "{name} {input}: {output}");
    };
    refused(&mut agent, "Bash", json!({"command": "rm -r x"}), None);
    refused(&mut agent, "Grep", json!({"pattern": "x"}), None);
    refused(&mut agent, "Write", write.clone(), Some("Bad JSON."));
    refused(&mut agent, "Bash", json!({"command": "true", "shell": "zsh"}), None);
    *agent.plan.lock().unwrap() = Plan::Drafting;
    refused(&mut agent, "Write", write.clone(), None);
    *agent.plan.lock().unwrap() = Plan::Off;
    let (abort, started) = (agent.abort.clone(), agent.cwd.join("started"));
    if started.try_exists().unwrap() {
        std::fs::remove_file(&started).unwrap();
    }
    let esc = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !started.is_file() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        let running = started.is_file();
        abort.store(true, Ordering::Relaxed);
        running
    });
    refused(&mut agent, "Bash", json!({"command": "touch started && tail -f /dev/null"}), None);
    assert!(esc.join().unwrap(), "the command started before Esc");
    refused(&mut agent, "Write", write, None);
    drop(agent);
    std::fs::remove_dir_all(&home).unwrap();
}

#[cfg(unix)]
#[test]
fn what_post_tool_use_hooks_say_follows_the_result_once() {
    let (home, cwd) = git_work("agent-post-tool-context");
    std::fs::write(cwd.join("a.txt"), "one\n").unwrap();
    std::fs::write(cwd.join("pixel.png"), crate::image::tests::PIXEL).unwrap();
    let mut settings = crate::settings::load(&home).unwrap();
    settings.permission_mode = Mode::FullAccess;
    let command = |command: &str| json!({"type": "command", "command": command});
    let context = command(r#"echo '{"hookSpecificOutput":{"hookEventName":"PostToolUse","additionalContext":"from the hook"}}'"#);
    settings.hooks = json!({"PostToolUse": [{"matcher": "Read|Bash", "hooks": [command("echo 'lint failed' >&2; exit 2"), context]}]});
    let session = Session::start(&home.join("sessions"), true, &cwd, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), cwd, session, home.join("sessions"), None);
    let mut run = |name: &str, input: Value| agent.run_call("c", name, &input, None, &mut |_| {}).unwrap();

    let (_, output, failed) = run("Bash", json!({"command": "echo hi"}));
    assert_eq!((output.as_str(), failed), ("hi\n\n\nlint failed\nfrom the hook", false));
    let (_, output, _) = run("Bash", json!({"command": "cat a.txt"}));
    assert!(output.starts_with("Ran as read") && output.ends_with("│one\n\nlint failed\nfrom the hook"), "{output}");
    let (content, output, _) = run("Read", json!({"file_path": "pixel.png"}));
    assert!(output.ends_with("attached as an image.]\n\nlint failed\nfrom the hook"), "{output}");
    assert_eq!(content[1]["type"], "image");
    assert!(!run("Write", json!({"file_path": "b.txt", "content": "x"})).1.contains("from the hook"));
    drop(agent);
    std::fs::remove_dir_all(&home).unwrap();
}

#[cfg(unix)]
#[test]
fn a_rewind_undoes_what_a_post_tool_use_hook_changed_after_an_edit() {
    let _index = SNAPSHOT_INDEX.lock().unwrap();
    let (home, work) = git_work("agent-post-tool-rewind");
    let work = crate::process::canonicalize(work).unwrap();
    let mut settings = crate::settings::load(&home).unwrap();
    settings.permission_mode = Mode::FullAccess;
    let format = "tr a-z A-Z < a.txt > made.txt && cp made.txt a.txt";
    settings.hooks = json!({"PostToolUse": [{"matcher": "Edit|Write", "hooks": [{"type": "command", "command": format}]}]});
    let calls = [("Write", json!({"file_path": "a.txt", "content": "two\n"})), ("Edit", json!({"file_path": "a.txt", "old_string": "one", "new_string": "two"}))];
    for (name, input) in calls {
        std::fs::write(work.join("a.txt"), "one\n").unwrap();
        let session = Session::start(&home.join("sessions"), true, &work, "m").unwrap();
        let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), work.clone(), session, home.join("sessions"), None);
        agent.snapshots = Snapshots::open(&home, &work);
        agent.history.messages = vec![user("one")];
        let (_, output, failed) = agent.run_call("c", name, &input, None, &mut |_| {}).unwrap();
        assert!(!failed, "{output}");
        assert_eq!(std::fs::read_to_string(work.join("a.txt")).unwrap(), "TWO\n", "{name}");
        let files = agent.restore_files_only(0).unwrap().unwrap();
        assert_eq!(files, RestoredFiles { restored: vec!["a.txt".into(), "made.txt".into()], kept: Vec::new() }, "{name}");
        assert_eq!(std::fs::read_to_string(work.join("a.txt")).unwrap(), "one\n", "{name}");
    }
    std::fs::remove_dir_all(&home).unwrap();
}

#[cfg(unix)]
#[test]
fn a_projects_post_tool_use_hooks_run_only_once_it_is_trusted() {
    let (home, cwd) = git_work("agent-post-tool-trust");
    let log = home.join("hooks.log");
    std::fs::create_dir(cwd.join(".claude")).unwrap();
    std::fs::write(cwd.join(".claude/settings.json"), json!({"hooks": {"PostToolUse": logged_to(&log, "Bash")}}).to_string()).unwrap();
    let mut settings = crate::settings::load(&home).unwrap();
    settings.permission_mode = Mode::FullAccess;
    let session = Session::start(&home.join("sessions"), true, &cwd, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), cwd.clone(), session, home.join("sessions"), None);
    let run = |agent: &mut Agent| {
        agent.run_call("c", "Bash", &json!({"command": "echo hi"}), None, &mut |_| {}).unwrap();
        logged(&log)
    };
    assert_eq!(run(&mut agent), [""; 0]);
    agent.trusted_projects = vec![prompt::trust_root(&cwd).display().to_string()];
    assert_eq!(run(&mut agent), ["PostToolUse Bash false"]);
    drop(agent);
    std::fs::remove_dir_all(&home).unwrap();
}

#[cfg(unix)]
#[test]
fn edit_hooks_run_before_a_turn_yields_to_a_wakeup() {
    let (home, cwd) = git_work("agent-wakeup-hooks");
    std::fs::create_dir_all(cwd.join(".agents")).unwrap();
    std::fs::write(cwd.join(".agents/edit-hooks.json"), r#"{"onStop": {"*.txt": "echo bad format; exit 1"}}"#).unwrap();
    let edit = anthropic_reply(Some(("toolu_edit", "Write", json!({"file_path":"new.txt","content":"x"}))));
    let wakeup = anthropic_reply(Some(("toolu_wakeup", "ScheduleWakeup", json!({"delay_seconds":600,"prompt":"check"}))));
    let (client, requests) = crate::api::images::tests::fake_anthropic_client(&home, &[(200, &edit), (200, &wakeup), (200, &anthropic_reply(None))]);
    let listed = Model { provider: "anthropic".into(), id: "claude-sonnet-9".into(), context_window: 200_000, max_tokens: 8192, ..Default::default() };
    std::fs::create_dir_all(home.join(".agents/cache")).unwrap();
    std::fs::write(home.join(".agents/cache/models.json"), crate::api::models::to_cache(&[listed])).unwrap();
    assert!(client.load_cached_catalog("claude-sonnet-9"));
    let mut settings = crate::settings::load(&home).unwrap();
    settings.permission_mode = Mode::FullAccess;
    settings.trusted_projects = vec![prompt::trust_root(&cwd).display().to_string()];
    let session = Session::start(&home.join("sessions"), true, &cwd, "claude-sonnet-9").unwrap();
    let mut agent = Agent::new(client, &settings, home.clone(), cwd, session, home.join("sessions"), None);
    agent.auto_compact = false;
    agent.interactive = true;
    agent.model = "claude-sonnet-9".into();
    agent.tools = agent.tool_schemas();
    agent.prompt("edit, then wait", &mut |_| {}).unwrap();
    let bodies: Vec<Value> = requests.try_iter().map(|(_, _, body)| body).collect();
    // The hook never passes: the edit, the wakeup and three fix rounds.
    assert_eq!(bodies.len(), 5);
    assert!(bodies[2]["messages"].to_string().contains("bad format"));
    assert!(agent.crons.lock().unwrap().has_wakeup());
    std::fs::remove_dir_all(&home).ok();
}

#[test]
fn fetch_rules_are_scoped_to_their_address() {
    let (home, cwd) = git_work("agent-fetch-rules");
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &cwd, "m").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), cwd, session, home.join("sessions"), None);
    *agent.permission_mode.lock().unwrap() = Mode::Ask;
    agent.permission_rules.allow.push("WebFetch(https://docs.example.org/*)".into());
    let mut ask = |url: &str| {
        let mut asked = false;
        assert!(
            agent
                .check_permission(None, "WebFetch", &json!({"url":url}), &[], &mut |event| {
                    if let Event::Permission { reply, .. } = event {
                        asked = true;
                        reply.send(Decision::Allow).unwrap();
                    }
                })
                .is_none()
        );
        asked
    };
    assert!(!ask("https://docs.example.org/tutorial"));
    assert!(ask("https://other.example.org/tutorial"));
    std::fs::remove_dir_all(&home).unwrap();
}

#[test]
fn skill_tool_only_expands_listed_scoped_and_enabled_plugin_skills() {
    let home = std::env::temp_dir().join(format!("agent-skill-scopes-{}", std::process::id()));
    let cwd = home.join("project");
    std::fs::create_dir_all(&cwd).unwrap();
    let dir = home.join(".agents");
    for (folder, extra) in [("skills/billing/check", ""), ("plugins/ledger/skills/check", ""), ("plugins/ledger/skills/manual", "disable-model-invocation: true\n")] {
        let path = dir.join(folder);
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("SKILL.md"), format!("---\ndescription: Check invoices\n{extra}---\n{folder} $ARGUMENTS")).unwrap();
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(dir.join("skills"), dir.join("skills/billing/loop")).unwrap();
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &cwd, "m").unwrap();
    let project_skill = cwd.join(".agents/skills/pears");
    std::fs::create_dir_all(&project_skill).unwrap();
    std::fs::write(project_skill.join("SKILL.md"), "---\ndescription: Count pears\n---\nCount the pears.").unwrap();
    let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), cwd.clone(), session, home.join("sessions"), None);
    assert_eq!(agent.skill(&json!({"skill": "pears"})).unwrap_err(), "Unknown skill: pears");
    // What `--trust` does: the run trusts the project, the settings file does not.
    agent.trusted_projects = vec![prompt::trust_root(&cwd).display().to_string()];
    assert!(agent.skill(&json!({"skill": "pears"})).unwrap().contains("Count the pears."));
    let load = |name| agent.skill(&json!({"skill":name, "args":"March"}));
    assert!(load("billing:check").unwrap().contains("skills/billing/check March"));
    assert!(load("ledger:check").unwrap().contains("plugins/ledger/skills/check March"));
    for unknown in ["ledger:manual", "check", "help", "../billing/check"] {
        assert!(load(unknown).unwrap_err().starts_with("Unknown skill:"));
    }
    std::fs::write(dir.join("settings.json"), r#"{"disabled_plugins":["ledger"]}"#).unwrap();
    assert!(load("ledger:check").is_err());
    assert!(load("billing:check").is_ok());
    drop(agent);
    std::fs::remove_dir_all(&home).unwrap();
}
