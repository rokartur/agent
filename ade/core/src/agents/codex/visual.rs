//! One ADE-owned dynamic tool. An external MCP server, even if it uses the same
//! name, goes through elicitation and cannot consult or change these decisions.
use super::{Event, PermissionOption, Rpc, State, Value, json};
use crate::store::{edit_guard, read_json, write_json};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const TOOL: &str = "ade_html_render";

#[derive(Clone, Debug, PartialEq)]
pub struct Policy {
    root: PathBuf,
    project: String,
    account: String,
}
impl Policy {
    pub fn new(root: &Path, project: &str, account: &str) -> Option<Self> {
        let path = Path::new(project);
        if !path.is_absolute() || !path.is_dir() {
            return None;
        }
        Some(Self { root: root.into(), project: crate::workspace::canonicalize(path).ok()?.to_str()?.into(), account: account.into() })
    }

    fn approvals(&self, edit: Option<bool>) -> Result<Vec<String>, String> {
        let path = self.root.join("codex-html-render-approvals-v1.json");
        let _guard = edit.map(|_| edit_guard(&path)).transpose()?;
        if path.is_symlink() {
            return Err("Use a regular file for project approvals.".into());
        }
        let mut list: BTreeSet<(String, String)> = read_json(&path)?.unwrap_or_default();
        if let Some(grant) = edit {
            let key = (self.project.clone(), self.account.clone());
            if grant {
                list.insert(key);
            } else {
                list.remove(&key);
            }
            write_json(&path, &json!(list))?;
        }
        Ok(list.into_iter().filter_map(|(project, account)| (project == self.project).then_some(account)).collect())
    }

    // Settings can only narrow permissions. Grants require an active card.
    pub fn settings(root: &Path, project: &str, revoke: Option<String>) -> Result<Vec<String>, String> {
        let Some(policy) = Self::new(root, project, revoke.as_deref().unwrap_or_default()) else { return Ok(vec![]) };
        policy.approvals(revoke.map(|_| false))
    }
}

pub(super) fn spec() -> Value {
    json!({"type":"function","name":TOOL,"description":"Display a self-contained HTML visual in this chat. No external resources.","deferLoading":false,
        "inputSchema":{"type":"object","properties":{"html":{"type":"string","maxLength":49152}},"required":["html"],"additionalProperties":false}})
}

fn input<'a>(state: &'a State, p: &'a Value, turn: Option<&str>) -> Option<(&'a Policy, &'a str)> {
    let policy = state.visual.as_ref()?;
    let args = &p["arguments"];
    let html = args["html"].as_str()?;
    if state.supervised.load(super::Ordering::Acquire)
        || p["tool"] != TOOL
        || !p["namespace"].is_null()
        || p["threadId"].as_str()? != state.thread.get()?
        || p["turnId"].as_str()? != turn?
        || p["callId"].as_str()?.is_empty()
        || args.as_object()?.len() != 1
        || html.trim().is_empty()
        || html.len() > 48 << 10
        || args["html"].to_string().len() > (48 << 10) + 2
    {
        return None;
    }
    Some((policy, html))
}

fn reply(ok: bool) -> Value {
    let text = if ok { "Displayed the visual in this chat." } else { "The visual was not allowed." };
    json!({"success":ok,"contentItems":[{"type":"inputText","text":text}]})
}

fn render(html: &str) -> Event {
    Event::AgentHtml { uri: "ade-visual://reply/index.html".into(), html: html.into() }
}

pub(super) fn request(rpc: &Rpc, state: &State, id: &Value, p: &Value) -> Option<Event> {
    let active = state.visual_turn.lock().unwrap();
    let Some((policy, html)) = input(state, p, active.as_deref()) else {
        let _ = rpc.respond(id, Ok(reply(false)));
        return None;
    };
    if policy.approvals(None).is_ok_and(|list| list.contains(&policy.account)) {
        let _ = rpc.respond(id, Ok(reply(true)));
        return Some(render(html));
    }
    let mut options = super::approval_options("Always allow in this project");
    options[1] = PermissionOption { id: "allow_project".into(), kind: "allow_project".into(), name: "Always allow in this project".into() };
    state.asked.lock().unwrap().insert(id.to_string(), ("item/tool/call".into(), p.clone()));
    Some(Event::Permission { request: id.clone(), title: format!("Codex · Display HTML in chat · {}", policy.project), options, tool: json!({"toolCallId":p["callId"],"rawInput":p["arguments"]}) })
}

pub(super) fn answer(rpc: &Rpc, state: &State, id: &Value, p: &Value, answer: &Value) -> Result<(), String> {
    let active = state.visual_turn.lock().unwrap();
    let outcome = &answer["outcome"];
    let option = outcome["optionId"].as_str().unwrap_or_default();
    if outcome["outcome"] == "selected"
        && matches!(option, "accept" | "allow_project")
        && let Some((policy, html)) = input(state, p, active.as_deref())
    {
        if option == "allow_project"
            && let Err(error) = policy.approvals(Some(true))
        {
            state.asked.lock().unwrap().insert(id.to_string(), ("item/tool/call".into(), p.clone()));
            return Err(error);
        }
        state.events.send_blocking(render(html)).map_err(|_| "The chat closed.")?;
        return rpc.respond(id, Ok(reply(true)));
    }
    rpc.respond(id, Ok(reply(false)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_registered_visual_in_the_current_turn_can_use_the_project_grant() {
        let dir = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let root = dir.path();
        let project = root.to_str().unwrap();
        let policy = Policy::new(root, project, "a").unwrap();
        policy.approvals(Some(true)).unwrap();
        assert_eq!(Policy::settings(root, project, None).unwrap(), ["a"]);
        assert!(Policy::settings(root, other.path().to_str().unwrap(), None).unwrap().is_empty());
        assert_eq!(Policy::settings(root, project, Some("b".into())).unwrap(), ["a"]);
        Policy::settings(root, project, Some("a".into())).unwrap();
        assert!(policy.approvals(None).unwrap().is_empty());
        let (mut state, _) = State::new(async_channel::unbounded().0);
        state.thread.set("t".into()).unwrap();
        let p = json!({"threadId":"t","turnId":"x","tool":TOOL,"callId":"id","arguments":{"html":"<p>Hi</p>"}});
        assert!(input(&state, &p, Some("x")).is_none());
        state.visual = Some(policy);
        assert!(input(&state, &p, Some("x")).is_some());
        assert!(input(&state, &p, Some("y")).is_none());
        for (field, val) in [
            ("threadId", json!("child")),
            ("tool", json!("html_render")),
            ("namespace", json!("mcp")),
            ("arguments", json!({"html":"hi","path":"x"})),
            ("arguments", json!({"html":" ".repeat(60000)})),
        ] {
            let mut bad = p.clone();
            bad[field] = val;
            assert!(input(&state, &bad, Some("x")).is_none());
        }
    }
}
