//! Antigravity through Google's own `agy` CLI over the Agent Client Protocol. agy runs each turn with its own tools,
//! sign-in and plan quota: Google's terms allow its CLI as a subagent over ACP, not its OAuth in another client.
use serde_json::{Value, json};
use std::collections::HashSet;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::Duration;

use super::models::Model;
use super::{ApiError, Delta, Reply, Usage};
use crate::agent::permissions::{Decision, Kind, Request};

pub const PROVIDER: &str = "antigravity";
pub const PROGRAM: &str = "agy";
/// What agy's `usage_update` reports as the window of Gemini 4 Hydrogen; session/new names no size.
const CONTEXT_WINDOW: u64 = 1_048_576;
const MAX_TOKENS: u64 = 65_536;
/// agy's thinking levels, lowest first; `set_thinking` takes the highest the model offers up to the effort.
const LEVELS: [&str; 4] = ["low", "medium", "high", "xhigh"];

/// One sign-in of agy: a config directory of its own, or agy's own one when `home` is empty.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Profile {
    pub home: String,
    /// A Google account, whose tokens agy then keeps in `home`, not in the system's one keychain entry.
    pub personal: bool,
    /// `key` is a Vertex AI key, not a Gemini API one.
    pub vertex: bool,
    /// Where the API key is, `keychain:<service>` or `op://...`; empty for a Google sign-in. Read when agy starts and
    /// given to that process only, so no tool of this agent sees it.
    pub key: String,
}

/// What would point a profile's agy at another account or directory.
const FOREIGN_ENV: [&str; 14] = [
    "GOOGLE_APPLICATION_CREDENTIALS",
    "GEMINI_API_KEY",
    "GOOGLE_API_KEY",
    "GOOGLE_CLOUD_PROJECT",
    "GOOGLE_CLOUD_LOCATION",
    "GOOGLE_CLOUD_QUOTA_PROJECT",
    "GOOGLE_GENAI_USE_VERTEXAI",
    "GCLOUD_PROJECT",
    "CLOUDSDK_CORE_PROJECT",
    "AGY_ACP_CCPA_PROJECT",
    "AGY_ACP_ENABLE_OAUTH",
    "GEMINI_HOME",
    "AGY_CLI_FORCE_FILE_TOKEN_STORAGE",
    "SSH_CONNECTION",
];

impl Profile {
    /// `agy acp` on this sign-in.
    fn command(&self) -> Result<Command, String> {
        let mut command = crate::process::command(PROGRAM);
        command.arg("acp");
        if self.home.is_empty() && self.key.is_empty() {
            return Ok(command);
        }
        for name in FOREIGN_ENV {
            command.env_remove(name);
        }
        if !self.home.is_empty() {
            command.args(["--gemini-dir", &self.home, "--app-data-dir", "antigravity-acp"]);
            command.env("GEMINI_HOME", &self.home).env("AGY_ACP_FORCE_FILE_STORAGE", "1").env("AGY_CLI_DISABLE_AUTO_UPDATE", "true");
        }
        if self.personal {
            // Older agy versions keep the tokens in files only on a remote host, which SSH_CONNECTION tells them.
            command.env("AGY_CLI_FORCE_FILE_TOKEN_STORAGE", "1").env("SSH_CONNECTION", "127.0.0.1 0 127.0.0.1 0");
        }
        if !self.key.is_empty() {
            command.env(if self.vertex { "GOOGLE_API_KEY" } else { "GEMINI_API_KEY" }, read_key(&self.key)?);
        }
        Ok(command)
    }
}

/// The key a `keychain:<service>` or `op://...` reference names. An error never repeats what the program printed.
fn read_key(reference: &str) -> Result<String, String> {
    let (program, args) = match reference.strip_prefix("keychain:") {
        Some(service) => ("security", ["find-generic-password", "-s", service, "-w"].to_vec()),
        None => ("op", ["read", "--no-newline", reference].to_vec()),
    };
    let failed = || format!("Cannot read the Antigravity API key with `{program}`.");
    let output = crate::process::command(program).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().map_err(|_| failed())?;
    let key = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if output.status.success() && !key.is_empty() { Ok(key) } else { Err(failed()) }
}

/// Whether agy's error says the account's plan or key has nothing left for now, so another account may.
pub(super) fn out_of_quota(error: &str) -> bool {
    let error = error.to_lowercase();
    ["quota", "resource_exhausted", "resource exhausted", "rate limit", "ratelimit", "too many requests", "429"].iter().any(|sign| error.contains(sign))
}

