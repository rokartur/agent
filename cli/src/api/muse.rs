//! Muse Code through Meta's own `muse` CLI over the Muse Session Protocol (`muse serve`, JSON-RPC lines). Muse runs
//! each turn with its own tools, sandbox and sign-in: Meta's subscription "works only through the Muse Code CLI".
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::Duration;

use super::antigravity::{continued, first_prompt, held_form, prompt_blocks};
use super::models::Model;
use super::{ApiError, Delta, Reply, Usage, shown};
use crate::agent::permissions::{Decision, Kind, Request};

pub const PROVIDER: &str = "muse-code";
pub const PROGRAM: &str = "muse";
/// Muse Spark's window, for a catalog row that declares none.
const CONTEXT_WINDOW: u64 = 1_048_576;
const MAX_TOKENS: u64 = 131_072;
/// How long a request outside a turn may wait; a session start also starts its MCP servers.
const CALL_TIMEOUT: Duration = Duration::from_secs(60);

/// One `muse serve` process and the sessions it holds for this agent's conversations.
pub struct Muse {
    child: Child,
    stdin: ChildStdin,
    incoming: Receiver<Value>,
    next_id: u64,
    /// Each session id with what it holds: the messages sent to it and its replies, in the agent's history form.
    sessions: Vec<(String, Vec<Value>)>,
    /// "Don't ask again" answers, by `Request::grant`.
    granted: HashSet<String>,
}

