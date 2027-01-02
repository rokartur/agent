//! `agent_background_wait`: the agent names background commands it waits on, and its thread shows as Waiting until
//! they end (`crate::ipc::waits`). Only for the thread that calls.

use crate::shell::AppHandle;
use ade_core::waits::Marked;
use serde::Deserialize;
use serde_json::{Value, json};

pub(crate) const TOOL: &str = "agent_background_wait";
const MOST: usize = 20;
const LONGEST: usize = 200;
const NONE_RUN: &str = "None of these IDs is running background work of this thread, so it waits on none of them. If the work already finished, read its output now. Otherwise pass the ID your tool gave you for a background command or a monitor you started.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Input {
    task_ids: Vec<String>,
    waiting: Option<bool>,
    needs_user_action: Option<bool>,
}

pub(crate) fn tool() -> Value {
    json!({
        "name": TOOL,
        "title": "Wait on background work",
        "description": "Show this thread as Waiting after your turn until the named background commands or monitors end. Call before you end a turn whose result depends on them. Not for a dev server. `waiting=false` clears.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "taskIds": {"type": "array", "items": {"type": "string", "minLength": 1, "maxLength": LONGEST}, "minItems": 1, "maxItems": MOST, "description": "The IDs your shell tool gave the commands."},
                "waiting": {"type": "boolean", "description": "Default true. False: no longer wait on them."},
                "needsUserAction": {"type": "boolean", "description": "True: only the user can finish the work, such as a sign-in. The thread then shows that it needs them."}
            },
            "required": ["taskIds"],
            "additionalProperties": false
        },
        "annotations": {"title": "Wait on background work", "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false},
        "_meta": {"anthropic/alwaysLoad": true},
    })
}

pub(crate) fn call(app: &AppHandle, session: &str, input: Value) -> Result<Value, String> {
    let Input { task_ids, waiting, needs_user_action } = parse(input)?;
    let waiting = waiting.unwrap_or(true);
    answer(crate::ipc::waits::mark(app, session, &task_ids, waiting, needs_user_action == Some(true))?, waiting)
}

fn parse(input: Value) -> Result<Input, String> {
    let input: Input = serde_json::from_value(input).map_err(|error| format!("Invalid input: {error}"))?;
    let valid = |id: &String| !id.trim().is_empty() && id.len() <= LONGEST && !id.chars().any(char::is_control);
    if input.task_ids.is_empty() || input.task_ids.len() > MOST || !input.task_ids.iter().all(valid) {
        return Err(format!("`taskIds` takes 1 to {MOST} IDs of background work."));
    }
    Ok(input)
}

fn answer(marked: Marked, waiting: bool) -> Result<Value, String> {
    if waiting && marked.matched.is_empty() {
        return Err(NONE_RUN.into());
    }
    Ok(json!({"matched": marked.matched, "unmatched": marked.unmatched}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_takes_a_few_named_ids_and_nothing_else() {
        let input = parse(json!({"taskIds": ["bt-1"], "needsUserAction": true})).unwrap();
        assert_eq!((input.task_ids, input.waiting, input.needs_user_action), (vec!["bt-1".to_string()], None, Some(true)));
        let many: Vec<String> = (0..=MOST).map(|n| n.to_string()).collect();
        for bad in [json!({}), json!({"taskIds": []}), json!({"taskIds": [" "]}), json!({"taskIds": ["a\nb"]}), json!({"taskIds": many}), json!({"taskIds": ["a"], "threadId": "other"})] {
            assert!(parse(bad.clone()).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_wait_on_nothing_that_runs_is_an_error_and_clearing_it_is_not() {
        let marked = |matched: &[&str]| Marked { matched: matched.iter().map(|id| id.to_string()).collect(), unmatched: vec!["x".into()] };
        assert_eq!(answer(marked(&[]), true), Err(NONE_RUN.into()));
        assert_eq!(answer(marked(&["a"]), true), Ok(json!({"matched": ["a"], "unmatched": ["x"]})));
        assert_eq!(answer(marked(&[]), false), Ok(json!({"matched": [], "unmatched": ["x"]})));
    }
}
