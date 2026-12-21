//! The `acp` adapter: any agent that speaks the Agent Client Protocol on stdio, `agent acp` by default.
//!
//! Not handled yet, each with its milestone or the reason it can wait:
//! - `authMethods` and the client's `auth.terminal`: a terminal login needs the terminal of M4.
//! - The `-32000` auth-required error: shown as its message, which names the login; a login button waits for M4.
//! - `$/cancel_request`: ADE has no way to cancel a starting session; closing stdin ends it.
//! - `additionalDirectories`: a session is one worktree; no milestone adds a second directory.
//! - `terminal/*` and terminal tool content: M4.
//! - `tool_call.name` (an `agent acp` extra): the title carries it.
//! - Plan `priority`, notice `severity`, usage `cost.currency`: `agent acp` sends only medium, info and USD.
//! - `cachedWriteTokens`: `Tokens::read` counts them through `totalTokens`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::rpc::{self, METHOD_NOT_FOUND, Rpc};
use super::{Launch, text};
use crate::event::{Choice, Command, ConfigOption, Event, Limit, Limits, PermissionOption, PlanEntry, SUBAGENT, Tokens};

const PROTOCOL_VERSION: u64 = 1;
const INVALID_PARAMS: i64 = -32602;
/// How long a closed session's agent may take to answer `session/close`; a running turn ends first.
const CLOSE_GRACE: Duration = Duration::from_secs(2);

pub struct Acp {
    rpc: Arc<Rpc>,
    session: String,
    /// `agentCapabilities` from initialize.
    capabilities: Value,
}

/// Starts the agent, opens a new session or resumes `resume`, and sends every event the agent reports to `events`.
pub async fn start(command: &[String], launch: &Launch, cwd: &str, resume: &str, events: async_channel::Sender<Event>) -> Result<Acp, String> {
    let method = if resume.is_empty() { "session/new" } else { "session/resume" };
    open(command, launch, cwd, method, resume, events).await
}

/// Starts the agent on its stored session `session`, whose history it replays as events before it answers.
pub async fn load(command: &[String], launch: &Launch, cwd: &str, session: &str, events: async_channel::Sender<Event>) -> Result<Acp, String> {
    open(command, launch, cwd, "session/load", session, events).await
}

/// `method` is `session/new`, or `session/resume` or `session/load` of the agent's session `session`.
async fn open(command: &[String], launch: &Launch, cwd: &str, method: &str, session: &str, events: async_channel::Sender<Event>) -> Result<Acp, String> {
    let (rpc, stdout) = Rpc::spawn(command, cwd, &launch.env)?;
    let rpc = Arc::new(rpc);
    let reader = rpc.clone();
    let root = PathBuf::from(cwd);
    let sender = events.clone();
    // A prompt the agent echoes in a live turn is already the user's own event; only a load's replay brings new ones.
    let replaying = Arc::new(AtomicBool::new(method == "session/load"));
    let replayed = replaying.clone();
    std::thread::spawn(move || {
        rpc::read(&reader, stdout, &sender, |message| {
            if message["params"]["update"]["sessionUpdate"] == "user_message_chunk" && !replayed.load(Ordering::Relaxed) {
                return None;
            }
            if crate::terminal::acp(&reader, &root.to_string_lossy(), message) {
                return None;
            }
            // Claude Code's bridge sends its rate limit with the context size, one update for two events.
            if let Some(limits) = claude_limits(&message["params"]["update"]) {
                let _ = sender.send_blocking(Event::Limits { limits });
            }
            handle(&reader, &root, message)
        })
    });

    let opened = initialize_and_open(&rpc, cwd, method, session, &launch.mcp_servers, &events).await;
    replaying.store(false, Ordering::Relaxed);
    // An agent that ignores the closed stdin would outlive a start that failed.
    let (info, opened) = opened.inspect_err(|_| {
        rpc.kill();
    })?;
    let session = opened["sessionId"].as_str().unwrap_or(session).to_string();
    let version = text(&info["agentInfo"]["version"]);
    let _ = events.send(Event::Started { private: false, agent_session: session.clone(), resumed: method != "session/new", version }).await;
    let _ = events.send(Event::Config { options: config_options(&opened) }).await;
    Ok(Acp { rpc, session, capabilities: info["agentCapabilities"].clone() })
}

