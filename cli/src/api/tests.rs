use super::thread::THREAD_IDLE;
use super::*;

#[test]
fn a_clearing_edit_replaces_all_but_the_newest_unexcluded_and_short_results() {
    let prompt = |text: &str| json!({"role": "user", "content": text});
    let call = |id: &str, name: &str| json!({"role": "assistant", "content": [{"type": "tool_use", "id": id, "name": name, "input": {}}]});
    let output = "output\n".repeat(100);
    let result = |id: &str, content: &str| json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": id, "content": content}]});
    let request = json!({
        "messages": [prompt("go"), call("a", "Read"), result("a", &output), call("b", "Todo"), result("b", &output), call("c", "Bash"), result("c", "token 7f3a"), call("d", "Bash"), result("d", &output), json!({"role": "assistant", "content": "done"}), prompt("next"), call("e", "Bash"), result("e", &output)],
        "context_management": {"edits": [{"keep": {"type": "tool_uses", "value": 1}, "exclude_tools": ["Todo"]}]},
    });
    let cleared = request::clear_tool_uses(&request);
    let results: Vec<&str> = cleared["messages"].as_array().unwrap().iter().filter_map(|m| m["content"][0]["content"].as_str()).collect();
    let [a, b, c, d, e] = results[..] else { panic!("{results:?}") };
    assert!([a, d].iter().all(|result| result.starts_with("[Old tool result cleared")), "{results:?}");
    assert_eq!([b, c, e], [output.as_str(), "token 7f3a", output.as_str()]);
    assert!(cleared.get("context_management").is_none());
}

#[test]
fn the_shell_tool_goes_out_under_the_active_shells_name_and_its_calls_come_back_as_bash() {
    use crate::process::Shell;
    let call = |name: &str| json!({"role": "assistant", "content": [{"type": "text", "text": "Bash"}, {"type": "tool_use", "id": "a", "name": name, "input": {"command": "Bash"}}]});
    let sent = |tool: &str| {
        json!({
            "system": [{"type": "text", "text": "rules"}],
            "tools": [{"name": "Read"}, {"name": tool}, {"name": "Page"}],
            "messages": [{"role": "user", "content": "Bash"}, call(tool), call("Read")],
        })
    };
    for (shell, name) in [(Shell::Bash, "Bash"), (Shell::Pwsh, "PowerShell"), (Shell::WindowsPs51, "PowerShell"), (Shell::Cmd, "Cmd")] {
        let mut request = sent("Bash");
        request::offer_shell(&mut request, shell);
        assert_eq!(request, sent(name));
        // Its definition stays loaded: tool search would hide a tool every turn needs.
        defer_rare_tools(&mut request);
        let deferred: Vec<&str> = request["tools"].as_array().unwrap().iter().filter(|tool| tool["defer_loading"] == true).map(|tool| tool["name"].as_str().unwrap()).collect();
        assert_eq!(deferred, ["Page"]);
        for (reply, saved) in [(name, "Bash"), ("Bash", "Bash"), ("Read", "Read")] {
            let mut message = call(reply);
            request::own_calls(&mut message, shell);
            assert_eq!(message, call(saved));
        }
    }
    let mut plain = request::plain_request("m", "s", "p", 1);
    let before = plain.clone();
    request::offer_shell(&mut plain, Shell::Cmd);
    assert_eq!(plain, before);
}

#[test]
fn a_request_that_clears_reaches_anthropic_with_the_results_replaced_and_the_same_prefix_each_call() {
    let home = std::env::temp_dir().join(format!("agent-clear-wire-{}", std::process::id()));
    let (client, requests) = threaded_client(&home, &[(200, &ended_turn("msg_1"))]);
    let call = |id: &str| json!({"role": "assistant", "content": [{"type": "tool_use", "id": id, "name": "Read", "input": {}}]});
    let output = "output\n".repeat(100);
    let result = |id: &str| json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": id, "content": output}]});
    let send = |history: &[Value], keep: u64| {
        let mut request = turn(history);
        request["context_management"] = json!({"edits": [{"keep": {"type": "tool_uses", "value": keep}, "exclude_tools": []}]});
        client.send_in_thread(&request, &mut MessageThread::default(), &AtomicBool::new(false), false, &mut |_| {}).unwrap();
        requests.recv().unwrap()
    };

    let mut history = vec![user("go"), call("a"), result("a"), call("b"), result("b"), json!({"role": "assistant", "content": [{"type": "text", "text": "done"}]}), user("next")];
    let first = send(&history, 1);
    history.extend([call("c"), result("c")]);
    let second = send(&history, 2);
    std::fs::remove_dir_all(&home).ok();

    for sent in [&first, &second] {
        assert!(sent.get("context_management").is_none() && sent.get("thread").is_none(), "{sent}");
        assert_eq!(sent["anthropic-beta"], THINKING_BETA);
        assert!(sent["messages"][2]["content"][0]["content"].as_str().unwrap().starts_with("[Old tool result cleared"), "{sent}");
        assert_eq!(sent["messages"][4]["content"][0]["content"], output);
    }
    // Anthropic's own edit cleared a set that moved between calls of one turn, and each move rewrote the cache (2026-11-30).
    assert_eq!(second["messages"].as_array().unwrap()[..6], first["messages"].as_array().unwrap()[..6]);
}

#[test]
fn picking_an_account_reports_it_before_the_next_request() {
    let home = std::env::temp_dir().join(format!("agent-pick-{}", std::process::id()));
    let client = Client::new(&home).unwrap();
    let account = |name: &str| Account { provider: "anthropic".into(), name: name.into(), secret: Secret::ApiKey("sk".into()) };
    client.reload(vec![account("home"), account("work")]);
    client.state.lock().unwrap().current.insert("anthropic".into(), "home".into());

    let mut settings = crate::settings::load(&home).unwrap();
    settings.default_accounts.insert("anthropic".into(), "work".into());
    client.configure(&settings);

    assert_eq!(client.account("anthropic"), Some(("work".into(), None)));
    std::fs::remove_dir_all(&home).ok();
}

#[test]
fn a_default_account_no_longer_saved_reports_the_first_one() {
    let home = std::env::temp_dir().join(format!("agent-stale-default-{}", std::process::id()));
    let client = Client::new(&home).unwrap();
    let account = |name: &str| Account { provider: "anthropic".into(), name: name.into(), secret: Secret::ApiKey("sk".into()) };
    client.reload(vec![account("home"), account("work")]);
    let mut settings = crate::settings::load(&home).unwrap();
    settings.default_accounts.insert("anthropic".into(), "deleted".into());
    client.configure(&settings);
    std::fs::remove_dir_all(&home).ok();

    assert_eq!(client.account("anthropic"), Some(("home".into(), None)));
}

#[test]
fn a_remote_headroom_gets_the_requests_with_the_proxy_token() {
    let home = std::env::temp_dir().join(format!("agent-remote-headroom-{}", std::process::id()));
    let mut client = Client::new(&home).unwrap();
    client.anthropic_base = "http://127.0.0.1:9".into();
    let (headroom, requests) = mock_provider(&[(200, PONG)]);
    client.reload(vec![Account { provider: "anthropic".into(), name: "work".into(), secret: Secret::ApiKey("sk".into()) }]);
    *client.catalog.write().unwrap() = vec![Model { provider: "anthropic".into(), id: "claude".into(), ..Model::default() }].into();
    let mut settings = crate::settings::load(&home).unwrap();
    (settings.headroom, settings.headroom_url, settings.headroom_token) = (true, headroom, "t0ken".into());
    client.configure(&settings);

    let sent = client.send(&json!({"model": "claude", "max_tokens": 10}), &AtomicBool::new(false), &mut |_| {});
    std::fs::remove_dir_all(&home).ok();

    assert!(sent.is_ok(), "{:?}", sent.err());
    assert_eq!(requests.recv().unwrap()["x-headroom-proxy-token"], "t0ken");
}

#[test]
fn a_failed_token_refresh_moves_the_request_to_the_next_account() {
    let home = std::env::temp_dir().join(format!("agent-refresh-{}", std::process::id()));
    let client = Client::new(&home).unwrap();
    let expired = oauth::Tokens { access: "a".into(), refresh: "r".into(), expires: 0, account_id: None, enterprise: None };
    let account = |name: &str| Account { provider: "anthropic".into(), name: name.into(), secret: Secret::OAuth(expired.clone()) };
    client.reload(vec![account("home"), account("work")]);
    *client.catalog.write().unwrap() = vec![Model { provider: "anthropic".into(), id: "claude".into(), ..Model::default() }].into();

    let mut notices = Vec::new();
    let error = client.send(&json!({"model": "claude"}), &AtomicBool::new(false), &mut |delta| {
        if let Delta::Notice(text) = delta {
            notices.push(text.to_string());
        }
    });
    std::fs::remove_dir_all(&home).ok();

    // Neither account is in the accounts file, so each refresh fails without a network call.
    assert!(error.is_err());
    assert!(notices.iter().any(|n| n.starts_with("home ")) && notices.iter().any(|n| n.starts_with("work ")), "{notices:?}");
}

#[test]
fn account_names_maps_saved_account_ids_to_names() {
    let home = std::env::temp_dir().join(format!("agent-names-{}", std::process::id()));
    let client = Client::new(&home).unwrap();
    let saved = |name: &str, id: &str| Account {
        provider: "anthropic".into(),
        name: name.into(),
        secret: Secret::OAuth(oauth::Tokens { access: "a".into(), refresh: "r".into(), expires: 5, account_id: Some(id.into()), enterprise: None }),
    };
    client.reload(vec![saved("home", "uuid-home"), saved("work", "uuid-work")]);

    let ids = |id: &str| HashMap::from([("anthropic".to_string(), id.to_string())]);
    assert_eq!(client.account_names(&ids("uuid-work")), HashMap::from([("anthropic".to_string(), "work".to_string())]));
    assert_eq!(client.account_names(&ids("uuid-gone")), HashMap::new());
    std::fs::remove_dir_all(&home).ok();
}

#[test]
fn moving_an_account_reorders_only_its_provider_and_is_saved() {
    let home = std::env::temp_dir().join(format!("agent-move-account-{}", std::process::id()));
    let client = Client::new(&home).unwrap();
    for (provider, name) in [("anthropic", "zeta"), ("openrouter", "or"), ("anthropic", "alpha"), ("anthropic", "mid")] {
        client.add(Account { provider: provider.into(), name: name.into(), secret: Secret::ApiKey("k".into()) }).unwrap();
    }
    let names = || client.accounts().into_iter().filter(|a| a.provider == "anthropic").map(|a| a.name).collect::<Vec<_>>();
    assert_eq!(names(), ["zeta", "alpha", "mid"]);

    client.move_account("anthropic", "mid", true).unwrap();
    client.move_account("anthropic", "zeta", true).unwrap();
    assert_eq!(names(), ["zeta", "mid", "alpha"]);
    client.move_account("anthropic", "zeta", false).unwrap();
    let saved: Vec<_> = accounts::load(&home).unwrap().into_iter().map(|a| a.name).collect();
    std::fs::remove_dir_all(&home).ok();
    assert_eq!(saved, ["mid", "zeta", "alpha", "or"]);
}

#[test]
fn stream_builds_text_thinking_and_tool_blocks() {
    let events = [
        r#"{"type":"message_start","message":{"id":"msg_1","usage":{"input_tokens":10,"cache_read_input_tokens":5,"output_tokens":1}}}"#,
        r#"{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":""}}"#,
        r#"{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"hm"}}"#,
        r#"{"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"sig"}}"#,
        r#"{"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}"#,
        r#"{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Hi"}}"#,
        r#"{"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":"t1","name":"bash","input":{}}}"#,
        r#"{"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"{\"command\":"}}"#,
        r#"{"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"\"ls\"}"}}"#,
        r#"{"type":"content_block_stop","index":2}"#,
        r#"{"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":7}}"#,
        r#"{"type":"message_stop"}"#,
    ];
    let body: String = events.iter().map(|e| format!("event: x\ndata: {e}\n\n")).collect();
    let mut streamed = String::new();
    let on_delta = &mut |delta: Delta| match delta {
        Delta::Text(t) => streamed.push_str(t),
        Delta::Thinking(t) => streamed.push_str(&format!("[{t}]")),
        _ => {}
    };
    let reply = parse_stream(&mut body.as_bytes(), &AtomicBool::new(false), on_delta).ok().unwrap();
    assert_eq!(streamed, "[hm]Hi");
    assert_eq!(reply.stop_reason, "tool_use");
    assert_eq!(reply.first_iteration, None, "a single iteration");
    assert_eq!((reply.usage.input, reply.usage.output, reply.usage.cache_read), (10, 7, 5));
    assert_eq!(reply.id, "msg_1");
    let content = &reply.message["content"];
    assert_eq!(content[0], json!({"type": "thinking", "thinking": "hm", "signature": "sig"}));
    assert_eq!(content[2]["input"], json!({"command": "ls"}));
}

#[test]
fn server_tool_iterations_bill_their_sum_but_the_context_is_one_request() {
    let events = [
        r#"{"type":"message_start","message":{"id":"msg_1","usage":{"input_tokens":4,"cache_creation_input_tokens":2769,"cache_read_input_tokens":0,"output_tokens":2}}}"#,
        r#"{"type":"content_block_start","index":0,"content_block":{"type":"server_tool_use","id":"srvtoolu_1","name":"tool_search_tool_regex","input":{}}}"#,
        r#"{"type":"content_block_stop","index":0}"#,
        r#"{"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"input_tokens":641,"cache_creation_input_tokens":2769,"cache_read_input_tokens":2769,"output_tokens":211}}"#,
        r#"{"type":"message_stop"}"#,
    ];
    let body: String = events.iter().map(|e| format!("event: x\ndata: {e}\n\n")).collect();
    let reply = parse_stream(&mut body.as_bytes(), &AtomicBool::new(false), &mut |_| {}).ok().unwrap();
    assert_eq!((reply.usage.input, reply.usage.cache_read, reply.usage.cache_write), (641, 2769, 2769));
    assert_eq!(reply.context_tokens, 4 + 2769 + 211);
    assert_eq!(reply.first_iteration, Some(Usage { input: 4, output: 2, cache_read: 0, cache_write: 2769 }));
}

