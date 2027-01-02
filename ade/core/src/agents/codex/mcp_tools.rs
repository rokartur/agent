//! Codex's questions whether an MCP server may run a tool, and the tools a project always allows. Codex keeps its own
//! "always" in config.toml, which does not hold the servers Agent hands it, so Agent remembers those itself.

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Event, Launch, PermissionOption, Rpc, State, text};
use crate::store::{edit_turn, read_json, write_json};

/// A tool its project allows without a question, for the threads of one Codex account.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Approval {
    pub account: String,
    pub server: String,
    pub tool: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Policy {
    file: PathBuf,
    project: String,
    account: String,
}

impl Policy {
    pub fn new(root: &Path, project: &str, account: &str) -> Option<Self> {
        let path = Path::new(project);
        if !path.is_absolute() || !path.is_dir() {
            return None;
        }
        let project = crate::workspace::canonicalize(path).ok()?.to_str()?.into();
        Some(Self { file: root.join("codex-mcp-tool-approvals-v1.json"), project, account: account.into() })
    }

    /// The tools the project allows, and, with `revoke`, only after those are taken back.
    pub fn settings(root: &Path, project: &str, revoke: &[Approval]) -> Result<Vec<Approval>, String> {
        let Some(policy) = Self::new(root, project, "") else { return Ok(vec![]) };
        if !revoke.is_empty() {
            policy.change(|granted| granted.retain(|(project, approval)| *project != policy.project || !revoke.contains(approval)))?;
        }
        Ok(policy.read()?.into_iter().filter_map(|(project, approval)| (project == policy.project).then_some(approval)).collect())
    }

    fn read(&self) -> Result<BTreeSet<(String, Approval)>, String> {
        if self.file.is_symlink() {
            return Err("Use a regular file for project approvals.".into());
        }
        Ok(read_json(&self.file)?.unwrap_or_default())
    }

    fn change(&self, edit: impl FnOnce(&mut BTreeSet<(String, Approval)>)) -> Result<(), String> {
        let _guard = edit_turn(&self.file)?;
        let mut granted = self.read()?;
        edit(&mut granted);
        write_json(&self.file, &json!(granted))
    }

    fn key(&self, server: &str, tool: &str) -> (String, Approval) {
        (self.project.clone(), Approval { account: self.account.clone(), server: server.into(), tool: tool.into() })
    }
}

/// What the reader thread needs to answer for the person: the project's grants and the servers they can be for.
#[derive(Default)]
pub(super) struct Approvals {
    policy: Option<Policy>,
    own: HashSet<String>,
}

impl Approvals {
    pub(super) fn new(launch: &Launch) -> Self {
        let own = launch.codex_mcp_gateways.iter().filter_map(|server| server["name"].as_str().map(String::from)).collect();
        Self { policy: launch.codex_mcp_approvals.clone(), own }
    }
}

fn is_tool_call(params: &Value) -> bool {
    let fields = &params["requestedSchema"]["properties"];
    params["mode"] == "form" && params["_meta"]["codex_approval_kind"] == "mcp_tool_call" && (fields.is_null() || fields.as_object().is_some_and(|fields| fields.is_empty()))
}

/// The policy with the key of the asked tool, when the project can allow it: only a server Agent itself handed to
/// Codex, and never where the organization requires a review.
fn project_grant<'a>(state: &'a State, params: &Value) -> Option<(&'a Policy, (String, Approval))> {
    let policy = state.mcp_approvals.policy.as_ref()?;
    let (server, tool) = (params["serverName"].as_str()?, params["_meta"]["tool_name"].as_str()?);
    let named = (1..=128).contains(&tool.len()) && tool.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'));
    if state.supervised.load(Ordering::Acquire) || !state.mcp_approvals.own.contains(server) || !named {
        return None;
    }
    Some((policy, policy.key(server, tool)))
}

