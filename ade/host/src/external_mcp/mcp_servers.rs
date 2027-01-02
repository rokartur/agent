//! `agent_mcp_servers_read` and `agent_mcp_server_update`. A server runs any command, so a change is made for a caller
//! with full access, or for a thread whose person agreed to this very change.

use std::sync::Mutex;

use ade_core::store::Store;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::ipc::Sessions;
use crate::ipc::app_approval::{self, Reply};
use crate::pasted_keys;
use crate::shell::AppHandle;
use crate::tool_settings::{self, agent_servers};

pub(super) fn read_schema() -> Value {
    super::tools::object(json!({"projectId": {"type": "string", "description": "A project's id, from agent_project_list: list that project's own servers."}}), &[])
}

pub(super) fn update_schema() -> Value {
    let secret = json!({"type": "object", "additionalProperties": false, "properties": {"stored": {"type": "boolean", "const": true}, "secretRef": {"type": "string"}, "prefix": {"type": "string"}}});
    let value = json!({"anyOf": [{"type": "string"}, secret]});
    let values = json!({"type": "object", "additionalProperties": value});
    let server = json!({"type": ["object", "null"], "additionalProperties": false, "properties": {
        "enabled": {"type": "boolean"},
        "command": {"type": "string"},
        "args": {"type": "array", "maxItems": 64, "items": value},
        "cwd": {"type": "string"},
        "env": values,
        "eager": {"type": "boolean", "description": "Start with every thread instead of at the first use of a tool."},
        "url": value,
        "headers": values,
        "oauth": {"type": "object", "additionalProperties": false, "required": ["clientId"], "properties": {"clientId": {"type": "string"}, "clientSecret": value}}
    }});
    super::tools::object(json!({"projectId": {"type": "string", "description": "Change this project's own server."}, "name": {"type": "string", "maxLength": 48}, "server": server}), &["name"])
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Read {
    pub project_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Update {
    pub project_id: Option<String>,
    name: String,
    /// None removes the server.
    server: Option<agent_servers::Server>,
    asker: Asker,
}

/// Who asks, as client access says it: the thread, if it is one, and the loosest mode it may use, empty for full access.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Asker {
    thread: String,
    max_mode: String,
}

pub(crate) fn read(asked: &Read) -> Result<Value, String> {
    agent_servers::listed(&tool_settings::home()?, tool_settings::project_dir(asked.project_id.as_deref())?.as_deref())
}

pub(crate) fn update(app: &AppHandle, asked: Update) -> Result<Value, String> {
    let store = app.state::<Mutex<Store>>();
    let full = {
        let store = store.lock().unwrap();
        if store.locked(&["mcp_servers"]) {
            return Err(store.policy.manages("MCP servers"));
        }
        asked.asker.max_mode.is_empty() && (store.policy.max_mode.is_empty() || ade_core::event::mode_within("full-access", &store.policy.max_mode))
    };
    let (home, project) = (tool_settings::home()?, tool_settings::project_dir(asked.project_id.as_deref())?);
    let thread = asked.asker.thread.as_str();
    let secret = |path: &str| {
        if thread.is_empty() {
            return Err("A `secretRef` can only be used from a thread of this computer.".to_string());
        }
        pasted_keys::read(&pasted_keys::root_for(&store, thread)?, path).map_err(|_| "That `secretRef` names no secret. Ask for it again with request_secret.".into())
    };
    let plan = agent_servers::plan(&home, project.as_deref(), &asked.name, asked.server, &secret)?;
    permit(full, || {
        let sessions = app.state::<Sessions>();
        if thread.is_empty() || !app_approval::can_ask(&sessions, thread) {
            return Reply::Unavailable;
        }
        let tool = json!({"title": "MCP server approval", "kind": "execute", "rawInput": {"command": plan.line}, "_meta": {"ade": {"mcpServer": asked.name}}});
        app_approval::ask(&sessions, thread, &plan.title, tool)
    })?;
    plan.apply(&home, project.as_deref())?;
    agent_servers::listed(&home, project.as_deref())
}

fn permit(full: bool, ask: impl FnOnce() -> Reply) -> Result<(), String> {
    if full {
        return Ok(());
    }
    let refused = match ask() {
        Reply::Allowed => return Ok(()),
        Reply::Declined => "The person declined this change. Nothing was saved; do not ask for it again unless they want it.",
        Reply::Unanswered => "Nobody answered before the turn ended. Nothing was saved.",
        Reply::Unavailable => "An MCP server runs any command, so a change needs full access or a yes from the person in a running thread. Nothing was saved.",
    };
    Err(refused.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_needs_full_access_or_a_yes() {
        assert!(permit(true, || panic!("full access is not asked")).is_ok());
        assert!(permit(false, || Reply::Allowed).is_ok());
        for reply in [Reply::Declined, Reply::Unanswered, Reply::Unavailable] {
            assert!(permit(false, || reply).unwrap_err().contains("Nothing was saved"), "{reply:?}");
        }
    }

    #[test]
    fn the_caller_is_only_who_client_access_says() {
        let asked = |value: Value| serde_json::from_value::<Update>(value).is_ok();
        assert!(asked(json!({"name": "a", "server": null, "asker": {"thread": "s1", "max_mode": "ask"}})));
        assert!(!asked(json!({"name": "a", "server": null})));
        assert!(!asked(json!({"name": "a", "server": null, "asker": {"thread": "s1", "max_mode": "ask"}, "approved": true})));
    }
}
