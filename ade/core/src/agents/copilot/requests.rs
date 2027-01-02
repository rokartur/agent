//! What Copilot asks the user: approvals, forms, a single question and a plan to accept, and the answers as it takes them.

use serde_json::{Value, json};

use super::super::rpc::FIELD_ORDER;
use super::text;
use crate::event::{Event, PermissionOption};

/// Marks an answer as the user's own, which Copilot's review otherwise does not count as consent.
pub(super) fn by_the_user() -> Value {
    json!({"source": "human_response", "responseCapability": "interactive", "surface": "sdk", "outcome": "prompted_user"})
}

// Without a reason Copilot treats a refusal as Stop and abandons the turn.
const DECLINED: &str = "The user declined this action.";
const KEEP_PLANNING: &str = "The user did not accept this plan. Do not start on it. End your turn and wait for their next message.";
const TYPED: &str = "answer_typed";

/// A request that waits for the user.
pub(super) enum Asked {
    Permission {
        id: String,
        /// What "for the session" would allow; None when Copilot cannot remember the answer.
        grant: Option<Value>,
        /// The tool call and the request, when the same call asks again for the command itself once its paths are allowed.
        path: Option<(String, String)>,
    },
    Form {
        id: String,
        /// The form asks for no field, so it was shown as an approval.
        consent: bool,
    },
    /// A request of the server to the client: it is answered under its JSON-RPC id.
    Question {
        rpc: Value,
        choices: Vec<String>,
    },
    Plan {
        rpc: Value,
        call: String,
        action: &'static str,
    },
}

/// How a permission request is settled without the user, or that it is theirs.
#[derive(Debug, PartialEq)]
pub(super) enum Verdict {
    /// The access the user picked covers it.
    Allow,
    /// Copilot's own review allowed it, which is recorded as such.
    Reviewed,
    Ask {
        human: bool,
    },
}

/// Copilot says in `approvalPolicy` whether the client may approve by itself. An older CLI sends none: then nothing a
/// company manages, or that leaves the sandbox, is approved here.
pub(super) fn verdict(data: &Value, ours: bool) -> Verdict {
    let (request, policy) = (&data["permissionRequest"], &data["approvalPolicy"]);
    let (host, reviewed) = if policy.is_object() {
        (policy["hostAutoApprovalAllowed"] == true, policy["canAcceptAssistedApproval"] == true)
    } else {
        (request["managedApprovalRequired"] != true && request["requestSandboxBypass"] != true, false)
    };
    match (host, reviewed) {
        (true, _) if ours => Verdict::Allow,
        (_, true) => Verdict::Reviewed,
        (host, _) => Verdict::Ask { human: !host },
    }
}

pub(super) fn allowed_once() -> Value {
    json!({"kind": "approve-once"})
}

