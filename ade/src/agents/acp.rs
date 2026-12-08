//! The `acp` adapter: any agent that speaks the Agent Client Protocol on stdio, `agent acp` by default.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};

use super::rpc::{self, Rpc};
use crate::event::{Choice, Command, ConfigOption, Event, PermissionOption, PlanEntry, Tokens};

const PROTOCOL_VERSION: u64 = 1;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;

pub struct Acp {
    rpc: Arc<Rpc>,
    session: String,
}

/// Starts the agent, opens a new session or resumes `resume`, and sends every event the agent reports to `events`.
pub async fn start(command: &[String], cwd: &str, resume: &str, events: async_channel::Sender<Event>) -> Result<Acp, String> {
    let (rpc, stdout) = Rpc::spawn(command, cwd)?;
    let rpc = Arc::new(rpc);
    let reader = rpc.clone();
    let root = PathBuf::from(cwd);
    let sender = events.clone();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
            let Some(incoming) = reader.route(message) else { continue };
            if let Some(event) = handle(&reader, &root, &incoming)
                && sender.send_blocking(event).is_err()
            {
                break;
            }
        }
        reader.closed();
        if !reader.killed() {
            let _ = sender.send_blocking(Event::Error { text: "The agent exited.".into() });
        }
    });

    let capabilities = json!({"fs": {"readTextFile": true, "writeTextFile": true}, "terminal": false, "elicitation": {"form": {}}, "session": {"notices": {}}});
    let initialize = json!({"protocolVersion": PROTOCOL_VERSION, "clientCapabilities": capabilities, "clientInfo": {"name": "ade", "version": env!("CARGO_PKG_VERSION")}});
    let info = rpc::result(rpc.request("initialize", initialize)).await?;
    let opened = if resume.is_empty() {
        rpc::result(rpc.request("session/new", json!({"cwd": cwd, "mcpServers": []}))).await?
    } else {
        rpc::result(rpc.request("session/resume", json!({"sessionId": resume, "cwd": cwd, "mcpServers": []}))).await?
    };
    let session = opened["sessionId"].as_str().unwrap_or(resume).to_string();
    let version = text(&info["agentInfo"]["version"]);
    let _ = events.send(Event::Started { agent_session: session.clone(), resumed: !resume.is_empty(), version }).await;
    let _ = events.send(Event::Config { options: config_options(&opened) }).await;
    Ok(Acp { rpc, session })
}

impl Acp {
    /// Runs one turn; the result is ACP's stop reason and the turn's tokens when the agent reports them.
    pub async fn prompt(&self, blocks: Vec<Value>) -> Result<(String, Option<Tokens>), String> {
        let result = rpc::result(self.rpc.request("session/prompt", json!({"sessionId": self.session, "prompt": blocks}))).await?;
        Ok((result["stopReason"].as_str().unwrap_or("end_turn").to_string(), tokens(&result["usage"])))
    }

    pub fn cancel(&self) -> Result<(), String> {
        self.rpc.notify("session/cancel", json!({"sessionId": self.session}))
    }

    /// `answer` is the JSON-RPC result for the agent's request `request`.
    pub fn answer(&self, request: &Value, answer: Value) -> Result<(), String> {
        self.rpc.respond(request, Ok(answer))
    }

    /// Sets a picker; the answer is the agent's new list of options.
    pub async fn set_option(&self, option: &ConfigOption, value: &str) -> Result<Vec<ConfigOption>, String> {
        if option.via_mode {
            rpc::result(self.rpc.request("session/set_mode", json!({"sessionId": self.session, "modeId": value}))).await?;
            return Ok(Vec::new());
        }
        let result = rpc::result(self.rpc.request("session/set_config_option", json!({"sessionId": self.session, "configId": option.id, "value": value}))).await?;
        Ok(config_options(&result))
    }

    pub fn close(&self) {
        self.rpc.kill();
    }

    #[cfg(test)]
    pub fn pid(&self) -> u32 {
        self.rpc.pid()
    }
}