fn options(state: &State, params: &Value) -> Vec<PermissionOption> {
    let option = |id: &str, name: &str, kind: &str| PermissionOption { id: id.into(), name: name.into(), kind: kind.into() };
    let persists = |scope: &str| params["_meta"]["persist"].as_array().is_some_and(|scopes| scopes.iter().any(|each| each == scope));
    let mut options = vec![option("accept", "Approve", "allow_once")];
    if persists("session") {
        options.push(option("session", "Always allow this session", "allow_always"));
    }
    if project_grant(state, params).is_some() {
        options.push(option("allow_project", "Always allow in this project", "allow_project"));
    } else if persists("always") && !state.mcp_approvals.own.contains(params["serverName"].as_str().unwrap_or_default()) {
        options.push(option("always", "Always allow", "allow_always"));
    }
    options.push(option("decline", "Decline", "reject_once"));
    options
}

/// The card for a tool call Codex asks about, `Ok(None)` when the project allows the tool and Codex already has its
/// answer. `Err` is any other form.
pub(super) fn request(rpc: &Rpc, state: &State, id: &Value, params: &Value) -> Result<Option<Event>, ()> {
    if !is_tool_call(params) {
        return Err(());
    }
    if let Some((policy, key)) = project_grant(state, params)
        && policy.read().is_ok_and(|granted| granted.contains(&key))
    {
        let _ = rpc.respond(id, Ok(accept(None)));
        return Ok(None);
    }
    let tool = json!({"server": params["serverName"], "title": params["_meta"]["tool_name"]});
    Ok(Some(Event::Permission { request: id.clone(), title: text(&params["message"]), options: options(state, params), tool }))
}

/// Codex's result for the person's answer; `None` when the question was another form.
pub(super) fn answer(state: &State, params: &Value, answer: &Value) -> Option<Value> {
    if !is_tool_call(params) {
        return None;
    }
    let picked = answer["outcome"]["optionId"].as_str().filter(|_| answer["outcome"]["outcome"] == "selected").unwrap_or_default();
    if !options(state, params).iter().any(|option| option.id == picked) {
        return Some(json!({"action": "cancel"}));
    }
    Some(match picked {
        "decline" => json!({"action": "decline"}),
        "session" | "always" => accept(Some(picked)),
        "allow_project" => {
            if let Some((policy, key)) = project_grant(state, params)
                && policy.change(|granted| _ = granted.insert(key)).is_err()
            {
                let text = format!("Approved {} for this call only. Agent couldn't save the project approval and will ask again next time.", text(&params["_meta"]["tool_name"]));
                let _ = state.events.try_send(Event::Notice { text });
            }
            accept(None)
        }
        _ => accept(None),
    })
}

