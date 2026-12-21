//! The agents' tools for linked computers (HOST-11), T3 Code's `t3_environment_links`, `t3_environment_link` and
//! `t3_environment_unlink`, and the thread tools that launch, message, read, wait on and stop sessions there. Each
//! call carries the session's own mode: a session started there runs in no more than that and the link's access.

use std::time::Duration;

use serde_json::{Map, Value, json};

use super::access::Access;
use super::hosts::{Hosts, link_view};
use super::peer::{There, said};
use super::secret;

/// The MCP server's name, which agents show before each tool.
pub const SERVER_NAME: &str = "ade-links";
/// How long `environment_wait` waits at most, and by default.
const WAIT_MAX: u64 = 600;
const WAIT_DEFAULT: u64 = 300;
const POLL: Duration = Duration::from_secs(2);
/// What one record's text is cut to.
const TEXT_MAX: usize = 4000;

pub const INSTRUCTIONS: &str = "Computers this one is linked to, which agents here may work on: environment_links lists them. environment_link asks the user to link another: a card appears in this session, so never ask for a pairing code in chat. environment_sessions and environment_projects list what a linked computer has; environment_start starts a session there, environment_send messages one, environment_session_read reads it, environment_wait waits for its turn to end, and environment_stop stops it. A session started there runs in no more than this session's own mode and the link's access. Below full access, only sessions this computer started there can be messaged or stopped.";

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({"name": name, "description": description, "inputSchema": {"type": "object", "properties": properties, "required": required, "additionalProperties": false}})
}

pub fn tools() -> Vec<Value> {
    let environment = json!({"type": "string", "description": "A linked computer: its id from environment_links, or its name."});
    let session = json!({"type": "string", "description": "A session id on that computer."});
    vec![
        tool("environment_links", "List the computers this one is linked to, with each link's access and status, and this session's link requests.", json!({}), &[]),
        tool(
            "environment_link",
            "Ask the user to link another computer. A card appears in this session for the user, who makes a pairing code on that computer and enters it there. Returns pending; the outcome arrives as a message. Never ask for a pairing code in chat.",
            json!({
                "name": {"type": "string", "maxLength": 64, "description": "The computer, as the user calls it."},
                "address": {"type": "string", "maxLength": 300, "description": "Its client access address, such as https://box.example.ts.net, if known."},
                "access": {"type": "string", "enum": ["ask", "accept-edits", "auto", "full-access"], "description": "The access to suggest. The user decides."},
                "reason": {"type": "string", "maxLength": 500, "description": "Why, for the user."},
            }),
            &["reason"],
        ),
        tool("environment_unlink", "Remove a link from this computer. The other computer ends it too when it answers.", json!({"environment": environment}), &["environment"]),
        tool("environment_sessions", "List a linked computer's sessions. `started` lists those this computer started there.", json!({"environment": environment}), &["environment"]),
        tool("environment_projects", "List a linked computer's projects, the folders a session there may start in.", json!({"environment": environment}), &["environment"]),
        tool(
            "environment_start",
            "Start a session on a linked computer, and send it `prompt` when given. It runs in no more than this session's mode and the link's access. A prompt is text: one that starts with a command such as /compact or with ! is refused. When `sent` is false, send the prompt with environment_send.",
            json!({
                "environment": environment,
                "prompt": {"type": "string", "maxLength": 100000},
                "cwd": {"type": "string", "description": "A project of that computer from environment_projects; empty for a scratch folder."},
                "agent": {"type": "array", "items": {"type": "string"}, "description": "An agent's command line as that computer knows it; omit for its default."},
            }),
            &["environment"],
        ),
        tool(
            "environment_send",
            "Send a prompt to a session on a linked computer. It is text for the agent: one that starts with a command such as /compact or with ! is refused.",
            json!({"environment": environment, "session": session, "text": {"type": "string", "maxLength": 100000}}),
            &["environment", "session", "text"],
        ),
        tool(
            "environment_session_read",
            "Read a session on a linked computer: its prompts, answers, tool calls and turn ends, after `after` when given.",
            json!({"environment": environment, "session": session, "after": {"type": "integer", "minimum": 0}}),
            &["environment", "session"],
        ),
        tool(
            "environment_wait",
            "Wait until a session on a linked computer ends its turn, then return what it said since the wait began.",
            json!({"environment": environment, "session": session, "timeoutSeconds": {"type": "integer", "minimum": 1, "maximum": WAIT_MAX}}),
            &["environment", "session"],
        ),
        tool("environment_stop", "Stop the turn of a session on a linked computer.", json!({"environment": environment, "session": session}), &["environment", "session"]),
    ]
}