impl Drop for Muse {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The models Muse offers, from a host that can neither run commands nor write.
pub fn models() -> Result<Vec<Model>, String> {
    let mut muse = Muse::spawn(&["--disable-shell", "--disable-write", "--no-session-log"])?;
    Ok(parse_models(&muse.call("model/list", json!({}))?))
}

fn parse_models(listed: &Value) -> Vec<Model> {
    let mut models = Vec::new();
    for entry in listed["models"].as_array().into_iter().flatten() {
        let Some(id) = entry["modelId"].as_str() else { continue };
        let name = entry["displayLabel"].as_str().filter(|label| !label.trim().is_empty()).unwrap_or(id);
        models.push(Model {
            provider: PROVIDER.into(),
            id: format!("{PROVIDER}/{id}"),
            name: name.into(),
            context_window: entry["contextLimit"].as_u64().unwrap_or(CONTEXT_WINDOW),
            max_tokens: entry["outputLimit"].as_u64().unwrap_or(MAX_TOKENS),
            accounts: Vec::new(),
            price: None,
            async_tools: false,
            default_effort: None,
            // "unknown" when Muse cannot say; a turn then keeps Muse's default effort.
            efforts: entry["variants"].as_array().into_iter().flatten().filter_map(|e| Some(e.as_str()?.to_string())).collect(),
        });
    }
    models
}

impl Muse {
    pub fn spawn(flags: &[&str]) -> Result<Muse, String> {
        let mut child = crate::process::command(PROGRAM)
            .arg("serve")
            .args(flags)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Cannot start `{PROGRAM} serve`: {e}. Install Muse Code and sign in with `{PROGRAM} login`."))?;
        let stdin = child.stdin.take().expect("stdin is piped");
        let stdout = child.stdout.take().expect("stdout is piped");
        let (sender, incoming) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Ok(message) = serde_json::from_str(&line)
                    && sender.send(message).is_err()
                {
                    return;
                }
            }
        });
        let mut muse = Muse { child, stdin, incoming, next_id: 0, sessions: Vec::new(), granted: HashSet::new() };
        let client = json!({"name": "agent", "title": "agent", "version": env!("CARGO_PKG_VERSION")});
        let initialized = muse.call("initialize", json!({"clientInfo": client, "capabilities": {"userInputDialogs": false}}))?;
        if initialized["schema"]["version"] != 1 {
            return Err(format!("`{PROGRAM} serve` speaks session protocol {}, this agent speaks 1.", initialized["schema"]["version"]));
        }
        muse.write(&json!({"jsonrpc": "2.0", "method": "initialized"}))?;
        Ok(muse)
    }

    /// One agent turn as one Muse turn: the session that holds the history so far gets only the new user messages; any
    /// other history starts a session with a transcript of it. Muse's tool calls show as notices, its approvals as permissions.
    pub fn send(&mut self, request: &Value, efforts: &[String], abort: &AtomicBool, on_delta: &mut dyn FnMut(Delta)) -> Result<Reply, ApiError> {
        let messages: Vec<Value> = request["messages"].as_array().into_iter().flatten().map(held_form).collect();
        let model = request["model"].as_str().unwrap_or_default();
        let model = model.strip_prefix(&format!("{PROVIDER}/")).unwrap_or(model);
        let (session, blocks) = match continued(&self.sessions, &messages) {
            Some(index) => {
                let held = self.sessions[index].1.len();
                let session = self.sessions.remove(index).0;
                // The user may have picked another Muse model since the last turn; the same one is a no-op.
                self.command("session/setModel", json!({"sessionId": session, "model": {"modelId": model}})).map_err(ApiError::fatal)?;
                (session, prompt_blocks(&messages[held..]))
            }
            None => (self.start_session(model).map_err(ApiError::fatal)?, first_prompt(&messages)),
        };
        let mut turn = json!({"sessionId": session, "input": blocks.iter().map(part).collect::<Vec<_>>()});
        if let Some(effort) = request["output_config"]["effort"].as_str().filter(|_| !efforts.is_empty()) {
            turn["reasoningEffort"] = json!(super::codex::effort(effort, efforts));
        }
        let reply = self.turn(&session, turn, abort, on_delta)?;
        if reply.stop_reason == "end_turn" {
            let mut held = messages;
            held.push(reply.message.clone());
            self.sessions.push((session, held));
        }
        Ok(reply)
    }

    // Muse takes a Windows root in the verbatim `\\?\` form std keeps, as T3 Code's `museWorkspaceRoot` sends it.
    #[allow(clippy::disallowed_methods)]
    fn start_session(&mut self, model: &str) -> Result<String, String> {
        let cwd = std::env::current_dir().and_then(std::fs::canonicalize).map_err(|e| format!("No working directory for Muse Code: {e}."))?;
        let started = self.command("session/start", json!({"workspaceRoot": cwd, "modelId": model, "approvalMode": "promptUnmatched"}))?;
        started["session"]["sessionId"].as_str().map(String::from).ok_or("Muse Code started no session.".into())
    }

    /// Starts a turn and streams its items until `turn/completed`. `abort` interrupts it; Muse then ends it as cancelled.
    fn turn(&mut self, session: &str, mut params: Value, abort: &AtomicBool, on_delta: &mut dyn FnMut(Delta)) -> Result<Reply, ApiError> {
        let mut turn_id = uuid_v7();
        params["commandId"] = json!(turn_id);
        let start = self.request("turn/start", params).map_err(ApiError::fatal)?;
        let mut stream = Stream::default();
        let mut approved = HashSet::new();
        let mut interrupted = false;
        loop {
            let message = match self.incoming.recv_timeout(Duration::from_millis(100)) {
                Ok(message) => message,
                Err(RecvTimeoutError::Timeout) => {
                    if !interrupted && abort.load(Ordering::Relaxed) {
                        interrupted = true;
                        self.request("turn/interrupt", json!({"commandId": uuid_v7(), "sessionId": session, "turnId": turn_id})).map_err(ApiError::fatal)?;
                    }
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return Err(ApiError::fatal(format!("`{PROGRAM} serve` exited."))),
            };
            let params = &message["params"];
            match message["method"].as_str() {
                None if message["id"] == start => turn_id = answer("turn/start", &message).map_err(ApiError::fatal)?["turnId"].as_str().unwrap_or(&turn_id).to_string(),
                // The ack of an approval decision or an interrupt.
                None => {
                    if let Err(error) = answer("command", &message) {
                        on_delta(Delta::Notice(&error));
                    }
                }
                Some(_) if params["sessionId"] != session => self.refuse(&message).map_err(ApiError::fatal)?,
                Some("item/started" | "item/updated" | "item/completed") if params["item"]["turnId"] == turn_id.as_str() => {
                    stream.item(&params["item"], message["method"] == "item/completed", on_delta)
                }
                Some("item/delta") => stream.delta(params, on_delta),
                Some("session/contextUsage") => stream.context_tokens = params["usedTokens"].as_u64().unwrap_or(stream.context_tokens),
                Some(method @ ("approval/requested" | "approval/updated")) => {
                    // An update names the next stage of a shell pipeline once the one before it is decided.
                    if method == "approval/updated" && (params["change"]["kind"] != "stageResolved" || params["change"]["requirementId"] == params["currentRequirementId"]) {
                        continue;
                    }
                    let approval = params["approvalId"].as_str().unwrap_or_default().to_string();
                    let decision = if approved.contains(&approval) { Decision::Allow } else { approve(params, &mut self.granted, on_delta) };
                    if !matches!(decision, Decision::Deny) {
                        approved.insert(approval);
                    }
                    self.decide(params, decision).map_err(ApiError::fatal)?;
                }
                Some("turn/completed") if params["turnId"] == turn_id.as_str() => return finished(params, stream),
                _ => self.refuse(&message).map_err(ApiError::fatal)?,
            }
        }
    }

    /// Answers an approval with the offered choice that applies `decision`; one that offers none is left to Muse.
    fn decide(&mut self, params: &Value, decision: Decision) -> Result<(), String> {
        let wanted: &[&str] = match decision {
            Decision::Allow => &["approved"],
            Decision::AllowAlways => &["approvedForSession", "approved"],
            Decision::Deny | Decision::Redirect(_) => &["denied", "abort"],
        };
        let choices = params["availableChoices"].as_array().cloned().unwrap_or_default();
        let Some(choice) = wanted.iter().find_map(|wanted| choices.iter().find(|choice| choice["decision"] == *wanted)) else { return Ok(()) };
        let decide = json!({
            "commandId": uuid_v7(),
            "sessionId": params["sessionId"],
            "approvalId": params["approvalId"],
            "requirementId": params["currentRequirementId"],
            "choiceId": choice["choiceId"],
        });
        self.request("approval/decide", decide).map(|_| ())
    }

    /// A command: a request with the UUIDv7 idempotency handle MSP requires.
    fn command(&mut self, method: &str, mut params: Value) -> Result<Value, String> {
        params["commandId"] = json!(uuid_v7());
        self.call(method, params)
    }

    /// Sends a request and waits for its answer; notifications meanwhile are skipped, requests from Muse refused.
    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.request(method, params)?;
        loop {
            let message = match self.incoming.recv_timeout(CALL_TIMEOUT) {
                Ok(message) => message,
                Err(RecvTimeoutError::Timeout) => return Err(format!("`{PROGRAM} serve` did not answer {method} in {}s.", CALL_TIMEOUT.as_secs())),
                Err(RecvTimeoutError::Disconnected) => return Err(format!("`{PROGRAM} serve` exited.")),
            };
            if message.get("method").is_none() && message["id"] == id {
                return answer(method, &message);
            }
            self.refuse(&message)?;
        }
    }

    fn request(&mut self, method: &str, params: Value) -> Result<u64, String> {
        self.next_id += 1;
        self.write(&json!({"jsonrpc": "2.0", "id": self.next_id, "method": method, "params": params}))?;
        Ok(self.next_id)
    }

    /// Answers a request from Muse this agent does not serve; anything else needs no answer.
    fn refuse(&mut self, message: &Value) -> Result<(), String> {
        if message.get("method").is_none() || message.get("id").is_none() {
            return Ok(());
        }
        self.write(&json!({"jsonrpc": "2.0", "id": message["id"], "error": {"code": -32601, "message": "Method not found"}}))
    }

    fn write(&mut self, message: &Value) -> Result<(), String> {
        writeln!(self.stdin, "{message}").and_then(|_| self.stdin.flush()).map_err(|e| format!("`{PROGRAM} serve` stopped reading: {e}."))
    }
}

