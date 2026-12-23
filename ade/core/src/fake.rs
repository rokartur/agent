//! A stand-in ACP agent for the benches and tests: `ade --fake-agent`. It streams `ADE_FAKE_CHUNKS` text chunks
//! (default 3) at `ADE_FAKE_RATE` per second (default 200) for each prompt, and holds a prompt whose text is `hold`
//! until it is cancelled. `session/resume` keeps the session id it was given; `session/load` replays one prompt, `hello`.
//! Each prompt is echoed back as a `user_message_chunk`, as some agents do. `ADE_FAKE_MODELS`, a comma list, gives it a
//! model picker on the first of them. `ADE_FAKE_SWITCHES=1` adds Claude Code's fast mode and ultracode switches, both off.
//! `ADE_FAKE_MODES`, a comma list, gives it a permission mode picker on the first of them, also when it is resumed.
//! `ADE_FAKE_COMMANDS`, a comma list, is sent as its slash commands once a session starts, each described as "Runs <name>".
//! `ADE_FAKE_REPLY` is the whole reply to each prompt, as one chunk.
//! `ADE_FAKE_DUMP`, a directory, gets `<pid>.json` with the agent's environment and the method and params of its
//! `session/new`, `session/resume` or `session/load`.

use std::io::{BufRead, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

/// Benchmarks must not reuse a previous store, even if the OS recycles a PID.
/// Keep the guard until the window exits so its children share the same home.
pub fn bench_home() -> tempfile::TempDir {
    tempfile::Builder::new().prefix("ade-bench-").tempdir().expect("a private benchmark directory")
}

#[test]
fn benchmark_homes_are_distinct_and_leave_other_runs_alone() {
    let a = bench_home();
    let marker = a.path().join("marker");
    std::fs::write(&marker, b"existing").unwrap();
    let b = bench_home();
    assert_ne!(a.path(), b.path());
    assert!(!b.path().join("marker").exists());
    drop(b);
    assert_eq!(std::fs::read(marker).unwrap(), b"existing");
}

pub fn run() {
    let out = Arc::new(Mutex::new(std::io::stdout()));
    let cancelled = Arc::new(AtomicBool::new(false));
    let reply = std::env::var("ADE_FAKE_REPLY").ok();
    let chunks = if reply.is_some() { 1 } else { env_number("ADE_FAKE_CHUNKS", 3) };
    let pause = Duration::from_secs_f64(1. / env_number("ADE_FAKE_RATE", 200) as f64);
    let models = std::env::var("ADE_FAKE_MODELS").unwrap_or_default();
    let switches = std::env::var_os("ADE_FAKE_SWITCHES").is_some();
    let modes = std::env::var("ADE_FAKE_MODES").unwrap_or_default();
    // Each picker's id and current value, the model first.
    let mut current = vec![("model".to_string(), models.split(',').next().unwrap_or_default().to_string())];
    if switches {
        current.extend([("fast".to_string(), "off".to_string()), ("ultracode".to_string(), "off".to_string())]);
    }
    if !modes.is_empty() {
        current.push(("mode".to_string(), modes.split(',').next().unwrap_or_default().to_string()));
    }
    let pickers = |current: &[(String, String)]| {
        let mut pickers = Vec::new();
        let choices_of = |list: &str| -> Vec<Value> { list.split(',').filter(|value| !value.is_empty()).map(|value| json!({"value": value, "name": value})).collect() };
        let choices = choices_of(&models);
        for (id, value) in current {
            let picker = match id.as_str() {
                "model" if choices.is_empty() => continue,
                "model" => json!({"id": id, "name": "Model", "category": "model", "type": "select", "currentValue": value, "options": choices}),
                "mode" => json!({"id": id, "name": "Permission mode", "category": "mode", "type": "select", "currentValue": value, "options": choices_of(&modes)}),
                "fast" => {
                    json!({"id": id, "name": "Fast mode", "category": "speed", "type": "select", "currentValue": value, "options": [{"value": "off", "name": "Off"}, {"value": "on", "name": "On"}]})
                }
                _ => {
                    json!({"id": id, "name": "Ultracode", "category": "model_config", "type": "select", "currentValue": value, "options": [{"value": "on", "name": "On"}, {"value": "off", "name": "Off"}]})
                }
            };
            pickers.push(picker);
        }
        Value::Array(pickers)
    };
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
        let id = message["id"].clone();
        let params = &message["params"];
        let method = message["method"].as_str().unwrap_or_default();
        // Tests read what a fake agent was started with and asked for: `<pid>.json` in `ADE_FAKE_DUMP`.
        if let Some(dir) = std::env::var_os("ADE_FAKE_DUMP").filter(|_| ["session/new", "session/resume", "session/load"].contains(&method)) {
            let env: serde_json::Map<String, Value> = std::env::vars().map(|(key, value)| (key, Value::String(value))).collect();
            let _ = std::fs::write(std::path::Path::new(&dir).join(format!("{}.json", std::process::id())), json!({"env": env, "method": method, "params": params}).to_string());
        }
        let result = match method {
            "initialize" => json!({
                "protocolVersion": 1,
                "agentCapabilities": {"loadSession": true, "sessionCapabilities": {"resume": {}, "close": {}}},
                "agentInfo": {"name": "fake", "version": "0.0.0"},
            }),
            "session/new" => {
                let session = format!("fake-{}", std::process::id());
                let commands: Vec<Value> = std::env::var("ADE_FAKE_COMMANDS")
                    .unwrap_or_default()
                    .split(',')
                    .filter(|name| !name.is_empty())
                    .map(|name| json!({"name": name, "description": format!("Runs {name}")}))
                    .collect();
                if !commands.is_empty() {
                    let update = json!({"sessionUpdate": "available_commands_update", "availableCommands": commands});
                    write(&out, &json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": update}}));
                }
                json!({"sessionId": session, "configOptions": pickers(&current)})
            }
            "session/set_config_option" => {
                if let Some((_, value)) = current.iter_mut().find(|(id, _)| params["configId"] == id.as_str()) {
                    *value = params["value"].as_str().unwrap_or_default().to_string();
                }
                json!({"configOptions": pickers(&current)})
            }
            "session/resume" if !modes.is_empty() => json!({"sessionId": params["sessionId"], "configOptions": pickers(&current)}),
            "session/resume" => json!({"sessionId": params["sessionId"]}),
            "session/load" => {
                let update = json!({"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": "hello"}});
                write(&out, &json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": params["sessionId"], "update": update}}));
                json!({})
            }
            "session/cancel" => {
                cancelled.store(true, Ordering::Relaxed);
                continue;
            }
            "session/prompt" => {
                let hold = params["prompt"][0]["text"] == "hold";
                let (out, cancelled, session, reply) = (out.clone(), cancelled.clone(), params["sessionId"].clone(), reply.clone());
                cancelled.store(false, Ordering::Relaxed);
                let echo = json!({"sessionUpdate": "user_message_chunk", "content": params["prompt"][0]});
                write(&out, &json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": echo}}));
                std::thread::spawn(move || {
                    let mut sent = 0;
                    while !cancelled.load(Ordering::Relaxed) && (hold || sent < chunks) {
                        if !hold {
                            // A paragraph every 20 chunks, as a real reply has; one 2000-chunk paragraph relays out whole each frame.
                            let end = if sent % 20 == 19 { "\n\n" } else { " " };
                            let text = reply.clone().unwrap_or_else(|| format!("chunk {sent}{end}"));
                            let update = json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}});
                            write(&out, &json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": update}}));
                            sent += 1;
                        }
                        std::thread::sleep(pause);
                    }
                    let reason = if cancelled.load(Ordering::Relaxed) { "cancelled" } else { "end_turn" };
                    write(&out, &json!({"jsonrpc": "2.0", "id": id, "result": {"stopReason": reason}}));
                });
                continue;
            }
            _ if id.is_null() => continue,
            _ => Value::Null,
        };
        write(&out, &json!({"jsonrpc": "2.0", "id": id, "result": result}));
    }
}

fn write(out: &Mutex<std::io::Stdout>, message: &Value) {
    let mut out = out.lock().unwrap();
    let _ = writeln!(out, "{message}").and_then(|()| out.flush());
}

fn env_number(name: &str, default: u64) -> u64 {
    std::env::var(name).ok().and_then(|value| value.parse().ok()).unwrap_or(default)
}

/// The fake agent as a command a unit test can start: the test binary itself, running only its `fake::tests::agent`.
/// A crate whose tests call this defines that test too, as `ade`'s `main.rs` does.
#[cfg(any(test, feature = "test-support"))]
pub fn command() -> Vec<String> {
    let exe = std::env::current_exe().unwrap().to_string_lossy().into_owned();
    ["env", "ADE_FAKE_AGENT=1", &exe, "fake::tests::agent", "--exact", "--quiet"].map(String::from).to_vec()
}

#[cfg(test)]
mod tests {
    /// Only runs as the fake agent of `command`; libtest writes its own lines to stdout, which the reader skips.
    #[test]
    fn agent() {
        if std::env::var_os("ADE_FAKE_AGENT").is_some() {
            super::run();
            std::process::exit(0);
        }
    }
}