/// One `agy acp` process and the ACP sessions it holds for this agent's conversations.
pub struct Agy {
    child: Child,
    stdin: ChildStdin,
    incoming: Receiver<Value>,
    next_id: u64,
    /// Each session id with what it holds: the messages sent to it and its replies, in the agent's history form.
    sessions: Vec<(String, Vec<Value>)>,
    /// "Don't ask again" answers, by `Request::grant`.
    granted: HashSet<String>,
}

impl Drop for Agy {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The models agy offers this account, from a throwaway session; none before `agy` is signed in, like a stopped Ollama.
pub fn models(profile: &Profile) -> Result<Vec<Model>, String> {
    let mut agy = Agy::spawn(profile)?;
    let never = AtomicBool::new(false);
    let created = match agy.call("session/new", json!({"cwd": std::env::temp_dir(), "mcpServers": []}), &never, &mut |_| None) {
        Err(error) if error.contains("Authentication required") => return Ok(Vec::new()),
        created => created?,
    };
    agy.call("session/close", json!({"sessionId": created["sessionId"]}), &never, &mut |_| None)?;
    Ok(parse_models(&created))
}

/// The `model` config option's choices; thinking levels are a separate option, set per turn from the effort.
fn parse_models(created: &Value) -> Vec<Model> {
    let options = config_option(created, "model")["options"].as_array().cloned().unwrap_or_default();
    let model = |option: &Value| {
        let id = option["value"].as_str()?;
        let name = option["name"].as_str().unwrap_or(id);
        Some(Model {
            provider: PROVIDER.into(),
            id: format!("{PROVIDER}/{id}"),
            name: name.into(),
            context_window: CONTEXT_WINDOW,
            max_tokens: MAX_TOKENS,
            accounts: Vec::new(),
            price: None,
            async_tools: false,
            default_effort: None,
            efforts: Vec::new(),
        })
    };
    options.iter().filter_map(model).collect()
}

fn config_option<'a>(result: &'a Value, id: &str) -> &'a Value {
    result["configOptions"].as_array().into_iter().flatten().find(|option| option["id"] == id).unwrap_or(&Value::Null)
}