/// One message from the agent: file requests are answered here, everything the thread shows becomes an event.
pub fn handle(rpc: &Rpc, root: &Path, message: &Value) -> Option<Event> {
    let id = message.get("id");
    let params = &message["params"];
    match (message["method"].as_str().unwrap_or_default(), id) {
        ("session/update", None) => event(&params["update"]),
        ("session/request_permission", Some(id)) => {
            let options = params["options"].as_array().into_iter().flatten();
            let options = options.map(|option| PermissionOption { id: text(&option["optionId"]), name: text(&option["name"]), kind: text(&option["kind"]) }).collect();
            Some(Event::Permission { request: id.clone(), title: text(&params["toolCall"]["title"]), options, tool: params["toolCall"].clone() })
        }
        ("elicitation/create", Some(id)) => Some(Event::Question { request: id.clone(), message: text(&params["message"]), schema: params["requestedSchema"].clone() }),
        ("fs/read_text_file", Some(id)) => {
            let _ = rpc.respond(id, read_text_file(root, params).map(|content| json!({"content": content})));
            None
        }
        ("fs/write_text_file", Some(id)) => {
            let _ = rpc.respond(id, write_text_file(root, params).map(|()| Value::Null));
            None
        }
        (method, Some(id)) => {
            let _ = rpc.respond(id, Err((METHOD_NOT_FOUND, format!("Method not found: {method}"))));
            None
        }
        _ => None,
    }
}

/// A `session/update` as an event; None for kinds the thread does not show.
pub fn event(update: &Value) -> Option<Event> {
    let content = &update["content"];
    Some(match update["sessionUpdate"].as_str()? {
        "agent_message_chunk" if content["type"] == "image" => Event::AgentImage { mime: text(&content["mimeType"]), data: text(&content["data"]) },
        "agent_message_chunk" => Event::AgentText { text: text(&content["text"]) },
        "agent_thought_chunk" => Event::Thought { text: text(&content["text"]) },
        "tool_call" => Event::ToolCall {
            id: text(&update["toolCallId"]),
            title: text(&update["title"]),
            kind: text(&update["kind"]),
            status: text(&update["status"]),
            input: update["rawInput"].clone(),
            content: update["content"].as_array().cloned().unwrap_or_default(),
        },
        "tool_call_update" => Event::ToolUpdate {
            id: text(&update["toolCallId"]),
            status: update["status"].as_str().map(String::from),
            title: update["title"].as_str().map(String::from),
            content: update["content"].as_array().cloned(),
            output: update.get("rawOutput").cloned(),
        },
        "plan" => Event::Plan { entries: update["entries"].as_array().into_iter().flatten().map(|entry| PlanEntry { content: text(&entry["content"]), status: text(&entry["status"]) }).collect() },
        "available_commands_update" => Event::Commands {
            commands: update["availableCommands"].as_array().into_iter().flatten().map(|command| Command { name: text(&command["name"]), description: text(&command["description"]) }).collect(),
        },
        "config_option_update" => Event::Config { options: config_options(update) },
        "usage_update" => Event::Usage { used: update["used"].as_u64().unwrap_or_default(), size: update["size"].as_u64().unwrap_or_default(), cost: update["cost"]["amount"].as_f64() },
        "session_info_update" => Event::Title { title: update["title"].as_str()?.to_string() },
        "notice" if update["_meta"]["agent"]["compaction"] == true => Event::Compacted,
        "notice" => Event::Notice { text: text(&update["title"]) },
        _ => return None,
    })
}

/// The pickers in a `session/new` answer or a config update: the select options, grouped ones flattened, and the
/// modes as one more picker when no option already has the mode category.
fn config_options(result: &Value) -> Vec<ConfigOption> {
    let mut options: Vec<ConfigOption> = Vec::new();
    for option in result["configOptions"].as_array().into_iter().flatten().filter(|option| option["type"] == "select") {
        let mut choices = Vec::new();
        for choice in option["options"].as_array().into_iter().flatten() {
            let grouped = choice["options"].as_array();
            for choice in grouped.into_iter().flatten().chain(grouped.is_none().then_some(choice)) {
                choices.push(Choice { value: text(&choice["value"]), name: text(&choice["name"]) });
            }
        }
        options.push(ConfigOption { id: text(&option["id"]), name: text(&option["name"]), category: text(&option["category"]), current: text(&option["currentValue"]), choices, via_mode: false });
    }
    let modes = &result["modes"];
    if modes.is_object() && !options.iter().any(|option| option.category == "mode") {
        let choices = modes["availableModes"].as_array().into_iter().flatten().map(|mode| Choice { value: text(&mode["id"]), name: text(&mode["name"]) }).collect();
        options.push(ConfigOption { id: "mode".into(), name: "Mode".into(), category: "mode".into(), current: text(&modes["currentModeId"]), choices, via_mode: true });
    }
    options
}

/// ACP's `usage` of a prompt answer; None when the agent sent none.
fn tokens(usage: &Value) -> Option<Tokens> {
    let count = |key: &str| usage[key].as_u64().unwrap_or_default();
    usage.is_object().then(|| Tokens { input: count("inputTokens"), output: count("outputTokens"), cached: count("cachedReadTokens"), total: count("totalTokens") })
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_string()
}

