//! The managed policy turns off a gateway the user switched on, also one that already runs.
// The test needs the debug build's `ADE_POLICY_FILE`.
#![cfg(debug_assertions)]
#![allow(clippy::disallowed_methods)]

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use serde_json::{Value, json};

const URL: &str = "http://127.0.0.1:9/mcp";

fn gateway(home: &Path, project: &Path) -> Child {
    Command::new(env!("CARGO_BIN_EXE_agent"))
        .args(["--mcp-gateway-stdio", "tracker"])
        .current_dir(project)
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env("ADE_POLICY_FILE", home.join("policy.json"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

fn refusal(mut child: Child) -> String {
    drop(child.stdin.take());
    let mut text = String::new();
    child.stderr.take().unwrap().read_to_string(&mut text).unwrap();
    assert!(!child.wait().unwrap().success());
    text
}

/// A home with the gateway on for one signed-in server, and a trusted project.
fn place(name: &str) -> (PathBuf, PathBuf, PathBuf) {
    let root = std::env::temp_dir().join(format!("agent-mcp-gateway-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (home, project) = (root.join("home"), root.join("work"));
    std::fs::create_dir_all(home.join(".agents/app")).unwrap();
    std::fs::create_dir_all(project.join(".git")).unwrap();
    let project = std::fs::canonicalize(&project).unwrap();
    let project = project.to_str().unwrap().strip_prefix(r"\\?\").map_or(project.clone(), Into::into);
    let save = |file: &str, value: Value| std::fs::write(home.join(file), value.to_string()).unwrap();
    save(".agents/app/settings.json", json!({"mcpGatewayEnabled": true, "mcpGatewayServers": {"tracker": URL}}));
    save(".agents/settings.json", json!({"trusted_projects": [project.to_str().unwrap()]}));
    save(".agents/mcp.json", json!({"mcpServers": {"tracker": {"url": URL}}}));
    save(".agents/mcp-auth.json", json!({URL: {"access": "a", "refresh": "r"}}));
    (root, home, project)
}

/// Whether the gateway starts and answers; else it says the policy turned it off.
fn answers(home: &Path, project: &Path) -> bool {
    let mut child = gateway(home, project);
    let _ = child.stdin.as_mut().unwrap().write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n");
    let mut reply = String::new();
    BufReader::new(child.stdout.as_mut().unwrap()).read_line(&mut reply).unwrap();
    if reply.is_empty() {
        assert!(refusal(child).contains("managed policy"));
        return false;
    }
    drop(child.stdin.take());
    let _ = child.wait();
    true
}

#[test]
fn a_remote_policy_is_read_from_the_signed_copy_the_window_saved() {
    let (root, home, project) = place("remote");
    // Made by openssl from the key pair of RFC 8032, test 1, with `limits.mcpGateway` false.
    let key = "-----BEGIN PUBLIC KEY-----\nMCowBQYDK2VwAyEA11qYAYKxCrfVS/7TyWQHOg7hcvPapiMlrwIaaPcHURo=\n-----END PUBLIC KEY-----\n";
    let token = "eyJhbGciOiJFZERTQSIsInR5cCI6ImFnZW50LW1hbmFnZWQtcG9saWN5K2p3dCJ9.eyJzY2hlbWFWZXJzaW9uIjoxLCJvcmdhbml6YXRpb24iOiJPcmNoYXJkIiwibGltaXRzIjp7Im1jcEdhdGV3YXkiOmZhbHNlfSwiYXVkIjoiaHR0cHM6Ly9pdC5leGFtcGxlLm9yZy9hZ2VudC5qd3QifQ.TFnI8WvCy1YvW4NpWbdSvSBLCSKjren63DrxdrUwCeVk-PUmeDmhBQgJMuR7GlvVAHyCbXBaQu_ITeZIyUhQAg";
    let point = |required: bool| {
        let pointer = json!({"schemaVersion": 1, "organization": "Orchard", "remote": {"url": "https://it.example.org/agent.jwt", "publicKeys": [key], "required": required}});
        std::fs::write(home.join("policy.json"), pointer.to_string()).unwrap();
    };
    let copy = home.join(".agents/app/managed-policy.jwt");
    point(true);
    assert!(!answers(&home, &project), "no copy of a required policy");
    point(false);
    assert!(answers(&home, &project), "no copy of an optional policy");
    std::fs::write(&copy, token).unwrap();
    assert!(!answers(&home, &project), "the copy turns the gateway off");
    std::fs::write(&copy, token.replace("TFnI", "TFnJ")).unwrap();
    assert!(answers(&home, &project), "an unsigned copy counts as none");
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_policy_closes_a_gateway_the_user_turned_on() {
    let (root, home, project) = place("policy");
    let mut running = gateway(&home, &project);
    let ping = |child: &mut Child| child.stdin.as_mut().unwrap().write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n").unwrap();
    ping(&mut running);
    let mut reply = String::new();
    BufReader::new(running.stdout.as_mut().unwrap()).read_line(&mut reply).unwrap();
    assert!(reply.contains("\"result\":{}"), "{reply}");

    std::fs::write(home.join("policy.json"), json!({"schemaVersion": 1, "organization": "Org", "limits": {"mcpGateway": false}}).to_string()).unwrap();
    ping(&mut running);
    assert!(refusal(running).contains("managed policy"));
    assert!(refusal(gateway(&home, &project)).contains("managed policy"));
    std::fs::remove_dir_all(&root).unwrap();
}
