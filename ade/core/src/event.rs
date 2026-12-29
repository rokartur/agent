//! The one event model: what an adapter reads from its agent, what the store keeps, what the thread view draws.
//! The variants follow ACP's `session/update` kinds. Every field has a serde default so an older log still reads.

use serde::{Deserialize, Serialize};
use serde_json::Value;

mod transfer;
pub use transfer::{MoveDestination, ThreadTransfer};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    /// The prompt the user sent, with the paths of its attachments.
    User {
        #[serde(default)]
        text: String,
        #[serde(default)]
        attachments: Vec<String>,
    },
    AgentText {
        #[serde(default)]
        text: String,
    },
    AgentImage {
        #[serde(default)]
        mime: String,
        #[serde(default)]
        data: String,
    },
    /// One-shot request from a live CLI. Its private URL must not enter the session log or a replay.
    OpenPage {
        url: String,
    },
    /// Private, transient request offered to the window that initiated this turn.
    MoveProposal {
        state: String,
    },
    /// One-shot model notification from the unrestricted local session. Never replay.
    Push {
        text: String,
    },
    /// Active time reported by the CLI, including earlier turns restored from disk.
    TurnTiming {
        elapsed_ms: u64,
        session_ms: u64,
    },
    /// Full replacement for the live plugin footer and account labels of an
    /// unrestricted local CLI. The window keeps it out of persisted records.
    PluginStatus {
        #[serde(default)]
        plugins: Vec<PluginStatus>,
    },
    /// An HTML document to show inline, such as an MCP App's frame.
    AgentHtml {
        #[serde(default)]
        uri: String,
        #[serde(default)]
        html: String,
    },
    Thought {
        #[serde(default)]
        text: String,
    },
    ToolCall {
        #[serde(default)]
        id: String,
        #[serde(default)]
        title: String,
        #[serde(default)]
        kind: String,
        #[serde(default)]
        status: String,
        #[serde(default)]
        input: Value,
        #[serde(default)]
        content: Vec<Value>,
        /// ACP's `locations`: the files the call touches, each `{path, line}`. Stored only: no milestone of the plan
        /// shows them yet, and `input` names the same file.
        #[serde(default)]
        locations: Vec<Value>,
        /// The subagent call this call runs under, as Claude Code's `parentToolUseId`; empty for the agent's own.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        parent: String,
    },
    /// Only the fields the agent sent; the thread view merges it into its call.
    ToolUpdate {
        #[serde(default)]
        id: String,
        #[serde(default)]
        status: Option<String>,
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        content: Option<Vec<Value>>,
        #[serde(default)]
        output: Option<Value>,
        /// ACP's `rawInput`, which some agents (claude-agent-acp) send only here, after an empty one in the call.
        #[serde(default)]
        input: Option<Value>,
    },
    /// The agents that call `id` started, for the ones that outlive it and for a workflow's. Only what changed: `agents`
    /// merge by id, an empty `name` or `phases` says nothing new.
    Agents {
        #[serde(default)]
        id: String,
        /// The workflow's name; empty for plain subagents.
        #[serde(default)]
        name: String,
        /// The id `/tasks stop agent` takes, when `agent serve` runs it.
        #[serde(default)]
        task: String,
        /// `running`, `completed`, `failed` or `stopped`.
        #[serde(default)]
        status: String,
        #[serde(default)]
        phases: Vec<AgentPhase>,
        #[serde(default)]
        agents: Vec<AgentRun>,
    },
    Plan {
        #[serde(default)]
        entries: Vec<PlanEntry>,
    },
    /// `session/request_permission`; `request` is the JSON-RPC id to answer.
    Permission {
        #[serde(default)]
        request: Value,
        #[serde(default)]
        title: String,
        #[serde(default)]
        options: Vec<PermissionOption>,
        /// ACP's `toolCall`: what the approval row shows, its command or its diff.
        #[serde(default)]
        tool: Value,
    },
    /// `elicitation/create` in form mode: the agent's question with a JSON schema of its fields.
    Question {
        #[serde(default)]
        request: Value,
        #[serde(default)]
        message: String,
        #[serde(default)]
        schema: Value,
    },
    /// The answer to a Permission or Question with the same `request`; Null when it was cancelled.
    Answered {
        #[serde(default)]
        request: Value,
        #[serde(default)]
        answer: Value,
    },
    Usage {
        #[serde(default)]
        used: u64,
        #[serde(default)]
        size: u64,
        /// The session's cost so far in dollars, when the agent prices its requests.
        #[serde(default)]
        cost: Option<f64>,
    },
    Commands {
        #[serde(default)]
        commands: Vec<Command>,
        #[serde(default)]
        transcript: Option<TranscriptPreferences>,
    },
    /// The account's usage limits, where the protocol reports them: Codex's `account/rateLimits/updated`, Claude Code's
    /// `_claude/rateLimit` in `usage_update`.
    Limits {
        #[serde(default)]
        limits: Limits,
    },
    /// The agent's pickers: its modes and its select config options, each as the full list.
    Config {
        #[serde(default)]
        options: Vec<ConfigOption>,
    },
    /// ACP's `current_mode_update`: the agent switched its own mode, as on leaving plan mode.
    Mode {
        #[serde(default)]
        id: String,
    },
    Title {
        #[serde(default)]
        title: String,
    },
    Notice {
        #[serde(default)]
        text: String,
    },
    /// The agent compacted the conversation to fit its context window.
    Compacted,
    /// The connection to a session server dropped, or it is up and the server has sent all of the history.
    Link {
        #[serde(default)]
        up: bool,
    },
    /// The agent session's conversation comes next, in place of the rows shown before it. It ends with `Started` of a
    /// resumed session after `session/load`, and with `Link` up from a session server.
    Replay,
    Error {
        #[serde(default)]
        text: String,
    },
    /// The agent's own id for the session, which a later start resumes.
    Started {
        #[serde(default)]
        agent_session: String,
        /// The attached server forbids writing session data to local storage.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        private: bool,
        /// The agent resumed a session it ran before, rather than starting a new one.
        #[serde(default)]
        resumed: bool,
        /// `agentInfo.version` from initialize.
        #[serde(default)]
        version: String,
    },
    /// The attached session moved to another checkout on its host. The server owns the location.
    WorkspaceChanged {
        cwd: String,
    },
    /// An empty receipt clears a previous transfer limit after explicit confirmation on the host.
    TransferChanged {
        transfer: ThreadTransfer,
    },
    /// The agent wrote `path` through `fs/write_text_file` or a Codex file change: from line `first` (0-based), `removed` lines became `added`.
    Wrote {
        #[serde(default)]
        path: String,
        #[serde(default)]
        first: usize,
        #[serde(default)]
        removed: usize,
        #[serde(default)]
        added: usize,
        /// The CRC-32 of each added line, so the mark follows its line when a person edits above it. Empty in
        /// records written before it.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        hashes: Vec<u32>,
    },
    /// Mechanic 5: the records from seq `from` up to this one are retired; the log keeps them.
    Rewind {
        #[serde(default)]
        from: u64,
    },
    /// Mechanic 16: the session switched to another agent mid-thread; the next prompt carries the history.
    Handoff {
        #[serde(default)]
        from: String,
        #[serde(default)]
        to: String,
        /// `/clear`: the same agent starts anew and hears nothing of what came before.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        fresh: bool,
    },
    /// What the MCP App of call `call` tells the agent with every prompt from now on; empty text takes it back.
    AppContext {
        #[serde(default)]
        call: String,
        #[serde(default)]
        text: String,
    },
    /// A child session's final reply, in its parent's log.
    Report {
        #[serde(default)]
        session: String,
        #[serde(default)]
        title: String,
        #[serde(default)]
        text: String,
    },
    /// A coordinator's task: a crew session runs `prompt` once each task in `after` has reported.
    Task {
        #[serde(default)]
        name: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        after: Vec<String>,
        #[serde(default)]
        prompt: String,
    },
    /// The crew session `session` was started for the coordinator's task `task`.
    Dispatched {
        #[serde(default)]
        task: String,
        #[serde(default)]
        session: String,
    },
    /// A coordinator's decision gate: it needs the user until `Decided`.
    Gate {
        #[serde(default)]
        question: String,
        /// The answers the user can pick; any other can be typed.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        options: Vec<String>,
    },
    /// The user answered the open gate with a prompt.
    Decided,
    /// What woke the session or started its turn: a watch's event or a schedule. With `context`, the next prompt
    /// carries `text` instead of a turn starting now.
    Woke {
        #[serde(default)]
        kind: String,
        #[serde(default)]
        text: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        context: bool,
    },
    /// The agent asked to link the session to pull request or issue `number`; `kind` is `pr` or `issue`.
    LinkRequest {
        #[serde(default)]
        kind: String,
        #[serde(default)]
        number: u64,
    },
    /// The user answered the link request of the same kind and number.
    LinkAnswered {
        #[serde(default)]
        kind: String,
        #[serde(default)]
        number: u64,
        #[serde(default)]
        linked: bool,
    },
    TurnStart,
    /// `stop_reason` is ACP's, or `aborted` for a turn a crash left open.
    TurnEnd {
        #[serde(default)]
        stop_reason: String,
        /// The turn's tokens, when the agent reports them in its prompt answer.
        #[serde(default)]
        tokens: Option<Tokens>,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Limits {
    #[serde(default)]
    pub windows: Vec<Limit>,
    /// The credit balance, as the agent words it; empty when it reports none.
    #[serde(default)]
    pub credits: String,
    /// A limit is reached: turns fail until a window resets.
    #[serde(default)]
    pub reached: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Limit {
    /// The window's length, as `5h` or `7d`.
    #[serde(default)]
    pub window: String,
    /// Percent of the window's allowance used.
    #[serde(default)]
    pub used: f64,
    /// When the window resets, in seconds since the Unix epoch; 0 when unknown.
    #[serde(default)]
    pub resets_at: u64,
}

impl Limits {
    /// The window nearest its limit.
    pub fn tightest(&self) -> Option<&Limit> {
        self.windows.iter().max_by(|a, b| a.used.total_cmp(&b.used))
    }
}

/// A window of `minutes` as its label: `5h`, `7d`, `45m`.
pub fn window(minutes: u64) -> String {
    match minutes {
        minutes if minutes >= 1440 && minutes % 1440 == 0 => format!("{}d", minutes / 1440),
        minutes if minutes >= 60 && minutes % 60 == 0 => format!("{}h", minutes / 60),
        minutes => format!("{minutes}m"),
    }
}

/// A phase of a workflow.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AgentPhase {
    #[serde(default)]
    pub index: u64,
    #[serde(default)]
    pub title: String,
}

/// An agent a call started. `status` is `queued` or one of `Event::Agents`; times are milliseconds since the epoch.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AgentRun {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub label: String,
    /// The `index` of its phase.
    #[serde(default)]
    pub phase: Option<u64>,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub started: Option<u64>,
    #[serde(default)]
    pub ended: Option<u64>,
    /// The tools it ran, known once it ended.
    #[serde(default)]
    pub steps: u64,
    /// The start of its answer.
    #[serde(default)]
    pub result: String,
}