/// The approval row for `permission.requested`, under the request id `key`.
pub(super) fn permission(key: &str, data: &Value, human: bool) -> (Event, Option<Value>) {
    let (request, prompt) = (&data["permissionRequest"], &data["promptRequest"]);
    let (title, reason, grant) = describe(prompt);
    // Company policy and leaving the sandbox are asked about every time.
    let grant = grant.filter(|_| !human);
    let review = &data["assistedApprovalAssessment"];
    let reasons = [escalation(request).as_deref(), review["rationale"].as_str().filter(|_| review["status"] == "completed"), reason.as_deref()]
        .into_iter()
        .flatten()
        .map(str::trim)
        .filter(|reason| !reason.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let kind = match (prompt["kind"].as_str(), prompt["accessKind"].as_str()) {
        (Some("commands"), _) | (Some("path"), Some("shell")) => "execute",
        (Some("write"), _) | (Some("path"), Some("write")) => "edit",
        (Some("read" | "path"), _) => "read",
        (Some("url"), _) => "fetch",
        _ => "other",
    };
    let mut tool = json!({"toolCallId": request["toolCallId"], "kind": kind});
    if let Some(command) = prompt["fullCommandText"].as_str() {
        tool["rawInput"] = json!({"command": command});
    }
    if let Some(diff) = request["diff"].as_str().filter(|_| request["kind"] == "write") {
        let (old, new) = super::super::codex::hunk_texts(diff);
        tool["content"] = json!([{"type": "diff", "path": prompt["fileName"], "oldText": old, "newText": new}]);
    }
    let title = if reasons.is_empty() { title } else { format!("{title}\n{reasons}") };
    (Event::Permission { request: key.into(), title, options: options(grant.is_some()), tool }, grant)
}

fn options(session: bool) -> Vec<PermissionOption> {
    let option = |id: &str, name: &str, kind: &str| PermissionOption { id: id.into(), name: name.into(), kind: kind.into() };
    let mut options = vec![option("accept", "Allow", "allow_once"), option("decline", "Deny", "reject_once")];
    if session {
        options.insert(1, option("acceptForSession", "Allow for the session", "allow_always"));
    }
    options
}

/// The title of an approval, why Copilot asks, and what an answer for the whole session would be.
fn describe(prompt: &Value) -> (String, Option<String>, Option<Value>) {
    let said = |key: &str| prompt[key].as_str().map(str::to_string);
    let approval = |approval: Value| Some(json!({"kind": "approve-for-session", "approval": approval}));
    match prompt["kind"].as_str().unwrap_or_default() {
        "commands" => {
            let identifiers = prompt["commandIdentifiers"].as_array().filter(|list| !list.is_empty() && prompt["canOfferSessionApproval"] == true);
            (format!("Run {}", text(&prompt["fullCommandText"])), said("warning").or(said("intention")), identifiers.and_then(|list| approval(json!({"kind": "commands", "commandIdentifiers": list}))))
        }
        "write" => (format!("Edit {}", text(&prompt["fileName"])), said("intention"), approval(json!({"kind": "write"})).filter(|_| prompt["canOfferSessionApproval"] == true)),
        "read" => (format!("Read {}", text(&prompt["path"])), said("intention"), approval(json!({"kind": "read"}))),
        "path" => {
            let paths: Vec<&str> = prompt["paths"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            let doing = if prompt["accessKind"] == "write" { "Write" } else { "Use" };
            let grant = match prompt["readOnlyDirectories"].as_array().filter(|list| !list.is_empty()) {
                Some(directories) => json!({"kind": "approve-read-only-for-session", "directories": directories}),
                None => json!({"kind": "approve-for-session"}),
            };
            (format!("{doing} {}", paths.join(", ")), said("intention").or(Some("Outside this workspace".into())), Some(grant))
        }
        "mcp" => {
            let server = said("serverDisplayName").unwrap_or_else(|| text(&prompt["serverName"]));
            let tool = said("toolTitle").filter(|title| !title.is_empty()).unwrap_or_else(|| text(&prompt["toolName"]));
            (format!("{server}: {tool}"), None, approval(json!({"kind": "mcp", "serverName": prompt["serverName"], "toolName": prompt["toolName"]})))
        }
        "url" => {
            let address = text(&prompt["url"]);
            let domain = url::Url::parse(&address).ok().and_then(|url| url.host_str().map(str::to_string));
            let reason = said("redirectedFrom").map(|from| format!("Redirected from {from}")).or(said("intention"));
            (format!("Open {address}"), reason, domain.map(|domain| json!({"kind": "approve-for-session", "domain": domain})))
        }
        "memory" => (format!("Remember: {}", text(&prompt["fact"])), said("reason"), approval(json!({"kind": "memory"}))),
        "custom-tool" => (text(&prompt["toolName"]), said("toolDescription"), approval(json!({"kind": "custom-tool", "toolName": prompt["toolName"]}))),
        "hook" => (text(&prompt["toolName"]), said("hookMessage"), None),
        "workflow" => (format!("{} workflow: {}", if prompt["operation"] == "run" { "Run" } else { "Save" }, text(&prompt["name"])), said("description"), None),
        "extension-management" => (["Copilot extension".to_string(), text(&prompt["operation"]), text(&prompt["extensionName"])].join(" ").trim().to_string(), None, None),
        "extension-launch" => (format!("Start Copilot extension: {}", text(&prompt["extensionName"])), Some(list(&prompt["capabilities"])), None),
        "extension-env-access" => (format!("Share environment variables with Copilot extension: {}", text(&prompt["extensionName"])), Some(list(&prompt["environmentVariables"])), None),
        _ => ("GitHub Copilot asks for permission".into(), None, None),
    }
}

fn list(values: &Value) -> String {
    values.as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")
}

/// Only the raw request says so for file reads and writes.
fn escalation(request: &Value) -> Option<String> {
    if request["requestSandboxBypass"] != true {
        return None;
    }
    let what = if request["requestSandboxPermissive"] == true { "Lifts the sandbox's file and process limits." } else { "Runs outside the sandbox." };
    Some([what, request["requestSandboxBypassReason"].as_str().unwrap_or_default()].join(" ").trim().to_string())
}

/// Copilot's result for the option the user picked; None when the request was cancelled, as by Stop.
pub(super) fn permission_result(answer: &Value, grant: Option<Value>) -> Option<Value> {
    Some(match answer["outcome"]["optionId"].as_str()? {
        "accept" => allowed_once(),
        "acceptForSession" => grant.unwrap_or_else(allowed_once),
        _ => json!({"kind": "reject", "feedback": DECLINED}),
    })
}

/// A form the agent or an MCP server asks with. One without fields, or a page to open, is a yes or no. None when there is
/// nothing to show.
pub(super) fn form(key: &str, data: &Value) -> Option<(Event, bool)> {
    let message = text(&data["message"]);
    let fields = data["requestedSchema"]["properties"].as_object();
    if data["mode"] != "url" && fields.is_some_and(|fields| !fields.is_empty()) {
        return Some((Event::Question { request: key.into(), message, schema: data["requestedSchema"].clone() }, false));
    }
    let url = data["url"].as_str();
    if data["mode"] == "url" && !url.is_some_and(|url| url.starts_with("https://") || url.starts_with("http://")) {
        return None;
    }
    let source = data["elicitationSource"].as_str().map(|source| format!("{source}: ")).unwrap_or_default();
    let title = format!("{source}{message}{}", url.map(|url| format!("\n{url}")).unwrap_or_default());
    Some((Event::Permission { request: key.into(), title, options: options(false), tool: json!({"toolCallId": data["toolCallId"], "kind": "other"}) }, true))
}

pub(super) fn form_result(answer: &Value, consent: bool) -> Value {
    if consent {
        return match answer["outcome"]["optionId"].as_str() {
            Some("accept") => json!({"action": "accept", "content": {}}),
            Some(_) => json!({"action": "decline"}),
            None => json!({"action": "cancel"}),
        };
    }
    match answer["action"].as_str() {
        Some("accept") => json!({"action": "accept", "content": answer["content"]}),
        Some("decline") => json!({"action": "decline"}),
        _ => json!({"action": "cancel"}),
    }
}

/// `userInput.request`, one question with choices, a typed answer or both.
pub(super) fn question(key: &str, params: &Value) -> (Event, Vec<String>) {
    let choices: Vec<String> = params["choices"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|choice| !choice.trim().is_empty()).map(str::to_string).collect();
    let asked = params["question"].as_str().map(str::trim).filter(|asked| !asked.is_empty()).unwrap_or("GitHub Copilot needs your input").to_string();
    let mut properties = json!({"answer": {"type": "string", "title": "Question", "description": asked}});
    if !choices.is_empty() {
        properties["answer"]["oneOf"] = choices.iter().map(|choice| json!({"const": choice, "title": choice})).collect();
        if params["allowFreeform"] != false {
            properties[TYPED] = json!({"type": "string"});
        }
    }
    (Event::Question { request: key.into(), message: asked, schema: json!({"type": "object", "properties": properties, (FIELD_ORDER): ["answer"]}) }, choices)
}

pub(super) fn question_result(answer: &Value, choices: &[String]) -> Value {
    if answer["action"] != "accept" {
        return json!({"answer": "The user skipped this question.", "wasFreeform": true, "decisionContext": by_the_user()});
    }
    let given: Vec<&str> = ["answer", TYPED].into_iter().filter_map(|field| answer["content"][field].as_str()).map(str::trim).filter(|given| !given.is_empty()).collect();
    let given = given.join(", ");
    json!({"wasFreeform": !choices.contains(&given), "answer": given, "decisionContext": by_the_user()})
}

/// `exitPlanMode.request`: the row with the plan, and the approval to start on it.
pub(super) fn plan(key: &str, call: &str, params: &Value) -> [Event; 2] {
    let plan = params["planContent"].as_str().map(str::trim).filter(|plan| !plan.is_empty()).or(params["summary"].as_str()).unwrap_or_default();
    let (title, input) = ("Ready to code?", json!({"plan": plan}));
    let option = |id: &str, name: &str, kind: &str| PermissionOption { id: id.into(), name: name.into(), kind: kind.into() };
    [
        Event::ToolCall {
            id: call.into(),
            title: title.into(),
            kind: "switch_mode".into(),
            status: "in_progress".into(),
            input: input.clone(),
            content: Vec::new(),
            locations: Vec::new(),
            parent: String::new(),
        },
        Event::Permission {
            request: key.into(),
            title: title.into(),
            options: vec![option("accept", "Yes, start on the plan", "allow_once"), option("decline", "No, keep planning", "reject_once")],
            tool: json!({"toolCallId": call, "kind": "switch_mode", "title": title, "rawInput": input}),
        },
    ]
}

/// The way out of plan mode that gives the agent no more rights: never Copilot's autopilot.
pub(super) fn plan_action(params: &Value) -> &'static str {
    let offered = |wanted: &str| params["actions"].as_array().is_some_and(|actions| actions.iter().any(|action| action == wanted));
    if !offered("interactive") && offered("exit_only") { "exit_only" } else { "interactive" }
}

pub(super) fn plan_result(answer: &Value, action: &str) -> Value {
    if answer["outcome"]["optionId"] != "accept" {
        return json!({"approved": false, "feedback": KEEP_PLANNING});
    }
    json!({"approved": true, "selectedAction": action, "decisionContext": by_the_user()})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picked(option: &str) -> Value {
        json!({"outcome": {"outcome": "selected", "optionId": option}})
    }

    #[test]
    fn only_copilots_policy_or_its_review_answers_for_the_user() {
        let request = |request: Value, policy: Value| json!({"permissionRequest": request, "approvalPolicy": policy});
        let allowed = json!({"hostAutoApprovalAllowed": true});
        assert_eq!(verdict(&request(json!({}), allowed.clone()), true), Verdict::Allow);
        assert_eq!(verdict(&request(json!({}), allowed), false), Verdict::Ask { human: false });
        assert_eq!(verdict(&request(json!({}), json!({"canAcceptAssistedApproval": true})), false), Verdict::Reviewed);
        assert_eq!(verdict(&request(json!({}), json!({})), true), Verdict::Ask { human: true }, "a policy that allows nothing");
        assert_eq!(verdict(&request(json!({}), Value::Null), true), Verdict::Allow, "an older CLI");
        for managed in ["managedApprovalRequired", "requestSandboxBypass"] {
            assert_eq!(verdict(&request(json!({managed: true}), Value::Null), true), Verdict::Ask { human: true }, "{managed}");
        }
    }

    #[test]
    fn an_approval_offers_the_session_only_where_copilot_can_remember_it() {
        let data = json!({"permissionRequest": {"toolCallId": "c", "kind": "shell"}, "promptRequest": {"kind": "commands", "fullCommandText": "git push", "commandIdentifiers": ["git"], "canOfferSessionApproval": true, "intention": "Push"}});
        let (event, grant) = permission("k", &data, false);
        let Event::Permission { title, options, tool, .. } = event else { panic!() };
        assert_eq!((title.as_str(), options.len()), ("Run git push\nPush", 3));
        assert_eq!(tool, json!({"toolCallId": "c", "kind": "execute", "rawInput": {"command": "git push"}}));
        assert_eq!(permission_result(&picked("acceptForSession"), grant).unwrap(), json!({"kind": "approve-for-session", "approval": {"kind": "commands", "commandIdentifiers": ["git"]}}));
        assert_eq!(permission_result(&picked("decline"), None).unwrap()["kind"], "reject");
        assert_eq!(permission_result(&json!({"outcome": {"outcome": "cancelled"}}), None), None);

        let bypass = json!({"permissionRequest": {"requestSandboxBypass": true, "requestSandboxBypassReason": "It needs the network."}, "promptRequest": data["promptRequest"]});
        let (event, grant) = permission("k", &bypass, true);
        assert!(grant.is_none(), "leaving the sandbox is asked about every time");
        assert!(matches!(event, Event::Permission { title, options, .. } if title.contains("Runs outside the sandbox. It needs the network.") && options.len() == 2));

        let url = json!({"promptRequest": {"kind": "url", "url": "https://docs.rs/x"}});
        assert_eq!(permission("k", &url, false).1.unwrap(), json!({"kind": "approve-for-session", "domain": "docs.rs"}));
        let write = json!({"permissionRequest": {"kind": "write", "diff": "@@ -1 +1 @@\n-a\n+b\n"}, "promptRequest": {"kind": "write", "fileName": "/r/a"}});
        assert!(matches!(permission("k", &write, false).0, Event::Permission { tool, options, .. } if tool["content"][0]["newText"] == "b\n" && options.len() == 2));
    }

    #[test]
    fn a_form_goes_back_as_its_fields_and_one_without_fields_as_consent() {
        let (event, consent) = form("k", &json!({"message": "Which?", "requestedSchema": {"properties": {"size": {"type": "string"}}}})).unwrap();
        assert!(matches!(event, Event::Question { .. }) && !consent);
        assert_eq!(form_result(&json!({"action": "accept", "content": {"size": "L"}}), false), json!({"action": "accept", "content": {"size": "L"}}));
        assert_eq!(form_result(&json!({"action": "cancel"}), false), json!({"action": "cancel"}));
        let (event, consent) = form("k", &json!({"message": "Sign in", "mode": "url", "url": "https://x.dev/login", "elicitationSource": "x"})).unwrap();
        assert!(consent && matches!(event, Event::Permission { title, .. } if title == "x: Sign in\nhttps://x.dev/login"));
        assert_eq!(form_result(&picked("accept"), true)["action"], "accept");
        assert!(form("k", &json!({"message": "Open", "mode": "url", "url": "file:///etc/passwd"})).is_none());
    }

    #[test]
    fn a_question_keeps_the_choice_apart_from_a_typed_answer() {
        let (event, choices) = question("k", &json!({"question": "Which?", "choices": ["a", "b", " "]}));
        assert!(matches!(event, Event::Question { schema, .. } if schema["properties"][TYPED].is_object() && schema["properties"]["answer"]["oneOf"].as_array().unwrap().len() == 2));
        assert_eq!(question_result(&json!({"action": "accept", "content": {"answer": "a"}}), &choices)["wasFreeform"], false);
        let typed = question_result(&json!({"action": "accept", "content": {TYPED: "c"}}), &choices);
        assert_eq!((&typed["answer"], &typed["wasFreeform"]), (&json!("c"), &json!(true)));
        assert_eq!(question_result(&json!({"action": "decline"}), &choices)["answer"], "The user skipped this question.");
    }

    #[test]
    fn an_accepted_plan_never_starts_copilots_autopilot() {
        assert_eq!(plan_action(&json!({"actions": ["autopilot", "exit_only", "interactive"]})), "interactive");
        assert_eq!(plan_action(&json!({"actions": ["autopilot", "exit_only"]})), "exit_only");
        assert_eq!(plan_action(&json!({"actions": ["autopilot", "autopilot_fleet"]})), "interactive");
        assert_eq!(plan_result(&picked("accept"), "interactive")["selectedAction"], "interactive");
        let refused = plan_result(&picked("decline"), "interactive");
        assert_eq!((&refused["approved"], refused["feedback"].is_string()), (&json!(false), true));
    }
}