fn text(input: &Map<String, Value>, key: &str) -> String {
    input.get(key).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn required(input: &Map<String, Value>, key: &str) -> Result<String, String> {
    let value = text(input, key);
    if value.trim().is_empty() { Err(format!("Give `{key}`.")) } else { Ok(value) }
}

fn cut(text: &str) -> String {
    if text.chars().count() > TEXT_MAX { format!("{}…", text.chars().take(TEXT_MAX).collect::<String>()) } else { text.to_string() }
}

/// A record as an agent reads it: what was said and done, without the rest.
pub fn condensed(record: &Value) -> Option<Value> {
    let event = &record["event"];
    let kind = event["type"].as_str()?;
    let field = |name: &str| event[name].as_str().unwrap_or_default().to_string();
    let said = match kind {
        "user" | "agent_text" => field("text"),
        "tool_call" => [field("title"), field("name"), field("kind")].into_iter().find(|text| !text.is_empty()).unwrap_or_default(),
        "turn_start" => String::new(),
        "turn_end" => field("stop_reason"),
        "error" => field("message"),
        "title" => field("title"),
        "permission" | "question" => "Waits for an answer from that computer's owner. A link does not answer it.".to_string(),
        _ => return None,
    };
    Some(json!({"seq": record["seq"], "type": kind, "text": cut(&said)}))
}

/// The permission mode a session runs in, from its records: the mode picker of its last configuration, as the
/// agent last switched it. Empty when it reported none.
pub fn mode_from(records: &[Value]) -> String {
    let mut current = String::new();
    for record in records {
        let event = &record["event"];
        match event["type"].as_str().unwrap_or_default() {
            "replay" | "handoff" => current.clear(),
            "config" => {
                current = event["options"]
                    .as_array()
                    .and_then(|options| options.iter().find(|option| option["category"] == "mode"))
                    .and_then(|option| option["current"].as_str())
                    .unwrap_or_default()
                    .to_string();
            }
            "mode" => current = event["id"].as_str().unwrap_or_default().to_string(),
            _ => {}
        }
    }
    current
}

/// The id a prompt or a session is sent under, so one sent twice runs once.
fn key() -> Result<String, String> {
    secret::id()
}

/// Runs one tool for `session`, whose token the caller checked.
pub fn call(hosts: &Hosts, session: &str, tool: &str, input: &Value) -> Result<Value, String> {
    let empty = Map::new();
    let input = input.as_object().unwrap_or(&empty);
    if let Ok(app) = hosts.app()
        && hosts.started_by_link(session, &app.ancestors(session))
    {
        return Err("A session started through a link cannot use links itself: links do not chain.".into());
    }
    hosts.active()?;
    let mode = || hosts.app().map(|app| app.mode_of(session)).unwrap_or_default();
    match tool {
        "environment_links" => {
            let now = hosts.now();
            let links: Vec<Value> = hosts
                .store
                .lock()
                .unwrap()
                .stored
                .links
                .iter()
                .map(|link| {
                    let view = link_view(link, now);
                    json!({"id": view.id, "name": view.label, "access": view.access, "status": view.status, "detail": view.detail, "routes": link.routes, "pullRequests": {"here": view.pr, "there": view.remote_pr}})
                })
                .collect();
            Ok(json!({"environments": links, "requests": hosts.requests_of(session)}))
        }
        "environment_link" => {
            let access = input.get("access").and_then(Value::as_str).and_then(Access::named);
            hosts.request_link(session, &text(input, "name"), &text(input, "address"), access, &text(input, "reason"))
        }
        "environment_unlink" => {
            let id = hosts.resolve(&required(input, "environment")?).ok_or("That computer is not linked. environment_links lists the linked ones.")?;
            let forgotten = hosts.forget(&id)?;
            Ok(json!({"unlinked": forgotten.label, "endedThere": matches!(forgotten.there, There::Ended | There::AlreadyEnded)}))
        }
        "environment_sessions" => hosts.call(&required(input, "environment")?, "sessions", json!({})),
        "environment_projects" => hosts.call(&required(input, "environment")?, "projects", json!({})),
        "environment_start" => {
            let environment = required(input, "environment")?;
            let agent: Vec<String> = input.get("agent").and_then(Value::as_array).map(|parts| parts.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();
            let started =
                hosts.call(&environment, "start", json!({"command": agent, "cwd": text(input, "cwd"), "ceiling": mode(), "requestId": key()?, "prompt": text(input, "prompt"), "key": key()?}))?;
            if let Some(id) = hosts.resolve(&environment)
                && let Some(started) = started["session"].as_str()
            {
                hosts.remember_started(&id, started);
            }
            Ok(started)
        }
        "environment_send" => hosts
            .call(&required(input, "environment")?, "send", json!({"id": required(input, "session")?, "text": required(input, "text")?, "ceiling": mode(), "key": key()?}))
            .map(|_| json!({"sent": true})),
        "environment_stop" => hosts.call(&required(input, "environment")?, "stop", json!({"id": required(input, "session")?})).map(|_| json!({"stopped": true})),
        "environment_session_read" => {
            let after = input.get("after").and_then(Value::as_u64);
            let transcript = hosts.call(&required(input, "environment")?, "records", json!({"id": required(input, "session")?, "after": after}))?;
            Ok(read(&transcript))
        }
        "environment_wait" => {
            wait(hosts, &required(input, "environment")?, &required(input, "session")?, input.get("timeoutSeconds").and_then(Value::as_u64).unwrap_or(WAIT_DEFAULT).clamp(1, WAIT_MAX))
        }
        other => Err(format!("No linked environment tool {}.", said(other).chars().take(64).collect::<String>())),
    }
}

fn read(transcript: &Value) -> Value {
    let records: Vec<Value> = transcript["records"].as_array().map(|records| records.iter().filter_map(condensed).collect()).unwrap_or_default();
    json!({"working": transcript["working"].as_bool().unwrap_or(false), "records": records})
}

/// Waits until the session's turn ends, reading only what is new.
fn wait(hosts: &Hosts, environment: &str, session: &str, seconds: u64) -> Result<Value, String> {
    let started = std::time::Instant::now();
    let first = hosts.call(environment, "records", json!({"id": session}))?;
    let mut after = first["records"].as_array().and_then(|records| records.last()).and_then(|record| record["seq"].as_u64());
    let mut said = Vec::new();
    let mut working = first["working"].as_bool().unwrap_or(false);
    while working && started.elapsed() < Duration::from_secs(seconds) {
        std::thread::sleep(POLL);
        let next = hosts.call(environment, "records", json!({"id": session, "after": after}))?;
        if let Some(records) = next["records"].as_array() {
            if let Some(last) = records.last().and_then(|record| record["seq"].as_u64()) {
                after = Some(last);
            }
            said.extend(records.iter().filter_map(condensed));
        }
        working = next["working"].as_bool().unwrap_or(false);
    }
    Ok(json!({"working": working, "timedOut": working, "records": said}))
}

impl Hosts {
    /// A token for the bridge of `session`'s agent, which it is started with. A session started again gets a new one;
    /// its old one stops working.
    pub fn agent_token(&self, session: &str) -> Result<String, String> {
        let token = secret::token()?;
        let mut agents = self.agents.lock().unwrap();
        agents.retain(|_, known| known != session);
        agents.insert(token.digest(), session.to_string());
        Ok(token.expose().to_string())
    }

    /// The session a bridge's token was made for.
    pub fn agent_session(&self, token: &str) -> Option<String> {
        if token.is_empty() {
            return None;
        }
        self.agents.lock().unwrap().get(&secret::digest(token)).cloned()
    }

    /// Notes a session this computer started on a linked one, for the settings' count and the map.
    pub fn remember_started(&self, id: &str, session: &str) {
        let _ = self.store.lock().unwrap().change(|stored, _| {
            if let Some(link) = stored.links.iter_mut().find(|link| link.id == id)
                && !link.started.iter().any(|known| known == session)
            {
                link.started.push(session.to_string());
                if link.started.len() > super::model::MAX_STARTED {
                    link.started.remove(0);
                }
            }
            Ok(())
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_has_t3_codes_shape_and_a_closed_input() {
        let tools = tools();
        let names: Vec<&str> = tools.iter().map(|tool| tool["name"].as_str().unwrap()).collect();
        assert_eq!(
            names,
            [
                "environment_links",
                "environment_link",
                "environment_unlink",
                "environment_sessions",
                "environment_projects",
                "environment_start",
                "environment_send",
                "environment_session_read",
                "environment_wait",
                "environment_stop"
            ]
        );
        for tool in &tools {
            assert_eq!(tool["inputSchema"]["additionalProperties"], json!(false), "{}", tool["name"]);
            assert!(tool["description"].as_str().unwrap().ends_with('.'));
        }
        let link = &tools[1]["inputSchema"]["properties"];
        assert!(link.get("code").is_none(), "an agent never handles a pairing code");
        assert_eq!(link["access"]["enum"], json!(["ask", "accept-edits", "auto", "full-access"]));
    }

    #[test]
    fn a_session_runs_in_the_mode_its_records_last_say() {
        let record = |event: Value| json!({"seq": 1, "at": 0, "event": event});
        let config = |current: &str| record(json!({"type": "config", "options": [{"id": "model", "category": "model", "current": "x"}, {"id": "mode", "category": "mode", "current": current}]}));
        assert_eq!(mode_from(&[]), "");
        assert_eq!(mode_from(&[config("ask")]), "ask");
        assert_eq!(mode_from(&[config("ask"), record(json!({"type": "mode", "id": "auto"}))]), "auto");
        assert_eq!(mode_from(&[config("auto"), record(json!({"type": "replay"}))]), "", "a replay forgets the options until they come again");
    }

    #[test]
    fn a_record_reads_as_what_was_said_and_a_permission_is_not_for_a_link_to_answer() {
        let record = |event: Value| json!({"seq": 7, "at": 0, "event": event});
        assert_eq!(condensed(&record(json!({"type": "agent_text", "text": "Done."}))), Some(json!({"seq": 7, "type": "agent_text", "text": "Done."})));
        assert_eq!(condensed(&record(json!({"type": "turn_end", "stop_reason": "end_turn"}))).unwrap()["text"], json!("end_turn"));
        assert!(condensed(&record(json!({"type": "permission", "id": 1}))).unwrap()["text"].as_str().unwrap().contains("does not answer"));
        assert_eq!(condensed(&record(json!({"type": "agent_thought", "text": "hm"}))), None);
        let long = condensed(&record(json!({"type": "user", "text": "x".repeat(5000)}))).unwrap();
        assert_eq!(long["text"].as_str().unwrap().chars().count(), TEXT_MAX + 1);
    }
}