fn answer(method: &str, message: &Value) -> Result<Value, String> {
    match message.get("error") {
        Some(error) => Err(format!("muse {method}: {}", shown(error["message"].as_str().unwrap_or(&error.to_string())))),
        None => Ok(message["result"].clone()),
    }
}

/// What a turn showed so far.
#[derive(Default)]
struct Stream {
    /// The kind of each item of this turn, by id; deltas name only the item.
    kinds: HashMap<String, String>,
    /// The agent messages in order, each with the text shown of it.
    messages: Vec<(String, String)>,
    context_tokens: u64,
}

impl Stream {
    fn item(&mut self, item: &Value, completed: bool, on_delta: &mut dyn FnMut(Delta)) {
        let (Some(id), Some(kind)) = (item["itemId"].as_str(), item["kind"].as_str()) else { return };
        self.kinds.insert(id.into(), kind.into());
        match kind {
            // A single-shot message never streams, so its full text may hold more than its deltas did.
            "agentMessage" => {
                if let Some(full) = item["text"].as_str().filter(|text| !text.is_empty()) {
                    let text = self.message(id, on_delta);
                    if let Some(rest) = full.strip_prefix(text.as_str()).filter(|rest| !rest.is_empty()).map(String::from) {
                        on_delta(Delta::Text(&rest));
                        text.push_str(&rest);
                    }
                }
            }
            "toolCall" if completed => {
                let call = item["commandText"].as_str().or(item["tool"].as_str()).unwrap_or("tool call");
                on_delta(Delta::Notice(&format!("muse: {}", shown(call))));
            }
            _ => {}
        }
    }