fn accept(persist: Option<&str>) -> Value {
    let mut result = json!({"action": "accept", "content": {}});
    if let Some(persist) = persist {
        result["_meta"] = json!({"persist": persist});
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(policy: Option<Policy>) -> (State, async_channel::Receiver<Event>) {
        let (events, received) = async_channel::unbounded();
        let (mut state, _) = State::new(events);
        state.mcp_approvals = Approvals { policy, own: HashSet::from(["ade-browser".to_string()]) };
        (state, received)
    }

    fn call(server: &str, tool: &str) -> Value {
        json!({"threadId": "t", "turnId": "x", "serverName": server, "mode": "form", "message": format!("Allow the {server} MCP server to run tool \"{tool}\"?"),
            "_meta": {"codex_approval_kind": "mcp_tool_call", "tool_name": tool, "persist": ["session", "always"]}, "requestedSchema": {"type": "object", "properties": {}}})
    }

    fn pick(option: &str) -> Value {
        json!({"outcome": {"outcome": "selected", "optionId": option}})
    }

    fn remembered(state: &State, params: &Value) -> bool {
        project_grant(state, params).is_some_and(|(policy, key)| policy.read().unwrap().contains(&key))
    }

    fn ids(state: &State, params: &Value) -> Vec<String> {
        options(state, params).into_iter().map(|option| option.id).collect()
    }

    #[test]
    fn a_project_grant_holds_for_its_tool_and_project_until_it_is_revoked() {
        let (root, here, there) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let policy = |project: &tempfile::TempDir, account: &str| Policy::new(root.path(), project.path().to_str().unwrap(), account);
        let (first, _) = state(policy(&here, "work"));
        let open = call("ade-browser", "browser_open");
        assert!(!remembered(&first, &open));
        assert_eq!(answer(&first, &open, &pick("allow_project")), Some(json!({"action": "accept", "content": {}})));

        // A new state is Codex started again.
        let (again, _) = state(policy(&here, "work"));
        assert!(remembered(&again, &open));
        assert!(!remembered(&again, &call("ade-browser", "browser_click")));
        assert!(!remembered(&again, &call("github", "browser_open")));
        assert!(!remembered(&state(policy(&there, "work")).0, &open));
        assert!(!remembered(&state(policy(&here, "private")).0, &open));
        again.supervised.store(true, Ordering::Release);
        assert!(!remembered(&again, &open));
        again.supervised.store(false, Ordering::Release);

        let project = here.path().to_str().unwrap();
        let saved = Approval { account: "work".into(), server: "ade-browser".into(), tool: "browser_open".into() };
        assert_eq!(Policy::settings(root.path(), project, &[]).unwrap(), std::slice::from_ref(&saved));
        assert!(Policy::settings(root.path(), there.path().to_str().unwrap(), std::slice::from_ref(&saved)).unwrap().is_empty());
        assert!(remembered(&again, &open));
        assert!(Policy::settings(root.path(), project, &[saved]).unwrap().is_empty());
        assert!(!remembered(&again, &open));
    }

    #[test]
    fn a_remembered_tool_is_answered_without_a_card() {
        let (root, project) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (state, _) = state(Policy::new(root.path(), project.path().to_str().unwrap(), ""));
        let program = if cfg!(windows) { ["cmd", "/c", "more"].map(String::from).to_vec() } else { vec!["cat".to_string()] };
        let (rpc, _stdout) = Rpc::spawn(&program, project.path().to_str().unwrap(), &[]).unwrap();
        let open = call("ade-browser", "browser_open");
        let Ok(Some(Event::Permission { title, options, .. })) = request(&rpc, &state, &json!(1), &open) else { panic!("no card") };
        assert!(title.contains("browser_open"));
        assert_eq!(options.iter().map(|option| option.id.as_str()).collect::<Vec<_>>(), ["accept", "session", "allow_project", "decline"]);
        answer(&state, &open, &pick("allow_project")).unwrap();
        assert!(matches!(request(&rpc, &state, &json!(2), &open), Ok(None)));
        rpc.kill();
    }

    #[test]
    fn a_users_own_server_keeps_codexs_answers_and_nothing_else_is_granted() {
        let (root, project) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (state, _) = state(Policy::new(root.path(), project.path().to_str().unwrap(), ""));
        let foreign = call("github", "create_issue");
        assert_eq!(ids(&state, &foreign), ["accept", "session", "always", "decline"]);
        assert_eq!(answer(&state, &foreign, &pick("always")).unwrap()["_meta"]["persist"], "always");
        assert_eq!(answer(&state, &foreign, &pick("session")).unwrap()["_meta"]["persist"], "session");
        for (picked, action) in [("allow_project", "cancel"), ("nonsense", "cancel"), ("decline", "decline"), ("accept", "accept")] {
            assert_eq!(answer(&state, &foreign, &pick(picked)).unwrap()["action"], action, "{picked}");
        }
        assert_eq!(answer(&state, &foreign, &json!({"outcome": {"outcome": "cancelled"}})).unwrap()["action"], "cancel");
        let mut form = foreign;
        form["requestedSchema"]["properties"] = json!({"name": {"type": "string"}});
        assert_eq!(answer(&state, &form, &pick("accept")), None);
    }

    #[test]
    fn an_unsaved_grant_allows_one_call_and_says_so() {
        let (root, project) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        std::fs::create_dir(root.path().join("codex-mcp-tool-approvals-v1.json")).unwrap();
        let (state, events) = state(Policy::new(root.path(), project.path().to_str().unwrap(), ""));
        assert_eq!(answer(&state, &call("ade-browser", "browser_open"), &pick("allow_project")).unwrap()["action"], "accept");
        assert!(matches!(events.try_recv(), Ok(Event::Notice { text }) if text.contains("for this call only")));
    }
}