/// The path of a file request, refused outside the session's directory: a link or `..` that leaves it counts as outside.
fn inside(root: &Path, params: &Value) -> Result<PathBuf, (i64, String)> {
    let path = PathBuf::from(params["path"].as_str().unwrap_or_default());
    let dir = path.parent().and_then(|dir| dir.canonicalize().ok());
    let root = root.canonicalize().map_err(|error| (INVALID_PARAMS, format!("Cannot resolve {}: {error}", root.display())))?;
    match dir {
        Some(dir) if path.is_absolute() && dir.starts_with(&root) => Ok(dir.join(path.file_name().unwrap_or_default())),
        _ => Err((INVALID_PARAMS, format!("{} is outside {}.", path.display(), root.display()))),
    }
}

/// ACP: `line` is 1-based, `limit` counts lines.
fn read_text_file(root: &Path, params: &Value) -> Result<String, (i64, String)> {
    let path = inside(root, params)?;
    let content = std::fs::read_to_string(&path).map_err(|error| (INVALID_PARAMS, format!("Cannot read {}: {error}", path.display())))?;
    let skip = params["line"].as_u64().map_or(0, |line| line.saturating_sub(1) as usize);
    let take = params["limit"].as_u64().map_or(usize::MAX, |limit| limit as usize);
    if skip == 0 && take == usize::MAX {
        return Ok(content);
    }
    Ok(content.split_inclusive('\n').skip(skip).take(take).collect())
}

fn write_text_file(root: &Path, params: &Value) -> Result<(), (i64, String)> {
    let path = inside(root, params)?;
    std::fs::write(&path, params["content"].as_str().unwrap_or_default()).map_err(|error| (INVALID_PARAMS, format!("Cannot write {}: {error}", path.display())))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `agent acp` wrote during one recorded turn: a tool call that asked for permission, a plan, the reply.
    const TRANSCRIPT: &str = include_str!("../../tests/acp-transcript.jsonl");

    fn events(transcript: &str) -> Vec<Event> {
        let (rpc, _) = Rpc::spawn(&["cat".into()], ".").unwrap();
        let root = std::env::current_dir().unwrap();
        let events = transcript.lines().filter_map(|line| rpc.route(serde_json::from_str(line).unwrap())).filter_map(|message| handle(&rpc, &root, &message)).collect();
        rpc.kill();
        events
    }

    #[test]
    fn a_recorded_transcript_becomes_the_expected_events() {
        let expected: Vec<Event> = include_str!("../../tests/acp-events.jsonl").lines().map(|line| serde_json::from_str(line).unwrap()).collect();
        assert_eq!(events(TRANSCRIPT), expected);
    }

    #[test]
    fn a_reordered_transcript_fails_the_match() {
        let expected: Vec<Event> = include_str!("../../tests/acp-events.jsonl").lines().map(|line| serde_json::from_str(line).unwrap()).collect();
        let mut lines: Vec<&str> = TRANSCRIPT.lines().collect();
        lines.reverse();
        assert_ne!(events(&lines.join("\n")), expected);
    }

    #[test]
    fn file_requests_stay_inside_the_session_directory() {
        let root = std::env::temp_dir().join(format!("ade-acp-fs-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("a.txt");
        write_text_file(&root, &json!({"path": file, "content": "one\ntwo\nthree\n"})).unwrap();
        assert_eq!(read_text_file(&root, &json!({"path": file, "line": 2, "limit": 1})).unwrap(), "two\n");
        assert!(read_text_file(&root, &json!({"path": root.join("../etc-passwd")})).is_err());
        assert!(write_text_file(&root, &json!({"path": "relative.txt", "content": ""})).is_err());
    }

    #[test]
    fn modes_become_a_picker_only_without_a_mode_option() {
        let modes = json!({"currentModeId": "ask", "availableModes": [{"id": "ask", "name": "ask"}, {"id": "auto", "name": "auto"}]});
        let only_modes = config_options(&json!({"modes": modes}));
        assert_eq!((only_modes.len(), only_modes[0].via_mode, only_modes[0].current.as_str()), (1, true, "ask"));
        let option = json!({"id": "mode", "name": "Mode", "category": "mode", "type": "select", "currentValue": "auto", "options": [{"value": "auto", "name": "auto"}]});
        let both = config_options(&json!({"modes": modes, "configOptions": [option]}));
        assert_eq!((both.len(), both[0].via_mode), (1, false));
    }
}