/// The initialize answer and the answer to `method`, which the agent must support.
async fn initialize_and_open(rpc: &Rpc, cwd: &str, method: &str, session: &str, mcp_servers: &[Value], events: &async_channel::Sender<Event>) -> Result<(Value, Value), String> {
    let capabilities = json!({"fs": {"readTextFile": true, "writeTextFile": true}, "terminal": true, "elicitation": {"form": {}}, "session": {"notices": {}}});
    let initialize = json!({"protocolVersion": PROTOCOL_VERSION, "clientCapabilities": capabilities, "clientInfo": {"name": "ade", "version": env!("CARGO_PKG_VERSION")}});
    let info = rpc::result(rpc.request("initialize", initialize)).await?;
    if info["protocolVersion"] != PROTOCOL_VERSION {
        return Err(format!("The agent speaks ACP version {}, and Agent speaks {PROTOCOL_VERSION}.", info["protocolVersion"]));
    }
    if !supports(&info["agentCapabilities"], method) {
        return Err(format!("The agent does not offer {method}."));
    }
    // A stdio server every agent takes; http and sse only one whose `mcpCapabilities` name them.
    let mcp = &info["agentCapabilities"]["mcpCapabilities"];
    let servers: Vec<&Value> = mcp_servers.iter().filter(|server| server["type"].as_str().is_none_or(|kind| mcp[kind] == true)).collect();
    let mut params = json!({"cwd": cwd, "mcpServers": servers});
    if method != "session/new" {
        params["sessionId"] = session.into();
    }
    if method == "session/load" {
        let _ = events.send(Event::Replay).await;
    }
    let opened = rpc::result(rpc.request(method, params)).await?;
    Ok((info, opened))
}

/// Whether `agentCapabilities` offer `method`; the methods every agent has are always offered.
fn supports(capabilities: &Value, method: &str) -> bool {
    match method {
        "session/load" => capabilities["loadSession"] == true,
        "session/resume" | "session/list" | "session/close" => capabilities["sessionCapabilities"][&method["session/".len()..]].is_object(),
        _ => true,
    }
}

/// A session the agent stored, from `session/list`.
#[derive(Debug, PartialEq)]
pub struct Stored {
    pub id: String,
    pub cwd: String,
    pub title: String,
    /// ISO 8601.
    pub updated: String,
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

    /// The agent's stored sessions in `cwd`, newest first as the agent sends them.
    #[allow(dead_code, reason = "the session history browser of M12 lists them")]
    pub async fn list(&self, cwd: &str) -> Result<Vec<Stored>, String> {
        if !supports(&self.capabilities, "session/list") {
            return Err("The agent does not offer session/list.".into());
        }
        Ok(stored(&rpc::result(self.rpc.request("session/list", json!({"cwd": cwd}))).await?))
    }

    /// Sends `session/close` when the agent offers it, then stops the process once the agent answers or `CLOSE_GRACE`
    /// passes: `agent acp` serves more sessions from one process, so the close alone does not end it. The handle ends
    /// once the process group is gone, so a quit can wait for it.
    pub fn close(&self) -> std::thread::JoinHandle<()> {
        // Dropping the agent closes it again after Session::close did.
        if self.rpc.killed() {
            return std::thread::spawn(|| {});
        }
        self.rpc.expect_exit();
        let closed = supports(&self.capabilities, "session/close").then(|| self.rpc.request("session/close", json!({"sessionId": self.session})));
        let rpc = self.rpc.clone();
        std::thread::spawn(move || {
            let deadline = Instant::now() + CLOSE_GRACE;
            while closed.as_ref().is_some_and(|closed| closed.try_recv().is_err_and(|error| error.is_empty())) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            let _ = rpc.kill().join();
        })
    }