    fn delta(&mut self, params: &Value, on_delta: &mut dyn FnMut(Delta)) {
        let (Some(id), Some(chunk)) = (params["itemId"].as_str(), params["delta"].as_str()) else { return };
        if chunk.is_empty() {
            return;
        }
        match self.kinds.get(id).map(String::as_str) {
            Some("agentMessage") if params.get("field").is_none_or(|field| *field == "text") => {
                self.message(id, on_delta).push_str(chunk);
                on_delta(Delta::Text(chunk));
            }
            Some("reasoning") => on_delta(Delta::Thinking(chunk)),
            _ => {}
        }
    }

    /// The text shown of message `id`; a new message after another starts a paragraph.
    fn message(&mut self, id: &str, on_delta: &mut dyn FnMut(Delta)) -> &mut String {
        let index = match self.messages.iter().position(|(message, _)| message == id) {
            Some(index) => index,
            None => {
                if !self.messages.is_empty() {
                    on_delta(Delta::Text("\n\n"));
                }
                self.messages.push((id.into(), String::new()));
                self.messages.len() - 1
            }
        };
        &mut self.messages[index].1
    }
}

/// `turn/completed` as the agent's reply, or the turn's error.
fn finished(params: &Value, stream: Stream) -> Result<Reply, ApiError> {
    let stop_reason = match params["terminal"].as_str() {
        Some("completed") => "end_turn",
        Some("cancelled") => "aborted",
        _ => return Err(turn_error(params)),
    };
    let usage = usage(&params["usage"]);
    let text = stream.messages.into_iter().map(|(_, text)| text).collect::<Vec<_>>().join("\n\n");
    let content = if text.is_empty() { json!([]) } else { json!([{"type": "text", "text": text}]) };
    Ok(Reply {
        message: json!({"role": "assistant", "content": content}),
        stop_reason: stop_reason.into(),
        context_tokens: if stream.context_tokens > 0 { stream.context_tokens } else { usage.context_tokens() },
        usage,
        ..Reply::default()
    })
}

fn turn_error(params: &Value) -> ApiError {
    let error = &params["error"];
    let message = shown(error["message"].as_str().or(params["reason"].as_str()).unwrap_or("the turn failed"));
    if error["kind"] == "authRequired" {
        return ApiError::fatal(format!("Muse Code is not signed in: {message} Run `{PROGRAM} login`."));
    }
    if let Some(at) = error["quota"]["resetsAtMs"].as_f64() {
        return ApiError::fatal(format!("Muse Code is over its usage limit: {message} It resets {}.", super::accounts::resets_in(at as u64)));
    }
    let message = format!("Muse Code: {message}");
    if error["retryable"] == true { ApiError::retryable(message) } else { ApiError::fatal(message) }
}

fn usage(usage: &Value) -> Usage {
    let count = |key: &str| usage[key].as_u64().unwrap_or(0);
    // shortcut: Meta counts cached tokens inside the input, as OpenAI does, and the agent beside it; check the split against `muse usage` if costs look off.
    let cache_read = usage["cacheReadTokens"].as_u64().unwrap_or(count("cachedTokens"));
    Usage { input: count("inputTokens").saturating_sub(cache_read), output: count("outputTokens"), cache_read, cache_write: count("cacheWriteTokens") }
}