impl Agy {
    pub fn spawn(profile: &Profile) -> Result<Agy, String> {
        let mut child = profile
            .command()?
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Cannot start `{PROGRAM} acp`: {e}. Install the Antigravity CLI and sign in with `{PROGRAM}`."))?;
        let stdin = child.stdin.take().expect("stdin is piped");
        let stdout = child.stdout.take().expect("stdout is piped");
        let (sender, incoming) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                // agy writes only JSON-RPC to stdout; a line that is not JSON is skipped, not fatal.
                if let Ok(message) = serde_json::from_str(&line)
                    && sender.send(message).is_err()
                {
                    return;
                }
            }
        });
        let mut agy = Agy { child, stdin, incoming, next_id: 0, sessions: Vec::new(), granted: HashSet::new() };
        let never = AtomicBool::new(false);
        agy.call("initialize", json!({"protocolVersion": 1, "clientCapabilities": {}}), &never, &mut |_| None)?;
        Ok(agy)
    }

    /// One agent turn as one ACP prompt: the session that holds the history so far gets only the new user messages; any
    /// other history starts a session with a transcript of it. agy's tool calls show as notices, its asks as permissions.
    pub fn send(&mut self, request: &Value, abort: &AtomicBool, on_delta: &mut dyn FnMut(Delta)) -> Result<Reply, ApiError> {
        let messages: Vec<Value> = request["messages"].as_array().into_iter().flatten().map(held_form).collect();
        let (session, prompt) = match continued(&self.sessions, &messages) {
            Some(index) => {
                let held = self.sessions[index].1.len();
                (self.sessions.remove(index).0, prompt_blocks(&messages[held..]))
            }
            None => (self.new_session(abort).map_err(ApiError::fatal)?, first_prompt(&messages)),
        };
        let model = request["model"].as_str().unwrap_or_default();
        self.set_model(&session, model.strip_prefix(&format!("{PROVIDER}/")).unwrap_or(model), effort(request), abort).map_err(ApiError::fatal)?;
        let mut text = String::new();
        let mut context_tokens = 0;
        let mut granted = std::mem::take(&mut self.granted);
        let mut on_message = |message: &Value| match message["method"].as_str() {
            Some("session/update") => {
                on_update(&message["params"]["update"], &mut text, &mut context_tokens, on_delta);
                None
            }
            Some("session/request_permission") => Some(permission(&message["params"], &mut granted, on_delta)),
            _ => None,
        };
        let result = self.call("session/prompt", json!({"sessionId": session, "prompt": prompt}), abort, &mut on_message);
        self.granted = granted;
        let result = result.map_err(ApiError::fatal)?;
        let reply = reply(&result, text, context_tokens);
        if reply.stop_reason == "end_turn" {
            let mut held = messages;
            held.push(reply.message.clone());
            self.sessions.push((session, held));
        }
        Ok(reply)
    }

    fn new_session(&mut self, abort: &AtomicBool) -> Result<String, String> {
        let cwd = std::env::current_dir().map_err(|e| format!("No working directory for agy: {e}."))?;
        let created = self.call("session/new", json!({"cwd": cwd, "mcpServers": []}), abort, &mut |_| None)?;
        created["sessionId"].as_str().map(String::from).ok_or("agy started no session.".into())
    }

    /// Sets the model, then the highest thinking level it offers up to `effort`.
    fn set_model(&mut self, session: &str, model: &str, effort: &str, abort: &AtomicBool) -> Result<(), String> {
        let set = self.call("session/set_config_option", json!({"sessionId": session, "configId": "model", "value": model}), abort, &mut |_| None)?;
        let offered: Vec<&str> = config_option(&set, "thought_level")["options"].as_array().into_iter().flatten().filter_map(|o| o["value"].as_str()).collect();
        let wanted = LEVELS.iter().position(|level| *level == effort).unwrap_or(LEVELS.len() - 1);
        let Some(level) = LEVELS[..=wanted].iter().rev().find(|level| offered.contains(level)) else { return Ok(()) };
        self.call("session/set_config_option", json!({"sessionId": session, "configId": "thought_level", "value": level}), abort, &mut |_| None)?;
        Ok(())
    }

    /// Sends a JSON-RPC request and waits for its answer. Messages from agy meanwhile go to `on_message`; a request among
    /// them gets its return value as the result, or "method not found" for None. `abort` cancels a prompt.
    fn call(&mut self, method: &str, params: Value, abort: &AtomicBool, on_message: &mut dyn FnMut(&Value) -> Option<Value>) -> Result<Value, String> {
        self.next_id += 1;
        let id = self.next_id;
        let session = params["sessionId"].clone();
        self.write(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
        let mut cancelled = false;
        loop {
            let message = match self.incoming.recv_timeout(Duration::from_millis(100)) {
                Ok(message) => message,
                Err(RecvTimeoutError::Timeout) => {
                    if method == "session/prompt" && !cancelled && abort.load(Ordering::Relaxed) {
                        cancelled = true;
                        self.write(&json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": session}}))?;
                    }
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return Err(format!("`{PROGRAM} acp` exited.")),
            };
            if message.get("method").is_none() {
                if message["id"] != id {
                    continue;
                }
                return match message.get("error") {
                    Some(error) => Err(format!("agy {method}: {}", super::shown(error["message"].as_str().unwrap_or(&error.to_string())))),
                    None => Ok(message["result"].clone()),
                };
            }
            let answer = on_message(&message);
            if message.get("id").is_some() {
                let reply = match answer {
                    Some(result) => json!({"jsonrpc": "2.0", "id": message["id"], "result": result}),
                    None => json!({"jsonrpc": "2.0", "id": message["id"], "error": {"code": -32601, "message": "Method not found"}}),
                };
                self.write(&reply)?;
            }
        }
    }

    fn write(&mut self, message: &Value) -> Result<(), String> {
        writeln!(self.stdin, "{message}").and_then(|_| self.stdin.flush()).map_err(|e| format!("`{PROGRAM} acp` stopped reading: {e}."))
    }
}

/// The session whose messages start `messages`, followed only by user messages.
pub(super) fn continued(sessions: &[(String, Vec<Value>)], messages: &[Value]) -> Option<usize> {
    sessions.iter().position(|(_, held)| messages.len() > held.len() && messages[..held.len()] == held[..] && messages[held.len()..].iter().all(|m| m["role"] == "user"))
}

/// A message as the session compares it: the cache breakpoint `request` puts on the last block moves every turn.
pub(super) fn held_form(message: &Value) -> Value {
    let mut message = message.clone();
    for block in message["content"].as_array_mut().into_iter().flatten() {
        if let Some(block) = block.as_object_mut() {
            block.remove("cache_control");
        }
    }
    message
}

/// The agent's effort as agy's thinking level; `max` is agy's top level.
fn effort(request: &Value) -> &str {
    match request["output_config"]["effort"].as_str() {
        Some("off" | "minimal" | "low") => "low",
        Some("medium") => "medium",
        Some("high") => "high",
        _ => "xhigh",
    }
}

/// The trailing user messages as ACP content blocks.
pub(super) fn prompt_blocks(messages: &[Value]) -> Vec<Value> {
    let mut blocks = Vec::new();
    for message in messages {
        match &message["content"] {
            Value::String(text) => blocks.push(json!({"type": "text", "text": text})),
            content => {
                for block in content.as_array().into_iter().flatten() {
                    match block["type"].as_str() {
                        Some("text") => blocks.push(json!({"type": "text", "text": block["text"]})),
                        Some("image") => blocks.push(json!({"type": "image", "mimeType": block["source"]["media_type"], "data": block["source"]["data"]})),
                        _ => {}
                    }
                }
            }
        }
    }
    blocks
}

/// A new session's prompt: a transcript of the conversation before the trailing user messages (another model's
/// turns, or a history agy lost), then those messages.
pub(super) fn first_prompt(messages: &[Value]) -> Vec<Value> {
    let start = messages.iter().rposition(|m| m["role"] != "user").map_or(0, |i| i + 1);
    let mut blocks = Vec::new();
    if start > 0 {
        blocks.push(json!({"type": "text", "text": format!("The conversation so far, for context:\n\n{}", transcript(&messages[..start]))}));
    }
    blocks.extend(prompt_blocks(&messages[start..]));
    blocks
}

// shortcut: tool inputs and results are cut to 2,000 characters each; summarize instead if long sessions lose detail.
fn transcript(messages: &[Value]) -> String {
    let cut = |text: &str| text.chars().take(2000).collect::<String>();
    let mut lines = Vec::new();
    for message in messages {
        let role = if message["role"] == "user" { "User" } else { "Assistant" };
        let blocks = match &message["content"] {
            Value::String(text) => vec![json!({"type": "text", "text": text})],
            content => content.as_array().cloned().unwrap_or_default(),
        };
        for block in blocks {
            let line = match block["type"].as_str() {
                Some("text") => format!("{role}: {}", block["text"].as_str().unwrap_or_default()),
                Some("tool_use") => format!("{role} called {}: {}", block["name"].as_str().unwrap_or_default(), cut(&block["input"].to_string())),
                Some("tool_result") => format!("Tool result: {}", cut(&tool_result_text(&block["content"]))),
                Some("image") => format!("{role}: [image]"),
                _ => continue,
            };
            lines.push(line);
        }
    }
    lines.join("\n\n")
}

fn tool_result_text(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        blocks => blocks.as_array().into_iter().flatten().filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n"),
    }
}

/// Streams a `session/update`: message and thought chunks, a notice per tool call, the context in use.
fn on_update(update: &Value, text: &mut String, context_tokens: &mut u64, on_delta: &mut dyn FnMut(Delta)) {
    match update["sessionUpdate"].as_str() {
        Some("agent_message_chunk") => {
            let chunk = update["content"]["text"].as_str().unwrap_or_default();
            text.push_str(chunk);
            on_delta(Delta::Text(chunk));
        }
        Some("agent_thought_chunk") => on_delta(Delta::Thinking(update["content"]["text"].as_str().unwrap_or_default())),
        Some("tool_call") => on_delta(Delta::Notice(&format!("agy: {}", super::shown(update["title"].as_str().unwrap_or("tool call"))))),
        Some("usage_update") => *context_tokens = update["used"].as_u64().unwrap_or(*context_tokens),
        _ => {}
    }
}

/// Answers `session/request_permission` with the user's decision, asked through `Delta::Permission`. A caller that
/// cannot ask (a quiet send) drops the reply, which denies.
fn permission(params: &Value, granted: &mut HashSet<String>, on_delta: &mut dyn FnMut(Delta)) -> Value {
    let request = permission_request(&params["toolCall"]);
    let decision = if granted.contains(&request.grant) {
        Decision::Allow
    } else {
        let grant = request.grant.clone();
        let (reply, answer) = mpsc::channel();
        on_delta(Delta::Permission(request, reply));
        let decision = answer.recv().unwrap_or(Decision::Deny);
        if matches!(decision, Decision::AllowAlways) {
            granted.insert(grant);
        }
        decision
    };
    let wanted: &[&str] = match decision {
        Decision::Allow | Decision::AllowAlways => &["allow_once", "allow_always"],
        Decision::Deny | Decision::Redirect(_) => &["reject_once", "reject_always"],
    };
    let options = params["options"].as_array().into_iter().flatten();
    match options.into_iter().find(|o| wanted.contains(&o["kind"].as_str().unwrap_or_default())) {
        Some(option) => json!({"outcome": {"outcome": "selected", "optionId": option["optionId"]}}),
        None => json!({"outcome": {"outcome": "cancelled"}}),
    }
}

fn permission_request(call: &Value) -> Request {
    let title = super::shown(call["title"].as_str().unwrap_or("a tool call"));
    let paths: Vec<String> = call["locations"].as_array().into_iter().flatten().filter_map(|l| l["path"].as_str()).map(super::shown).collect();
    let (kind, question, detail) = match call["kind"].as_str() {
        Some("execute") => (Kind::Command, "Allow Antigravity to run this command?", call["rawInput"]["CommandLine"].as_str().map_or(title, super::shown)),
        Some("edit" | "delete" | "move") if !paths.is_empty() => (Kind::Edit, "Allow Antigravity to change these files?", paths.join("\n")),
        Some("fetch") => (Kind::Web, "Allow Antigravity to fetch this?", title),
        _ => (Kind::Plugin, "Allow Antigravity to do this?", title),
    };
    // A title alone can name different calls, so "don't ask again" beyond commands and files covers the exact input.
    let covered = match kind {
        Kind::Command | Kind::Edit => detail.clone(),
        _ => format!("{detail}\n{}", call["rawInput"]),
    };
    Request { kind, question, grant: format!("agy:{}:{covered}", kind.label()), detail }
}

/// The prompt's result as the agent's reply: the streamed text, ACP's stop reason, its token counts.
fn reply(result: &Value, text: String, context_tokens: u64) -> Reply {
    let usage = &result["usage"];
    let count = |key: &str| usage[key].as_u64().unwrap_or(0);
    let usage = Usage { input: count("inputTokens"), output: count("outputTokens") + count("thoughtTokens"), cache_read: count("cachedReadTokens"), cache_write: count("cachedWriteTokens") };
    let stop_reason = match result["stopReason"].as_str() {
        Some("cancelled") => "aborted",
        Some("max_tokens") => "max_tokens",
        Some("refusal") => "refusal",
        _ => "end_turn",
    };
    let content = if text.is_empty() { json!([]) } else { json!([{"type": "text", "text": text}]) };
    Reply {
        message: json!({"role": "assistant", "content": content}),
        stop_reason: stop_reason.into(),
        context_tokens: if context_tokens > 0 { context_tokens } else { usage.context_tokens() },
        usage,
        ..Reply::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_profile_without_a_folder_still_uses_its_key() {
        // No such reference: reading it is what fails, so the key was asked for.
        let keyed = Profile { key: "op://agent-test/no-such-item/key".into(), ..Profile::default() };
        assert!(keyed.command().unwrap_err().contains("API key"));
        let own = Profile::default().command().unwrap();
        assert_eq!((own.get_args().collect::<Vec<_>>(), own.get_envs().any(|(name, _)| name == "GEMINI_HOME")), (vec![std::ffi::OsStr::new("acp")], false));
    }

    fn user(text: &str) -> Value {
        json!({"role": "user", "content": [{"type": "text", "text": text}]})
    }

    fn assistant(text: &str) -> Value {
        json!({"role": "assistant", "content": [{"type": "text", "text": text}]})
    }

    #[test]
    fn a_session_continues_only_the_history_it_holds() {
        let held = vec![user("hi"), assistant("hello")];
        let sessions = [("s".to_string(), held.clone())];
        let mut next = held.clone();
        next.push(user("again"));
        assert_eq!(continued(&sessions, &next), Some(0));
        let mut cached = next.clone();
        cached[1]["content"][0]["cache_control"] = json!({"type": "ephemeral"});
        let cached: Vec<Value> = cached.iter().map(held_form).collect();
        assert_eq!(continued(&sessions, &cached), Some(0), "the moving cache breakpoint is not a change");
        assert_eq!(continued(&sessions, &[user("hi"), assistant("other"), user("again")]), None);
        assert_eq!(continued(&sessions, &held), None, "nothing new to send");
        let mut other_reply = held;
        other_reply.push(assistant("more"));
        assert_eq!(continued(&sessions, &other_reply), None, "a reply agy never gave");
    }

    #[test]
    fn a_new_session_gets_the_earlier_turns_as_a_transcript() {
        let messages = vec![
            user("fix it"),
            json!({"role": "assistant", "content": [{"type": "tool_use", "id": "t", "name": "Read", "input": {"file_path": "a.rs"}}]}),
            json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t", "content": "fn a() {}"}]}),
            assistant("done"),
            user("now test it"),
        ];
        let prompt = first_prompt(&messages);
        assert_eq!(prompt.len(), 2);
        let transcript = prompt[0]["text"].as_str().unwrap();
        assert!(transcript.contains("User: fix it") && transcript.contains("Assistant called Read: {\"file_path\":\"a.rs\"}"));
        assert!(transcript.contains("Tool result: fn a() {}") && transcript.contains("Assistant: done"));
        assert_eq!(prompt[1], json!({"type": "text", "text": "now test it"}));
        assert_eq!(first_prompt(&[user("only")]), vec![json!({"type": "text", "text": "only"})]);
    }

    #[test]
    fn models_come_from_the_model_option_and_effort_maps_to_a_level() {
        let created = json!({"configOptions": [{"id": "model", "options": [{"value": "gemini-4-hydrogen", "name": "Gemini 4 Hydrogen"}]}]});
        let models = parse_models(&created);
        assert_eq!((models[0].id.as_str(), models[0].name.as_str(), models[0].provider.as_str()), ("antigravity/gemini-4-hydrogen", "Gemini 4 Hydrogen", PROVIDER));
        assert_eq!(effort(&json!({"output_config": {"effort": "minimal"}})), "low");
        assert_eq!(effort(&json!({"output_config": {"effort": "max"}})), "xhigh");
    }

    #[test]
    fn a_permission_ask_follows_the_users_decision_and_remembers_always() {
        let params = json!({
            "toolCall": {"kind": "execute", "title": "ls", "rawInput": {"CommandLine": "ls -la"}},
            "options": [{"optionId": "allow", "kind": "allow_once"}, {"optionId": "deny", "kind": "reject_once"}],
        });
        let mut granted = HashSet::new();
        let mut asked = Vec::new();
        let denied = permission(&params, &mut granted, &mut |delta: Delta| {
            if let Delta::Permission(_, reply) = delta {
                reply.send(Decision::Deny).unwrap();
            }
        });
        assert_eq!(denied["outcome"]["optionId"], "deny");
        let always = permission(&params, &mut granted, &mut |delta: Delta| {
            if let Delta::Permission(request, reply) = delta {
                asked.push(request.detail.clone());
                reply.send(Decision::AllowAlways).unwrap();
            }
        });
        assert_eq!(always["outcome"]["optionId"], "allow");
        assert_eq!(asked, ["ls -la"]);
        let again = permission(&params, &mut granted, &mut |_| panic!("a granted command is not asked again"));
        assert_eq!(again["outcome"]["optionId"], "allow");
        let other = |input: &str| permission_request(&json!({"kind": "other", "title": "Browse", "rawInput": {"url": input}})).grant;
        assert_ne!(other("a"), other("b"), "an always on one input does not cover another under the same title");
        let unasked = permission(&params, &mut HashSet::new(), &mut |_| {});
        assert_eq!(unasked["outcome"]["optionId"], "deny", "a caller that cannot ask denies");
    }

    #[test]
    fn the_prompt_result_becomes_the_reply() {
        let result = json!({"stopReason": "end_turn", "usage": {"inputTokens": 100, "outputTokens": 20, "thoughtTokens": 5, "cachedReadTokens": 40}});
        let reply = reply(&result, "pong".into(), 24_420);
        assert_eq!(reply.message, assistant("pong"));
        assert_eq!((reply.stop_reason.as_str(), reply.context_tokens), ("end_turn", 24_420));
        assert_eq!(reply.usage, Usage { input: 100, output: 25, cache_read: 40, cache_write: 0 });
        assert_eq!(super::reply(&json!({"stopReason": "cancelled"}), String::new(), 0).stop_reason, "aborted");
    }
}