    #[cfg(any(test, feature = "test-support"))]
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
        (method @ ("session/request_permission" | "elicitation/create"), Some(id)) => request(method, id, params),
        ("fs/read_text_file", Some(id)) => {
            let _ = rpc.respond(id, read_text_file(root, params).map(|content| json!({"content": content})));
            None
        }
        ("fs/write_text_file", Some(id)) => {
            let written = write_text_file(root, params);
            let _ = rpc.respond(id, written.clone().map(|_| Value::Null));
            written.ok()
        }
        (method, Some(id)) => {
            let _ = rpc.respond(id, Err((METHOD_NOT_FOUND, format!("Method not found: {method}"))));
            None
        }
        _ => None,
    }
}

/// A permission request or a question the agent waits on the answer to.
pub fn request(method: &str, id: &Value, params: &Value) -> Option<Event> {
    match method {
        "session/request_permission" => {
            let options = params["options"].as_array().into_iter().flatten();
            let options = options.map(|option| PermissionOption { id: text(&option["optionId"]), name: text(&option["name"]), kind: text(&option["kind"]) }).collect();
            Some(Event::Permission { request: id.clone(), title: text(&params["toolCall"]["title"]), options, tool: params["toolCall"].clone() })
        }
        "elicitation/create" => Some(Event::Question { request: id.clone(), message: text(&params["message"]), schema: params["requestedSchema"].clone() }),
        _ => None,
    }
}

/// A `session/update` as an event; None for kinds the thread does not show.
pub fn event(update: &Value) -> Option<Event> {
    let content = &update["content"];
    Some(match update["sessionUpdate"].as_str()? {
        "user_message_chunk" => Event::User { text: text(&content["text"]), attachments: Vec::new() },
        "agent_message_chunk" if content["type"] == "image" => Event::AgentImage { mime: text(&content["mimeType"]), data: text(&content["data"]) },
        "agent_message_chunk" if content["type"] == "resource" => crate::event::html_resource(content)?,
        "agent_message_chunk" => Event::AgentText { text: text(&content["text"]) },
        "agent_thought_chunk" => Event::Thought { text: text(&content["text"]) },
        "tool_call" => Event::ToolCall {
            id: text(&update["toolCallId"]),
            title: text(&update["title"]),
            // Claude Code's Agent call, Task before 2.1, starts a subagent whose calls name it as their parent.
            kind: match update["_meta"]["claudeCode"]["toolName"].as_str() {
                Some("Agent" | "Task") => SUBAGENT.into(),
                _ => text(&update["kind"]),
            },
            parent: text(&update["_meta"]["claudeCode"]["parentToolUseId"]),
            status: text(&update["status"]),
            input: update["rawInput"].clone(),
            content: update["content"].as_array().cloned().unwrap_or_default(),
            locations: update["locations"].as_array().cloned().unwrap_or_default(),
        },
        "tool_call_update" if ["status", "title", "content", "rawOutput", "rawInput"].iter().all(|key| update[*key].is_null()) => return None,
        "tool_call_update" => Event::ToolUpdate {
            id: text(&update["toolCallId"]),
            status: update["status"].as_str().map(String::from),
            title: update["title"].as_str().map(String::from),
            content: update["content"].as_array().cloned(),
            output: update.get("rawOutput").cloned(),
            input: update.get("rawInput").cloned(),
        },
        "current_mode_update" => Event::Mode { id: text(&update["currentModeId"]) },
        "plan" => Event::Plan { entries: update["entries"].as_array().into_iter().flatten().map(|entry| PlanEntry { content: text(&entry["content"]), status: text(&entry["status"]) }).collect() },
        "available_commands_update" => {
            let waiting = update["_meta"]["agent"]["waitCommands"].as_array().and_then(|names| names.iter().map(Value::as_str).collect::<Option<std::collections::HashSet<_>>>());
            let commands = update["availableCommands"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|command| {
                    let name = text(&command["name"]);
                    let wait_for_turn = waiting.as_ref().map(|names| names.contains(name.as_str()));
                    Command { name, description: text(&command["description"]), hint: text(&command["input"]["hint"]), wait_for_turn }
                })
                .collect();
            Event::Commands { commands }
        }
        "config_option_update" => Event::Config { options: config_options(update) },
        "usage_update" => Event::Usage { used: update["used"].as_u64().unwrap_or_default(), size: update["size"].as_u64().unwrap_or_default(), cost: update["cost"]["amount"].as_f64() },
        "session_info_update" => Event::Title { title: update["title"].as_str()?.to_string() },
        "notice" if update["_meta"]["agent"]["compaction"] == true => Event::Compacted,
        "notice" => Event::Notice { text: text(&update["title"]) },
        _ => return None,
    })
}

