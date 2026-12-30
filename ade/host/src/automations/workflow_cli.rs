//! Commands on the existing local desktop control socket. Only the engine writes
//! its files. The caller never supplies an executable, runtime mode or project.
use super::{
    Automations, Inner,
    model::{Run, RunStatus},
    workflows::file_name as file,
};
use crate::shell::AppHandle;
use ade_core::store::now_ms;
use serde_json::{Value, json};

pub(crate) fn workflow_request(app: &AppHandle, args: &[String]) -> Result<Value, String> {
    let automations = app.try_state::<Automations>().ok_or("Workflows are not ready.")?;
    let result = execute(&automations.inner, args);
    if result.is_ok() {
        automations.changed(app)
    }
    result
}

fn flag<'a>(args: &'a [String], key: &str) -> Option<&'a str> {
    args.as_chunks::<2>().0.iter().find(|pair| pair[0] == key).map(|pair| pair[1].as_str())
}
fn options(args: &[String], allowed: &[&str]) -> Result<(), String> {
    let mut keys = std::collections::BTreeSet::new();
    if !args.len().is_multiple_of(2) || args.as_chunks::<2>().0.iter().any(|p| !allowed.contains(&p[0].as_str()) || !keys.insert(&p[0]) || p[1].trim().is_empty()) {
        return Err("Invalid or repeated workflow flag. Run workflow --help.".into());
    }
    Ok(())
}
fn parse(raw: &str) -> Result<Value, String> {
    serde_json::from_str(raw).map_err(|e| format!("Expected JSON: {e}"))
}
pub(crate) const TOOL: &str = "workflow";

/// The commands as a tool of a session's agent.
pub(crate) fn tool() -> Value {
    json!({
        "name": TOOL,
        "description": "Manage durable workflow runs of Agent, by command line words in args. Load the durable-workflows skill first. start NAME [--input JSON] [--key KEY] | list [--status S] [--tag T] [--subject ID] | show RUN | resume RUN | cancel RUN [--reason TEXT] | questions [--kind K] | signal JSON (--run RUN --wait NAME | --workflow NAME --channel C) | withdraw --run RUN --wait NAME | hooks | store list [PREFIX] | store set KEY JSON | store delete KEY. A question of a run is the user's to answer: signal an answer only when the user gave it. Changes need a session with full access.",
        "inputSchema": {"type": "object", "properties": {"args": {"type": "array", "items": {"type": "string"}, "minItems": 1, "maxItems": 16}}, "required": ["args"], "additionalProperties": false},
        "annotations": {"title": "Workflow runs", "readOnlyHint": false, "destructiveHint": true, "idempotentHint": false, "openWorldHint": true},
    })
}

/// Runs the tool for a session's agent. A run works in the user's default permission mode, which may be looser than
/// the session's, so without full access (`limited`) it only looks.
pub(crate) fn call(app: &AppHandle, input: &Value, limited: bool) -> Result<Value, String> {
    let args: Vec<String> = serde_json::from_value(input["args"].clone()).map_err(|_| "Pass args, a list of words.")?;
    if limited && !looks(&args) {
        return Err("A workflow does not run in this session's permission mode. Without full access this session can only list and show runs.".into());
    }
    workflow_request(app, &args)
}

/// Whether the command changes nothing and tells no secret address.
fn looks(args: &[String]) -> bool {
    matches!(args.first().map(String::as_str), Some("list" | "show" | "questions")) || matches!(args, [store, list, ..] if store == "store" && list == "list")
}

/// Whether the `summary` of a run has this tag and is about this subject.
pub(super) fn about(run: &Value, tag: Option<&str>, subject: Option<&str>) -> bool {
    tag.is_none_or(|value| run["tags"].as_array().is_some_and(|tags| tags.iter().any(|tag| tag == value)))
        && subject.is_none_or(|value| run["subject"] == value || run["subject"]["id"] == value || run["subject"]["url"] == value)
}