#[test]
fn the_1h_cache_write_split_survives_to_the_reply() {
    let start = |usage: &str| format!(r#"{{"type":"message_start","message":{{"id":"msg_1","usage":{usage}}}}}"#);
    let parse = |usage: &str| {
        let body = format!("data: {}\n\ndata: {{\"type\":\"message_stop\"}}\n\n", start(usage));
        parse_stream(&mut body.as_bytes(), &AtomicBool::new(false), &mut |_| {}).ok().unwrap().cache_write_1h
    };
    let split = r#"{"input_tokens":4,"cache_creation_input_tokens":300,"cache_creation":{"ephemeral_5m_input_tokens":0,"ephemeral_1h_input_tokens":300}}"#;
    assert_eq!(parse(split), Some(300));
    assert_eq!(parse(r#"{"input_tokens":4,"cache_creation_input_tokens":300}"#), None);
}

#[test]
fn tool_input_keeps_a_raw_tab_inside_a_string() {
    let events = [
        r#"{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"t1","name":"write","input":{}}}"#,
        r#"{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"text\": \"\\\"\tx\\n\"}"}}"#,
        r#"{"type":"content_block_stop","index":0}"#,
        r#"{"type":"message_stop"}"#,
    ];
    let body: String = events.iter().map(|e| format!("event: x\ndata: {e}\n\n")).collect();
    let reply = parse_stream(&mut body.as_bytes(), &AtomicBool::new(false), &mut |_| {}).ok().unwrap();
    assert_eq!(reply.message["content"][0]["input"], json!({"text": "\"\tx\n"}));
}

#[test]
fn invalid_tool_input_is_reported_not_fatal() {
    let events = [
        r#"{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"t1","name":"write","input":{}}}"#,
        r#"{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"text\": \"a\"b\"}"}}"#,
        r#"{"type":"content_block_stop","index":0}"#,
        r#"{"type":"message_stop"}"#,
    ];
    let body: String = events.iter().map(|e| format!("event: x\ndata: {e}\n\n")).collect();
    let reply = parse_stream(&mut body.as_bytes(), &AtomicBool::new(false), &mut |_| {}).ok().unwrap();
    assert_eq!(reply.message["content"][0]["input"], json!({}));
    let [bad] = reply.bad_tool_inputs.as_slice() else { panic!("expected one bad input") };
    assert_eq!((bad.id.as_str(), bad.raw.as_str()), ("t1", r#"{"text": "a"b"}"#));
    assert!(bad.error.starts_with("Bad tool input JSON: expected `,` or `}`"), "{}", bad.error);
}

#[test]
fn rare_tools_load_through_tool_search_and_the_breakpoint_moves_to_a_loaded_tool() {
    let tools = json!([{"name": "Read"}, {"name": "Edit"}, {"name": "Code"}, {"name": "Agent"}, {"name": "WebSearch"}]);
    let mut body = request("m", 1000, "high", "5m", "sys", "", &tools, &[]);
    defer_rare_tools(&mut body);
    let names: Vec<&str> = body["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["tool_search_tool_bm25", "Read", "Edit", "Code", "Agent", "WebSearch"]);
    assert_eq!(body["tools"][3]["cache_control"]["type"], "ephemeral", "Code stays loaded: it is offered only with Code mode on");
    for deferred in &body["tools"].as_array().unwrap()[4..] {
        assert_eq!((deferred["defer_loading"].as_bool(), deferred.get("cache_control")), (Some(true), None));
    }
    let names_deferred = body["system"].as_array().unwrap().last().unwrap()["text"].as_str().unwrap();
    assert!(names_deferred.ends_with(": Agent, WebSearch."), "{names_deferred}");
    let core_only = json!([{"name": "Read"}, {"name": "Grep"}]);
    let mut body = request("m", 1000, "high", "5m", "sys", "", &core_only, &[]);
    let before = body.clone();
    defer_rare_tools(&mut body);
    assert_eq!(body, before);
    let mut summary = plain_request("m", "sys", "prompt", 100);
    defer_rare_tools(&mut summary);
    assert!(summary.get("tools").is_none());
}

#[test]
fn anthropic_native_web_search_replaces_server_tool_and_web_fetch_stays_local() {
    let tools = json!([{"name": "Read"}, {"name": "Agent"}, {"name":"WebSearch"}, {"name": "web_search","type":"web_search_20250305"}, {"name": "WebFetch"}]);
    let mut latest = request("m", 1000, "high", "5m", "sys", "", &tools, &[]);
    request::use_anthropic_web_tools(&mut latest, request::AnthropicWebTools::Latest, None);
    defer_rare_tools(&mut latest);
    let search = latest["tools"].as_array().unwrap().iter().find(|t| t["name"] == "web_search").expect("native web_search");
    let fetch = latest["tools"].as_array().unwrap().iter().find(|t| t["name"] == "WebFetch").expect("local WebFetch");
    assert_eq!(search["max_uses"], 8);
    assert_eq!(search["type"], "web_search_20260209");
    assert!(fetch.get("type").is_none(), "server web_fetch only takes URLs already in the context");
    assert!(search.get("defer_loading").is_none() && fetch.get("defer_loading").is_none());
    assert_eq!(fetch["cache_control"]["type"], "ephemeral");

    let mut basic = request("m", 1000, "high", "5m", "sys", "", &tools, &[]);
    request::use_anthropic_web_tools(&mut basic, request::AnthropicWebTools::Basic, Some(5));
    let search = basic["tools"].as_array().unwrap().iter().find(|t| t["name"] == "web_search").expect("basic web_search");
    assert_eq!(search["max_uses"], 5);
    assert_eq!(search["type"], "web_search_20250305");
    assert!(!basic["tools"].as_array().unwrap().iter().any(|t| t["name"] == "web_fetch"));
}

#[test]
fn stream_parses_anthropic_web_search_blocks_and_citations() {
    let events = [
        r#"{"type":"message_start","message":{"id":"msg_ws","usage":{"input_tokens":10,"output_tokens":0}}}"#,
        r#"{"type":"content_block_start","index":0,"content_block":{"type":"server_tool_use","id":"srvtoolu_1","name":"web_search","input":{}}}"#,
        r#"{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"query\":\"rust 1.90\"}"}}"#,
        r#"{"type":"content_block_stop","index":0}"#,
        r#"{"type":"content_block_start","index":1,"content_block":{"type":"web_search_tool_result","tool_use_id":"srvtoolu_1","content":[]}}"#,
        r#"{"type":"content_block_stop","index":1}"#,
        r#"{"type":"content_block_start","index":2,"content_block":{"type":"text","text":""}}"#,
        r#"{"type":"content_block_delta","index":2,"delta":{"type":"text_delta","text":"Released."}}"#,
        r#"{"type":"content_block_delta","index":2,"delta":{"type":"citations_delta","citation":{"type":"web_search_result_location","url":"https://rust-lang.org"}}}"#,
        r#"{"type":"content_block_stop","index":2}"#,
        r#"{"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":5}}"#,
        r#"{"type":"message_stop"}"#,
    ];
    let body: String = events.iter().map(|e| format!("data: {e}\n\n")).collect();
    let mut notices = Vec::new();
    let reply = parse_stream(&mut body.as_bytes(), &AtomicBool::new(false), &mut |delta| {
        if let Delta::Notice(text) = delta {
            notices.push(text.to_string());
        }
    })
    .ok()
    .unwrap();
    assert_eq!(notices, ["web_search: rust 1.90"]);
    assert_eq!(reply.message["content"][0]["input"], json!({"query": "rust 1.90"}));
    assert_eq!(reply.message["content"][1]["type"], "web_search_tool_result");
    assert_eq!(reply.message["content"][2]["citations"][0]["url"], "https://rust-lang.org");
}

#[test]
fn request_marks_cache_breakpoints() {
    let tools = json!([{"name": "a"}, {"name": "b"}]);
    let messages = [json!({"role": "user", "content": [{"type": "text", "text": "1"}, {"type": "text", "text": "2"}]})];
    let body = request("m", 1000, "high", "5m", "sys", "<cwd>/a</cwd>", &tools, &messages);
    assert!(body["tools"][0].get("cache_control").is_none());
    assert_eq!(body["tools"][1]["cache_control"]["type"], "ephemeral");
    assert!(body["messages"][0]["content"][0].get("cache_control").is_none());
    assert_eq!(body["messages"][0]["content"][1]["cache_control"]["type"], "ephemeral");
    assert_eq!(body["system"][0]["cache_control"]["type"], "ephemeral");
    assert_eq!(body["system"][1], json!({"type": "text", "text": "<cwd>/a</cwd>"}));
    assert_eq!(request("m", 1000, "high", "5m", "sys", "", &tools, &messages)["system"].as_array().unwrap().len(), 1);
    let hour = request("m", 1000, "high", "1h", "sys", "", &tools, &messages);
    for breakpoint in [&hour["tools"][1], &hour["messages"][0]["content"][1], &hour["system"][0]] {
        assert_eq!(breakpoint["cache_control"], json!({"type": "ephemeral", "ttl": "1h"}));
    }
}

#[test]
#[cfg(unix)]
fn a_stalled_stream_times_out_and_esc_ends_it_as_aborted() {
    use std::io::Write;
    use std::os::unix::net::UnixStream;
    let (mut server, client) = UnixStream::pair().unwrap();
    server.write_all(b"data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"usage\":{}}}\n").unwrap();
    let not_aborted = AtomicBool::new(false);
    let error = parse_stream(&mut watched_body(client.try_clone().unwrap(), &not_aborted, Duration::from_millis(200)), &not_aborted, &mut |_| {}).err().unwrap();
    assert!(error.retryable && error.message.contains("no data"), "{}", error.message);

    let abort = Arc::new(AtomicBool::new(false));
    let setter = Arc::clone(&abort);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        setter.store(true, Ordering::Relaxed);
    });
    let started = Instant::now();
    let reply = parse_stream(&mut watched_body(client, &abort, Duration::from_secs(60)), &abort, &mut |_| {}).ok().unwrap();
    assert_eq!(reply.stop_reason, "aborted");
    assert!(started.elapsed() < Duration::from_secs(5));
    drop(server);
}

/// Serves a models list that both Anthropic and OpenRouter parse; messages get `replies` in order, the last one from then on,
/// and their request bodies go to the returned receiver with the proxy token and beta headers in them.
fn mock_provider(replies: &[(u16, &str)]) -> (String, std::sync::mpsc::Receiver<Value>) {
    use std::io::{BufRead, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (sent, received) = std::sync::mpsc::channel();
    let mut replies: Vec<(u16, String)> = replies.iter().map(|(status, body)| (*status, body.to_string())).collect();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut request_line = String::new();
            reader.read_line(&mut request_line).unwrap();
            // Read the whole request, so closing the socket does not reset it under the client.
            let mut length = 0;
            let mut proxy_token = None;
            let mut beta = None;
            let mut header = String::new();
            while reader.read_line(&mut header).unwrap() > 2 {
                if let Some(value) = header.to_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
                if let Some(value) = header.to_lowercase().strip_prefix("x-headroom-proxy-token:") {
                    proxy_token = Some(value.trim().to_string());
                }
                if let Some(value) = header.to_lowercase().strip_prefix("anthropic-beta:") {
                    beta = Some(value.trim().to_string());
                }
                header.clear();
            }
            let mut request = vec![0; length];
            std::io::Read::read_exact(&mut reader, &mut request).unwrap();
            let (status, body) = if request_line.contains("/codex/models?") {
                let models = if request_line.starts_with("GET /codex/models?client_version=0.177.4 ") {
                    json!([
                        {"slug": "gpt-6.3-astra", "context_window": 272000, "visibility": "list", "supported_reasoning_levels": [{"effort": "low"}, {"effort": "max"}, {"effort": "ultra"}, {"effort": "persistent"}]},
                        {"slug": "gpt-6.2-sol", "context_window": 500000, "visibility": "list", "supported_reasoning_levels": [{"effort": "low"}, {"effort": "max"}]},
                        {"slug": "gpt-6.2-astra", "context_window": 272000, "visibility": "list", "supported_reasoning_levels": [{"effort": "low"}, {"effort": "max"}]},
                        {"slug": "codex-auto-review", "context_window": 272000, "visibility": "hide"}
                    ])
                } else {
                    json!([])
                };
                (200, json!({"models": models}).to_string())
            } else if request_line.contains("/v1/models") {
                (
                        200,
                        r#"{"data":[{"id":"claude-haiku-9","max_input_tokens":200000,"max_tokens":8192},{"id":"a/one:free","context_length":1000,"supported_parameters":["tools"]},{"id":"b/two:free","context_length":1000,"supported_parameters":["tools"]},{"id":"openai/gpt-7","context_length":400000,"supported_parameters":["tools"]}]}"#.to_string(),
                    )
            } else if request_line.starts_with("GET /oai/models ") {
                (200, r#"{"data":[{"id":"gpt-7"},{"id":"text-embedding-9"},{"id":"gpt-6.2-sol"}]}"#.to_string())
            } else if request_line.starts_with("GET") {
                // Codex and Claude usage windows; unknown usage does not block a request.
                (404, "{}".to_string())
            } else {
                let mut request: Value = serde_json::from_slice(&request).unwrap();
                if let Some(token) = proxy_token {
                    request["x-headroom-proxy-token"] = json!(token);
                }
                if let Some(beta) = beta {
                    request["anthropic-beta"] = json!(beta);
                }
                // A test that only reads the doctor lines has dropped the receiver.
                let _ = sent.send(request);
                if replies.len() > 1 { replies.remove(0) } else { replies[0].clone() }
            };
            write!(stream, "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
    });
    (base, received)
}

#[test]
fn a_claude_subscription_takes_its_usage_from_the_reply_headers_without_polling() {
    use std::io::{BufRead, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (seen, request_lines) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let (mut request_line, mut header, mut length) = (String::new(), String::new(), 0);
            reader.read_line(&mut request_line).unwrap();
            while reader.read_line(&mut header).unwrap() > 2 {
                if let Some(value) = header.to_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
                header.clear();
            }
            std::io::Read::read_exact(&mut reader, &mut vec![0; length]).unwrap();
            let _ = seen.send(request_line);
            let headers = "anthropic-ratelimit-unified-5h-utilization: 0.26\r\nanthropic-ratelimit-unified-7d-utilization: 0.91\r\n";
            write!(stream, "HTTP/1.1 200 X\r\n{headers}content-length: {}\r\nconnection: close\r\n\r\n{PONG}", PONG.len()).unwrap();
        }
    });
    let home = std::env::temp_dir().join(format!("agent-usage-headers-{}", std::process::id()));
    let mut client = Client::new(&home).unwrap();
    client.anthropic_base = base;
    let tokens = oauth::Tokens { access: "a".into(), refresh: "r".into(), expires: u64::MAX, account_id: None, enterprise: None };
    client.reload(vec![Account { provider: "anthropic".into(), name: "max".into(), secret: Secret::OAuth(tokens) }]);
    *client.catalog.write().unwrap() = vec![Model { provider: "anthropic".into(), id: "claude".into(), ..Model::default() }].into();

    client.send(&plain_request("claude", "Be brief.", "ping", 10), &AtomicBool::new(false), &mut |_| {}).unwrap();
    std::fs::remove_dir_all(&home).ok();

    let usage = client.account_usage("anthropic", "max").unwrap();
    assert_eq!((usage.five_hour, usage.seven_day), (Some(26.0), 91.0));
    std::thread::sleep(std::time::Duration::from_millis(200));
    let lines: Vec<String> = request_lines.try_iter().collect();
    assert!(lines.iter().all(|line| line.starts_with("POST /v1/messages")), "{lines:?}");
}

#[test]
fn an_open_window_asks_once_for_the_week_of_one_model() {
    let reply = r#"{"five_hour": null, "seven_day": {"utilization": 3.0, "resets_at": null}, "limits": [{"kind": "weekly_scoped", "percent": 0, "resets_at": null, "scope": {"model": {"display_name": "Fable"}}}]}"#;
    let home = std::env::temp_dir().join(format!("agent-usage-scoped-{}", std::process::id()));
    let mut client = Client::new(&home).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    client.anthropic_base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        use std::io::{BufRead, Write};
        let mut stream = listener.accept().unwrap().0;
        let lines = BufReader::new(stream.try_clone().unwrap()).lines().map(Result::unwrap).take_while(|line| !line.is_empty()).collect::<Vec<_>>();
        assert!(lines[0].starts_with("GET /api/oauth/usage "), "{lines:?}");
        write!(stream, "HTTP/1.1 200 X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}", reply.len()).unwrap();
    });
    let tokens = oauth::Tokens { access: "a".into(), refresh: "r".into(), expires: u64::MAX, account_id: None, enterprise: None };
    client.reload(vec![Account { provider: "anthropic".into(), name: "max".into(), secret: Secret::OAuth(tokens) }]);
    let model = |provider: &str, id: &str| Model { provider: provider.into(), id: id.into(), ..Model::default() };
    *client.catalog.write().unwrap() = vec![model("anthropic", "claude"), model("xai", "grok")].into();
    let ask = |id: &str| {
        let (done, fetched) = std::sync::mpsc::channel();
        client.refresh_scoped_usage(id, move || done.send(()).unwrap());
        // Without a fetch the callback is dropped, so this ends at once.
        fetched.recv_timeout(Duration::from_secs(10)).is_ok()
    };
    let asked = [ask("grok"), ask("claude"), ask("claude")];
    std::fs::remove_dir_all(&home).ok();

    assert_eq!(asked, [false, true, false]);
    let windows: Vec<_> = client.model_usage("claude").unwrap().windows.into_iter().map(|w| (w.title.into_owned(), w.used)).collect();
    assert_eq!(windows, [("Current week (all models)".to_string(), 3.0), ("Current week (Fable)".to_string(), 0.0)]);
}

const PONG: &str = concat!("data: {\"type\":\"message_start\",\"message\":{\"id\":\"m\",\"usage\":{}}}\n\n", "data: {\"type\":\"message_stop\"}\n\n");

#[test]
fn doctor_reports_ok_for_a_working_account_and_the_provider_error_for_a_rejected_one() {
    let home = std::env::temp_dir().join(format!("agent-doctor-{}", std::process::id()));
    let check = |messages_status, messages_body| {
        let mut client = Client::new(&home).unwrap();
        client.anthropic_base = mock_provider(&[(messages_status, messages_body)]).0;
        client.reload(vec![Account { provider: "anthropic".into(), name: "work".into(), secret: Secret::ApiKey("sk".into()) }]);
        client.doctor(Some("anthropic"))
    };

    let ok = check(200, PONG);
    let rejected = check(401, r#"{"error":{"message":"invalid x-api-key"}}"#);
    std::fs::remove_dir_all(&home).ok();

    assert!(matches!(&ok[..], [Ok(line)] if line.contains("anthropic/work")), "{ok:?}");
    assert!(matches!(&rejected[..], [Err(line)] if line.contains("anthropic/work") && line.contains("401") && line.contains("invalid x-api-key")), "{rejected:?}");
}

#[test]
fn account_status_puts_a_running_check_over_a_rate_limit_over_the_last_result() {
    let account = Account { provider: "anthropic".into(), name: "work".into(), secret: Secret::ApiKey("sk".into()) };
    let now = Instant::now();
    let mut state = State::default();
    assert_eq!(status(&state, &account, now), AccountStatus::Unchecked);
    state.usage_errors.insert(key(&account), "Usage request failed (401).".into());
    assert_eq!(status(&state, &account, now), AccountStatus::Failed("Usage request failed (401).".into()));
    state.checks.insert(key(&account), AccountStatus::Working);
    assert_eq!(status(&state, &account, now), AccountStatus::Working);
    state.limited.insert(key(&account), now + LIMITED_FOR);
    assert_eq!(status(&state, &account, now), AccountStatus::Limited);
    state.checks.insert(key(&account), AccountStatus::Checking);
    assert_eq!(status(&state, &account, now), AccountStatus::Checking);
}

#[test]
fn doctor_pings_openrouter_on_free_models_without_a_thinking_field() {
    let home = std::env::temp_dir().join(format!("agent-doctor-or-{}", std::process::id()));
    let mut client = Client::new(&home).unwrap();
    let (base, requests) = mock_provider(&[(200, PONG)]);
    client.openrouter_base = base;
    client.reload(vec![Account { provider: "openrouter".into(), name: "key".into(), secret: Secret::ApiKey("sk".into()) }]);

    let lines = client.doctor(Some("openrouter"));
    std::fs::remove_dir_all(&home).ok();

    assert!(matches!(&lines[..], [Ok(_)]), "{lines:?}");
    let ping = requests.recv().unwrap();
    assert!(ping.get("thinking").is_none(), "{ping}");
    assert_eq!(ping["model"], "a/one:free");
    // A free model hits its rate limit often, so OpenRouter moves the ping to the next one.
    assert_eq!(ping["fallbacks"], json!([{"model": "b/two:free"}]));
}

#[test]
fn each_provider_gets_its_endpoint_and_parser() {
    // main() installs it; run alone (nextest, a filtered cargo test) the test panics in ureq without it.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let home = std::env::temp_dir().join(format!("agent-outgoing-{}", std::process::id()));
    let mut client = Client::new(&home).unwrap();
    client.anthropic_base = ANTHROPIC_API.into();
    let custom = |name: &str, api| CustomProvider { name: name.into(), base_url: "http://x".into(), api_key_env: String::new(), api, models: Vec::new() };
    client.state.lock().unwrap().custom_providers = vec![custom("own-anthropic", CustomApi::Anthropic), custom("own-openai", CustomApi::OpenAi)];
    let request = json!({"model": "m", "max_tokens": 10, "messages": [{"role": "user", "content": "hi"}]});
    for speed in ["fast", "ultrafast"] {
        let mut fast = request.clone();
        fast["speed"] = json!(speed);
        let account = Account { provider: "anthropic".into(), name: "work".into(), secret: Secret::ApiKey("test".into()) };
        assert_eq!(client.outgoing(&account, &fast).map_err(|e| e.message).unwrap().body["speed"], "fast");
    }
    let tokens = oauth::Tokens { access: "a".into(), refresh: "r".into(), expires: u64::MAX, account_id: Some("p".into()), enterprise: None };
    let rows = [
        ("own-anthropic", Secret::ApiKey("k".into()), Parser::Messages, "max_tokens"),
        ("own-openai", Secret::ApiKey("k".into()), Parser::OpenAiChat, "stream_options"),
        ("anthropic", Secret::OAuth(tokens.clone()), Parser::Messages, "system"),
        ("openrouter", Secret::ApiKey("k".into()), Parser::Messages, "max_tokens"),
        (copilot::PROVIDER, Secret::OAuth(tokens.clone()), Parser::OpenAiChat, "stream_options"),
        (xai::PROVIDER, Secret::OAuth(tokens.clone()), Parser::Codex, "input"),
        ("openai-codex", Secret::OAuth(tokens), Parser::Codex, "input"),
    ];
    for (provider, secret, parser, marker) in rows {
        let outgoing = client.outgoing(&Account { provider: provider.into(), name: "n".into(), secret }, &request).map_err(|e| e.message).unwrap();
        assert_eq!((provider, &outgoing.parser, outgoing.body.get(marker).is_some()), (provider, &parser, true), "{}", outgoing.body);
        assert_eq!((provider, outgoing.gzip), (provider, provider == "anthropic"));
    }
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn openrouter_drops_strict_from_the_tools_of_a_non_anthropic_model() {
    // main() installs it; run alone (nextest, a filtered cargo test) the test panics in ureq without it.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let home = std::env::temp_dir().join(format!("agent-openrouter-strict-{}", std::process::id()));
    let client = Client::new(&home).unwrap();
    let account = Account { provider: "openrouter".into(), name: "n".into(), secret: Secret::ApiKey("k".into()) };
    let tools_sent = |model: &str| {
        let request = json!({"model": model, "max_tokens": 10, "messages": [], "tools": [{"name": "Write", "strict": true, "input_schema": {"type": "object"}}]});
        client.outgoing(&account, &request).map_err(|e| e.message).unwrap().body["tools"].clone()
    };

    assert_eq!(tools_sent("deepseek/deepseek-v4.1-flash-1214"), json!([{"name": "Write", "input_schema": {"type": "object"}}]));
    assert_eq!(tools_sent("anthropic/claude-haiku-5-5")[0]["strict"], true);
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_usagefleet_pool_gets_plain_messages_at_its_own_server_and_reports_stacked_windows() {
    use std::io::{BufRead, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (seen, requests) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let (mut head, mut header, mut length) = (String::new(), String::new(), 0);
            while reader.read_line(&mut header).unwrap() > 2 {
                if let Some(value) = header.to_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
                head.push_str(&header.to_lowercase());
                header.clear();
            }
            let started = Instant::now();
            let mut body = vec![0; length];
            std::io::Read::read_exact(&mut reader, &mut body).unwrap();
            let _ = seen.send((head, String::from_utf8(body).unwrap(), started.elapsed()));
            let headers = "anthropic-ratelimit-unified-7d-utilization: 0.4\r\nx-usagefleet-pool-accounts: 2\r\n";
            write!(stream, "HTTP/1.1 200 X\r\n{headers}content-length: {}\r\nconnection: close\r\n\r\n{PONG}", PONG.len()).unwrap();
        }
    });
    let home = std::env::temp_dir().join(format!("agent-pool-{}", std::process::id()));
    let mut client = Client::new(&home).unwrap();
    // Anthropic's own endpoint takes gzip and threads; a pool whose server does not name them must not get them.
    client.anthropic_base = ANTHROPIC_API.into();
    client.state.lock().unwrap().message_threads = true;
    client.state.lock().unwrap().pool_threads = true;
    client.reload(vec![Account { provider: accounts::POOL.into(), name: "fleet".into(), secret: Secret::Pool { url, token: "uf_1".into() } }]);
    *client.catalog.write().unwrap() = vec![Model { provider: accounts::POOL.into(), id: "usagefleet/claude/claude".into(), ..Model::default() }].into();

    let history = "x".repeat(4 << 20);
    let mut request = turn(&[user(&history)]);
    request["model"] = json!("usagefleet/claude/claude");
    client.send_in_thread(&request, &mut MessageThread::default(), &AtomicBool::new(false), true, &mut |_| {}).unwrap();
    std::fs::remove_dir_all(&home).ok();

    let (head, body, elapsed) = requests.recv().unwrap();
    assert!(body.contains(&history));
    // Held to 2 Mbit/s, as uploads once were, this body took 16 s on every request.
    assert!(elapsed < Duration::from_secs(8), "large upload arrived in {elapsed:?}");
    assert!(head.starts_with("post /api/v1/pool/v1/messages "), "{head}");
    assert!(head.contains("x-api-key: uf_1\r\n") && head.contains(&format!("x-session-id: {}\r\n", client.cache_key)) && !head.contains("content-encoding"), "{head}");
    let body: Value = serde_json::from_str(&body).unwrap();
    assert!(body["model"] == "claude" && body.get("thread").is_none(), "{body}");
    let usage = client.account_usage(accounts::POOL, "fleet").unwrap();
    assert_eq!((usage.seven_day, usage.percent(usage.seven_day)), (40.0, "80% of 200%".into()));
    assert!(client.accounts()[0].oauth);
}

/// A usagefleet server whose OpenAI model list is `openai_list`; it sends each request's head and body to the receiver.
fn mock_pool(openai_list: &'static str) -> (String, std::sync::mpsc::Receiver<(String, String)>) {
    use std::io::{BufRead, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (seen, requests) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let (mut head, mut header, mut length) = (String::new(), String::new(), 0);
            while reader.read_line(&mut header).unwrap() > 2 {
                if let Some(value) = header.to_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
                head.push_str(&header.to_lowercase());
                header.clear();
            }
            let mut body = vec![0; length];
            std::io::Read::read_exact(&mut reader, &mut body).unwrap();
            let reply = if head.contains("/models") && head.contains("anthropic-version") {
                r#"{"data":[{"id":"claude-x","max_input_tokens":200000,"max_tokens":8192}]}"#.to_string()
            } else if head.contains("/models") {
                openai_list.to_string()
            } else {
                "data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"usage\":{\"input_tokens\":1,\"output_tokens\":1}}}\n\n".to_string()
            };
            let _ = seen.send((head, String::from_utf8(body).unwrap()));
            write!(stream, "HTTP/1.1 200 X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}", reply.len()).unwrap();
        }
    });
    (url, requests)
}

