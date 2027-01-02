//! `agent_worktree_handoff` and `agent_worktree_status`: an agent moves its own thread to a new git worktree, or asks
//! where the thread works. No tool here names another thread, and no outside app is offered them.

use std::path::Path;
use std::sync::Mutex;

use crate::shell::AppHandle;
use crate::worktrees::handoff::Handoff;
use ade_core::store::{SessionMeta, Store};
use serde::Deserialize;
use serde_json::{Value, json};

const HANDOFF: &str = "agent_worktree_handoff";
const STATUS: &str = "agent_worktree_status";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Input {
    branch: String,
    base_ref: Option<String>,
    start_from_origin: Option<bool>,
    run_setup_script: Option<bool>,
}

pub(crate) fn tools() -> Vec<Value> {
    vec![
        json!({
            "name": HANDOFF,
            "title": "Hand off thread to a git worktree",
            "description": "Move THIS thread to a new git worktree and branch; `git worktree add` does not. Call last in your turn: your process and its background commands end with it, and the next turn resumes the task there. Uncommitted changes stay in the old folder. Already in a worktree: use `git worktree add`. Deleting the thread keeps the worktree.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "branch": {"type": "string", "minLength": 1, "maxLength": 200, "description": "The new branch."},
                    "baseRef": {"type": "string", "minLength": 1, "maxLength": 200, "description": "Default: the project's start point, else its checked-out branch."},
                    "startFromOrigin": {"type": "boolean", "description": "True: fetch, start from the remote ref; check `startedFromOrigin`. Default: the user's setting."},
                    "runSetupScript": {"type": "boolean", "description": "Default true. Only a script the user approved runs, and only with Full access."}
                },
                "required": ["branch"],
                "additionalProperties": false
            },
            "annotations": {"title": "Hand off thread to a git worktree", "readOnlyHint": false, "destructiveHint": true, "idempotentHint": false, "openWorldHint": false},
        }),
        json!({
            "name": STATUS,
            "title": "Get thread worktree status",
            "description": "Report this thread's worktree: attached or not, path, branch, project root, and the `startFromOrigin` default. Check before `agent_worktree_handoff`.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false},
            "annotations": {"title": "Get thread worktree status", "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false},
        }),
    ]
}

/// `mode` is the calling thread's own: below Full access no script and no hook of the repository runs.
pub(crate) fn call(app: &AppHandle, meta: &SessionMeta, tool: &str, input: Value, mode: &str) -> Result<Value, String> {
    if tool == STATUS {
        return Ok(status(&app.state::<Mutex<Store>>().lock().unwrap(), meta));
    }
    if mode == "plan" {
        return Err("A thread in plan mode only reads. Ask the user to change its mode first.".into());
    }
    let full_access = mode == "full-access";
    let asked = parse(input)?;
    movable(&app.state::<Mutex<Store>>().lock().unwrap(), meta)?;
    let (base, setup) = (asked.base_ref.unwrap_or_default(), asked.run_setup_script.unwrap_or(true));
    let handoff = Handoff { branch: asked.branch, base, from_origin: asked.start_from_origin, setup, full_access };
    let moved = crate::ipc::worktree_move::hand_off(app, meta, handoff)?;
    let limited = if full_access { "" } else { " Setup scripts and git hooks of the project do not run for a thread below Full access." };
    Ok(json!({
        "worktreePath": moved.worktree.path,
        "branch": moved.worktree.branch,
        "baseRef": moved.base,
        "startedFromOrigin": moved.from_origin,
        "setupScript": {"status": moved.setup},
        "continuation": {"status": "scheduled"},
        "note": format!("Handoff recorded. End your turn now: anything else you do still happens in the old folder. The follow-up runs in the worktree and picks up the conversation. The worktree stays after the thread is deleted.{limited}"),
    }))
}

fn parse(input: Value) -> Result<Input, String> {
    let asked: Input = serde_json::from_value(input).map_err(|error| format!("Invalid input: {error}"))?;
    if asked.branch.len() > 200 || asked.base_ref.as_ref().is_some_and(|base| base.is_empty() || base.len() > 200) {
        return Err("`branch` and `baseRef` take 1 to 200 characters.".into());
    }
    Ok(asked)
}

fn movable(store: &Store, meta: &SessionMeta) -> Result<(), String> {
    if ade_core::sidebar::in_worktree(meta, &store.root) {
        return Err(format!("This thread is already in the worktree {}. To work on another branch, use `git worktree add` or start a thread of its own.", meta.cwd));
    }
    if Path::new(&meta.cwd).starts_with(ade_core::workspace::scratch_root(&store.root)) {
        return Err("This thread belongs to no project, so there is no repository to make a worktree of.".into());
    }
    Ok(())
}

fn status(store: &Store, meta: &SessionMeta) -> Value {
    let attached = ade_core::sidebar::in_worktree(meta, &store.root);
    json!({
        "attached": attached,
        "worktreePath": attached.then_some(&meta.cwd),
        "branch": ade_core::workspace::branch(Path::new(&meta.cwd)),
        "projectWorkspaceRoot": meta.project(),
        "defaultStartFromOrigin": store.settings(Some(meta.project())).new_worktrees_start_from_origin,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_handoff_names_a_branch_and_never_another_thread_or_folder() {
        let asked = parse(json!({"branch": "feat/x", "baseRef": "main", "runSetupScript": false})).unwrap();
        assert_eq!((asked.branch.as_str(), asked.base_ref.as_deref(), asked.run_setup_script, asked.start_from_origin), ("feat/x", Some("main"), Some(false), None));
        for bad in [json!({}), json!({"branch": 1}), json!({"branch": "b", "baseRef": ""}), json!({"branch": "b", "threadId": "t"}), json!({"branch": "b".repeat(201)})] {
            assert!(parse(bad.clone()).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_thread_in_a_worktree_is_told_why_it_cannot_move_and_its_status_says_where_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let local = SessionMeta { id: "s".into(), cwd: "/code/app".into(), ..Default::default() };
        assert_eq!(movable(&store, &local), Ok(()));
        assert_eq!((status(&store, &local)["attached"].clone(), status(&store, &local)["worktreePath"].clone()), (json!(false), Value::Null));
        let attached = SessionMeta { cwd: "/trees/s".into(), project: "/code/app".into(), ..local.clone() };
        assert!(movable(&store, &attached).unwrap_err().contains("already in the worktree /trees/s"));
        assert_eq!(status(&store, &attached)["worktreePath"], "/trees/s");
        assert_eq!(status(&store, &attached)["projectWorkspaceRoot"], "/code/app");
        let root = ade_core::workspace::scratch_root(&store.root);
        let scratch = SessionMeta { cwd: root.join("1").to_string_lossy().into_owned(), project: root.to_string_lossy().into_owned(), ..local };
        assert!(movable(&store, &scratch).unwrap_err().contains("no project"));
    }
}