/// The user's decision on a Muse approval, asked through `Delta::Permission` unless an earlier "always" covers it. A
/// caller that cannot ask (a quiet send) drops the reply, which denies.
fn approve(params: &Value, granted: &mut HashSet<String>, on_delta: &mut dyn FnMut(Delta)) -> Decision {
    let request = permission_request(params);
    if granted.contains(&request.grant) {
        return Decision::Allow;
    }
    let grant = request.grant.clone();
    let (reply, answer) = mpsc::channel();
    on_delta(Delta::Permission(request, reply));
    let decision = answer.recv().unwrap_or(Decision::Deny);
    if matches!(decision, Decision::AllowAlways) {
        granted.insert(grant);
    }
    decision
}

fn permission_request(params: &Value) -> Request {
    let subject = &params["subject"];
    let field = |key: &str| subject[key].as_str().unwrap_or_default().to_string();
    let (kind, question, covered) = match subject["kind"].as_str() {
        Some("shell") => (Kind::Command, "Allow Muse Code to run this command?", field("command")),
        Some("fileAccess") if subject["access"] == "write" => (Kind::Edit, "Allow Muse Code to change this file?", field("path")),
        Some("fileAccess") => (Kind::Plugin, "Allow Muse Code to read this file?", field("path")),
        Some("network") => (Kind::Web, "Allow Muse Code to reach this host?", field("host")),
        _ => (Kind::Plugin, "Allow Muse Code to do this?", format!("{} {}", field("toolName"), params["rawArgs"].as_str().unwrap_or_default())),
    };
    // Whole, unlike `shown`'s 500 characters: a tail past them must be seen before it runs, and an "always" must not cover it.
    let detail = covered.chars().filter(|c| !c.is_control() || *c == '\n').collect();
    Request { kind, question, grant: format!("{PROVIDER}:{}:{covered}", kind.label()), detail }
}

/// An ACP prompt block, as `first_prompt` builds them, as an MSP turn input part.
fn part(block: &Value) -> Value {
    match block["type"].as_str() {
        Some("image") => json!({"type": "image", "mediaType": block["mimeType"], "base64Data": block["data"]}),
        _ => block.clone(),
    }
}