#[test]
fn a_usagefleet_pool_lists_only_the_models_of_providers_it_has_accounts_for() {
    let home = std::env::temp_dir().join(format!("agent-pool-models-{}", std::process::id()));
    let client = Client::new(&home).unwrap();
    let ids = |openai_list: &'static str| {
        let (url, _) = mock_pool(openai_list);
        let models = client.list_models(&Account { provider: accounts::POOL.into(), name: "fleet".into(), secret: Secret::Pool { url, token: "uf_1".into() } }).unwrap();
        models.into_iter().map(|m| (m.id, m.context_window)).collect::<Vec<_>>()
    };

    let claude_only = ids(r#"{"data":[{"id":"claude-x","owned_by":"claude"}]}"#);
    let all = ids(
        r#"{"data":[{"id":"claude-x","owned_by":"claude"},{"id":"gpt-9","owned_by":"codex","context_window":272000},{"id":"grok-9","owned_by":"grok"},{"id":"grok-imagine-1","owned_by":"grok"}]}"#,
    );
    let gpt_only = ids(r#"{"data":[{"id":"gpt-9","owned_by":"codex","context_window":272000}]}"#);
    std::fs::remove_dir_all(&home).ok();

    assert_eq!(claude_only, [("usagefleet/claude/claude-x".into(), 200_000)]);
    assert_eq!(all, [("usagefleet/claude/claude-x".into(), 200_000), ("usagefleet/codex/gpt-9".into(), 272_000), ("usagefleet/grok/grok-9".into(), xai::CONTEXT_WINDOW)]);
    assert_eq!(gpt_only, [("usagefleet/codex/gpt-9".into(), 272_000)]);
}

#[test]
fn a_usagefleet_pool_sends_gpt_and_grok_to_its_responses_route() {
    let (url, requests) = mock_pool(r#"{"data":[]}"#);
    let home = std::env::temp_dir().join(format!("agent-pool-responses-{}", std::process::id()));
    let client = Client::new(&home).unwrap();
    client.reload(vec![Account { provider: accounts::POOL.into(), name: "fleet".into(), secret: Secret::Pool { url, token: "uf_1".into() } }]);
    let pool_model = |id: &str| Model { provider: accounts::POOL.into(), id: id.into(), ..Model::default() };
    *client.catalog.write().unwrap() = vec![pool_model("usagefleet/codex/gpt-9"), pool_model("usagefleet/grok/grok-9")].into();

    for id in ["gpt-9", "grok-9"] {
        let mut request = turn(&[user("ls")]);
        request["model"] = json!(models::upgrade_pool_id(&format!("usagefleet/{id}")));
        client.send(&request, &AtomicBool::new(false), &mut |_| {}).unwrap();
        let (head, body) = requests.recv().unwrap();
        assert!(head.starts_with("post /api/v1/pool/v1/responses "), "{head}");
        assert!(head.contains("x-api-key: uf_1\r\n") && head.contains(&format!("x-session-id: {}\r\n", client.cache_key)), "{head}");
        let body: Value = serde_json::from_str(&body).unwrap();
        assert!(body["model"] == id && body.get("input").is_some(), "{body}");
    }
    std::fs::remove_dir_all(&home).ok();
}

#[test]
fn a_request_over_the_pools_size_limit_fails_without_an_upload() {
    let (url, requests) = mock_pool(r#"{"data":[]}"#);
    let home = std::env::temp_dir().join(format!("agent-pool-too-large-{}", std::process::id()));
    let client = Client::new(&home).unwrap();
    client.reload(vec![Account { provider: accounts::POOL.into(), name: "fleet".into(), secret: Secret::Pool { url: url.clone(), token: "uf_1".into() } }]);
    *client.catalog.write().unwrap() = vec![Model { provider: accounts::POOL.into(), id: "usagefleet/claude/claude".into(), ..Model::default() }].into();
    // Gzipped it would be 32 KB, but the server counts the plain body.
    client.state.lock().unwrap().pools.insert(url, PoolServer { gzip: true, ..PoolServer::default() });
    let mut request = turn(&[user(&"x".repeat(pool_upload::MAX_BODY))]);
    request["model"] = json!("usagefleet/claude/claude");

    let sent = client.send(&request, &AtomicBool::new(false), &mut |_| {});
    std::fs::remove_dir_all(&home).ok();

    assert!(sent.is_err_and(|error| error.starts_with(TOO_LARGE)));
    assert!(requests.try_recv().is_err());
}

const NEW_POOL: &str = "x-usagefleet-pool-accepts: gzip, message-threads\r\n";

/// A client on a pool whose server gives `replies` as status, headers and body; the model list, already asked for, came
/// with the first one's headers. Each request goes to the receiver decoded, after whether it was gzipped.
fn pool_client(home: &Path, replies: &[(u16, &'static str, &str)]) -> (Client, std::sync::mpsc::Receiver<(bool, Value)>) {
    use std::io::{BufRead, Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (seen, requests) = std::sync::mpsc::channel();
    let mut replies: Vec<(u16, &str, String)> = replies.iter().map(|(status, headers, body)| (*status, *headers, body.to_string())).collect();
    replies.insert(0, (200, replies[0].1, r#"{"data":[{"id":"gpt-9","owned_by":"codex"}]}"#.into()));
    std::thread::spawn(move || {
        for (status, headers, body) in replies {
            let mut stream = listener.accept().unwrap().0;
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let (mut head, mut length) = (String::new(), 0);
            while reader.read_line(&mut head).unwrap() > 2 {
                if let Some(value) = head.lines().last().unwrap().to_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
            }
            let mut request = vec![0; length];
            reader.read_exact(&mut request).unwrap();
            let gzip = head.to_lowercase().contains("content-encoding: gzip\r\n");
            if gzip {
                let mut plain = Vec::new();
                flate2::read::GzDecoder::new(&request[..]).read_to_end(&mut plain).unwrap();
                request = plain;
            }
            if head.starts_with("POST") {
                seen.send((gzip, serde_json::from_slice(&request).unwrap())).unwrap();
            }
            write!(stream, "HTTP/1.1 {status} X\r\n{headers}content-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
    });
    let client = Client::new(home).unwrap();
    let account = Account { provider: accounts::POOL.into(), name: "fleet".into(), secret: Secret::Pool { url, token: "uf_1".into() } };
    client.list_models(&account).unwrap();
    client.reload(vec![account]);
    let pool_model = |id: &str| Model { provider: accounts::POOL.into(), id: id.into(), ..Model::default() };
    *client.catalog.write().unwrap() = vec![pool_model("usagefleet/claude/claude"), pool_model("usagefleet/codex/gpt-9")].into();
    client.state.lock().unwrap().pool_threads = true;
    (client, requests)
}

/// Sends `turns` turns of one conversation, and gives per request that reached the pool: gzipped, thread, messages.
fn pool_turns(name: &str, turns: usize, replies: &[(u16, &'static str, &str)]) -> Value {
    let home = std::env::temp_dir().join(format!("agent-pool-{name}-{}", std::process::id()));
    let (client, requests) = pool_client(&home, replies);
    let mut thread = MessageThread::default();
    let mut history = vec![user("ls")];
    for _ in 0..turns {
        let mut request = turn(&history);
        request["model"] = json!("usagefleet/claude/claude");
        let reply = client.send_in_thread(&request, &mut thread, &AtomicBool::new(false), true, &mut |_| {}).unwrap();
        history.extend([reply.message, user("next")]);
    }
    std::fs::remove_dir_all(&home).ok();
    requests.try_iter().map(|(gzip, body)| json!([gzip, body["thread"]["type"], body["messages"].as_array().unwrap().len()])).collect()
}

#[test]
fn a_pool_that_takes_gzip_and_threads_gets_only_the_new_messages_from_the_second_request_on() {
    let (first, second, third) = (ended_turn("msg_1"), ended_turn("msg_2"), ended_turn("msg_3"));
    let limited = r#"{"type":"error","error":{"type":"rate_limit_error","message":"Every anthropic account of the pool is out of its limit."}}"#;
    // A gateway's 502 says nothing about the server; a 429 means no other subscription could take the conversation, so the
    // thread stays; the 404 is the pool moving the session to another subscription.
    let replies = [(200, NEW_POOL, &*first), (502, "", "Bad gateway"), (429, NEW_POOL, limited), (200, NEW_POOL, &second), (404, NEW_POOL, THREAD_NOT_FOUND), (200, NEW_POOL, &third)];
    let sent = pool_turns("threads", 3, &replies);
    let again = json!([true, "continue", 1]);
    assert_eq!(sent, json!([[true, "create", 1], again, again, again, again, [true, "create", 5]]));
}

#[test]
fn an_older_server_in_a_pools_place_gets_the_whole_conversation_plain_and_no_gzip_again() {
    let (first, second, third) = (ended_turn("msg_1"), ended_turn("msg_2"), ended_turn("msg_3"));
    // The last one still names threads, as when another request heard from a newer server behind the same URL.
    for (name, status, headers) in [("bad-json", 400, ""), ("bad-encoding", 415, ""), ("mixed", 400, "x-usagefleet-pool-accepts: message-threads\r\n")] {
        let sent = pool_turns(name, 3, &[(200, NEW_POOL, &first), (status, headers, r#"{"error":"invalid json"}"#), (200, NEW_POOL, &second), (200, NEW_POOL, &third)]);
        assert_eq!(sent, json!([[true, "create", 1], [true, "continue", 1], [false, null, 3], [false, "create", 5]]), "{name}");
    }
}

#[test]
fn an_account_check_pings_an_older_pool_server_again_without_gzip() {
    let home = std::env::temp_dir().join(format!("agent-pool-check-{}", std::process::id()));
    let list = r#"{"data":[{"id":"gpt-9","owned_by":"codex"}]}"#;
    let done = "data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"usage\":{}}}\n\n";
    let (client, requests) = pool_client(&home, &[(200, NEW_POOL, list), (400, "", r#"{"error":"invalid json"}"#), (200, "", done)]);
    let checked = client.doctor(None);
    std::fs::remove_dir_all(&home).ok();

    assert!(checked[0].is_ok(), "{checked:?}");
    assert_eq!(requests.try_iter().map(|(gzip, _)| gzip).collect::<Vec<_>>(), [true, false]);
}

#[test]
fn a_gpt_model_on_a_pool_goes_gzipped_without_a_thread_and_its_own_400_is_not_sent_again() {
    let home = std::env::temp_dir().join(format!("agent-pool-gpt-{}", std::process::id()));
    let (client, requests) = pool_client(&home, &[(400, NEW_POOL, INVALID_REQUEST)]);
    let mut request = turn(&[user("ls")]);
    request["model"] = json!("usagefleet/codex/gpt-9");
    let sent = client.send_in_thread(&request, &mut MessageThread::default(), &AtomicBool::new(false), true, &mut |_| {});
    std::fs::remove_dir_all(&home).ok();

    assert!(sent.is_err_and(|error| error.starts_with("API error 400")));
    let sent: Vec<(bool, Value)> = requests.try_iter().collect();
    assert_eq!(sent.len(), 1);
    assert!(sent[0].0 && sent[0].1.get("thread").is_none() && sent[0].1.get("input").is_some(), "{sent:?}");
}

#[test]
fn a_gzipped_body_decodes_to_the_same_json() {
    let body = json!({"messages": [{"role": "user", "content": "hi ".repeat(1000)}]}).to_string();
    let compressed = gzipped(body.as_bytes());
    let mut decoded = String::new();
    std::io::Read::read_to_string(&mut flate2::read::GzDecoder::new(&compressed[..]), &mut decoded).unwrap();
    assert!(compressed.len() < body.len() / 10, "{} of {}", compressed.len(), body.len());
    assert_eq!(decoded, body);
}

#[test]
fn a_custom_provider_model_replaces_the_openrouter_model_with_the_same_id() {
    let home = std::env::temp_dir().join(format!("agent-custom-clash-{}", std::process::id()));
    let mut client = Client::new(&home).unwrap();
    client.reload(vec![Account { provider: "openrouter".into(), name: "key".into(), secret: Secret::ApiKey("sk".into()) }]);
    let (base, _) = mock_provider(&[(200, PONG)]);
    client.openrouter_base = base;
    let model = crate::settings::CustomModel { id: "one:free".into(), context_window: 1, max_tokens: 1 };
    client.state.lock().unwrap().custom_providers = vec![CustomProvider { name: "a".into(), base_url: "http://x".into(), api_key_env: String::new(), api: CustomApi::OpenAi, models: vec![model] }];

    let errors = client.load_catalog();
    std::fs::remove_dir_all(&home).ok();

    assert!(errors.is_empty(), "{errors:?}");
    let catalog = client.catalog();
    let same_id: Vec<&str> = catalog.iter().filter(|m| m.id == "a/one:free").map(|m| m.provider.as_str()).collect();
    assert_eq!(same_id, ["a"]);
}

#[test]
fn loading_the_catalog_again_lists_the_models_of_an_account_added_since() {
    let home = std::env::temp_dir().join(format!("agent-catalog-reload-{}", std::process::id()));
    let mut client = Client::new(&home).unwrap();
    let (base, _) = mock_provider(&[(200, PONG)]);
    (client.anthropic_base, client.openrouter_base) = (base.clone(), base);
    client.reload(Vec::new());
    client.load_catalog();
    let has_claude = |client: &Client| client.catalog().iter().any(|m| m.provider == "anthropic" && m.id == "claude-haiku-9");
    assert!(!has_claude(&client));

    client.reload(vec![Account { provider: "anthropic".into(), name: "work".into(), secret: Secret::ApiKey("sk".into()) }]);
    let errors = client.load_catalog();
    std::fs::remove_dir_all(&home).ok();

    assert!(errors.is_empty(), "{errors:?}");
    assert!(has_claude(&client));
    assert!(!client.catalog().iter().any(|m| m.provider == "openrouter"));
}

/// An Anthropic account answering `status` on every attempt, with an OpenRouter account and `a/one:free` as `fallback_model`.
fn send_with_failover(status: u16, body: &'static str) -> (Result<Reply, String>, Vec<String>, std::sync::mpsc::Receiver<Value>) {
    let home = std::env::temp_dir().join(format!("agent-failover-{status}-{}", std::process::id()));
    let mut client = Client::new(&home).unwrap();
    client.anthropic_base = mock_provider(&[(status, body)]).0;
    let (openrouter_base, fallback_requests) = mock_provider(&[(200, PONG)]);
    client.openrouter_base = openrouter_base;
    client.reload(vec![
        Account { provider: "anthropic".into(), name: "work".into(), secret: Secret::ApiKey("sk".into()) },
        Account { provider: "openrouter".into(), name: "key".into(), secret: Secret::ApiKey("sk".into()) },
    ]);
    let models = vec![Model { provider: "anthropic".into(), id: "claude".into(), ..Model::default() }, Model { provider: "openrouter".into(), id: "a/one:free".into(), ..Model::default() }];
    *client.catalog.write().unwrap() = models.into();
    client.state.lock().unwrap().fallback_model = "a/one:free".into();

    let mut notices = Vec::new();
    let sent = client.send(&json!({"model": "claude", "max_tokens": 10}), &AtomicBool::new(false), &mut |delta| {
        if let Delta::Notice(text) = delta {
            notices.push(text.to_string());
        }
    });
    std::fs::remove_dir_all(&home).ok();
    (sent, notices, fallback_requests)
}

#[test]
fn an_overloaded_provider_fails_over_to_the_fallback_model_after_its_retries() {
    let (sent, notices, fallback_requests) = send_with_failover(529, r#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#);

    assert_eq!(sent.unwrap().model, "a/one:free");
    assert_eq!(fallback_requests.recv().unwrap()["model"], "a/one:free");
    assert!(notices.last().is_some_and(|n| n.contains("Switched to a/one:free for this request")), "{notices:?}");
}

#[test]
fn an_account_a_plugin_blocks_until_a_reset_moves_the_session_to_the_next() {
    let home = std::env::temp_dir().join(format!("agent-plugin-block-{}", std::process::id()));
    let client = Client::new(&home).unwrap();
    std::fs::remove_dir_all(&home).ok();
    let account = |name: &str| Account { provider: "anthropic".into(), name: name.into(), secret: Secret::ApiKey("sk".into()) };
    client.reload(vec![account("first"), account("second")]);
    *client.catalog.write().unwrap() = vec![Model { provider: "anthropic".into(), id: "claude".into(), ..Model::default() }].into();
    let in_a_week = crate::process::now_ms() + 7 * 24 * 3_600_000;

    client.state.lock().unwrap().threshold = 0.0;
    assert!(!client.switch_account_until("claude", in_a_week), "switching off keeps the account");
    client.state.lock().unwrap().threshold = 90.0;

    assert!(client.switch_account_until("claude", in_a_week));
    assert_eq!(client.account("anthropic").unwrap().0, "second");
    // A pick mid-turn must not return to the blocked account once LIMITED_FOR runs out.
    assert!(client.state.lock().unwrap().limited["anthropic/first"] > Instant::now() + LIMITED_FOR);
}

#[test]
fn a_rejected_request_does_not_fail_over() {
    let (sent, notices, fallback_requests) = send_with_failover(401, r#"{"error":{"message":"invalid x-api-key"}}"#);

    assert!(sent.is_err_and(|error| error.contains("401")));
    assert!(fallback_requests.try_recv().is_err());
    assert!(notices.iter().all(|n| !n.contains("Switched")), "{notices:?}");
}

#[test]
fn a_custom_provider_model_goes_to_its_chat_completions_endpoint_without_the_name_prefix() {
    let home = std::env::temp_dir().join(format!("agent-custom-{}", std::process::id()));
    let client = Client::new(&home).unwrap();
    let (base, requests) = mock_provider(&[(200, "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"pong\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n")]);
    let local = CustomProvider { name: "ollama".into(), base_url: format!("{base}/v1"), api_key_env: String::new(), api: CustomApi::OpenAi, models: Vec::new() };
    *client.catalog.write().unwrap() = vec![Model { provider: "ollama".into(), id: "ollama/qwen3:8b".into(), ..Model::default() }].into();
    client.state.lock().unwrap().custom_providers = vec![local];

    let reply = client.send(&plain_request("ollama/qwen3:8b", "Be brief.", "ping", 10), &AtomicBool::new(false), &mut |_| {});
    std::fs::remove_dir_all(&home).ok();

    let reply = reply.unwrap();
    assert_eq!(reply.message["content"], json!([{"type": "text", "text": "pong"}]));
    assert_eq!((reply.provider.as_str(), reply.model.as_str()), ("ollama", "ollama/qwen3:8b"));
    assert_eq!(requests.recv().unwrap()["model"], "qwen3:8b");
}

#[test]
fn a_running_ollama_lists_its_models_without_settings_and_a_stopped_one_is_no_error() {
    let home = std::env::temp_dir().join(format!("agent-ollama-{}", std::process::id()));
    let mut client = Client::new(&home).unwrap();
    let (base, requests) = mock_provider(&[(200, "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"pong\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n")]);
    (client.openrouter_base, client.ollama_base) = (base.clone(), format!("{base}/v1"));

    let errors = client.load_catalog();
    let listed = client.catalog().iter().any(|m| m.provider == "ollama" && m.id == "ollama/claude-haiku-9");
    let reply = client.send(&plain_request("ollama/claude-haiku-9", "Be brief.", "ping", 10), &AtomicBool::new(false), &mut |_| {});
    client.ollama_base = "http://127.0.0.1:1/v1".into();
    let stopped_errors = client.load_catalog();
    std::fs::remove_dir_all(&home).ok();

    assert!(errors.is_empty(), "{errors:?}");
    assert!(listed);
    assert_eq!(reply.unwrap().message["content"], json!([{"type": "text", "text": "pong"}]));
    assert_eq!(requests.recv().unwrap()["model"], "claude-haiku-9");
    assert!(stopped_errors.is_empty(), "{stopped_errors:?}");
    assert!(!client.catalog().iter().any(|m| m.provider == "ollama"));
}

#[test]
fn an_anthropic_compatible_provider_gets_a_messages_request_without_anthropic_only_fields() {
    let home = std::env::temp_dir().join(format!("agent-custom-anthropic-{}", std::process::id()));
    let client = Client::new(&home).unwrap();
    let (base, requests) = mock_provider(&[(200, PONG)]);
    let minimax = CustomProvider { name: "minimax".into(), base_url: base, api_key_env: String::new(), api: CustomApi::Anthropic, models: Vec::new() };
    *client.catalog.write().unwrap() = vec![Model { provider: "minimax".into(), id: "minimax/MiniMax-M2".into(), ..Model::default() }].into();
    client.state.lock().unwrap().custom_providers = vec![minimax];
    let mut request = plain_request("minimax/MiniMax-M2", "Be brief.", "ping", 10);
    request["thinking"] = json!({"type": "adaptive"});
    request["speed"] = json!("fast");

    let reply = client.send(&request, &AtomicBool::new(false), &mut |_| {});
    std::fs::remove_dir_all(&home).ok();

    assert_eq!(reply.unwrap().provider, "minimax");
    let sent = requests.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(sent["model"], "MiniMax-M2");
    assert!(sent.get("thinking").is_none() && sent.get("speed").is_none(), "{sent}");
}

#[test]
fn a_saved_google_account_lists_no_models_and_never_reaches_codex() {
    let home = std::env::temp_dir().join(format!("agent-gemini-cli-{}", std::process::id()));
    let mut client = Client::new(&home).unwrap();
    let (base, requests) = mock_provider(&[(200, r#"{"models":[]}"#)]);
    client.chatgpt_base = base;
    // Expired, as a saved one is by now: the check must come before a refresh its provider no longer has.
    let tokens = oauth::Tokens { access: "a".into(), refresh: "r".into(), expires: 0, account_id: None, enterprise: None };
    let listed = |provider: &str| client.list_models(&Account { provider: provider.into(), name: "gemini".into(), secret: Secret::OAuth(tokens.clone()) }).err().unwrap();
    let errors = [listed("google-gemini-cli"), listed("google-antigravity")];
    std::fs::remove_dir_all(&home).ok();

    assert_eq!(errors.map(|e| e.ends_with("accounts are no longer supported. Remove this account with /logout.")), [true, true]);
    assert!(requests.recv_timeout(std::time::Duration::from_millis(200)).is_err());
}

#[test]
fn a_rejected_codex_tier_retries_once_at_standard_speed() {
    let home = std::env::temp_dir().join(format!("agent-tier-{}", std::process::id()));
    let mut client = Client::new(&home).unwrap();
    let (base, requests) = mock_provider(&[(400, r#"{"error":{"message":"Unsupported service_tier: ultrafast"}}"#)]);
    client.chatgpt_base = base;
    let tokens = oauth::Tokens { access: "a".into(), refresh: "r".into(), expires: u64::MAX, account_id: None, enterprise: None };
    client.reload(vec![Account { provider: "openai-codex".into(), name: "pro".into(), secret: Secret::OAuth(tokens) }]);
    *client.catalog.write().unwrap() = vec![Model { provider: "openai-codex".into(), id: "gpt".into(), ..Model::default() }].into();
    let mut request = plain_request("gpt", "Be brief.", "ping", 10);
    request["speed"] = json!("ultrafast");

    let mut notices = Vec::new();
    let sent = client.send(&request, &AtomicBool::new(false), &mut |delta| {
        if let Delta::Notice(text) = delta {
            notices.push(text.to_string());
        }
    });
    std::fs::remove_dir_all(&home).ok();

    assert!(sent.is_err_and(|error| error.contains("service_tier")));
    assert_eq!(requests.recv().unwrap()["service_tier"], "ultrafast");
    assert_eq!(requests.recv_timeout(std::time::Duration::from_secs(5)).unwrap().get("service_tier"), None);
    assert!(requests.try_recv().is_err());
    assert!(notices.iter().any(|n| n.contains("Retrying at standard speed")), "{notices:?}");
}

#[test]
fn a_claude_model_without_fast_mode_retries_once_at_standard_speed() {
    let home = std::env::temp_dir().join(format!("agent-claude-speed-{}", std::process::id()));
    let mut client = Client::new(&home).unwrap();
    let refusal = r#"{"type":"error","error":{"type":"invalid_request_error","message":"'claude-opus-5-6' does not support the `speed` parameter."}}"#;
    let (base, requests) = mock_provider(&[(400, refusal)]);
    client.anthropic_base = base;
    client.reload(vec![Account { provider: "anthropic".into(), name: "key".into(), secret: Secret::ApiKey("k".into()) }]);
    *client.catalog.write().unwrap() = vec![Model { provider: "anthropic".into(), id: "claude-opus-5-6".into(), ..Model::default() }].into();
    let mut request = plain_request("claude-opus-5-6", "Be brief.", "ping", 10);
    request["speed"] = json!("fast");

    let mut notices = Vec::new();
    let sent = client.send(&request, &AtomicBool::new(false), &mut |delta| {
        if let Delta::Notice(text) = delta {
            notices.push(text.to_string());
        }
    });
    std::fs::remove_dir_all(&home).ok();

    assert!(sent.is_err_and(|error| error.contains("speed")));
    assert_eq!(requests.recv().unwrap()["speed"], "fast");
    assert_eq!(requests.recv_timeout(std::time::Duration::from_secs(5)).unwrap().get("speed"), None);
    assert!(requests.try_recv().is_err());
    assert!(notices.iter().any(|n| n.contains("Retrying at standard speed")), "{notices:?}");
}

#[test]
fn a_grok_model_that_rejects_the_effort_retries_once_without_it() {
    let home = std::env::temp_dir().join(format!("agent-grok-effort-{}", std::process::id()));
    let mut client = Client::new(&home).unwrap();
    let (base, requests) = mock_provider(&[(400, r#"{"code":"Client specified an invalid argument","error":"Model grok-build does not support parameter reasoningEffort."}"#)]);
    client.xai_billing_base = base.clone();
    client.xai_base = base;
    let tokens = oauth::Tokens { access: "a".into(), refresh: "r".into(), expires: u64::MAX, account_id: None, enterprise: None };
    client.reload(vec![Account { provider: xai::PROVIDER.into(), name: "grok".into(), secret: Secret::OAuth(tokens) }]);
    *client.catalog.write().unwrap() = vec![Model { provider: xai::PROVIDER.into(), id: "xai-grok/grok-build".into(), ..Model::default() }].into();
    let mut request = plain_request("xai-grok/grok-build", "Be brief.", "ping", 10);
    request["output_config"] = json!({"effort": "high"});

    let mut notices = Vec::new();
    let sent = client.send(&request, &AtomicBool::new(false), &mut |delta| {
        if let Delta::Notice(text) = delta {
            notices.push(text.to_string());
        }
    });
    std::fs::remove_dir_all(&home).ok();

    assert!(sent.is_err_and(|error| error.contains("reasoningEffort")));
    let first = requests.recv().unwrap();
    assert_eq!((&first["model"], &first["reasoning"]), (&json!("grok-build"), &json!({"effort": "high"})));
    assert_eq!(requests.recv_timeout(std::time::Duration::from_secs(5)).unwrap().get("reasoning"), None);
    assert!(requests.try_recv().is_err());
    assert!(notices.iter().any(|n| n.contains("Retrying without a reasoning effort")), "{notices:?}");
}

const RESPONSE_DONE: &str = "data: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_1\",\"usage\":{}}}\n\n";

/// A ChatGPT turn whose reasoning the history keeps.
fn reasoned_history() -> Vec<Value> {
    let reasoning = r#"openai-reasoning:{"type":"reasoning","summary":[],"encrypted_content":"gAAA"}"#;
    vec![
        json!({"role": "user", "content": "go"}),
        json!({"role": "assistant", "content": [{"type": "thinking", "thinking": "", "signature": reasoning}, {"type": "text", "text": "ok"}]}),
        json!({"role": "user", "content": "next"}),
    ]
}

fn codex_client(home: &Path, replies: &[(u16, &str)], efforts: &[&str]) -> (Client, std::sync::mpsc::Receiver<Value>) {
    let mut client = Client::new(home).unwrap();
    let (base, requests) = mock_provider(replies);
    client.chatgpt_base = base;
    let tokens = oauth::Tokens { access: "a".into(), refresh: "r".into(), expires: u64::MAX, account_id: None, enterprise: None };
    client.reload(vec![Account { provider: "openai-codex".into(), name: "pro".into(), secret: Secret::OAuth(tokens) }]);
    let efforts = efforts.iter().map(|e| e.to_string()).collect();
    *client.catalog.write().unwrap() = vec![Model { provider: "openai-codex".into(), id: "gpt".into(), efforts, ..Model::default() }].into();
    (client, requests)
}

#[test]
fn the_chatgpt_catalog_lists_and_sends_the_latest_models() {
    let home = std::env::temp_dir().join(format!("agent-latest-chatgpt-{}", std::process::id()));
    let mut client = Client::new(&home).unwrap();
    let (base, requests) = mock_provider(&[(200, RESPONSE_DONE)]);
    (client.chatgpt_base, client.openrouter_base, client.ollama_base) = (base.clone(), base, "http://127.0.0.1:1/v1".into());
    let tokens = oauth::Tokens { access: "a".into(), refresh: "r".into(), expires: u64::MAX, account_id: Some("account".into()), enterprise: None };
    client.reload(vec![Account { provider: "openai-codex".into(), name: "pro".into(), secret: Secret::OAuth(tokens) }]);

    let errors = client.load_catalog();
    assert!(errors.is_empty(), "{errors:?}");
    let catalog = client.catalog();
    let listed: Vec<_> = catalog.iter().filter(|m| m.provider == "openai-codex").map(|m| (m.id.as_str(), m.context_window)).collect();
    assert_eq!(listed, [("gpt-6.3-astra", 272000), ("gpt-6.2-sol", 500000), ("gpt-6.2-astra", 272000)]);
    let cached = |file: &str| std::fs::read_to_string(home.join(".agents/cache").join(file)).unwrap_or_default().contains("openai/gpt-7");
    assert!(cached("prices.json") && !cached("models.json"), "a model no account lists keeps its price but is not offered");

    for (id, _) in listed {
        assert!(client.load_cached_catalog(id));
        let mut request = turn(&[user("ping")]);
        request["model"] = json!(id);
        request["output_config"]["effort"] = json!("max");
        let reply = client.send(&request, &AtomicBool::new(false), &mut |_| {}).unwrap();
        assert_eq!((reply.provider.as_str(), reply.model.as_str()), ("openai-codex", id));
        let body = requests.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!((&body["model"], &body["reasoning"]["effort"], &body["tools"][0]["name"]), (&json!(id), &json!("max"), &json!("Read")));
    }
    std::fs::remove_dir_all(&home).unwrap();
}

#[test]
fn an_openai_api_key_lists_only_chat_models_with_router_sizes_and_sends_responses() {
    let home = std::env::temp_dir().join(format!("agent-openai-key-{}", std::process::id()));
    let mut client = Client::new(&home).unwrap();
    let (base, requests) = mock_provider(&[(200, RESPONSE_DONE)]);
    (client.openai_base, client.openrouter_base, client.ollama_base) = (format!("{base}/oai"), base, "http://127.0.0.1:1/v1".into());
    client.reload(vec![Account { provider: "openai-codex".into(), name: "api".into(), secret: Secret::ApiKey("sk-proj".into()) }]);

    let errors = client.load_catalog();
    assert!(errors.is_empty(), "{errors:?}");
    let catalog = client.catalog();
    let listed: Vec<_> = catalog.iter().filter(|m| m.provider == "openai-codex").map(|m| (m.id.as_str(), m.context_window, m.accounts.clone())).collect();
    assert_eq!(listed, [("gpt-7", 400000, vec!["api".to_string()])]);

    let mut request = turn(&[user("ping")]);
    request["model"] = json!("gpt-7");
    let reply = client.send(&request, &AtomicBool::new(false), &mut |_| {}).unwrap();
    assert_eq!((reply.provider.as_str(), reply.model.as_str()), ("openai-codex", "gpt-7"));
    let body = requests.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!((&body["model"], &body["store"], &body["tools"][0]["name"]), (&json!("gpt-7"), &json!(false), &json!("Read")));
    std::fs::remove_dir_all(&home).unwrap();
}

#[test]
fn a_refused_model_list_gives_the_providers_reason_and_no_html_page() {
    use std::io::{BufRead, Write};
    for (body, told) in [
        (r#"{"error": {"message": "Incorrect API key provided: sk-bad.", "code": "invalid_api_key"}}"#, "(401): Incorrect API key provided: sk-bad."),
        ("No such\nkey", "(401): No suchkey"),
        ("<html>Sign in</html>", "(401)."),
        ("", "(401)."),
    ] {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/models", listener.local_addr().unwrap());
        let serving = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
            while !lines.next().unwrap().unwrap().is_empty() {}
            write!(stream, "HTTP/1.1 401 Unauthorized\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).unwrap();
        });
        let refused = fetch_models(models_agent().get(&url), models::parse_openrouter).err();
        assert_eq!(refused, Some(format!("Model list request failed {told}")));
        serving.join().unwrap();
    }
}

#[test]
fn a_model_list_is_asked_for_and_read_as_gzip_and_a_bad_body_is_a_list_error() {
    use std::io::Write;
    let gzip = |body: &[u8]| {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        encoder.write_all(body).unwrap();
        encoder.finish().unwrap()
    };
    let list = br#"{"data": [{"id": "a/b", "name": "B", "context_length": 1000, "supported_parameters": ["tools"]}]}"#;
    let refusal = br#"{"error": {"message": "Incorrect API key provided."}}"#;
    let (packed, packed_refusal) = (gzip(list), gzip(refusal));
    let cut = &packed[..packed.len() / 2];
    let bomb = gzip(&vec![b' '; (10 << 20) + 1]);
    // `missing`: bytes the server announces and never sends, as when the connection drops.
    for (status, encoding, body, missing, told) in [
        (200, "identity", &list[..], 0, Ok("a/b")),
        (200, "gzip", &packed[..], 0, Ok("a/b")),
        (200, "GZIP", &packed[..], 0, Ok("a/b")),
        (200, "gzip", cut, 0, Err("Model list request failed: ")),
        (200, "gzip", cut, 100, Err("Model list request failed: ")),
        (200, "gzip", &list[..], 0, Err("Model list request failed: ")),
        (200, "gzip", &[][..], 0, Err("Model list ")),
        (200, "br", &packed[..], 0, Err("Model list ")),
        (200, "gzip", &bomb[..], 0, Err("Model list request failed: the response body is larger than request limit: 10485760.")),
        (401, "gzip", &packed_refusal[..], 0, Err("Model list request failed (401): Incorrect API key provided.")),
        (401, "gzip", &refusal[..], 0, Err("Model list request failed (401).")),
    ] {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/models", listener.local_addr().unwrap());
        let listed = std::thread::scope(|scope| {
            scope.spawn(|| {
                let (mut stream, _) = listener.accept().unwrap();
                let asked: Vec<String> = BufReader::new(stream.try_clone().unwrap()).lines().map(Result::unwrap).take_while(|line| !line.is_empty()).collect();
                assert!(asked.iter().any(|line| line.eq_ignore_ascii_case("accept-encoding: gzip")), "{asked:?}");
                write!(stream, "HTTP/1.1 {status} Any\r\ncontent-encoding: {encoding}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len() + missing).unwrap();
                // The client hangs up on the bomb before its end.
                let _ = stream.write_all(body);
            });
            fetch_models(models_agent().get(&url), models::parse_openrouter)
        });
        match (listed, told) {
            (Ok(models), Ok(id)) => assert_eq!(models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), [id]),
            (Err(error), Err(start)) => assert!(error.starts_with(start), "{error}"),
            (listed, _) => panic!("{status} {encoding} {told:?}: {:?}", listed.map(|models| models.len())),
        }
    }
}

#[test]
fn an_openai_api_key_goes_to_the_openai_api_with_native_web_search() {
    let home = std::env::temp_dir().join(format!("agent-openai-key-url-{}", std::process::id()));
    let client = Client::new(&home).unwrap();
    let request = json!({"model": "gpt-7", "max_tokens": 10, "messages": [{"role": "user", "content": "hi"}], "tools": [{"type": "web_search_20250305", "name": "web_search"}]});
    let account = Account { provider: "openai-codex".into(), name: "api".into(), secret: Secret::ApiKey("sk-proj".into()) };

    let outgoing = client.outgoing(&account, &request).map_err(|e| e.message).unwrap();
    let _ = std::fs::remove_dir_all(&home);

    assert_eq!(outgoing.call.uri_ref().unwrap().to_string(), "https://api.openai.com/v1/responses");
    let headers = outgoing.call.headers_ref().unwrap();
    assert_eq!(headers["authorization"], "Bearer sk-proj");
    assert!(headers.get("chatgpt-account-id").is_none());
    assert_eq!((outgoing.parser, &outgoing.body["tools"][0]["type"]), (Parser::Codex, &json!("web_search")));
}

#[test]
fn a_codex_request_replays_reasoning_at_an_effort_the_model_lists() {
    let home = std::env::temp_dir().join(format!("agent-codex-effort-{}", std::process::id()));
    let (client, requests) = codex_client(&home, &[(200, RESPONSE_DONE)], &["low", "high"]);
    let mut request = plain_request("gpt", "Be brief.", "ping", 10);
    request["messages"] = json!(reasoned_history());
    request["output_config"] = json!({"effort": "xhigh"});

    let sent = client.send(&request, &AtomicBool::new(false), &mut |_| {});
    std::fs::remove_dir_all(&home).ok();

    assert_eq!(sent.err(), None);
    let body = requests.recv().unwrap();
    assert_eq!(body["reasoning"]["effort"], "high");
    assert_eq!(body["input"][1], json!({"type": "reasoning", "summary": [], "encrypted_content": "gAAA"}));
}

#[test]
fn reasoning_that_does_not_decrypt_retries_once_without_it() {
    let home = std::env::temp_dir().join(format!("agent-codex-encrypted-{}", std::process::id()));
    let rejected = r#"{"error":{"message":"The encrypted content for item rs_1 could not be verified.","code":"invalid_encrypted_content"}}"#;
    let (client, requests) = codex_client(&home, &[(400, rejected), (200, RESPONSE_DONE)], &[]);
    let mut request = plain_request("gpt", "Be brief.", "ping", 10);
    request["messages"] = json!(reasoned_history());

    let mut notices = Vec::new();
    let sent = client.send(&request, &AtomicBool::new(false), &mut |delta| {
        if let Delta::Notice(text) = delta {
            notices.push(text.to_string());
        }
    });
    std::fs::remove_dir_all(&home).ok();

    assert_eq!(sent.err(), None);
    let reasoning_items = |body: Value| body["input"].as_array().unwrap().iter().filter(|item| item["type"] == "reasoning").count();
    assert_eq!(reasoning_items(requests.recv().unwrap()), 1);
    assert_eq!(reasoning_items(requests.recv_timeout(Duration::from_secs(5)).unwrap()), 0);
    assert!(notices.iter().any(|n| n.contains("Retrying without earlier reasoning")), "{notices:?}");
}

#[test]
fn a_messages_request_leaves_out_chatgpt_reasoning() {
    let home = std::env::temp_dir().join(format!("agent-messages-reasoning-{}", std::process::id()));
    let mut client = Client::new(&home).unwrap();
    let (base, requests) = mock_provider(&[(200, PONG)]);
    client.anthropic_base = base;
    client.reload(vec![Account { provider: "anthropic".into(), name: "work".into(), secret: Secret::ApiKey("sk".into()) }]);
    *client.catalog.write().unwrap() = vec![Model { provider: "anthropic".into(), id: "claude".into(), ..Model::default() }].into();
    let mut request = plain_request("claude", "Be brief.", "ping", 10);
    request["messages"] = json!(reasoned_history());

    let sent = client.send(&request, &AtomicBool::new(false), &mut |_| {});
    std::fs::remove_dir_all(&home).ok();

    assert_eq!(sent.err(), None);
    assert_eq!(requests.recv().unwrap()["messages"][1]["content"], json!([{"type": "text", "text": "ok"}]));
}

#[test]
fn a_responses_provider_gets_a_responses_request_with_its_key() {
    let home = std::env::temp_dir().join(format!("agent-custom-responses-{}", std::process::id()));
    let client = Client::new(&home).unwrap();
    let (base, requests) = mock_provider(&[(200, RESPONSE_DONE)]);
    let openai = CustomProvider { name: "openai".into(), base_url: base, api_key_env: String::new(), api: CustomApi::Responses, models: Vec::new() };
    *client.catalog.write().unwrap() = vec![Model { provider: "openai".into(), id: "openai/gpt-x".into(), ..Model::default() }].into();
    client.state.lock().unwrap().custom_providers = vec![openai];

    let reply = client.send(&plain_request("openai/gpt-x", "Be brief.", "ping", 10), &AtomicBool::new(false), &mut |_| {});
    std::fs::remove_dir_all(&home).ok();

    assert_eq!(reply.unwrap().provider, "openai");
    let sent = requests.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!((&sent["model"], &sent["instructions"], &sent["include"]), (&json!("gpt-x"), &json!("Be brief."), &json!(["reasoning.encrypted_content"])));
}

#[test]
fn a_custom_model_without_sizes_takes_its_openrouter_twins() {
    let home = std::env::temp_dir().join(format!("agent-custom-twin-{}", std::process::id()));
    let mut client = Client::new(&home).unwrap();
    client.reload(vec![Account { provider: "openrouter".into(), name: "key".into(), secret: Secret::ApiKey("sk".into()) }]);
    let (base, _requests) = mock_provider(&[]);
    (client.openrouter_base, client.ollama_base) = (base, "http://127.0.0.1:1/v1".into());
    let model = |id: &str| crate::settings::CustomModel { id: id.into(), context_window: models::DEFAULT_CONTEXT_WINDOW, max_tokens: models::DEFAULT_MAX_TOKENS };
    let direct = CustomProvider { name: "a".into(), base_url: "http://127.0.0.1:1".into(), api_key_env: String::new(), api: CustomApi::Responses, models: vec![model("one:free"), model("solo")] };
    client.state.lock().unwrap().custom_providers = vec![direct];

    let errors = client.load_catalog();
    std::fs::remove_dir_all(&home).ok();

    assert!(errors.is_empty(), "{errors:?}");
    let sizes = |id: &str| client.catalog().iter().find(|m| m.id == id).map(|m| (m.provider.clone(), m.context_window));
    assert_eq!(sizes("a/one:free"), Some(("a".into(), 1000)));
    assert_eq!(sizes("a/solo"), Some(("a".into(), models::DEFAULT_CONTEXT_WINDOW)));
}

/// An SSE reply `id` that ends its turn, which a thread keeps.
fn ended_turn(id: &str) -> String {
    let events =
        [json!({"type": "message_start", "message": {"id": id, "usage": {}}}), json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {}}), json!({"type": "message_stop"})];
    events.iter().map(|event| format!("data: {event}\n\n")).collect()
}

const THREAD_NOT_FOUND: &str = r#"{"type":"error","error":{"type":"not_found_error","message":"Thread not found.","details":{"error_code":"thread_not_found"}}}"#;

/// A client that sends Anthropic turns in message threads, as it does on api.anthropic.com, to a server answering `replies`.
fn threaded_client(home: &Path, replies: &[(u16, &str)]) -> (Client, std::sync::mpsc::Receiver<Value>) {
    let mut client = Client::new(home).unwrap();
    let (base, requests) = mock_provider(replies);
    client.anthropic_base = base;
    client.reload(vec![Account { provider: "anthropic".into(), name: "work".into(), secret: Secret::ApiKey("sk".into()) }]);
    *client.catalog.write().unwrap() = vec![Model { provider: "anthropic".into(), id: "claude".into(), ..Model::default() }].into();
    client.state.lock().unwrap().message_threads = true;
    (client, requests)
}

/// The request of a turn after `history`, built the way `run_turns` builds it.
fn turn(history: &[Value]) -> Value {
    request("claude", 10, "low", "5m", "You code.", "", &json!([{"name": "Read", "input_schema": {"type": "object"}}]), history)
}

fn user(text: &str) -> Value {
    json!({"role": "user", "content": [{"type": "text", "text": text}]})
}

#[test]
fn a_reply_cut_off_after_its_text_streamed_is_retried_when_that_text_can_be_taken_back() {
    let home = std::env::temp_dir().join(format!("agent-cut-retry-{}", std::process::id()));
    let started = [
        json!({"type": "message_start", "message": {"id": "msg_1", "usage": {}}}),
        json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}),
        json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "Hel"}}),
    ];
    let cut: String = started.iter().map(|event| format!("data: {event}\n\n")).collect();
    let (client, requests) = threaded_client(&home, &[(200, &cut), (200, &ended_turn("msg_2"))]);

    let sent = client.send_in_thread(&turn(&[user("hi")]), &mut MessageThread::default(), &AtomicBool::new(false), false, &mut |_| {});
    std::fs::remove_dir_all(&home).ok();

    assert_eq!(sent.unwrap().id, "msg_2");
    assert_eq!(requests.try_iter().count(), 2);
}

#[test]
fn a_turn_in_a_thread_sends_only_the_messages_after_the_last_reply() {
    let home = std::env::temp_dir().join(format!("agent-thread-continue-{}", std::process::id()));
    let (client, requests) = threaded_client(&home, &[(200, &ended_turn("msg_1")), (200, &ended_turn("msg_2"))]);
    let mut thread = MessageThread::default();

    let mut history = vec![user("ls")];
    let first = client.send_in_thread(&turn(&history), &mut thread, &AtomicBool::new(false), true, &mut |_| {}).unwrap();
    let first_thread = first.thread;
    history.extend([first.message, user("and pwd")]);
    let second = client.send_in_thread(&turn(&history), &mut thread, &AtomicBool::new(false), true, &mut |_| {});
    std::fs::remove_dir_all(&home).ok();

    let second = second.unwrap();
    assert_eq!((first_thread, second.thread), (Some("create"), Some("continue")));
    let create = requests.recv().unwrap();
    assert_eq!(create["thread"], json!({"type": "create"}));
    assert_eq!(create["anthropic-beta"], format!("{THINKING_BETA},{MESSAGE_THREADS_BETA}"));
    assert!(create.get("system").is_some() && create.get("tools").is_some(), "{create}");
    let next = requests.recv().unwrap();
    assert_eq!(next["thread"], json!({"type": "continue", "previous_message_id": "msg_1"}));
    assert_eq!(next["anthropic-beta"], create["anthropic-beta"]);
    assert!(next.get("system").is_none() && next.get("tools").is_none(), "{next}");
    // Only the new message, with the breakpoint that caches the turn.
    assert_eq!(next["messages"], json!([turn(&history)["messages"][2]]));
}

#[test]
fn a_thread_goes_on_while_max_tokens_falls_and_a_lost_one_is_replayed_with_the_current_cap() {
    let home = std::env::temp_dir().join(format!("agent-thread-max-tokens-{}", std::process::id()));
    let (client, requests) = threaded_client(&home, &[(200, &ended_turn("msg_1")), (200, &ended_turn("msg_2")), (404, THREAD_NOT_FOUND), (200, &ended_turn("msg_3"))]);
    let mut thread = MessageThread::default();

    let mut history = vec![user("ls")];
    for max_tokens in [64_000, 30_000, 20_000] {
        let mut request = turn(&history);
        request["max_tokens"] = json!(max_tokens);
        let reply = client.send_in_thread(&request, &mut thread, &AtomicBool::new(false), true, &mut |_| {}).unwrap();
        history.extend([reply.message, user("next")]);
    }
    std::fs::remove_dir_all(&home).ok();

    let sent: Vec<Value> = requests.try_iter().map(|request| json!([request["thread"]["type"], request["max_tokens"], request["messages"].as_array().unwrap().len()])).collect();
    assert_eq!(json!(sent), json!([["create", 64_000, 1], ["continue", 30_000, 1], ["continue", 20_000, 1], ["create", 20_000, 5]]));
}

#[test]
fn an_oauth_thread_names_claude_code_only_in_its_create() {
    let home = std::env::temp_dir().join(format!("agent-thread-oauth-{}", std::process::id()));
    let (client, requests) = threaded_client(&home, &[(200, &ended_turn("msg_1")), (200, &ended_turn("msg_2"))]);
    let tokens = oauth::Tokens { access: "a".into(), refresh: "r".into(), expires: u64::MAX, account_id: None, enterprise: None };
    client.reload(vec![Account { provider: "anthropic".into(), name: "pro".into(), secret: Secret::OAuth(tokens) }]);
    let mut thread = MessageThread::default();

    let mut history = vec![user("ls")];
    let first = client.send_in_thread(&turn(&history), &mut thread, &AtomicBool::new(false), true, &mut |_| {}).unwrap();
    history.extend([first.message, user("and pwd")]);
    let second = client.send_in_thread(&turn(&history), &mut thread, &AtomicBool::new(false), true, &mut |_| {});
    std::fs::remove_dir_all(&home).ok();

    assert!(second.is_ok(), "{:?}", second.err());
    let create = requests.recv().unwrap();
    assert_eq!(create["system"][0]["text"], CLAUDE_CODE_IDENTITY);
    let next = requests.recv().unwrap();
    assert_eq!(next["thread"]["type"], "continue");
    assert!(next.get("system").is_none(), "{next}");
    assert_eq!(next["anthropic-beta"], create["anthropic-beta"]);
}

#[test]
fn a_thread_continues_only_an_unchanged_conversation_after_a_reply_the_api_keeps() {
    let reply =
        |stop_reason: &str| Reply { message: json!({"role": "assistant", "content": [{"type": "text", "text": "ok"}]}), stop_reason: stop_reason.into(), id: "msg_1".into(), ..Reply::default() };
    let history = vec![user("ls")];
    let next = [history.clone(), vec![reply("end_turn").message, user("and pwd")]].concat();
    let mut thread = MessageThread::default();
    thread.record("anthropic/work".into(), &turn(&history), &reply("end_turn"));
    assert!(thread.continue_request("anthropic/work", &turn(&next)).is_some());

    let mut edited = next.clone();
    edited[0] = user("pwd");
    assert!(thread.continue_request("anthropic/work", &turn(&edited)).is_none());
    let answered_elsewhere = [next.clone(), vec![reply("end_turn").message, user("and date")]].concat();
    assert!(thread.continue_request("anthropic/work", &turn(&answered_elsewhere)).is_none());
    let mut other_effort = turn(&next);
    other_effort["output_config"]["effort"] = json!("high");
    assert!(thread.continue_request("anthropic/work", &other_effort).is_none());
    let mut other_model = turn(&next);
    other_model["model"] = json!("claude-other");
    assert!(thread.continue_request("anthropic/work", &other_model).is_none());
    assert!(thread.continue_request("anthropic/other", &turn(&next)).is_none());
    thread.last = Some(("msg_1".into(), Instant::now() - THREAD_IDLE));
    assert!(thread.continue_request("anthropic/work", &turn(&next)).is_none());

    let unparsed = BadToolInput { id: "t1".into(), error: "Bad tool input JSON.".into(), raw: "{".into() };
    for kept_back in [reply("max_tokens"), reply("refusal"), reply("pause_turn"), reply("aborted"), Reply { bad_tool_inputs: vec![unparsed], ..reply("tool_use") }] {
        thread.record("anthropic/work".into(), &turn(&history), &reply("end_turn"));
        thread.record("anthropic/work".into(), &turn(&history), &kept_back);
        assert!(thread.continue_request("anthropic/work", &turn(&next)).is_none(), "{}", kept_back.stop_reason);
    }
}

#[test]
fn a_lost_thread_is_replayed_and_turns_go_without_one_once_a_replay_is_lost() {
    let home = std::env::temp_dir().join(format!("agent-thread-lost-{}", std::process::id()));
    let (msg_1, msg_2, msg_3) = (ended_turn("msg_1"), ended_turn("msg_2"), ended_turn("msg_3"));
    let (client, requests) = threaded_client(&home, &[(200, &msg_1), (404, THREAD_NOT_FOUND), (200, &msg_2), (404, THREAD_NOT_FOUND), (200, &msg_3)]);
    let mut thread = MessageThread::default();

    let mut history = vec![user("ls")];
    let mut kinds = Vec::new();
    for text in ["and pwd", "and date", "and whoami"] {
        let reply = client.send_in_thread(&turn(&history), &mut thread, &AtomicBool::new(false), true, &mut |_| {}).unwrap();
        kinds.push(reply.thread);
        history.extend([reply.message, user(text)]);
    }
    let last = client.send_in_thread(&turn(&history), &mut thread, &AtomicBool::new(false), true, &mut |_| {});
    std::fs::remove_dir_all(&home).ok();

    assert!(last.is_ok(), "{:?}", last.err());
    let sent: Vec<Value> = requests.try_iter().collect();
    let threads: Vec<Value> = sent.iter().map(|request| request["thread"].clone()).collect();
    let create = json!({"type": "create"});
    let continue_from = |id: &str| json!({"type": "continue", "previous_message_id": id});
    assert_eq!(threads, [create.clone(), continue_from("msg_1"), create, continue_from("msg_2"), Value::Null, Value::Null]);
    assert_eq!(kinds, [Some("create"), Some("create"), None], "a replay is a create; a lost replay goes without a thread");
    // The replay carries the whole conversation; a request outside a thread names only the thinking beta.
    assert_eq!(sent[2]["messages"].as_array().unwrap().len(), 3);
    assert_eq!(sent[4]["anthropic-beta"], THINKING_BETA);
}

#[test]
fn a_turn_the_api_cannot_keep_in_a_thread_goes_without_one() {
    let home = std::env::temp_dir().join(format!("agent-thread-unsupported-{}", std::process::id()));
    let refused = r#"{"type":"error","error":{"type":"invalid_request_error","message":"Unsupported.","details":{"error_code":"thread_unsupported_request","unsupported":["hipaa"]}}}"#;
    let (client, requests) = threaded_client(&home, &[(400, refused), (200, &ended_turn("msg_1"))]);
    let mut thread = MessageThread::default();

    let mut history = vec![user("ls")];
    let first = client.send_in_thread(&turn(&history), &mut thread, &AtomicBool::new(false), true, &mut |_| {}).unwrap();
    history.extend([first.message, user("and pwd")]);
    let second = client.send_in_thread(&turn(&history), &mut thread, &AtomicBool::new(false), true, &mut |_| {});
    std::fs::remove_dir_all(&home).ok();

    assert!(second.is_ok(), "{:?}", second.err());
    let threads: Vec<Value> = requests.try_iter().map(|request| request["thread"].clone()).collect();
    assert_eq!(threads, [json!({"type": "create"}), Value::Null, Value::Null]);
}

const INVALID_REQUEST: &str = r#"{"type":"error","error":{"type":"invalid_request_error","message":"Invalid."}}"#;

#[test]
fn a_continue_refused_with_an_unknown_400_is_replayed() {
    let home = std::env::temp_dir().join(format!("agent-thread-continue-400-{}", std::process::id()));
    let (client, requests) = threaded_client(&home, &[(200, &ended_turn("msg_1")), (400, INVALID_REQUEST), (200, &ended_turn("msg_2"))]);
    let mut thread = MessageThread::default();

    let mut history = vec![user("ls")];
    let first = client.send_in_thread(&turn(&history), &mut thread, &AtomicBool::new(false), true, &mut |_| {}).unwrap();
    history.extend([first.message, user("and pwd")]);
    let second = client.send_in_thread(&turn(&history), &mut thread, &AtomicBool::new(false), true, &mut |_| {});
    std::fs::remove_dir_all(&home).ok();

    assert!(second.is_ok(), "{:?}", second.err());
    let threads: Vec<Value> = requests.try_iter().map(|request| request["thread"].clone()).collect();
    assert_eq!(threads, [json!({"type": "create"}), json!({"type": "continue", "previous_message_id": "msg_1"}), json!({"type": "create"})]);
}

#[test]
fn a_create_refused_with_an_unknown_400_goes_without_a_thread_on_that_model_once_the_plain_turn_passes() {
    let home = std::env::temp_dir().join(format!("agent-thread-create-400-{}", std::process::id()));
    let (client, requests) = threaded_client(&home, &[(400, INVALID_REQUEST), (200, &ended_turn("msg_1"))]);
    let models = ["claude", "other"].map(|id| Model { provider: "anthropic".into(), id: id.into(), ..Model::default() });
    *client.catalog.write().unwrap() = models.to_vec().into();
    let mut thread = MessageThread::default();

    let mut history = vec![user("ls")];
    let first = client.send_in_thread(&turn(&history), &mut thread, &AtomicBool::new(false), true, &mut |_| {}).unwrap();
    history.extend([first.message, user("and pwd")]);
    client.send_in_thread(&turn(&history), &mut thread, &AtomicBool::new(false), true, &mut |_| {}).unwrap();
    let mut other_model = turn(&history);
    other_model["model"] = json!("other");
    client.send_in_thread(&other_model, &mut thread, &AtomicBool::new(false), true, &mut |_| {}).unwrap();
    std::fs::remove_dir_all(&home).ok();

    let threads: Vec<Value> = requests.try_iter().map(|request| request["thread"].clone()).collect();
    assert_eq!(threads, [json!({"type": "create"}), Value::Null, Value::Null, json!({"type": "create"})]);
}

#[test]
fn a_create_refused_with_a_400_the_plain_turn_gets_too_keeps_threads_on() {
    let home = std::env::temp_dir().join(format!("agent-thread-create-real-400-{}", std::process::id()));
    let (client, requests) = threaded_client(&home, &[(400, INVALID_REQUEST), (400, INVALID_REQUEST), (200, &ended_turn("msg_1"))]);
    let mut thread = MessageThread::default();

    let history = vec![user("ls")];
    let refused = client.send_in_thread(&turn(&history), &mut thread, &AtomicBool::new(false), true, &mut |_| {});
    let retried = client.send_in_thread(&turn(&history), &mut thread, &AtomicBool::new(false), true, &mut |_| {});
    std::fs::remove_dir_all(&home).ok();

    assert!(refused.is_err() && retried.is_ok());
    let threads: Vec<Value> = requests.try_iter().map(|request| request["thread"].clone()).collect();
    assert_eq!(threads, [json!({"type": "create"}), Value::Null, json!({"type": "create"})]);
}

#[test]
fn threads_stay_off_behind_headroom_or_another_anthropic_base_url() {
    let home = std::env::temp_dir().join(format!("agent-thread-proxy-{}", std::process::id()));
    let mut client = Client::new(&home).unwrap();
    let mut settings = crate::settings::load(&home).unwrap();
    client.anthropic_base = ANTHROPIC_API.into();
    client.configure(&settings);
    assert!(client.message_threads());

    (settings.headroom, settings.headroom_url) = (true, "http://127.0.0.1:9".into());
    client.configure(&settings);
    assert!(!client.message_threads());
    settings.headroom = false;
    client.anthropic_base = "http://127.0.0.1:9".into();
    client.configure(&settings);
    std::fs::remove_dir_all(&home).ok();
    assert!(!client.message_threads());
    assert!(client.state.lock().unwrap().pool_threads, "a pool is another server");
}

#[test]
fn a_model_without_async_tools_gets_ordinary_results_and_late_ones_as_text() {
    let call = |id: &str| json!({"role": "assistant", "content": [{"type": "tool_use", "id": id, "name": "Bash", "input": {}}]});
    let request = json!({
        "tools": [{"name": "Bash"}, wait_tool()],
        "messages": [
            call("a"),
            json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "a", "content": "Started bt-1", "status": "running"}]}),
            call("w"),
            json!({"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "w", "content": "A result arrived.", "is_error": false},
                {"type": "tool_result", "tool_use_id": "a", "content": "bt-1 exited", "cache_control": {"type": "ephemeral"}},
                {"type": "text", "text": "typed"},
            ]}),
        ],
    });
    let sent = request::without_async_tools(&request);
    assert_eq!(sent["tools"], json!([{"name": "Bash"}]));
    assert_eq!(sent["messages"][1]["content"][0], json!({"type": "tool_result", "tool_use_id": "a", "content": "Started bt-1", "is_error": false}));
    assert_eq!(
        sent["messages"][3]["content"],
        json!([
            {"type": "tool_result", "tool_use_id": "w", "content": "A result arrived.", "is_error": false},
            {"type": "text", "text": "typed"},
            {"type": "text", "text": "bt-1 exited", "cache_control": {"type": "ephemeral"}},
        ])
    );
}

#[test]
fn the_anthropic_model_list_says_which_models_take_async_tools() {
    let body = json!({"data": [
        {"id": "claude-new", "max_input_tokens": 1, "max_tokens": 1, "capabilities": {"async_tools": {"supported": true}}},
        {"id": "claude-old", "max_input_tokens": 1, "max_tokens": 1},
    ]});
    let listed: Vec<(String, bool)> = models::parse_anthropic(&body).into_iter().map(|m| (m.id, m.async_tools)).collect();
    assert_eq!(listed, [("claude-new".to_string(), true), ("claude-old".to_string(), false)]);
    let cached = models::from_cache(&models::to_cache(&models::parse_anthropic(&body))).unwrap();
    assert!(cached[0].async_tools && !cached[1].async_tools);
}

#[test]
fn missing_accounts_and_accounts_without_model_access_offer_different_remedies() {
    let home = std::env::temp_dir().join(format!("agent-missing-account-{}", std::process::id()));
    let client = Client::new(&home).unwrap();
    let mut model = Model { provider: "openrouter".into(), id: "vendor/model".into(), ..Model::default() };
    let problem = |model: &Model| client.choose(model, false, &mut |_| {}).err().unwrap();
    assert_eq!(problem(&model), "No openrouter account. Use /login or set OPENROUTER_API_KEY.");
    model.provider = "anthropic".into();
    assert_eq!(problem(&model), "No anthropic account. Use /login.");
    client.reload(vec![Account { provider: "anthropic".into(), name: "project".into(), secret: Secret::ApiKey("fixture".into()) }]);
    *client.catalog.write().unwrap() = vec![Model { provider: "anthropic".into(), id: "other".into(), accounts: vec!["project".into()], ..Model::default() }].into();
    assert_eq!(problem(&model), "No anthropic account has access to vendor/model.");
    std::fs::remove_dir_all(&home).ok();
}

#[test]
fn cached_usage_comes_from_an_account_that_serves_the_model() {
    let home = std::env::temp_dir().join(format!("agent-model-usage-{}", std::process::id()));
    let client = Client::new(&home).unwrap();
    client.reload(["a", "b"].map(|name| Account { provider: "anthropic".into(), name: name.into(), secret: Secret::ApiKey("fixture".into()) }).into());
    let model = |id: &str, account: &str| Model { provider: "anthropic".into(), id: id.into(), accounts: vec![account.into()], ..Model::default() };
    *client.catalog.write().unwrap() = vec![model("first", "a"), model("second", "b")].into();
    {
        let mut state = client.state.lock().unwrap();
        state.current.insert("anthropic".into(), "a".into());
        for (name, used) in [("a", 10.0), ("b", 70.0)] {
            state.usage.insert(format!("anthropic/{name}"), (0, Some(accounts::Usage { five_hour: None, seven_day: used, resets_at: None, windows: Vec::new(), accounts: 1 })));
        }
    }
    let used = |id: &str| client.model_usage(id).unwrap().seven_day;
    assert_eq!((used("first"), used("second")), (10.0, 70.0));
    std::fs::remove_dir_all(&home).ok();
}

#[test]
fn a_new_session_starts_by_the_usage_another_one_saved_and_keeps_its_account() {
    let home = std::env::temp_dir().join(format!("agent-start-on-{}", std::process::id()));
    let subscription = |name: &str| {
        let tokens = oauth::Tokens { access: "a".into(), refresh: "r".into(), expires: u64::MAX, account_id: Some(name.into()), enterprise: None };
        Account { provider: "anthropic".into(), name: name.into(), secret: Secret::OAuth(tokens) }
    };
    let saved = || vec![Account { provider: "anthropic".into(), name: "key".into(), secret: Secret::ApiKey("sk".into()) }, subscription("home"), subscription("work")];
    let used = |seven_day: f64| {
        let windows = vec![accounts::Window { title: "Current week (all models)".into(), used: seven_day, resets_at: Some(u64::MAX) }];
        accounts::Usage { five_hour: None, seven_day, resets_at: Some(u64::MAX), windows, accounts: 1 }
    };
    let start = |settings: &Settings| {
        let mut client = Client::new(&home).unwrap();
        // Nothing listens there: every window below comes from the shared file.
        client.anthropic_base = "http://127.0.0.1:9".into();
        client.reload(saved());
        client.configure(settings);
        client
    };
    let model = Model { provider: "anthropic".into(), id: "claude".into(), ..Model::default() };
    let next = |client: &Client| match client.choose(&model, false, &mut |_| {}).unwrap() {
        Choice::Use(account) => account.name,
        Choice::Fallback => panic!("no fallback is set"),
    };
    let mut settings = crate::settings::load(&home).unwrap();
    let other = start(&settings);
    other.keep_usage(&subscription("home"), true, |_| used(70.0));
    other.keep_usage(&subscription("work"), true, |_| used(20.0));

    assert_eq!(next(&start(&settings)), "home", "in order, with the key behind the subscriptions");
    settings.switch_at = HashMap::from([("anthropic".into(), HashMap::from([("home".into(), 60)]))]);
    assert_eq!(next(&start(&settings)), "work", "home is over a percent of its own");

    settings.switch_at.clear();
    settings.start_on = StartOn::LeastUsed;
    let session = start(&settings);
    assert_eq!(next(&session), "work");
    session.keep_usage(&subscription("work"), false, |_| used(80.0));
    assert_eq!((next(&session), next(&start(&settings))), ("work".into(), "home".into()), "only a new session moves");
    session.keep_usage(&subscription("work"), false, |_| used(91.0));
    assert_eq!(next(&session), "home");

    let report = start(&settings).usage_report();
    std::fs::remove_dir_all(&home).ok();
    let rows: Vec<_> = report.as_array().unwrap().iter().map(|row| (row["name"].as_str().unwrap(), row["next"] == true, row["windows"][0]["used"].as_f64())).collect();
    assert_eq!(rows, [("home", true, Some(70.0)), ("work", false, Some(91.0)), ("key", false, None)]);
}

#[test]
fn a_key_records_what_its_requests_cost() {
    let home = std::env::temp_dir().join(format!("agent-key-spent-{}", std::process::id()));
    let mut client = Client::new(&home).unwrap();
    let reply = "data: {\"type\":\"message_start\",\"message\":{\"id\":\"m\",\"usage\":{\"input_tokens\":1000,\"output_tokens\":0}}}\n\ndata: {\"type\":\"message_stop\"}\n\n";
    client.anthropic_base = mock_provider(&[(200, reply), (200, reply)]).0;
    client.reload(vec![Account { provider: "anthropic".into(), name: "key".into(), secret: Secret::ApiKey("sk".into()) }]);
    let price = models::Price { base: models::Rates { input: 0.001, output: 0.0, cache_read: 0.0, cache_write: 0.0 }, long_prompt: Vec::new() };
    *client.catalog.write().unwrap() = vec![Model { provider: "anthropic".into(), id: "claude".into(), price: Some(price), ..Model::default() }].into();
    for _ in 0..2 {
        client.send(&plain_request("claude", "Be brief.", "ping", 10), &AtomicBool::new(false), &mut |_| {}).unwrap();
    }
    let report = client.usage_report();
    std::fs::remove_dir_all(&home).ok();
    assert_eq!((&report[0]["spent"], &report[0]["windows"], &report[0]["next"]), (&json!(2.0), &json!([]), &json!(true)));
}

#[test]
fn an_incomplete_provider_list_keeps_the_last_complete_model_cache() {
    let home = std::env::temp_dir().join(format!("agent-cache-guard-{}", std::process::id()));
    let mut client = Client::new(&home).unwrap();
    client.ollama_base = "http://127.0.0.1:1/v1".into();
    client.openrouter_base = "http://127.0.0.1:1".into();
    let cache = home.join(".agents/cache/models.json");
    std::fs::create_dir_all(cache.parent().unwrap()).unwrap();
    let saved = models::to_cache(&[Model { provider: "openrouter".into(), id: "vendor/model".into(), ..Model::default() }]);
    std::fs::write(&cache, &saved).unwrap();
    client.reload(vec![Account { provider: "openrouter".into(), name: "fixture".into(), secret: Secret::ApiKey("fixture".into()) }]);
    let errors = client.load_catalog();
    assert!(errors.iter().any(|e| e.starts_with("openrouter: ")));
    assert_eq!(std::fs::read_to_string(cache).unwrap(), saved);
    assert!(client.load_cached_catalog("vendor/model"));
    std::fs::remove_dir_all(&home).unwrap();
}

#[test]
fn no_openrouter_key_skips_the_public_list_and_stale_cached_models() {
    let home = std::env::temp_dir().join(format!("agent-no-router-{}", std::process::id()));
    let mut client = Client::new(&home).unwrap();
    client.openrouter_base = "http://127.0.0.1:1".into();
    client.ollama_base = "http://127.0.0.1:1/v1".into();
    client.reload(vec![Account { provider: "openrouter".into(), name: "empty".into(), secret: Secret::ApiKey(" ".into()) }]);
    assert!(client.load_catalog().is_empty());
    let path = home.join(".agents/cache/models.json");
    let stale = Model { provider: "openrouter".into(), id: "vendor/model".into(), ..Model::default() };
    let env = Model { provider: "anthropic".into(), accounts: vec!["env".into()], id: "claude-x".into(), ..Model::default() };
    std::fs::write(path, models::to_cache(&[stale, env])).unwrap();
    assert!(!client.load_cached_catalog("vendor/model"));
    assert!(!client.load_cached_catalog("claude-x"));
    std::fs::remove_dir_all(&home).ok();
}

#[test]
fn the_cached_catalog_leaves_out_what_the_accounts_and_settings_no_longer_have() {
    let home = std::env::temp_dir().join(format!("agent-cache-accounts-{}", std::process::id()));
    let client = Client::new(&home).unwrap();
    client.reload(vec![Account { provider: "anthropic".into(), name: "work".into(), secret: Secret::ApiKey("sk".into()) }]);
    let provider = |name: &str| CustomProvider { name: name.into(), base_url: "http://127.0.0.1:1".into(), api_key_env: String::new(), api: CustomApi::OpenAi, models: Vec::new() };
    client.state.lock().unwrap().custom_providers = vec![provider("lab")];
    let model = |provider: &str, id: &str, accounts: &[&str]| Model { provider: provider.into(), id: id.into(), accounts: accounts.iter().map(|name| name.to_string()).collect(), ..Model::default() };
    let saved = models::to_cache(&[model("anthropic", "shared", &["work", "removed"]), model("anthropic", "lost", &["removed"]), model("lab", "lab/m", &[]), model("dropped", "dropped/m", &[])]);
    let path = home.join(".agents/cache/models.json");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, &saved).unwrap();

    assert!(!client.load_cached_catalog("lost") && !client.load_cached_catalog("dropped/m"));
    assert!(client.catalog().is_empty());
    assert!(client.load_cached_catalog("shared"));
    let catalog = client.catalog();
    assert_eq!(catalog.iter().map(|m| (m.id.as_str(), m.accounts.join(","))).collect::<Vec<_>>(), [("shared", "work".to_string()), ("lab/m", String::new())]);

    for unusable in [saved.replace(r#""cyber":[],"#, ""), saved[..saved.len() / 2].to_string()] {
        std::fs::write(&path, unusable).unwrap();
        assert!(!client.load_cached_catalog("shared"), "an older version's cache or a cut one waits for the lists");
    }
    std::fs::remove_dir_all(&home).ok();
}

#[test]
fn a_failed_list_keeps_its_accounts_models_and_an_older_listing_changes_nothing() {
    let home = std::env::temp_dir().join(format!("agent-adopt-{}", std::process::id()));
    let client = Client::new(&home).unwrap();
    let model = |provider: &str, id: &str, accounts: &[&str]| Model { provider: provider.into(), id: id.into(), accounts: accounts.iter().map(|name| name.to_string()).collect(), ..Model::default() };
    let ids = || client.catalog().iter().map(|m| format!("{} {}", m.id, m.accounts.join(","))).collect::<Vec<_>>();
    *client.catalog.write().unwrap() = vec![
        model("anthropic", "retired", &["work"]),
        model("anthropic", "shared", &["work", "home"]),
        model("anthropic", "own", &["home"]),
        model("lab", "lab/m", &[]),
        model("openai-codex", "gpt", &["work"]),
    ]
    .into();

    let errors = vec!["anthropic/home: Model list request failed (500).".to_string(), "lab: Model list request failed.".to_string()];
    let late = Listing { models: vec![model("anthropic", "logged-out", &["old"])], errors: Vec::new(), load: 1 };
    let newer = Listing { models: vec![model("anthropic", "shared", &["work"]), model("openrouter", "lab/m", &[]), model("anthropic", "new", &["work"])], errors: errors.clone(), load: 2 };
    assert_eq!(client.adopt(newer), errors);
    let adopted = ["shared work,home", "lab/m ", "new work", "own home"];
    assert_eq!(ids(), adopted);
    assert_eq!(client.catalog()[1].provider, "lab", "the direct provider wins over OpenRouter's twin");

    assert!(client.adopt(late).is_empty());
    assert_eq!(ids(), adopted);
    std::fs::remove_dir_all(&home).ok();
}

#[test]
fn turning_provider_search_off_keeps_the_query_local() {
    let home = std::env::temp_dir().join(format!("agent-local-search-{}", std::process::id()));
    let (client, requests) = threaded_client(&home, &[(200, &ended_turn("unused"))]);
    client.state.lock().unwrap().local_web_search = true;
    let req = json!({"model":"claude","tools":[{"name":"web_search","type":"web_search_20250305"}],"messages":[user("search")]});
    assert_eq!(client.send(&req, &AtomicBool::new(false), &mut |_| {}).err().unwrap(), LOCAL_SEARCH);
    assert!(requests.try_recv().is_err());
    std::fs::remove_dir_all(home).ok();
}

const CHAT_PONG: &str = "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"pong\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";

#[test]
fn saved_keys_of_a_custom_provider_come_before_its_variable_and_take_over_at_a_limit() {
    let home = std::env::temp_dir().join(format!("agent-custom-keys-{}", std::process::id()));
    let client = Client::new(&home).unwrap();
    let (base, requests) = mock_provider(&[(429, r#"{"error":{"type":"rate_limit"}}"#), (200, CHAT_PONG)]);
    // The variable is not set, so only the saved keys can answer.
    let deepseek = CustomProvider { name: "deepseek".into(), base_url: format!("{base}/v1"), api_key_env: "AGENT_TEST_UNSET_KEY".into(), api: CustomApi::OpenAi, models: Vec::new() };
    client.state.lock().unwrap().custom_providers = vec![deepseek];
    let account = |name: &str| Account { provider: "deepseek".into(), name: name.into(), secret: Secret::ApiKey(name.into()) };
    client.reload(vec![account("home"), account("work")]);
    let errors = client.load_catalog();
    let model = client.catalog().iter().find(|m| m.provider == "deepseek").cloned().unwrap();
    assert!(!errors.iter().any(|e| e.contains("deepseek")), "{errors:?}");
    assert_eq!(model.accounts, ["home", "work"]);

    let mut notices = Vec::new();
    let reply = client.send(&plain_request(&model.id, "Be brief.", "ping", 10), &AtomicBool::new(false), &mut |delta| {
        if let Delta::Notice(text) = delta {
            notices.push(text.to_string());
        }
    });
    std::fs::remove_dir_all(&home).ok();

    assert_eq!(reply.unwrap().message["content"][0]["text"], "pong");
    assert_eq!(requests.try_iter().count(), 2);
    assert_eq!(notices, ["Switched to work: home hit a rate limit"]);
    assert_eq!(client.accounts().iter().map(|a| (a.name.as_str(), a.current)).collect::<Vec<_>>(), [("home", false), ("work", true)]);
}

#[test]
fn models_named_in_settings_are_listed_without_the_key() {
    let home = std::env::temp_dir().join(format!("agent-static-models-{}", std::process::id()));
    let client = Client::new(&home).unwrap();
    let models = vec![crate::settings::CustomModel { id: "m".into(), context_window: 1000, max_tokens: 100 }];
    client.state.lock().unwrap().custom_providers =
        vec![CustomProvider { name: "gate".into(), base_url: "http://127.0.0.1:1".into(), api_key_env: "AGENT_TEST_UNSET_KEY".into(), api: CustomApi::OpenAi, models }];
    let errors = client.load_catalog();
    std::fs::remove_dir_all(&home).ok();
    assert!(client.catalog().iter().any(|m| m.id == "gate/m"), "{errors:?}");
}

#[test]
fn a_saved_key_alone_turns_a_preset_on() {
    let home = std::env::temp_dir().join(format!("agent-preset-key-{}", std::process::id()));
    let client = Client::new(&home).unwrap();
    assert!(client.custom_provider("groq").is_none());
    client.reload(vec![Account { provider: "groq".into(), name: "groq".into(), secret: Secret::ApiKey("k".into()) }]);
    let groq = client.custom_provider("groq").unwrap();
    std::fs::remove_dir_all(&home).ok();
    assert_eq!((groq.base_url.as_str(), groq.api), ("https://api.groq.com/openai/v1", CustomApi::OpenAi));
    assert!(client.custom_provider("no-such-preset").is_none());
}

#[test]
fn antigravity_accounts_come_from_their_own_file_and_never_reach_accounts_json() {
    let home = std::env::temp_dir().join(format!("agent-agy-file-{}", std::process::id()));
    std::fs::create_dir_all(home.join(".agents")).unwrap();
    // The third would hold a key itself and the last has no name: both are left out.
    let file = json!({"accounts": [{"name": "Work", "home": "/profiles/work", "personal": true}, {"name": "Key", "home": "/profiles/key", "key": "keychain:gemini"}, {"name": "raw", "key": "AIza"}, {"home": "/x"}, {"name": "agy"}]});
    std::fs::write(accounts::antigravity_path(&home), file.to_string()).unwrap();
    let client = Client::new(&home).unwrap();
    client.add(Account { provider: "groq".into(), name: "groq".into(), secret: Secret::ApiKey("k".into()) }).unwrap();
    let rows: Vec<_> = client.accounts().into_iter().map(|a| (a.provider, a.name, a.oauth)).collect();
    let saved = std::fs::read_to_string(accounts::path(&home)).unwrap();
    std::fs::write(accounts::antigravity_path(&home), json!({"enabled": false, "accounts": file["accounts"]}).to_string()).unwrap();
    // The next request already heeds the app's switch, without a sync.
    let gem = Model { id: "antigravity/gem".into(), provider: "antigravity".into(), ..Model::default() };
    let refused = client.choose(&gem, false, &mut |_| {}).err().unwrap();
    let off = client.accounts();
    let unmovable = [client.remove("antigravity", "Work"), client.move_account("antigravity", "Work", false)];
    std::fs::remove_dir_all(&home).ok();
    assert!(refused.contains("turned off"), "{refused}");
    assert!(unmovable.iter().all(|result| result.as_ref().unwrap_err().contains("Settings → Providers")), "{unmovable:?}");
    assert_eq!(off.iter().map(|a| a.provider.as_str()).collect::<Vec<_>>(), ["groq"]);

    let row = |provider: &str, name: &str, oauth| (provider.to_string(), name.to_string(), oauth);
    assert_eq!(rows, [row("antigravity", "Work", true), row("antigravity", "agy", true), row("groq", "groq", false), row("antigravity", "Key", false)]);
    assert!(!saved.contains("antigravity"), "{saved}");
}

#[test]
fn an_antigravity_account_removed_in_the_app_gets_no_further_request() {
    let home = std::env::temp_dir().join(format!("agent-agy-removed-{}", std::process::id()));
    std::fs::create_dir_all(home.join(".agents")).unwrap();
    let write = |names: &[&str]| {
        let accounts: Vec<_> = names.iter().map(|name| json!({"name": name, "home": format!("/profiles/{name}")})).collect();
        std::fs::write(accounts::antigravity_path(&home), json!({"enabled": true, "accounts": accounts}).to_string()).unwrap();
    };
    write(&["work", "home"]);
    let client = Client::new(&home).unwrap();
    let gem = Model { id: "antigravity/gem".into(), provider: "antigravity".into(), ..Model::default() };
    let next = || match client.choose(&gem, false, &mut |_| {}) {
        Ok(Choice::Use(account)) => account.name,
        _ => panic!("expected an account"),
    };
    let before = next();
    client.state.lock().unwrap().limited.insert("antigravity/work".into(), Instant::now() + LIMITED_FOR);
    write(&["home"]);
    let after = next();
    // Another profile under the name of the limited one starts without its limit, whichever path reads the file.
    client.reload_saved().unwrap();
    let limited = client.state.lock().unwrap().limited.len();
    std::fs::write(accounts::antigravity_path(&home), "{").unwrap();
    let broken = client.choose(&gem, false, &mut |_| {}).is_err();
    std::fs::remove_dir_all(&home).ok();
    assert_eq!((before.as_str(), after.as_str(), limited), ("work", "home", 0));
    assert!(broken, "a file that cannot be read may say Antigravity is off");
}

#[test]
fn a_limit_of_a_replaced_login_does_not_count_for_the_new_one() {
    let home = std::env::temp_dir().join(format!("agent-replaced-login-{}", std::process::id()));
    let client = Client::new(&home).unwrap();
    std::fs::remove_dir_all(&home).ok();
    let keyed = |key: &str| Account { provider: "groq".into(), name: "work".into(), secret: Secret::ApiKey(key.into()) };
    let signed = |access: &str, id: &str| {
        let tokens = oauth::Tokens { access: access.into(), refresh: "r".into(), expires: u64::MAX, account_id: Some(id.into()), enterprise: None };
        Account { provider: "anthropic".into(), name: "max".into(), secret: Secret::OAuth(tokens) }
    };
    let limited = || client.state.lock().unwrap().limited.len();
    client.reload(vec![keyed("new"), signed("fresh", "uuid-b")]);
    client.limit(&keyed("old"), LIMITED_FOR);
    client.limit(&signed("a", "uuid-a"), LIMITED_FOR);
    assert_eq!(limited(), 0);
    client.limit(&keyed("new"), LIMITED_FOR);
    // Tokens refreshed during the request are the same login.
    client.limit(&signed("stale", "uuid-b"), LIMITED_FOR);
    assert_eq!(limited(), 2);
    // Nor does a check that begins once the login is another one leave the new one "Checking".
    let begins = |account: &Account| checking(&mut client.state.lock().unwrap(), account);
    assert!(!begins(&keyed("old")));
    assert!(client.state.lock().unwrap().checks.is_empty());
    assert!(begins(&keyed("new")));
}

#[test]
fn only_a_spent_plan_moves_an_antigravity_turn() {
    for error in ["agy session/prompt: RESOURCE_EXHAUSTED: Quota exceeded for model", "HTTP 429", "You hit the rate limit, try again in 3h"] {
        assert!(antigravity::out_of_quota(error), "{error}");
    }
    for error in ["`agy acp` exited.", "agy session/new: Authentication required"] {
        assert!(!antigravity::out_of_quota(error), "{error}");
    }
}

#[test]
fn a_request_asks_each_model_only_for_the_effort_speed_and_access_it_lists() {
    let tokens = oauth::Tokens { access: "a".into(), refresh: "r".into(), expires: u64::MAX, account_id: None, enterprise: None };
    let account = |provider: &str, secret: Secret| Account { provider: provider.into(), name: "work".into(), secret };
    let words = |list: &[&str]| list.iter().map(|word| word.to_string()).collect::<Vec<_>>();
    let model = |efforts: &[&str], speeds: &[&str], cyber: &[&str]| Model { efforts: words(efforts), speeds: words(speeds), cyber: words(cyber), ..Model::default() };
    let request = json!({"model": "m", "output_config": {"effort": "persistent"}, "speed": "ultrafast", "cyber_access": "daybreak_blue"});
    let sent = |account: &Account, model: &Model| {
        let fitted = fit(&request, account, Some(model)).unwrap_or_else(|| request.clone());
        [&fitted["output_config"]["effort"], &fitted["speed"], &fitted["cyber_access"]].map(|value| value.as_str().unwrap_or("-").to_string())
    };

    let chatgpt = account("openai-codex", Secret::OAuth(tokens));
    assert_eq!(sent(&chatgpt, &model(&["high", "persistent"], &["fast", "ultrafast"], &["standard", "daybreak_blue"])), ["persistent", "ultrafast", "daybreak_blue"]);
    assert_eq!(sent(&chatgpt, &model(&["high", "ultra"], &["fast"], &["standard"])), ["max", "fast", "-"]);
    let key = account("openai-codex", Secret::ApiKey("sk".into()));
    assert_eq!(sent(&key, &model(&["persistent"], &[], &["daybreak_blue"])), ["persistent", "ultrafast", "-"], "only a ChatGPT login has the access programs");
    let claude = account("anthropic", Secret::ApiKey("sk".into()));
    assert_eq!(sent(&claude, &model(&["low", "high"], &[], &[]))[0], "high");
}
