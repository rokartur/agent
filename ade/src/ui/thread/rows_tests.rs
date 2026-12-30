//! `thread.test.ts`.

use serde_json::{Value, json};

use super::*;

pub fn event(value: Value) -> Event {
    serde_json::from_value(value.clone()).unwrap_or_else(|error| panic!("{error}: {value}"))
}

pub fn user(text: &str) -> Value {
    json!({"type": "user", "text": text, "attachments": []})
}

pub fn text(text: &str) -> Value {
    json!({"type": "agent_text", "text": text})
}

pub fn start() -> Value {
    json!({"type": "turn_start"})
}

pub fn end(reason: &str) -> Value {
    json!({"type": "turn_end", "stop_reason": reason, "tokens": null})
}