/// `_claude/rateLimit` in a `usage_update`: one window per entry of `unifiedWindows`, `seven_day` as `7d`.
fn claude_limits(update: &Value) -> Option<Limits> {
    let limit = update["_meta"].get("_claude/rateLimit").filter(|_| update["sessionUpdate"] == "usage_update")?;
    let windows = limit["unifiedWindows"].as_object().into_iter().flatten().map(|(name, window)| {
        let label = match name.as_str() {
            "five_hour" => "5h".to_string(),
            "seven_day" => "7d".to_string(),
            other => other.replace("seven_day", "7d").replace('_', " "),
        };
        Limit { window: label, used: window["utilization"].as_f64().unwrap_or_default() * 100., resets_at: window["resetsAt"].as_u64().unwrap_or_default() }
    });
    Some(Limits { windows: windows.collect(), credits: String::new(), reached: limit["status"] == "rejected" })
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
                choices.push(Choice { value: text(&choice["value"]), name: text(&choice["name"]), description: text(&choice["description"]) });
            }
        }
        options.push(ConfigOption {
            id: text(&option["id"]),
            name: text(&option["name"]),
            category: text(&option["category"]),
            current: text(&option["currentValue"]),
            choices,
            via_mode: false,
            mode_revision: option["modeRevision"].as_str().map(str::to_owned),
        });
    }
    let modes = &result["modes"];
    if modes.is_object() && !options.iter().any(|option| option.category == "mode") {
        let choices =
            modes["availableModes"].as_array().into_iter().flatten().map(|mode| Choice { value: text(&mode["id"]), name: text(&mode["name"]), description: text(&mode["description"]) }).collect();
        options.push(ConfigOption { id: "mode".into(), name: "Mode".into(), category: "mode".into(), current: text(&modes["currentModeId"]), choices, via_mode: true, mode_revision: None });
    }
    options
}

fn stored(listed: &Value) -> Vec<Stored> {
    let sessions = listed["sessions"].as_array().into_iter().flatten();
    sessions.map(|session| Stored { id: text(&session["sessionId"]), cwd: text(&session["cwd"]), title: text(&session["title"]), updated: text(&session["updatedAt"]) }).collect()
}

