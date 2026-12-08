//! A stand-in ACP agent for the benches and tests: `ade --fake-agent`. It streams `ADE_FAKE_CHUNKS` text chunks
//! (default 3) at `ADE_FAKE_RATE` per second (default 200) for each prompt, and holds a prompt whose text is `hold`
//! until it is cancelled. `session/resume` keeps the session id it was given; `session/load` replays one prompt, `hello`.
//! Each prompt is echoed back as a `user_message_chunk`, as some agents do.

use std::io::{BufRead, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

pub fn run() {
    let out = Arc::new(Mutex::new(std::io::stdout()));
    let cancelled = Arc::new(AtomicBool::new(false));
    let chunks = env_number("ADE_FAKE_CHUNKS", 3);
    let pause = Duration::from_secs_f64(1. / env_number("ADE_FAKE_RATE", 200) as f64);
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
        let id = message["id"].clone();
        let params = &message["params"];
        let result = match message["method"].as_str().unwrap_or_default() {
            "initialize" => json!({
                "protocolVersion": 1,
                "agentCapabilities": {"loadSession": true, "sessionCapabilities": {"resume": {}, "close": {}}},
                "agentInfo": {"name": "fake", "version": "0.0.0"},
            }),
            "session/new" => json!({"sessionId": format!("fake-{}", std::process::id())}),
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
                let (out, cancelled, session) = (out.clone(), cancelled.clone(), params["sessionId"].clone());
                cancelled.store(false, Ordering::Relaxed);
                let echo = json!({"sessionUpdate": "user_message_chunk", "content": params["prompt"][0]});
                write(&out, &json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": echo}}));
                std::thread::spawn(move || {
                    let mut sent = 0;
                    while !cancelled.load(Ordering::Relaxed) && (hold || sent < chunks) {
                        if !hold {
                            // A paragraph every 20 chunks, as a real reply has; one 2000-chunk paragraph relays out whole each frame.
                            let end = if sent % 20 == 19 { "\n\n" } else { " " };
                            let update = json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": format!("chunk {sent}{end}")}});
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

/// The fake agent as a command a unit test can start: the test binary itself, running only `agent` below.
#[cfg(test)]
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