pub(super) fn summary(run: &Run) -> Value {
    let state = run.checkpoint.as_ref().unwrap_or(&Value::Null);
    json!({"id":run.id,"title":run.title,"status":run.status,"workflow":run.workflow,"tags":state["tags"],"subject":state["subject"],"wait":state["name"],"session":run.session,"key":run.key,"detail":run.error.as_ref().or(run.reason.as_ref()),"createdAt":run.created_at,"endedAt":run.ended_at})
}
fn execute(inner: &Inner, args: &[String]) -> Result<Value, String> {
    let engine = &inner.engine;
    if !engine.settings().workflows {
        return Err("Turn on Workflows in Settings → Labs.".into());
    }
    let Some((cmd, args)) = args.split_first() else { return Err("Missing workflow command.".into()) };
    let now = now_ms();
    let find = |id: &str| engine.runs(None, true).into_iter().find(|r| r.id == id).ok_or("No such workflow run.".to_string());
    match (cmd.as_str(), args) {
        ("start", [name, flags @ ..]) => {
            options(flags, &["--input", "--key"])?;
            let raw = flag(flags, "--input").unwrap_or("null");
            parse(raw)?;
            let run = engine.start_workflow(&file(name)?, raw, flag(flags, "--key").map(String::from), "", vec![], now)?;
            Ok(summary(&run))
        }
        ("list", flags) => {
            options(flags, &["--status", "--tag", "--subject"])?;
            let runs = engine
                .runs(None, true)
                .iter()
                .map(summary)
                .filter(|run| flag(flags, "--status").is_none_or(|value| run["status"] == value) && about(run, flag(flags, "--tag"), flag(flags, "--subject")))
                .collect::<Vec<_>>();
            Ok(json!(runs))
        }
        ("show", [id]) => Ok(json!(find(id)?)),
        ("questions", flags) => {
            options(flags, &["--kind"])?;
            Ok(Value::Array(
                engine
                    .runs(None, true)
                    .into_iter()
                    .filter(|r| r.status == RunStatus::Waiting)
                    .filter_map(|r| {
                        let q = r.question.filter(|q| q.answered_at.is_none() && flag(flags, "--kind").is_none_or(|v| q.kind.as_deref() == Some(v)))?;
                        Some(json!({"run":r.id,"question":q}))
                    })
                    .collect(),
            ))
        }
        ("resume", [id]) => {
            find(id)?;
            engine.resume(id)?;
            Ok(summary(&find(id)?))
        }
        ("cancel", [id, flags @ ..]) => {
            options(flags, &["--reason"])?;
            find(id)?;
            engine.cancel(inner.host()?, id, flag(flags, "--reason"), now)?;
            Ok(summary(&find(id)?))
        }
        ("signal", _) | ("withdraw", _) => {
            let (value, flags) = if cmd == "signal" {
                let Some((value, flags)) = args.split_first() else { return Err("Missing signal value.".into()) };
                (Some(parse(value)?), flags)
            } else {
                (None, args)
            };
            if let (Some(payload), Some(name), Some(channel)) = (&value, flag(flags, "--workflow"), flag(flags, "--channel")) {
                options(flags, &["--workflow", "--channel"])?;
                engine.workflow_signal(&file(name)?, channel, payload.clone(), now)?;
                return Ok(json!({"accepted":true}));
            }
            options(flags, &["--run", "--wait", "--reason"])?;
            let id = flag(flags, "--run").ok_or("Missing --run.")?;
            let name = flag(flags, "--wait").ok_or("Missing --wait.")?;
            let run = find(id)?;
            if run.checkpoint.as_ref().is_some_and(|s| s["wait"].is_object()) {
                engine.workflow_wake(id, name, value.ok_or("Only questions may be withdrawn.")?)?;
            } else {
                if run.question.as_ref().is_none_or(|q| q.id != name) {
                    return Err("This question is no longer open.".into());
                }
                let choice = value.as_ref().map(|value| value["choice"].as_str().ok_or("Expected a choice.")).transpose()?;
                let reason = value.as_ref().and_then(|v| v["reason"].as_str()).or_else(|| flag(flags, "--reason"));
                engine.answer(inner.host()?, id, choice, reason, now)?;
            }
            Ok(json!({"accepted":true}))
        }
        ("store", [sub, prefix @ ..]) if sub == "list" && prefix.len() < 2 => {
            let mut store = engine.workflow_store(&Value::Null)?;
            if let (Some(prefix), Some(entries)) = (prefix.first(), store.as_object_mut()) {
                entries.retain(|key, _| key.starts_with(prefix));
            }
            Ok(store)
        }
        ("store", [sub, key, value]) if sub == "set" && !key.trim().is_empty() => engine.workflow_store(&json!({key: {"value": parse(value)?}})),
        ("store", [sub, key]) if sub == "delete" => engine.workflow_store(&json!({key: null})),
        ("hooks", []) => {
            let view = engine.view(inner.listener_view(), now)?;
            if let Some(denial) = view.webhook_denial {
                return Err(denial);
            }
            if !view.settings.webhooks {
                return Err("Webhook tasks are disabled.".into());
            }
            let mut hooks = Vec::new();
            for entry in view.tasks.iter().filter(|entry| entry.task.workflow.is_some() && entry.task.trigger.is_webhook()) {
                let address = engine.webhook_address(&entry.task.id, view.listener.origin.as_deref())?;
                hooks.push(json!({"workflow":entry.task.workflow,"task":entry.task.id,"path":address.path,"url":address.url}));
            }
            Ok(json!(hooks))
        }
        _ => Err("Unknown workflow command or missing arguments. Run workflow --help.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_limited_session_only_looks() {
        let looks = |words: &str| looks(&words.split(' ').map(String::from).collect::<Vec<_>>());
        assert!(["list --status paused", "show r1", "questions", "store list a"].into_iter().all(looks));
        assert!(!["start a", "resume r1", "cancel r1", "signal 1", "withdraw", "store set a 1", "store delete a", "store", "hooks", ""].into_iter().any(looks));
    }
}