/// ACP's `usage` of a prompt answer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Tokens {
    #[serde(default)]
    pub input: u64,
    #[serde(default)]
    pub output: u64,
    #[serde(default)]
    pub cached: u64,
    #[serde(default)]
    pub total: u64,
}

impl Tokens {
    /// Every token the model read: new input, cache reads and cache writes, which `total` counts and `input` does not.
    pub fn read(&self) -> u64 {
        self.total.saturating_sub(self.output).max(self.input + self.cached)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PlanEntry {
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub status: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PermissionOption {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub kind: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PluginStatus {
    #[serde(default)]
    pub plugin: String,
    #[serde(default)]
    pub parts: Vec<PluginStatusPart>,
    #[serde(default)]
    pub labels: Vec<PluginAccountLabel>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PluginStatusPart {
    #[serde(default)]
    pub text: String,
    /// Empty for a muted part, otherwise ok, warn or error.
    #[serde(default)]
    pub tone: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PluginAccountLabel {
    #[serde(default)]
    pub provider: String,
    /// The name chosen by the local user. Provider IDs stay inside the CLI.
    #[serde(default)]
    pub account: String,
    #[serde(default)]
    pub label: String,
}

/// Only display preferences from Agent's control snapshot. Older hosts omit the entire snapshot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct TranscriptPreferences {
    pub scroll_lines: u32,
    pub expand_tools: bool,
    pub expand_thinking: bool,
    pub copy_on_select: bool,
    /// Older hosts do not say; their edits stay folded.
    #[serde(default)]
    pub inline_diffs: bool,
    /// The composer edits with Vim's keys (`editor_mode`). Older CLIs do not say.
    #[serde(default)]
    pub vim: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Command {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// ACP's `input.hint`: what to type after the command; empty for a command that takes no input.
    #[serde(default)]
    pub hint: String,
    /// None for older servers and third-party ACP agents that omit the queue policy.
    #[serde(default)]
    pub wait_for_turn: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ConfigOption {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// ACP's category: `mode`, `model`, `thought_level`, or empty.
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub current: String,
    #[serde(default)]
    pub choices: Vec<Choice>,
    /// Built from the agent's session modes, so it is set with `session/set_mode`.
    #[serde(default)]
    pub via_mode: bool,
    /// The CLI's short-lived revision for the mode this client saw. Older adapters omit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode_revision: Option<String>,
}

/// An embedded HTML resource content block as an `AgentHtml`; MCP Apps send `text/html;profile=mcp-app`.
pub fn html_resource(block: &Value) -> Option<Event> {
    let resource = &block["resource"];
    if block["type"] != "resource" || !resource["mimeType"].as_str().is_some_and(|mime| mime.starts_with("text/html")) {
        return None;
    }
    Some(Event::AgentHtml { uri: resource["uri"].as_str().unwrap_or_default().into(), html: resource["text"].as_str()?.into() })
}

/// `options` with the mode picker on `mode`, after the agent switched its own mode.
pub fn with_mode(options: &[ConfigOption], mode: &str) -> Vec<ConfigOption> {
    let mut options = options.to_vec();
    for option in options.iter_mut().filter(|option| option.category == "mode") {
        option.current = mode.to_string();
    }
    options
}

/// `mode` asks no less than `limit`: the same mode, or a known one no looser. An unknown mode is within only itself.
pub fn mode_within(mode: &str, limit: &str) -> bool {
    mode == limit || matches!((mode_rank(mode), mode_rank(limit)), (Some(mode), Some(limit)) if mode <= limit)
}

/// The permission modes of ACP, Claude Code and ADE, from the one that asks the most.
fn mode_rank(mode: &str) -> Option<u8> {
    match mode {
        "plan" => Some(0),
        "ask" | "default" => Some(1),
        "acceptEdits" | "accept-edits" => Some(2),
        "auto" => Some(3),
        "full-access" | "bypassPermissions" => Some(4),
        _ => None,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Choice {
    /// Only present when a model and its provider both accept native audio input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_input: Option<bool>,
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
}

/// One line of a session log.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
// TypeScript reserves `Record`; a struct's serde name changes no JSON, only the name specta exports.
#[cfg_attr(feature = "specta", derive(specta::Type), serde(rename = "SessionRecord"))]
pub struct Record {
    #[serde(default)]
    pub seq: u64,
    /// Milliseconds since the Unix epoch.
    #[serde(default)]
    pub at: u64,
    pub event: Event,
}

/// The answer to a question as the log keeps it: each field the question's `schema` marks a secret, with `writeOnly`
/// or the `password` format, holds a placeholder instead of what was typed, at any depth. A secret typed into another
/// field is cut out of its text.
pub fn without_secrets(schema: &Value, mut answer: Value) -> Value {
    if let Some(content) = answer.get_mut("content") {
        hide(schema, schema, content, 0);
        cut(content);
    }
    answer
}

/// Puts the placeholder into each part of `value` that `schema`, a part of the `root` schema, marks a secret.
fn hide(root: &Value, schema: &Value, value: &mut Value, depth: usize) {
    // Past this depth a schema refers to itself.
    if depth > 32 || !schema.is_object() {
        return;
    }
    if schema["writeOnly"] == true || schema["format"] == "password" {
        *value = Value::from(SECRET);
        return;
    }
    if let Some(target) = schema["$ref"].as_str().and_then(|path| path.strip_prefix('#')).and_then(|path| root.pointer(path)) {
        hide(root, target, value, depth + 1);
    }
    for branch in ["allOf", "anyOf", "oneOf"].iter().filter_map(|key| schema[*key].as_array()).flatten() {
        hide(root, branch, value, depth + 1);
    }
    match value {
        Value::Object(fields) => {
            for (name, field) in fields {
                let named = &schema["properties"][name.as_str()];
                hide(root, if named.is_object() { named } else { &schema["additionalProperties"] }, field, depth + 1);
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter_mut().enumerate() {
                let placed = &schema["prefixItems"][index];
                hide(root, if placed.is_object() { placed } else { &schema["items"] }, item, depth + 1);
            }
        }
        _ => {}
    }
}

/// Redacts every string in `value`.
fn cut(value: &mut Value) {
    match value {
        Value::String(text) => {
            let clean = crate::log::redact(text);
            if clean != *text {
                *text = clean;
            }
        }
        Value::Array(items) => items.iter_mut().for_each(cut),
        Value::Object(fields) => fields.values_mut().for_each(cut),
        _ => {}
    }
}

pub const SECRET: &str = "[secret]";
/// Mechanic 16: the history a new agent session gets, in bytes, 1 token per UTF-8 byte.
pub const HANDOFF_BUDGET: usize = 16_000;

/// `records` without those a later `Rewind` retired.
pub fn retire(mut records: Vec<Record>) -> Vec<Record> {
    let ranges: Vec<(u64, u64)> = records
        .iter()
        .filter_map(|record| match record.event {
            Event::Rewind { from } => Some((from, record.seq)),
            _ => None,
        })
        .collect();
    records.retain(|record| {
        !matches!(record.event, Event::PluginStatus { .. } | Event::Push { .. } | Event::MoveProposal { .. } | Event::OpenPage { .. })
            && !ranges.iter().any(|(from, to)| (*from..*to).contains(&record.seq))
    });
    records
}

/// The conversation in `events` as plain text for a new agent session, newest kept: at most `budget` bytes.
pub fn history<'a>(events: impl IntoIterator<Item = &'a Event>, budget: usize) -> String {
    excerpt("Earlier in this conversation, with another agent session:\n\n", events, budget)
}

/// The part of `events` an agent may still hear of: what followed the last `/clear`.
pub fn since_fresh(events: &[Record]) -> &[Record] {
    let start = events.iter().rposition(|record| matches!(record.event, Event::Handoff { fresh: true, .. })).map_or(0, |at| at + 1);
    &events[start..]
}

/// Portable handoffs reserve room for the original request when older history has to be omitted.
pub fn portable_history<'a>(id: &str, events: impl IntoIterator<Item = &'a Event>, budget: usize) -> String {
    let mut turns = transcript_rows(events, true);
    let budget = budget.min(64_000);
    let header = "Earlier in this conversation, with another agent session:\n\n";
    let size = turns.iter().map(|turn| turn.len() + 2).sum::<usize>() + header.len();
    let mut prefix = String::new();
    if size > budget
        && let Some(at) = turns.iter().position(|row| row.starts_with("User: "))
    {
        let first = &turns[at]["User: ".len()..];
        let end = floor_char_boundary(first, first.len().min(budget / 4));
        let note = format!("Original request: {}{}\n\nEarlier messages omitted. See saved thread {id}.\n\n", &first[..end], if end < first.len() { "…" } else { "" });
        if note.len() + header.len() + 2 < budget && turns.len() > 1 {
            prefix = note;
            turns.remove(at);
        }
    }
    let recent = fit_rows(header, &turns, budget - prefix.len());
    prefix + &recent
}

#[cfg(test)]
#[test]
fn portable_history_prioritizes_the_request_and_recent_partial_output() {
    let turns: Vec<_> = (0..100)
        .flat_map(|i| [Event::User { text: format!("request {i}"), attachments: vec!["private.zip".into()] }, Event::Thought { text: "internal".into() }, Event::AgentText { text: "ł".repeat(1000) }])
        .collect();
    let saved = portable_history("thread-1", &turns, 16_000);
    assert!((14_000..=16_000).contains(&saved.len()));
    assert!(saved.contains("request 0") && saved.contains("request 99") && saved.contains("thread-1"));
    assert!(!saved.contains("internal") && !saved.contains("private.zip"));
    assert_eq!(portable_history("thread-1", &turns[..3], 16_000), history(&turns[..3], 16_000));
    let chunks: Vec<_> = (0..200).map(|_| Event::AgentText { text: "x".into() }).collect();
    let short = portable_history("thread-1", std::iter::once(&turns[0]).chain(&chunks), 1024);
    assert!(!short.contains("omitted"));
    let tool: Event = serde_json::from_value(serde_json::json!({"type":"tool_update","title":"Build","status":"failed","output":"internal details"})).unwrap();
    let outcome = portable_history("thread-1", [&tool], 1024);
    assert!(outcome.contains("Build (failed)") && !outcome.contains("internal details"));
}

#[cfg(test)]
#[test]
fn a_new_agent_hears_only_what_followed_the_last_clear() {
    let record = |seq, event| Record { seq, at: 0, event };
    let user = |text: &str| Event::User { text: text.into(), attachments: Vec::new() };
    let handoff = |fresh| Event::Handoff { from: "Codex".into(), to: "Codex".into(), fresh };
    let records = [record(0, user("old")), record(1, handoff(false)), record(2, handoff(true)), record(3, user("new")), record(4, handoff(false))];
    assert_eq!(since_fresh(&records), &records[3..]);
    assert_eq!(since_fresh(&records[..2]), &records[..2]);
    // An ordinary handoff is written as it always was, and an older log reads as one.
    assert_eq!(serde_json::to_value(handoff(false)).unwrap(), serde_json::json!({"type": "handoff", "from": "Codex", "to": "Codex"}));
}

/// The coordinator's tasks to start now, name and prompt: not started yet, each task they wait on reported.
pub fn ready_tasks(events: &[&Event]) -> Vec<(String, String)> {
    let mut dispatched: Vec<(&str, &str)> = Vec::new();
    let mut reported: Vec<&str> = Vec::new();
    for event in events {
        match event {
            Event::Dispatched { task, session } => dispatched.push((task, session)),
            Event::Report { session, .. } => reported.push(session),
            _ => {}
        }
    }
    let done = |task: &str| dispatched.iter().any(|(name, session)| *name == task && reported.contains(session));
    let mut ready = Vec::new();
    for event in events {
        if let Event::Task { name, after, prompt } = event
            && !dispatched.iter().any(|(task, _)| task == name)
            && after.iter().all(|task| done(task))
        {
            ready.push((name.clone(), prompt.clone()));
        }
    }
    ready
}

/// Another thread's conversation, as `@thread:<id>` attaches it to a prompt: at most `budget` bytes, newest kept.
pub fn transcript<'a>(title: &str, id: &str, events: impl IntoIterator<Item = &'a Event>, budget: usize) -> String {
    excerpt(&format!("The thread \"{title}\" (session {id}), as attached with @thread:{id}:\n\n"), events, budget)
}

fn excerpt<'a>(header: &str, events: impl IntoIterator<Item = &'a Event>, budget: usize) -> String {
    fit_rows(header, &transcript_rows(events, false), budget)
}

fn transcript_rows<'a>(events: impl IntoIterator<Item = &'a Event>, portable: bool) -> Vec<String> {
    let mut turns: Vec<String> = Vec::new();
    for event in events {
        match event {
            Event::User { text, .. } => turns.push(format!("User: {text}")),
            Event::AgentText { text } => match turns.last_mut() {
                Some(last) if last.starts_with("Agent: ") => last.push_str(text),
                _ => turns.push(format!("Agent: {text}")),
            },
            Event::ToolCall { title, status, .. } if portable && !status.is_empty() => turns.push(format!("Tool: {title} ({status})")),
            Event::ToolCall { title, .. } => turns.push(format!("Tool: {title}")),
            Event::ToolUpdate { status: Some(status), title, .. } if portable && !status.is_empty() => turns.push(format!("Tool: {} ({status})", title.as_deref().unwrap_or("result"))),
            Event::Report { title, text, .. } => turns.push(format!("Report from {title}: {text}")),
            _ => {}
        }
    }
    turns
}

fn fit_rows(header: &str, turns: &[String], budget: usize) -> String {
    let mut kept: Vec<&str> = Vec::new();
    let mut used = header.len();
    for turn in turns.iter().rev() {
        let room = budget.saturating_sub(used + 2);
        if turn.len() > room {
            // A newest turn longer than the whole budget is cut rather than dropped.
            if kept.is_empty() && room > 0 {
                kept.push(&turn[..floor_char_boundary(turn, room)]);
            }
            break;
        }
        used += turn.len() + 2;
        kept.push(turn);
    }
    if kept.is_empty() {
        return String::new();
    }
    kept.reverse();
    format!("{header}{}\n\n", kept.join("\n\n"))
}
/// The `kind` of a tool call that runs a subagent: its calls carry its id as their `parent`.
pub const SUBAGENT: &str = "subagent";

const TOOL_LIMIT: usize = 64 << 10;
const ITEM_LIMIT: usize = 256 << 10;
const WHOLE_STRING: usize = 1 << 10;

/// Mechanic 4: a tool call fits in 64 KiB and any other event in 256 KiB once stored. The longest strings are cut
/// first, never below 1 KiB, each ending in a `…[truncated 12.3 MB]` marker.
pub fn bound(event: Event) -> Event {
    let limit = if matches!(event, Event::ToolCall { .. } | Event::ToolUpdate { .. } | Event::Permission { .. }) { TOOL_LIMIT } else { ITEM_LIMIT };
    let mut value = serde_json::to_value(&event).expect("an Event serializes");
    let mut size = serde_json::to_vec(&value).expect("a Value serializes").len();
    if size <= limit {
        return event;
    }
    while size > limit {
        let Some(longest) = longest_string(&mut value).filter(|text| text.len() > WHOLE_STRING) else { break };
        let excess = size - limit;
        let removed = (excess + 64).min(longest.len() - WHOLE_STRING);
        let keep = floor_char_boundary(longest, longest.len() - removed);
        let marker = format!("…[truncated {:.1} MB]", (longest.len() - keep) as f64 / 1e6);
        longest.truncate(keep);
        longest.push_str(&marker);
        size = serde_json::to_vec(&value).expect("a Value serializes").len();
    }
    serde_json::from_value(value).expect("a bounded Event still deserializes")
}

fn longest_string(value: &mut Value) -> Option<&mut String> {
    match value {
        Value::String(text) => Some(text),
        Value::Array(items) => items.iter_mut().filter_map(longest_string).max_by_key(|text| text.len()),
        Value::Object(fields) => fields.values_mut().filter_map(longest_string).max_by_key(|text| text.len()),
        _ => None,
    }
}

pub fn floor_char_boundary(text: &str, mut index: usize) -> usize {
    while !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn opening_an_older_log_never_replays_a_plugin_footer_or_a_page_request() {
        let events = [
            Event::PluginStatus { plugins: vec![PluginStatus { plugin: "balances".into(), ..PluginStatus::default() }] },
            Event::OpenPage { url: "https://example.test/temporary".into() },
            Event::Push { text: "temporary".into() },
            Event::AgentText { text: "saved".into() },
        ];
        let visible = retire(events.into_iter().enumerate().map(|(i, event)| Record { seq: i as u64, at: 1, event }).collect());
        assert_eq!(visible.len(), 1);
        assert!(matches!(visible[0], Record { seq: 3, event: Event::AgentText { .. }, .. }));
    }

    #[test]
    fn a_secret_field_of_an_answer_is_stored_as_a_placeholder() {
        let schema = json!({"type": "object", "properties": {
            "pin": {"type": "string", "writeOnly": true},
            "pass": {"type": "string", "format": "password"},
            "name": {"type": "string"},
        }});
        let answer = json!({"action": "accept", "content": {"pin": "fake-1", "pass": "fake-2", "name": "Ada", "extra": 3}});
        assert_eq!(without_secrets(&schema, answer), json!({"action": "accept", "content": {"pin": SECRET, "pass": SECRET, "name": "Ada", "extra": 3}}));
        assert_eq!(without_secrets(&schema, json!({"action": "decline"})), json!({"action": "decline"}));
        assert_eq!(without_secrets(&json!(null), json!({"content": "text"})), json!({"content": "text"}));
    }

    #[test]
    fn a_nested_secret_field_of_an_answer_is_stored_as_a_placeholder() {
        let schema = json!({
            "type": "object",
            "$defs": {"login": {"type": "object", "properties": {"user": {"type": "string"}, "password": {"type": "string", "writeOnly": true}}}},
            "properties": {
                "server": {"type": "object", "properties": {
                    "host": {"type": "string"},
                    "auth": {"type": "object", "properties": {"token": {"type": "string", "writeOnly": true}}},
                }},
                "keys": {"type": "array", "items": {"type": "object", "properties": {"label": {"type": "string"}, "value": {"type": "string", "format": "password"}}}},
                "pair": {"type": "array", "prefixItems": [{"type": "string"}, {"type": "string", "writeOnly": true}]},
                "vault": {"type": "object", "writeOnly": true},
                "login": {"$ref": "#/$defs/login"},
                "either": {"oneOf": [{"type": "string"}, {"type": "object", "properties": {"code": {"type": "string", "writeOnly": true}}}]},
                "env": {"type": "object", "additionalProperties": {"type": "string", "writeOnly": true}},
                "loop": {"$ref": "#/properties/loop"},
            },
        });
        let answer = json!({"action": "accept", "content": {
            "server": {"host": "example.test", "auth": {"token": "fake-1"}},
            "keys": [{"label": "a", "value": "fake-2"}, {"label": "b", "value": "fake-3"}],
            "pair": ["left", "fake-4"],
            "vault": {"any": ["fake-5"]},
            "login": {"user": "ada", "password": "fake-6"},
            "either": {"code": "fake-7"},
            "env": {"A": "fake-8"},
            "loop": "kept",
        }});
        let stored = without_secrets(&schema, answer);
        assert_eq!(
            stored["content"],
            json!({
                "server": {"host": "example.test", "auth": {"token": SECRET}},
                "keys": [{"label": "a", "value": SECRET}, {"label": "b", "value": SECRET}],
                "pair": ["left", SECRET],
                "vault": SECRET,
                "login": {"user": "ada", "password": SECRET},
                "either": {"code": SECRET},
                "env": {"A": SECRET},
                "loop": "kept",
            })
        );
        assert!(!stored.to_string().contains("fake-"));
    }

    #[test]
    fn a_secret_typed_into_a_plain_field_of_an_answer_is_cut() {
        let schema = json!({"type": "object", "properties": {"note": {"type": "string"}, "tags": {"type": "array", "items": {"type": "string"}}}});
        let answer = json!({"action": "accept", "content": {"note": "use ghp_FAKEfakeFAKEfakeFAKE0123456789abcd on main", "tags": ["a b", "password=fake-1"], "n": 2}});
        assert_eq!(without_secrets(&schema, answer)["content"], json!({"note": "use [secret] on main", "tags": ["a b", "password=[secret]"], "n": 2}));
    }

    #[test]
    fn a_tool_call_of_one_megabyte_is_stored_in_64_kib_with_a_marker() {
        let output = "x".repeat(1 << 20);
        let call = Event::ToolCall {
            id: "t1".into(),
            title: "Bash ls".into(),
            kind: "execute".into(),
            status: "completed".into(),
            input: json!({"command": "ls"}),
            content: vec![json!({"type": "content", "content": {"type": "text", "text": output}})],
            locations: Vec::new(),
            parent: String::new(),
        };
        let stored = bound(call);
        let bytes = serde_json::to_vec(&stored).unwrap();
        assert!(bytes.len() <= TOOL_LIMIT, "{} bytes", bytes.len());
        let Event::ToolCall { content, title, .. } = stored else { panic!("still a tool call") };
        assert_eq!(title, "Bash ls");
        assert!(content[0]["content"]["text"].as_str().unwrap().ends_with("…[truncated 1.0 MB]"));
    }

    #[test]
    fn strings_up_to_one_kib_stay_whole() {
        let fields: Vec<String> = (0..400).map(|i| format!("{i:01024}")).collect();
        let stored = bound(Event::ToolCall {
            id: "t".into(),
            title: String::new(),
            kind: String::new(),
            status: String::new(),
            input: json!(fields),
            content: Vec::new(),
            locations: Vec::new(),
            parent: String::new(),
        });
        let Event::ToolCall { input, .. } = stored else { panic!() };
        assert!(input.as_array().unwrap().iter().all(|field| field.as_str().unwrap().len() == 1024));
    }

    #[test]
    fn a_small_event_is_kept_as_it_is() {
        let text = Event::AgentText { text: "hi".into() };
        assert_eq!(bound(text.clone()), text);
    }
}