/// A UUIDv7: time-ordered, the idempotency handle every MSP command carries.
fn uuid_v7() -> String {
    let time = format!("{:012x}", crate::process::now_ms() & 0xffff_ffff_ffff);
    let random = super::oauth::random_hex(10);
    let variant = ["8", "9", "a", "b"][usize::from_str_radix(&random[3..4], 16).expect("hex digit") & 3];
    format!("{}-{}-7{}-{variant}{}-{}", &time[..8], &time[8..], &random[..3], &random[4..7], &random[7..19])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_come_from_the_catalog_with_their_sizes_and_efforts() {
        let listed = json!({"models": [
            {"modelId": "muse-spark-1.3", "displayLabel": "Muse Spark 1.3", "contextLimit": 1_048_576, "outputLimit": 65_536, "variants": ["low", "high", "max"]},
            {"modelId": "muse-ember-1.1", "displayLabel": " ", "contextLimit": null, "outputLimit": null, "variants": "unknown"},
        ]});
        let models = parse_models(&listed);
        assert_eq!((models[0].id.as_str(), models[0].name.as_str(), models[0].max_tokens), ("muse-code/muse-spark-1.3", "Muse Spark 1.3", 65_536));
        assert_eq!(models[0].efforts, ["low", "high", "max"]);
        assert_eq!((models[1].name.as_str(), models[1].context_window, models[1].efforts.len()), ("muse-ember-1.1", CONTEXT_WINDOW, 0));
    }

    #[test]
    fn deltas_and_single_shot_messages_stream_once_each() {
        let mut stream = Stream::default();
        let mut text = String::new();
        let mut thinking = String::new();
        let mut on_delta = |delta: Delta| match delta {
            Delta::Text(chunk) => text.push_str(chunk),
            Delta::Thinking(text) => thinking.push_str(text),
            _ => {}
        };
        stream.item(&json!({"itemId": "r", "kind": "reasoning"}), false, &mut on_delta);
        stream.delta(&json!({"itemId": "r", "delta": "hmm", "field": "summary.0"}), &mut on_delta);
        stream.item(&json!({"itemId": "a", "kind": "agentMessage"}), false, &mut on_delta);
        stream.delta(&json!({"itemId": "a", "delta": "Hel"}), &mut on_delta);
        stream.item(&json!({"itemId": "a", "kind": "agentMessage", "text": "Hello"}), true, &mut on_delta);
        stream.delta(&json!({"itemId": "other-turn", "delta": "x"}), &mut on_delta);
        stream.item(&json!({"itemId": "b", "kind": "agentMessage", "text": "Done."}), true, &mut on_delta);
        assert_eq!((text.as_str(), thinking.as_str()), ("Hello\n\nDone.", "hmm"));
        let reply = finished(&json!({"terminal": "completed", "usage": {"inputTokens": 100, "outputTokens": 20, "cachedTokens": 60, "reasoningTokens": 5}}), stream).ok().unwrap();
        assert_eq!(reply.message, json!({"role": "assistant", "content": [{"type": "text", "text": "Hello\n\nDone."}]}));
        assert_eq!(reply.usage, Usage { input: 40, output: 20, cache_read: 60, cache_write: 0 });
        assert_eq!(finished(&json!({"terminal": "cancelled"}), Stream::default()).ok().unwrap().stop_reason, "aborted");
    }

    #[test]
    fn a_failed_turn_says_how_to_recover() {
        let error = |params: Value| finished(&params, Stream::default()).err().unwrap();
        let signed_out = error(json!({"terminal": "failed", "error": {"kind": "authRequired", "message": "No credential.", "retryable": false}}));
        assert!(signed_out.message.contains("muse login") && !signed_out.retryable);
        let quota = error(json!({"terminal": "failed", "error": {"kind": "modelError", "message": "Limit reached.", "quota": {"resetsAtMs": 4.0e12}, "retryable": true}}));
        assert!(quota.message.contains("resets in") && !quota.retryable);
        assert!(error(json!({"terminal": "failed", "error": {"kind": "modelError", "message": "503", "retryable": true}})).retryable);
    }

    #[test]
    fn an_approval_maps_to_a_permission_and_its_choice() {
        let shell = json!({"subject": {"kind": "shell", "command": "cargo test"}, "rawArgs": "{}"});
        let request = permission_request(&shell);
        assert_eq!((request.kind, request.detail.as_str()), (Kind::Command, "cargo test"));
        let long = |tail: &str| permission_request(&json!({"subject": {"kind": "shell", "command": format!("echo {}{tail}", "a".repeat(600))}}));
        assert_ne!(long("").grant, long("; rm -rf ~").grant, "an always on a long command does not cover a longer one");
        assert!(long("; rm -rf ~").detail.ends_with("; rm -rf ~"), "the whole command is shown");
        let write = permission_request(&json!({"subject": {"kind": "fileAccess", "access": "write", "path": "src/a.rs"}}));
        assert_eq!((write.kind, write.detail.as_str()), (Kind::Edit, "src/a.rs"));
        let mut granted = HashSet::new();
        let always = approve(&shell, &mut granted, &mut |delta| {
            if let Delta::Permission(_, reply) = delta {
                reply.send(Decision::AllowAlways).unwrap();
            }
        });
        assert!(matches!(always, Decision::AllowAlways));
        assert!(matches!(approve(&shell, &mut granted, &mut |_| panic!("granted commands are not asked again")), Decision::Allow));
        assert!(matches!(approve(&json!({"subject": {"kind": "network", "host": "x"}}), &mut granted, &mut |_| {}), Decision::Deny), "a caller that cannot ask denies");
    }

    #[test]
    fn command_ids_are_uuid_v7() {
        let id = uuid_v7();
        let groups: Vec<&str> = id.split('-').collect();
        assert_eq!(groups.iter().map(|g| g.len()).collect::<Vec<_>>(), [8, 4, 4, 4, 12]);
        assert!(groups[2].starts_with('7') && "89ab".contains(&groups[3][..1]));
        assert!(id.chars().all(|c| c == '-' || c.is_ascii_hexdigit()));
        assert!(uuid_v7() != id);
    }
}