/// ACP's `usage` of a prompt answer; None when the agent sent none.
fn tokens(usage: &Value) -> Option<Tokens> {
    let count = |key: &str| usage[key].as_u64().unwrap_or_default();
    usage.is_object().then(|| Tokens { input: count("inputTokens"), output: count("outputTokens"), cached: count("cachedReadTokens"), total: count("totalTokens") })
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

/// Only the local session socket can publish these labels. A general ACP
/// update, even one that looks like this object, cannot create a footer.
pub(super) fn attached_plugin_status(status: &Value) -> Option<Event> {
    use crate::event::{PluginAccountLabel, PluginStatus, PluginStatusPart};
    let rows = status.as_array().filter(|rows| rows.len() <= 32)?;
    let mut plugins = Vec::new();
    for row in rows {
        let plugin = plugin_field(&row["plugin"])?;
        let mut parts = Vec::new();
        let mut labels = Vec::new();
        for part in row["parts"].as_array().filter(|list| list.len() <= 16)? {
            let text = part["text"].as_str().filter(|text| text.len() <= 128 && plugin_text(text))?;
            let tone = part["tone"].as_str().filter(|tone| matches!(*tone, "" | "ok" | "warn" | "error"))?;
            parts.push(PluginStatusPart { text: text.into(), tone: tone.into() });
        }
        let words: Vec<_> = parts.iter().map(|part| part.text.as_str()).collect();
        if !plugin_text(&words.concat()) || !plugin_text(&words.join(" ")) {
            return None;
        }
        for label in row["labels"].as_array().filter(|list| list.len() <= 16)? {
            labels.push(PluginAccountLabel { provider: plugin_field(&label["provider"])?, account: plugin_field(&label["account"])?, label: plugin_field(&label["label"])? });
        }
        plugins.push(PluginStatus { plugin, parts, labels });
    }
    Some(Event::PluginStatus { plugins })
}

fn plugin_field(field: &Value) -> Option<String> {
    field.as_str().filter(|text| text.len() <= 128 && !text.trim().is_empty() && plugin_text(text)).map(String::from)
}

/// Keep the log's credential rules. The footer also rejects account UUIDs
/// and short token prefixes (including a plugin's already shortened token).
fn plugin_text(text: &str) -> bool {
    !text.chars().any(|c| c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        && !text.as_bytes().windows(36).any(|bytes| bytes.iter().enumerate().all(|(i, b)| if matches!(i, 8 | 13 | 18 | 23) { *b == b'-' } else { b.is_ascii_hexdigit() }))
        && !text.as_bytes().windows(32).any(|bytes| bytes.iter().all(u8::is_ascii_hexdigit))
        && !crate::log::credential_hint(text)
        && crate::log::redact(text) == text
}

/// A server writes files itself. Stdio ACP gets this mark from fs/write_text_file instead.
/// Prefer the splice taken at write time, including on replay after a user edited the file.
pub(super) fn attached_write(update: &Value) -> Option<Event> {
    if update["sessionUpdate"] != "tool_call_update" || update["status"] != "completed" || update["toolCallId"].as_str()?.is_empty() {
        return None;
    }
    if let Some(mark) = update["_meta"]["agent"].get("wrote") {
        let path = write_path(mark)?;
        let count = |key: &str| usize::try_from(mark[key].as_u64()?).ok();
        let (first, removed, added) = (count("first")?, count("removed")?, count("added")?);
        let hashes = mark["hashes"].as_array()?;
        // The CLI omits checksums for longer splices. Partial or surplus checksums would
        // shift the attribution gutter or mistake a subsequent user edit for an agent line.
        if hashes.len() != if added <= 65_536 { added } else { 0 } {
            return None;
        }
        let hashes = hashes.iter().map(|hash| u32::try_from(hash.as_u64()?).ok()).collect::<Option<Vec<_>>>()?;
        // Never inflate a small server record into an unbounded line vector. Retain the
        // authored file in the review even when the marks exceed the patch budget.
        if first.checked_add(removed.max(added))? > crate::review::PATCH_LIMIT {
            return Some(Event::Wrote { path: path.into(), first: 0, removed: 0, added: 0, hashes: Vec::new() });
        }
        return Some(Event::Wrote { path: path.into(), first, removed, added, hashes });
    }
    // Older servers only sent an inline diff while the tool was live.
    let diff = update["content"].as_array()?.iter().find(|item| item["type"] == "diff")?;
    let path = write_path(diff)?;
    let before = match diff.get("oldText")? {
        Value::Null => "",
        text => text.as_str()?,
    };
    let after = diff["newText"].as_str()?;
    if before == after {
        return None;
    }
    if before.len().saturating_add(after.len()) > crate::review::PATCH_LIMIT {
        return Some(Event::Wrote { path: path.into(), first: 0, removed: 0, added: 0, hashes: Vec::new() });
    }
    Some(crate::review::wrote(Path::new(path), before, after))
}

fn write_path(mark: &Value) -> Option<&str> {
    // The host can run Windows even when this window runs on macOS.
    let path = mark["path"].as_str()?;
    let absolute = path.starts_with('/') || path.starts_with(r"\\") || matches!(path.as_bytes(), [drive, b':', b'/' | b'\\', ..] if drive.is_ascii_alphabetic());
    (absolute && !path.contains(char::is_control) && !path.split(['/', '\\']).any(|part| part == "..")).then_some(path)
}

/// The write as an `Event::Wrote`, the agent mark of the review's attribution gutter.
fn write_text_file(root: &Path, params: &Value) -> Result<Event, (i64, String)> {
    let path = inside(root, params)?;
    let content = params["content"].as_str().unwrap_or_default();
    // Lossy, so a file in another encoding keeps its unchanged lines unmarked; a missing file is empty.
    let before = std::fs::read(&path).map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).unwrap_or_default();
    std::fs::write(&path, content).map_err(|error| (INVALID_PARAMS, format!("Cannot write {}: {error}", path.display())))?;
    Ok(crate::review::wrote(&path, &before, content))
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};

    use super::*;
    use crate::agents::tests::block_on;

    /// What `agent acp` wrote during one recorded turn: a tool call that asked for permission, a plan, the reply.
    const TRANSCRIPT: &str = include_str!("../../../tests/acp-transcript.jsonl");

    #[test]
    fn slash_queue_policy_is_taken_from_the_matching_agent_snapshot() {
        let mut update = json!({
            "sessionUpdate": "available_commands_update",
            "availableCommands": [{"name": "help"}, {"name": "rename-title-ai"}, {"name":"skill:build"}]
        });
        let properties = |value: &Value| {
            let Event::Commands { commands } = event(value).unwrap() else { panic!("no command list") };
            commands.iter().map(|command| serde_json::to_value(command).unwrap()["wait_for_turn"].clone()).collect::<Vec<_>>()
        };
        assert_eq!(properties(&update), [Value::Null, Value::Null, Value::Null]);
        update["_meta"] = json!({"agent":{"waitCommands":["rename-title-ai", "skill:build"]}});
        assert_eq!(properties(&update), [json!(false), json!(true), json!(true)]);
        update["_meta"]["agent"]["waitCommands"] = json!([]);
        assert_eq!(properties(&update), [json!(false), json!(false), json!(false)]);
    }

    fn events(transcript: &str) -> Vec<Event> {
        let (rpc, _) = Rpc::spawn(&["cat".into()], ".", &[]).unwrap();
        let root = std::env::current_dir().unwrap();
        let events = transcript.lines().filter_map(|line| rpc.route(serde_json::from_str(line).unwrap())).filter_map(|message| handle(&rpc, &root, &message)).collect();
        rpc.kill();
        events
    }

    #[test]
    fn a_recorded_transcript_becomes_the_expected_events() {
        let expected: Vec<Event> = include_str!("../../../tests/acp-events.jsonl").lines().map(|line| serde_json::from_str(line).unwrap()).collect();
        assert_eq!(events(TRANSCRIPT), expected);
    }

    /// A later `agent acp`, driven like ADE: pickers set, a prompt with every content type that ran Todo, Read, Edit,
    /// Bash and AskUserQuestion with permissions and a question, a cancelled prompt, session/list, then the session
    /// closed, loaded with its history replayed, closed, resumed and closed.
    const FULL_TRANSCRIPT: &str = include_str!("../../../tests/acp-transcript-full.jsonl");

    #[test]
    fn the_full_recorded_transcript_becomes_the_expected_events() {
        let expected: Vec<Event> = include_str!("../../../tests/acp-events-full.jsonl").lines().map(|line| serde_json::from_str(line).unwrap()).collect();
        assert_eq!(events(FULL_TRANSCRIPT), expected);
        let answers: Vec<Value> = FULL_TRANSCRIPT.lines().map(|line| serde_json::from_str::<Value>(line).unwrap()).filter(|message| message["result"]["stopReason"].is_string()).collect();
        assert_eq!(answers[0]["result"]["stopReason"], "end_turn");
        assert_eq!(tokens(&answers[0]["result"]["usage"]), Some(Tokens { input: 12, output: 863, cached: 83_747, total: 107_336 }));
        assert_eq!(answers[1]["result"]["stopReason"], "cancelled");
    }

    #[test]
    fn the_recorded_capabilities_offer_every_session_method_ade_calls() {
        let initialize: Value = serde_json::from_str(FULL_TRANSCRIPT.lines().next().unwrap()).unwrap();
        let capabilities = &initialize["result"]["agentCapabilities"];
        assert!(["session/new", "session/load", "session/resume", "session/list", "session/close"].iter().all(|method| supports(capabilities, method)));
        assert!(!["session/load", "session/resume", "session/list", "session/close"].iter().any(|method| supports(&json!({}), method)));
    }

    #[cfg(unix)]
    #[test]
    fn an_agent_of_another_protocol_version_is_refused_and_stopped() {
        let pid_file = std::env::temp_dir().join(format!("ade-acp-version-{}", std::process::id()));
        let answer = r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":2}}"#;
        let script = format!("echo $$ > {}; read line; echo '{answer}'; exec sleep 30", pid_file.display());
        let (events, _received) = async_channel::unbounded();
        let error = block_on(start(&["sh".into(), "-c".into(), script], &Launch::default(), ".", "", events)).err().unwrap();
        assert!(error.contains("version 2"), "{error}");
        let pid: i32 = std::fs::read_to_string(&pid_file).unwrap().trim().parse().unwrap();
        std::fs::remove_file(&pid_file).unwrap();
        // `Rpc::kill` ends the group on a thread of its own.
        let gone = Instant::now() + Duration::from_secs(5);
        while unsafe { libc::kill(pid, 0) } == 0 && Instant::now() < gone {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(unsafe { libc::kill(pid, 0) }, -1, "the refused agent is stopped");
    }

    #[test]
    fn updates_bring_late_input_and_mode_changes_and_empty_ones_are_dropped() {
        let late = event(&json!({"sessionUpdate": "tool_call_update", "toolCallId": "t1", "rawInput": {"command": "ls"}}));
        assert!(matches!(late, Some(Event::ToolUpdate { input: Some(input), .. }) if input == json!({"command": "ls"})));
        assert_eq!(event(&json!({"sessionUpdate": "tool_call_update", "toolCallId": "t1"})), None);
        assert_eq!(event(&json!({"sessionUpdate": "current_mode_update", "currentModeId": "plan"})), Some(Event::Mode { id: "plan".into() }));
    }

    #[test]
    fn the_recorded_session_list_answer_becomes_stored_sessions() {
        let answer = FULL_TRANSCRIPT.lines().map(|line| serde_json::from_str::<Value>(line).unwrap()).find(|message| message["result"]["sessions"].is_array()).unwrap();
        let sessions = stored(&answer["result"]);
        assert_eq!((sessions[0].id.as_str(), sessions[0].cwd.as_str()), ("197c4343", "/private/tmp/ade-acp-rec"));
        assert!(!sessions[0].title.is_empty() && sessions[0].updated.contains('T'), "{sessions:?}");
    }

    #[test]
    fn a_loaded_session_replays_its_history_before_it_starts() {
        let (events, received) = async_channel::unbounded();
        let cwd = std::env::temp_dir().to_string_lossy().into_owned();
        let acp = block_on(load(&crate::fake::command(), &Launch::default(), &cwd, "s1", events)).unwrap();
        acp.close();
        let got: Vec<Event> = std::iter::from_fn(|| received.try_recv().ok()).take(3).collect();
        assert_eq!(got[..2], [Event::Replay, Event::User { text: "hello".into(), attachments: Vec::new() }]);
        assert!(matches!(&got[2], Event::Started { agent_session, resumed: true, .. } if agent_session == "s1"), "{got:?}");
    }

    #[test]
    fn a_prompt_the_agent_echoes_in_a_live_turn_is_not_a_second_user_event() {
        let (events, received) = async_channel::unbounded();
        let cwd = std::env::temp_dir().to_string_lossy().into_owned();
        let acp = block_on(start(&crate::fake::command(), &Launch::default(), &cwd, "", events)).unwrap();
        block_on(acp.prompt(vec![json!({"type": "text", "text": "hi"})])).unwrap();
        acp.close();
        let got: Vec<Event> = std::iter::from_fn(|| received.try_recv().ok()).collect();
        assert!(got.iter().any(|event| matches!(event, Event::AgentText { .. })), "{got:?}");
        assert!(!got.iter().any(|event| matches!(event, Event::User { .. })), "{got:?}");
    }

    #[test]
    fn close_sends_session_close_and_stops_an_agent_that_never_answers() {
        let (rpc, stdout) = Rpc::spawn(&["cat".into()], ".", &[]).unwrap();
        let acp = Acp { rpc: Arc::new(rpc), session: "s1".into(), capabilities: json!({"sessionCapabilities": {"close": {}}}) };
        acp.close();
        assert!(acp.rpc.killed(), "the exit is not reported as a crash");
        let mut lines = BufReader::new(stdout).lines();
        let sent: Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
        assert_eq!((sent["method"].as_str(), sent["params"]["sessionId"].as_str()), (Some("session/close"), Some("s1")));
        // `cat` echoes and never answers, so its stdout ends only when the grace runs out and the process is killed.
        assert!(lines.next().is_none());
    }

    #[test]
    fn close_without_the_capability_sends_nothing_and_stops_the_agent_at_once() {
        let (rpc, stdout) = Rpc::spawn(&["cat".into()], ".", &[]).unwrap();
        let acp = Acp { rpc: Arc::new(rpc), session: "s1".into(), capabilities: json!({}) };
        let started = Instant::now();
        acp.close().join().unwrap();
        assert!(started.elapsed() < CLOSE_GRACE, "{:?}", started.elapsed());
        assert!(BufReader::new(stdout).lines().next().is_none(), "nothing was sent");
    }

    #[test]
    fn a_reordered_transcript_fails_the_match() {
        let expected: Vec<Event> = include_str!("../../../tests/acp-events.jsonl").lines().map(|line| serde_json::from_str(line).unwrap()).collect();
        let mut lines: Vec<&str> = TRANSCRIPT.lines().collect();
        lines.reverse();
        assert_ne!(events(&lines.join("\n")), expected);
    }

    /// What `claude-agent-acp` 0.115.1 over Claude Code 2.1.339 wrote during one turn: a Write that asked for
    /// permission and the reply. The commands list is cut to two of its entries. The bridge sends each tool call with
    /// `rawInput: {}` and the real input in a later `tool_call_update`.
    #[test]
    fn the_claude_bridge_transcript_becomes_the_expected_events() {
        let expected: Vec<Event> = include_str!("../../../tests/claude-acp-events.jsonl").lines().map(|line| serde_json::from_str(line).unwrap()).collect();
        assert_eq!(events(include_str!("../../../tests/claude-acp-transcript.jsonl")), expected);
    }

    #[test]
    fn the_claude_bridge_rate_limit_becomes_the_limits() {
        let transcript = include_str!("../../../tests/claude-acp-transcript.jsonl");
        let messages: Vec<Value> = transcript.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
        let limits = messages.iter().find_map(|message| claude_limits(&message["params"]["update"])).expect("the bridge sends its rate limit");
        assert_eq!(limits.windows, [Limit { window: "7d".into(), used: 0.13 * 100., resets_at: 1797033600 }]);
        assert!(!limits.reached);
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
