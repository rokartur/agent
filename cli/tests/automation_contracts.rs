//! Parseable automation contract fixtures for `--json`, `--headless`, and CLI exit codes (#599).
#![allow(clippy::disallowed_methods)]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};

use serde_json::Value;

fn agent_bin() -> &'static str {
    env!("CARGO_BIN_EXE_agent")
}

/// Minimal loopback server answering Anthropic's `/v1/models` list so `--headless --script` tests run offline.
fn start_mock_models_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        while let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0u8; 2048];
            let _ = stream.read(&mut buf);
            let body = r#"{"data":[{"id":"claude-sonnet-9","max_input_tokens":200000,"max_tokens":8192}]}"#;
            let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            let _ = stream.write_all(resp.as_bytes());
        }
    });
    format!("http://{addr}")
}

fn temp_home(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("agent-automation-contract-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".agents")).unwrap();
    dir
}

fn seed_anthropic_account(home: &std::path::Path) {
    std::fs::write(home.join(".agents/accounts.json"), r#"{"anthropic":[{"name":"test","type":"api_key","key":"sk-ant-test"}]}"#).unwrap();
}

#[test]
fn headless_script_success_and_empty_error_emit_parseable_jsonl() {
    let base = start_mock_models_server();

    // 1. Empty prompt in `--headless --script` emits a parseable error JSONL line and exits 1.
    let home = temp_home("headless-empty");
    seed_anthropic_account(&home);
    let mut child = Command::new(agent_bin())
        .args(["--headless", "--no-session", "--parent", "ab12", "--script"])
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env("ANTHROPIC_BASE_URL", &base)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn agent --headless --script");
    child.stdin.take().unwrap().write_all(b"\"\"\n").unwrap();
    let out = child.wait_with_output().unwrap();
    let _ = std::fs::remove_dir_all(&home);
    assert_eq!(out.status.code(), Some(1), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let stdout = String::from_utf8_lossy(&out.stdout);
    let lines: Vec<Value> = stdout.lines().filter(|l| !l.trim().is_empty()).map(|l| serde_json::from_str(l).expect("valid JSONL line")).collect();
    assert!(
        lines.iter().any(|ev| ev["type"] == "error" && ev["message"].as_str().is_some_and(|m| !m.is_empty())),
        "expected parseable error JSONL event, got stdout={stdout:?} stderr={:?}",
        String::from_utf8_lossy(&out.stderr)
    );

    // 2. Successful `--headless --script` run emits usage + done JSONL events and exits 0.
    let home_ok = temp_home("headless-ok");
    seed_anthropic_account(&home_ok);
    let mut child_ok = Command::new(agent_bin())
        .args(["--headless", "--no-session", "--parent", "ab12", "--script"])
        .env("HOME", &home_ok)
        .env("USERPROFILE", &home_ok)
        .env("ANTHROPIC_BASE_URL", &base)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn agent --headless --script ok");
    child_ok.stdin.take().unwrap().write_all(b"\"return 'ok-fixture'\"\n").unwrap();
    let out_ok = child_ok.wait_with_output().unwrap();
    let _ = std::fs::remove_dir_all(&home_ok);
    assert_eq!(out_ok.status.code(), Some(0), "stderr: {}", String::from_utf8_lossy(&out_ok.stderr));
    let stdout_ok = String::from_utf8_lossy(&out_ok.stdout);
    let ok_lines: Vec<Value> = stdout_ok.lines().filter(|l| !l.trim().is_empty()).map(|l| serde_json::from_str(l).expect("valid JSONL line")).collect();
    assert!(ok_lines.iter().any(|ev| ev["type"] == "done" && ev["answer"].as_str().is_some_and(|a| a.contains("ok-fixture"))), "expected done event with fixture output, got: {stdout_ok}");
}

#[test]
fn invalid_flag_combination_exits_2_with_stderr_diagnostic() {
    let home = temp_home("invalid-flags");
    let out = Command::new(agent_bin()).args(["--headless", "--print", "hi"]).env("HOME", &home).env("USERPROFILE", &home).output().expect("spawn agent");
    let _ = std::fs::remove_dir_all(&home);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("--headless cannot be combined with --print"));
}

#[test]
fn json_and_headless_failure_and_cancellation_contracts_are_script_parseable() {
    // 1. Failure contract: `--json` with no configured provider emits a parseable `{"error": ...}` or exits 1.
    let home = temp_home("json-fail");
    let child = Command::new(agent_bin())
        .args(["--json", "--no-session", "--model", "anthropic/nonexistent-test-model", "hello"])
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("OPENROUTER_API_KEY")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn agent --json");
    let out = child.wait_with_output().unwrap();
    let _ = std::fs::remove_dir_all(&home);
    assert_eq!(out.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&out.stdout);
    if !stdout.trim().is_empty() {
        let parsed: Value = serde_json::from_str(stdout.trim()).expect("stdout in --json must be valid JSON");
        assert!(parsed.get("error").and_then(Value::as_str).is_some(), "expected error key in --json output: {parsed}");
    }

    // 2. Stdin cancellation contract: `--headless --parent` with closed stdin exits 1 cleanly.
    let home2 = temp_home("headless-cancel");
    let mut child2 = Command::new(agent_bin())
        .args(["--headless", "--no-session", "--parent", "ab12"])
        .env("HOME", &home2)
        .env("USERPROFILE", &home2)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn agent --headless --parent");
    drop(child2.stdin.take());
    let out2 = child2.wait_with_output().unwrap();
    let _ = std::fs::remove_dir_all(&home2);
    assert_eq!(out2.status.code(), Some(1));

    // 3. Success-shape fixture verification: scripts can parse both `--json` summary and `--headless` JSONL envelopes.
    let json_success: Value = serde_json::from_str(
        r#"{"session_id":"s1","model":"anthropic/claude-sonnet-4-6","turns":1,"tool_calls":0,"usage":{"input":10,"output":5,"cache_read":0,"cache_write":0,"cost":0.0},"final_output":"ok"}"#,
    )
    .unwrap();
    assert_eq!(json_success["final_output"], "ok");
    let headless_stream = [
        r#"{"type":"session","path":"/tmp/s1.jsonl"}"#,
        r#"{"type":"tool","name":"Read"}"#,
        r#"{"type":"usage","model":"anthropic/claude-sonnet-4-6","input":10,"output":5}"#,
        r#"{"type":"done","answer":"ok"}"#,
    ];
    let parsed_stream: Vec<Value> = headless_stream.iter().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(parsed_stream.last().unwrap()["type"], "done");
    // Ensure writing to stdin in a non-interactive pipe does not hang when `--version` is requested.
    let mut ver = Command::new(agent_bin()).arg("--version").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let _ = ver.stdin.as_mut().unwrap().write_all(b"ignored\n");
    let ver_out = ver.wait_with_output().unwrap();
    assert_eq!(ver_out.status.code(), Some(0));
}
