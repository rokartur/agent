//! Agent feedback (OPS-12, OPS-13): a report an agent writes about Agent itself, such as a tool that misbehaved or
//! an instruction that was wrong. T3 Code sends such a report to its team; Agent has no channel for one and sends
//! nothing, so a report is saved on this machine, where the user can read it, copy it into an issue or delete it.
//! Nothing in this module opens a connection.
//!
//! The rules are T3 Code's. Off refuses every report. When I ask (the default) takes only a report the user asked
//! for and shows it in a card first: the card holds exactly what Save keeps, and the user chooses there whether the
//! conversation goes with it. Automatic also keeps reports the agent makes unasked, never with the conversation.
//! Every report is scrubbed (`scrub`) before it is shown or stored, and feedback is off whenever telemetry is.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use ade_core::event::{Event, Record};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::env::{Env, Layers};
use super::scrub::{TEXT_MAX_CHARS, scrub, scrub_text};
use super::telemetry::{self, TelemetryState};
use super::{files, time, trace};

/// The key in `settings.json` and in the policy's settings.
pub const SETTING: &str = "agent_feedback";
/// The tool an agent reports through.
pub const TOOL: &str = "agent_feedback";
/// What the agent reads about the tool: when to call it, what to keep out of it, and where a report goes.
pub const TOOL_DESCRIPTION: &str = "Record feedback about Agent for its team: an Agent tool or `agent` command that misbehaved, a confusing instruction, a missing capability, or anything about Agent the user asks you to report. Not the user's own code. Use your own words; never quote the user's messages, code, files, or names. A report the user asks for opens a card where they approve it and choose whether to include the conversation of the `turns` you set, so call this when asked without asking first, and never paste the conversation into it. Reports are saved on this machine; nothing is sent.";
/// Turns the outline of a requested report covers at least.
pub const TRACE_TURNS: u32 = 5;
/// Requested reports count when their card is shown, unprompted ones when stored.
pub const MAX_REPORTS_PER_TURN: usize = 3;
/// Reports from no turn, such as a command's, have no turn to count in.
pub const MAX_REPORTS_OUTSIDE_TURNS_PER_HOUR: usize = 10;
/// `feedback list` and the page show this many, newest first.
pub const LIST_LIMIT: usize = 50;
const MAX_ENTRIES: usize = 80;
const MAX_TEXT_CHARS: usize = 1_000;
/// A trace stays small next to the report it belongs to.
const TRACE_MAX_BYTES: usize = 16_000;
/// The file keeps this many reports and this many cards; the oldest go first.
const MAX_REPORTS: usize = 1_000;
const MAX_REQUESTS: usize = 200;
const HOUR_MS: u64 = 60 * 60 * 1000;

pub const OFF_MESSAGE: &str = "Agent feedback is off. Turn it on in Agent under Settings > Diagnostics, then try again.";
pub const AWAITING_APPROVAL_NOTE: &str = "The user sees this report in a card and chooses there whether to save it and whether to include the conversation. Nothing is saved until they do, and you will not learn their choice. Do not wait for it or record it another way. Call again only if the user asks to change it; that shows a new card.";
pub const SAVED_NOTE: &str = "Saved locally. Nothing was sent.";
const NO_TURN: &str = "A report the user asks for is shown to them for approval in their thread, and this call has no active thread turn, so nothing was saved.";
const NOT_SAVED: &str = "Could not save agent feedback. Nothing was saved; Agent's log says why.";

/// The commands a report may name: the `agent` command's own, and the three the app answers in a terminal. The list is
/// kept by hand, and a command missing from it is stored as `general`.
const COMMANDS: &[&str] = &[
    "agent",
    "agent acp",
    "agent attach",
    "agent connect",
    "agent crew",
    "agent doctor",
    "agent hook",
    "agent message",
    "agent plugin",
    "agent serve",
    "agent service",
    "agent status",
    "agent update",
    "Agent triage",
    "Agent trace summary",
    "Agent feedback list",
];
/// ACP's tool kinds: a closed list, so a kind says nothing of the user's work.
const KINDS: &[&str] = &["read", "edit", "delete", "move", "search", "think", "fetch", "switch_mode", "subagent"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum FeedbackMode {
    Off,
    /// Only a report the user asked for, shown to them first.
    #[default]
    OnRequest,
    /// Also reports the agent makes unasked, saved without a card.
    Auto,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum FeedbackKind {
    Bug,
    Confusing,
    MissingCapability,
    WrongDocs,
    Other,
}

impl FeedbackKind {
    pub fn name(self) -> &'static str {
        match self {
            FeedbackKind::Bug => "bug",
            FeedbackKind::Confusing => "confusing",
            FeedbackKind::MissingCapability => "missing_capability",
            FeedbackKind::WrongDocs => "wrong_docs",
            FeedbackKind::Other => "other",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum TraceEntryKind {
    User,
    Assistant,
    Tool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum TraceOutcome {
    Ok,
    Error,
    Unfinished,
}

/// One line of a trace: who spoke or which tool ran. Never a tool's input or output.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct TraceEntry {
    /// 1 for the oldest turn outlined.
    pub turn: u32,
    #[serde(rename = "type")]
    pub kind: TraceEntryKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<TraceOutcome>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u32>,
    /// A message's length in characters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<u32>,
    /// A message's scrubbed text: only in the trace the user chose with "Include the conversation".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// Built here from the thread's records; the agent never writes it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct FeedbackTrace {
    pub turns: u32,
    /// Turns whose messages keep their text.
    pub text_turns: u32,
    /// A cap dropped an entry or cut or dropped a message's text.
    pub truncated: bool,
    pub entries: Vec<TraceEntry>,
}

/// Exactly what a report holds once saved, already scrubbed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct FeedbackPreview {
    pub kind: FeedbackKind,
    /// An Agent tool, an `agent` command, or `general`.
    pub subject: String,
    pub expected: String,
    pub actual: String,
    pub workaround: String,
    pub trace: Option<FeedbackTrace>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum FeedbackStatus {
    Pending,
    Saved,
    Declined,
    /// Closed without saving: feedback was turned off while the card waited.
    Cancelled,
}

/// A requested report waiting for the user's answer: the card in its thread.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct FeedbackRequest {
    pub id: String,
    pub thread: String,
    /// The `seq` of the record that began the turn the report was made in.
    pub turn: u64,
    pub created_at: String,
    pub status: FeedbackStatus,
    /// What Save keeps: the report with the outline, and once saved, with the trace that was kept.
    pub preview: FeedbackPreview,
    /// What Save keeps instead with "Include the conversation" on. None when no turn's text is in it, and once the
    /// card is answered: text the user did not choose to keep is not kept.
    pub conversation_trace: Option<FeedbackTrace>,
    pub answered_at: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum FeedbackSource {
    Agent,
    Cli,
}

/// A report saved on this machine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct FeedbackReport {
    pub id: String,
    pub thread: Option<String>,
    pub turn: Option<u64>,
    pub created_at: String,
    pub kind: FeedbackKind,
    pub subject: String,
    pub expected: String,
    pub actual: String,
    pub workaround: String,
    /// The user approved it in a card; false for one the agent made unasked in Automatic.
    pub user_requested: bool,
    pub trace: Option<FeedbackTrace>,
    pub source: FeedbackSource,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum FeedbackAnswer {
    Save,
    Decline,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct FeedbackSettings {
    /// The saved mode, lowered to the policy's when it sets one.
    pub mode: FeedbackMode,
    /// The mode in force: `off` whenever telemetry is off.
    pub effective_mode: FeedbackMode,
    /// `policy.json` sets the mode, so the page cannot change it.
    pub locked: bool,
    pub telemetry: TelemetryState,
    /// Why feedback is off although the mode says otherwise.
    pub off_because: Option<String>,
    /// The file saved reports are in.
    pub reports_path: String,
}

/// The arguments of the feedback tool, as the agent passes them.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Call {
    pub kind: FeedbackKind,
    pub subject: String,
    pub expected: String,
    pub actual: String,
    #[serde(default)]
    pub workaround: String,
    /// The user asked for this report.
    #[serde(default)]
    pub user_requested: bool,
    /// How many recent turns, counting this one, the problem spans.
    #[serde(default = "one")]
    pub turns: u32,
}

fn one() -> u32 {
    1
}

/// The tool's input schema, for the agent.
pub fn tool_schema() -> Value {
    let text = |description: &str| json!({ "type": "string", "maxLength": TEXT_MAX_CHARS, "description": description });
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["kind", "subject", "expected", "actual"],
        "properties": {
            "kind": { "type": "string", "enum": ["bug", "confusing", "missing_capability", "wrong_docs", "other"] },
            "subject": { "type": "string", "description": "Agent tool name, `agent` command, or `general`." },
            "expected": text("What you expected."),
            "actual": text("What happened instead."),
            "workaround": text("What you did instead, or empty."),
            "userRequested": { "type": "boolean", "description": "The user asked for this report." },
            "turns": { "type": "integer", "minimum": 1, "description": "How many recent turns, counting this one, the problem spans." },
        },
    })
}

/// A report on its way in, with what Agent knows about where it comes from.
pub struct Input<'a> {
    pub call: Call,
    pub source: FeedbackSource,
    /// The thread the agent runs in; None for a call from outside any thread.
    pub thread: Option<&'a str>,
    /// That thread's records, oldest first; empty outside a thread.
    pub records: &'a [Record],
    /// The id of the tool call making this report. It is still running; listed, it would read as a hung call.
    pub tool_call: Option<&'a str>,
    /// Values that identify the user's work, removed wherever the report holds them: the project's path and title,
    /// its branch, its remotes. The home folder, the user's name and the machine's are added here.
    pub sensitive: &'a [String],
    /// The names of Agent's own tools: a report's subject and a trace's tool names come from this list.
    pub tools: &'a [String],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Shown to the user as a card. Nothing is saved until they choose Save.
    AwaitingApproval(FeedbackRequest),
    /// Saved at once: an unprompted report in Automatic.
    Saved(FeedbackReport),
}

impl Outcome {
    /// What the agent is told. It never learns what the card's trace holds or what the user chose.
    pub fn for_agent(&self) -> Value {
        match self {
            Outcome::AwaitingApproval(_) => json!({ "status": "awaiting_approval", "note": AWAITING_APPROVAL_NOTE }),
            Outcome::Saved(report) => json!({
                "status": "saved",
                "id": report.id,
                "createdAt": report.created_at,
                "kind": report.kind,
                "subject": report.subject,
                "expected": report.expected,
                "actual": report.actual,
                "workaround": report.workaround,
                "note": SAVED_NOTE,
            }),
        }
    }
}

/// A card after its answer, and why Save kept nothing when it did not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answered {
    pub request: FeedbackRequest,
    pub refused: Option<String>,
}

#[derive(Default, Serialize, Deserialize)]
struct Stored {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    requests: Vec<FeedbackRequest>,
    #[serde(default)]
    reports: Vec<FeedbackReport>,
}

/// `<root>/feedback/reports.json`.
pub fn reports_path(root: &Path) -> PathBuf {
    root.join("feedback").join("reports.json")
}

/// The saved mode and whether the policy sets it. A policy lowers the mode and never raises it; a value in it that
/// is no mode turns feedback off.
pub fn mode(layers: &Layers) -> (FeedbackMode, bool) {
    let read = |layer: &Value| layer.get(SETTING).filter(|value| !value.is_null()).map(|value| serde_json::from_value::<FeedbackMode>(value.clone()).ok());
    let user = read(&layers.user).flatten().unwrap_or_default();
    match read(&layers.policy) {
        Some(policy) => (policy.unwrap_or(FeedbackMode::Off).min(user), true),
        None => (user, false),
    }
}

pub fn settings(env: &Env, layers: &Layers) -> FeedbackSettings {
    let telemetry = telemetry::resolve(env, layers);
    let (mode, locked) = mode(layers);
    FeedbackSettings {
        mode,
        effective_mode: if telemetry.enabled { mode } else { FeedbackMode::Off },
        locked,
        off_because: telemetry.off_because(&layers.owner),
        telemetry,
        reports_path: reports_path(&env.root).display().to_string(),
    }
}

/// Saves the mode in `settings.json`. A policy that sets it refuses the change.
pub fn set_mode(store: &mut ade_core::store::Store, mode: FeedbackMode) -> Result<(), String> {
    let value = serde_json::to_value(mode).map_err(|error| error.to_string())?;
    store.set_key(None, &[SETTING], Some(value)).map_err(|error| format!("The mode was not changed: {error}"))
}

/// The newest `limit` saved reports, newest first. Reads only: `feedback list` runs beside the app.
pub fn read_reports(root: &Path, limit: usize) -> Result<Vec<FeedbackReport>, String> {
    let stored = ade_core::store::read_json::<Stored>(&reports_path(root))?.unwrap_or_default();
    Ok(stored.reports.into_iter().rev().take(limit).collect())
}

/// The reports as `feedback list` prints them.
pub fn list_text(reports: &[FeedbackReport]) -> String {
    let mut text = String::new();
    for report in reports {
        let subject = if report.subject.is_empty() { "-" } else { report.subject.as_str() };
        let approved = if report.user_requested { "approved" } else { "unprompted" };
        text.push_str(&format!("{}  {}  {}  {subject}  {approved}  local\n", report.created_at, report.thread.as_deref().unwrap_or("-"), report.kind.name()));
        text.push_str(&format!("  expected: {}\n  actual: {}\n", report.expected, report.actual));
        if !report.workaround.is_empty() {
            text.push_str(&format!("  workaround: {}\n", report.workaround));
        }
        if let Some(trace) = &report.trace {
            let turns = if trace.turns == 1 { "turn" } else { "turns" };
            let entries = if trace.entries.len() == 1 { "entry" } else { "entries" };
            text.push_str(&format!("  trace: outline of {} {turns} ({} {entries}), text of {}\n", trace.turns, trace.entries.len(), trace.text_turns));
        }
    }
    text
}

struct ToolCall<'a> {
    id: &'a str,
    title: &'a str,
    kind: &'a str,
    status: String,
    started_at: u64,
    ended_at: Option<u64>,
    /// Its output says it failed although the call completed: a command's exit code.
    failed: bool,
}

enum Item<'a> {
    Message { user: bool, text: String },
    Tool(ToolCall<'a>),
}

struct Turn<'a> {
    /// The `seq` of the record that began it.
    seq: u64,
    items: Vec<Item<'a>>,
}

fn ended(status: &str) -> bool {
    matches!(status, "completed" | "failed")
}

/// A command's output that says it failed: an exit code other than 0, where the agent reports one.
fn failed_output(output: &Value) -> bool {
    let code = |key: &str| output.get(key).or_else(|| output.get("metadata").and_then(|metadata| metadata.get(key))).and_then(Value::as_i64);
    ["exit_code", "exitCode"].into_iter().filter_map(code).any(|code| code != 0)
}

/// The conversation as turns. A turn begins at the user's prompt, or where the agent starts without one. A reply
/// streams as many records, joined here. Records a rewind retired, the rows a replay replaces and a subagent's own
/// calls are not part of it.
fn turns_of(records: &[Record]) -> Vec<Turn<'_>> {
    fn current<'a, 'b>(turns: &'b mut Vec<Turn<'a>>, seq: u64) -> &'b mut Turn<'a> {
        if turns.is_empty() {
            turns.push(Turn { seq, items: Vec::new() });
        }
        turns.last_mut().expect("a turn was just made")
    }
    let retired: Vec<(u64, u64)> = records
        .iter()
        .filter_map(|record| match record.event {
            Event::Rewind { from } => Some((from, record.seq)),
            _ => None,
        })
        .collect();
    let mut turns: Vec<Turn> = Vec::new();
    // The prompt was logged and its turn has not started yet.
    let mut prompted = false;
    for record in records {
        if retired.iter().any(|(from, to)| (*from..*to).contains(&record.seq)) {
            continue;
        }
        match &record.event {
            Event::Replay => {
                turns.clear();
                prompted = false;
            }
            Event::User { text, .. } => {
                turns.push(Turn { seq: record.seq, items: vec![Item::Message { user: true, text: text.clone() }] });
                prompted = true;
            }
            Event::TurnStart => {
                if !prompted {
                    turns.push(Turn { seq: record.seq, items: Vec::new() });
                }
                prompted = false;
            }
            Event::TurnEnd { .. } => prompted = false,
            Event::AgentText { text } => {
                let turn = current(&mut turns, record.seq);
                match turn.items.last_mut() {
                    Some(Item::Message { user: false, text: reply }) => reply.push_str(text),
                    _ => turn.items.push(Item::Message { user: false, text: text.clone() }),
                }
            }
            Event::ToolCall { id, title, kind, status, parent, .. } if parent.is_empty() => {
                let call = ToolCall { id, title, kind, status: status.clone(), started_at: record.at, ended_at: ended(status).then_some(record.at), failed: false };
                current(&mut turns, record.seq).items.push(Item::Tool(call));
            }
            Event::ToolUpdate { id, status, output, .. } => {
                let call = turns.iter_mut().rev().flat_map(|turn| turn.items.iter_mut().rev()).find_map(|item| match item {
                    Item::Tool(call) if call.id == id => Some(call),
                    _ => None,
                });
                if let Some(call) = call {
                    if let Some(status) = status {
                        call.status = status.clone();
                        call.ended_at = ended(status).then_some(record.at);
                    }
                    call.failed |= output.as_ref().is_some_and(failed_output);
                }
            }
            _ => {}
        }
    }
    turns
}

/// The bare name of one of Agent's tools however an agent prefixed it, such as `mcp__agent__agent_feedback`.
fn resolve_tool(name: &str, tools: &[String]) -> Option<String> {
    let name = name.trim();
    if let Some(tool) = tools.iter().find(|tool| tool.as_str() == name) {
        return Some(tool.clone());
    }
    let prefixed = |tool: &&String| !tool.is_empty() && name.strip_suffix(tool.as_str()).is_some_and(|prefix| prefix.ends_with(['_', '.', ':', '/']));
    tools.iter().filter(prefixed).max_by_key(|tool| tool.len()).cloned()
}

/// The stored subject: an Agent tool, an `agent` command, or `general` for anything else. An agent names what it had
/// trouble with in its own words; refusing that loses the report, and storing it would keep its free text.
pub fn resolve_subject(value: &str, tools: &[String]) -> String {
    let subject = value.trim();
    if COMMANDS.contains(&subject) {
        return subject.to_string();
    }
    resolve_tool(subject, tools).unwrap_or_else(|| "general".to_string())
}

/// A tool call's name in a trace. Its title is the agent's wording and can name a file or a command, so it is
/// compared and never kept: the name is one of Agent's tools, `mcp` for another server's, or the call's kind.
fn tool_name(call: &ToolCall, tools: &[String]) -> String {
    if let Some(tool) = resolve_tool(call.title, tools) {
        return tool;
    }
    if call.title.get(..3).is_some_and(|start| start.eq_ignore_ascii_case("mcp")) {
        return "mcp".to_string();
    }
    match call.kind {
        "execute" => "shell",
        kind if KINDS.contains(&kind) => kind,
        _ => "other",
    }
    .to_string()
}

fn outcome(call: &ToolCall) -> TraceOutcome {
    match call.status.as_str() {
        "failed" => TraceOutcome::Error,
        "completed" if call.failed => TraceOutcome::Error,
        "completed" => TraceOutcome::Ok,
        _ => TraceOutcome::Unfinished,
    }
}

/// Turns outlined for a report that spans `turns`: no more than the entry cap could hold.
pub fn trace_window(turns: u32) -> usize {
    (turns.max(TRACE_TURNS) as usize).min(MAX_ENTRIES)
}

struct TraceInput<'a> {
    /// Turns the agent says the problem spans.
    asked: u32,
    with_text: bool,
    sensitive: &'a [String],
    tools: &'a [String],
    tool_call: Option<&'a str>,
}

/// The outline of the last few turns: who spoke and which tools ran, with no text, input or output. With
/// `with_text`, also the scrubbed text of the messages in the last `asked` of them.
fn build_trace(turns: &[Turn], input: &TraceInput) -> FeedbackTrace {
    let window = trace_window(input.asked);
    let shown = &turns[turns.len().saturating_sub(window)..];
    // Counted from 1, like the turns of the entries.
    let first_text_turn = if input.with_text { (shown.len() + 1).saturating_sub(input.asked as usize) } else { usize::MAX };
    // Asked for more turns than the window holds, in a thread long enough to have them.
    let mut truncated = input.asked as usize > window && turns.len() >= window;
    let mut entries = Vec::new();
    for (index, turn) in shown.iter().enumerate() {
        let entry = |kind| TraceEntry { turn: index as u32 + 1, kind, tool: None, outcome: None, duration_ms: None, length: None, text: None };
        for item in &turn.items {
            match item {
                Item::Message { user, text } => {
                    let mut message = TraceEntry { length: Some(text.chars().count().min(u32::MAX as usize) as u32), ..entry(if *user { TraceEntryKind::User } else { TraceEntryKind::Assistant }) };
                    if index + 1 >= first_text_turn {
                        let scrubbed = scrub_text(text, input.sensitive, MAX_TEXT_CHARS);
                        truncated |= scrubbed.cut;
                        message.text = Some(scrubbed.text);
                    }
                    entries.push(message);
                }
                Item::Tool(call) if input.tool_call == Some(call.id) => {}
                Item::Tool(call) => {
                    let duration_ms = call.ended_at.filter(|_| call.started_at > 0).map(|ended| ended.saturating_sub(call.started_at).min(u64::from(u32::MAX)) as u32);
                    entries.push(TraceEntry { tool: Some(tool_name(call, input.tools)), outcome: Some(outcome(call)), duration_ms, ..entry(TraceEntryKind::Tool) });
                }
            }
        }
    }
    // Tool calls go first, oldest first, so the messages of every turn stay.
    while entries.len() > MAX_ENTRIES {
        entries.remove(entries.iter().position(|entry| entry.kind == TraceEntryKind::Tool).unwrap_or(0));
        truncated = true;
    }
    let mut trace = FeedbackTrace { turns: shown.len() as u32, text_turns: 0, truncated, entries };
    loop {
        let mut with_text: Vec<u32> = trace.entries.iter().filter(|entry| entry.text.is_some()).map(|entry| entry.turn).collect();
        with_text.dedup();
        trace.text_turns = with_text.len() as u32;
        if trace.entries.is_empty() || serde_json::to_vec(&trace).map_or(0, |bytes| bytes.len()) <= TRACE_MAX_BYTES {
            return trace;
        }
        // Text goes first, oldest first; then whole entries.
        trace.truncated = true;
        match trace.entries.iter_mut().find(|entry| entry.text.is_some()) {
            Some(entry) => entry.text = None,
            None => drop(trace.entries.remove(0)),
        }
    }
}

/// Only saved reports and their cards belong in the private file. Pending previews,
/// including the optional conversation, live only for this process.
pub struct Feedback {
    path: PathBuf,
    /// Held from a change's read to its write, so a limit is counted and kept in one step.
    unsaved: Mutex<Vec<FeedbackRequest>>,
}

impl Feedback {
    pub fn new(root: &Path) -> Feedback {
        Feedback { path: reports_path(root), unsaved: Mutex::new(Vec::new()) }
    }

    fn load(&self) -> Result<Stored, String> {
        Ok(ade_core::store::read_json::<Stored>(&self.path)?.unwrap_or_default())
    }

    fn with_cards(&self, unsaved: &mut Vec<FeedbackRequest>) -> Result<Stored, String> {
        let mut stored = self.load()?;
        // Older versions also kept previews on disk. Move them into this
        // process once, without losing the user's opportunity to answer.
        if stored.requests.iter().any(|card| card.status != FeedbackStatus::Saved) {
            let legacy = Self::take_unsaved(&mut stored);
            self.write(&stored)?;
            unsaved.extend(legacy);
        }
        stored.requests.extend_from_slice(unsaved);
        stored.requests.sort_by(|a, b| a.created_at.cmp(&b.created_at));
        Ok(stored)
    }

    fn save(&self, stored: &mut Stored, unsaved: &mut Vec<FeedbackRequest>, persist: bool) -> Result<(), String> {
        stored.version = 1;
        let extra = stored.reports.len().saturating_sub(MAX_REPORTS);
        drop(stored.reports.drain(..extra));
        while stored.requests.len() > MAX_REQUESTS {
            // An answered card goes before one still waiting.
            let oldest = stored.requests.iter().position(|request| request.status != FeedbackStatus::Pending).unwrap_or(0);
            stored.requests.remove(oldest);
        }
        let volatile = Self::take_unsaved(stored);
        if persist {
            self.write(stored)?;
        }
        // On a failed write the original pending card is still available for retry.
        *unsaved = volatile;
        Ok(())
    }

    fn take_unsaved(stored: &mut Stored) -> Vec<FeedbackRequest> {
        let mut volatile = Vec::new();
        stored.requests.retain(|card| {
            if card.status == FeedbackStatus::Saved {
                true
            } else {
                volatile.push(card.clone());
                false
            }
        });
        volatile
    }

    fn write(&self, stored: &Stored) -> Result<(), String> {
        files::private_dir(self.path.parent().unwrap_or(Path::new(".")))?;
        let bytes = serde_json::to_vec_pretty(stored).map_err(|error| error.to_string())?;
        files::write_private(&self.path, &bytes)
    }

    /// Takes a report from an agent. One the user asked for becomes a card and is saved only if they choose Save;
    /// an unprompted one is saved at once in Automatic and refused otherwise.
    pub fn submit(&self, env: &Env, layers: &Layers, input: &Input, now_ms: u64) -> Result<Outcome, String> {
        let settings = settings(env, layers);
        let call = &input.call;
        // Early, so a refused report shows no card and touches no file.
        match settings.effective_mode {
            FeedbackMode::Off => {
                return Err(match &settings.off_because {
                    Some(reason) => format!("Agent feedback is off on this machine: {reason}. Nothing was saved."),
                    None => OFF_MESSAGE.to_string(),
                });
            }
            FeedbackMode::OnRequest if !call.user_requested => {
                return Err(match input.source {
                    FeedbackSource::Agent => "Agent feedback is set to When I ask: save a report only when the user asks for one.",
                    FeedbackSource::Cli => "Agent feedback is set to When I ask: ask your agent in a thread to save it, so you can approve what is saved.",
                }
                .to_string());
            }
            _ => {}
        }
        for (name, text) in [("expected", &call.expected), ("actual", &call.actual), ("workaround", &call.workaround)] {
            let length = text.chars().count();
            if length > TEXT_MAX_CHARS {
                return Err(format!("`{name}` holds {length} characters and a feedback field holds {TEXT_MAX_CHARS} at most. Nothing was saved; shorten it and call again."));
            }
        }
        if call.turns == 0 {
            return Err("`turns` counts the turns the problem spans, this one included, so it is 1 or more. Nothing was saved.".into());
        }
        let turns = turns_of(input.records);
        let turn = input.thread.zip(turns.last()).map(|(thread, turn)| (thread, turn.seq));
        let mut sensitive = vec![env.home.display().to_string(), env.user().unwrap_or_default(), env.host().to_string(), env.root.display().to_string(), input.thread.unwrap_or_default().to_string()];
        sensitive.extend(input.sensitive.iter().cloned());
        let field = |text: &str| scrub(text, &sensitive, TEXT_MAX_CHARS);
        let preview = FeedbackPreview {
            kind: call.kind,
            subject: resolve_subject(&call.subject, input.tools),
            expected: field(&call.expected),
            actual: field(&call.actual),
            workaround: field(&call.workaround),
            trace: None,
        };
        let id = trace::random_hex(16);
        let created_at = time::iso(now_ms);
        let failed = |error: String| {
            eprintln!("ade: agent feedback was not saved: {error}");
            NOT_SAVED.to_string()
        };
        let mut unsaved = self.unsaved.lock().unwrap_or_else(PoisonError::into_inner);
        let mut stored = self.with_cards(&mut unsaved).map_err(failed)?;
        if !call.user_requested {
            match turn {
                Some((thread, seq)) => {
                    let saved = stored.reports.iter().filter(|report| !report.user_requested && report.thread.as_deref() == Some(thread) && report.turn == Some(seq)).count();
                    if saved >= MAX_REPORTS_PER_TURN {
                        return Err(format!("This turn already saved {MAX_REPORTS_PER_TURN} agent feedback reports; nothing was saved."));
                    }
                }
                None => {
                    let since = time::iso(now_ms.saturating_sub(HOUR_MS));
                    if stored.reports.iter().filter(|report| report.turn.is_none() && report.created_at > since).count() >= MAX_REPORTS_OUTSIDE_TURNS_PER_HOUR {
                        return Err(format!("This machine already saved {MAX_REPORTS_OUTSIDE_TURNS_PER_HOUR} agent feedback reports outside a turn in the last hour; nothing was saved."));
                    }
                }
            }
            let FeedbackPreview { kind, subject, expected, actual, workaround, trace } = preview;
            let report = FeedbackReport {
                id,
                thread: turn.map(|(thread, _)| thread.to_string()),
                turn: turn.map(|(_, seq)| seq),
                created_at,
                kind,
                subject,
                expected,
                actual,
                workaround,
                user_requested: false,
                trace,
                source: input.source,
            };
            stored.reports.push(report.clone());
            self.save(&mut stored, &mut unsaved, true).map_err(failed)?;
            return Ok(Outcome::Saved(report));
        }
        let Some((thread, seq)) = turn else { return Err(NO_TURN.into()) };
        if stored.requests.iter().filter(|request| request.thread == thread && request.turn == seq).count() >= MAX_REPORTS_PER_TURN {
            return Err(format!("This turn already showed the user {MAX_REPORTS_PER_TURN} agent feedback reports to approve; nothing was shown."));
        }
        // Both traces are built now, so the card shows exactly what each choice keeps.
        let traced = |with_text| build_trace(&turns, &TraceInput { asked: call.turns, with_text, sensitive: &sensitive, tools: input.tools, tool_call: input.tool_call });
        let conversation = traced(true);
        let request = FeedbackRequest {
            id,
            thread: thread.to_string(),
            turn: seq,
            created_at,
            status: FeedbackStatus::Pending,
            preview: FeedbackPreview { trace: Some(traced(false)), ..preview },
            conversation_trace: (conversation.text_turns > 0).then_some(conversation),
            answered_at: None,
        };
        stored.requests.push(request.clone());
        self.save(&mut stored, &mut unsaved, false).map_err(failed)?;
        Ok(Outcome::AwaitingApproval(request))
    }

    /// The user's answer to a card. Save keeps what the card shows; either answer closes it, once.
    pub fn answer(&self, env: &Env, layers: &Layers, id: &str, answer: FeedbackAnswer, include_conversation: bool, now_ms: u64) -> Result<Answered, String> {
        let mut unsaved = self.unsaved.lock().unwrap_or_else(PoisonError::into_inner);
        let mut stored = self.with_cards(&mut unsaved).map_err(|error| format!("Could not load the feedback report: {error}. Nothing was changed."))?;
        let Some(index) = stored.requests.iter().position(|request| request.id == id) else { return Err("This feedback report no longer exists.".into()) };
        let request = &mut stored.requests[index];
        if request.status != FeedbackStatus::Pending {
            return Err("This feedback report was already answered.".into());
        }
        // Read last: the mode can change while a card waits.
        let off = settings(env, layers).effective_mode == FeedbackMode::Off;
        let answered_at = time::iso(now_ms);
        // Whatever the answer, text the user did not choose to keep goes.
        let conversation = request.conversation_trace.take();
        request.answered_at = Some(answered_at.clone());
        let mut refused = None;
        match answer {
            FeedbackAnswer::Decline => request.status = FeedbackStatus::Declined,
            FeedbackAnswer::Save if off => {
                request.status = FeedbackStatus::Cancelled;
                refused = Some("Agent feedback is off, so this report was not saved.".to_string());
            }
            FeedbackAnswer::Save => {
                if include_conversation && let Some(conversation) = conversation {
                    request.preview.trace = Some(conversation);
                }
                request.status = FeedbackStatus::Saved;
                let FeedbackPreview { kind, subject, expected, actual, workaround, trace } = request.preview.clone();
                stored.reports.push(FeedbackReport {
                    id: request.id.clone(),
                    thread: Some(request.thread.clone()),
                    turn: Some(request.turn),
                    created_at: answered_at,
                    kind,
                    subject,
                    expected,
                    actual,
                    workaround,
                    user_requested: true,
                    trace,
                    source: FeedbackSource::Agent,
                });
            }
        }
        let request = stored.requests[index].clone();
        self.save(&mut stored, &mut unsaved, request.status == FeedbackStatus::Saved).map_err(|error| format!("Could not record your answer: {error}"))?;
        Ok(Answered { request, refused })
    }

    /// The cards of `thread`, or every card, oldest first.
    pub fn requests(&self, thread: Option<&str>) -> Result<Vec<FeedbackRequest>, String> {
        let mut unsaved = self.unsaved.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(self.with_cards(&mut unsaved)?.requests.into_iter().filter(|request| thread.is_none_or(|thread| request.thread == thread)).collect())
    }

    /// The newest saved reports, newest first.
    pub fn reports(&self, limit: usize) -> Result<Vec<FeedbackReport>, String> {
        Ok(self.load()?.reports.into_iter().rev().take(limit).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::super::env::test_support::{env, scratch};
    use super::*;

    const HOME: &str = "/Users/fake-user";
    // Made up for the tests.
    const TOKEN: &str = "ghp_FAKEfakeFAKEfakeFAKE0123456789abcd";

    /// A thread's records, numbered and timed a second apart.
    #[derive(Default)]
    struct Log(Vec<Record>);

    impl Log {
        fn push(&mut self, event: Event) -> &mut Log {
            let seq = self.0.len() as u64;
            self.0.push(Record { seq, at: 1_000_000 + seq * 1_000, event });
            self
        }

        fn user(&mut self, text: &str) -> &mut Log {
            self.push(Event::User { text: text.into(), attachments: Vec::new() }).push(Event::TurnStart)
        }

        fn agent(&mut self, text: &str) -> &mut Log {
            self.push(Event::AgentText { text: text.into() })
        }

        fn call(&mut self, id: &str, title: &str, kind: &str, status: &str) -> &mut Log {
            self.push(Event::ToolCall {
                id: id.into(),
                title: title.into(),
                kind: kind.into(),
                status: status.into(),
                input: Value::Null,
                content: Vec::new(),
                locations: Vec::new(),
                parent: String::new(),
            })
        }

        fn update(&mut self, id: &str, status: &str, output: Option<Value>) -> &mut Log {
            self.push(Event::ToolUpdate { id: id.into(), status: Some(status.into()), title: None, content: None, output, input: None })
        }

        fn end(&mut self) -> &mut Log {
            self.push(Event::TurnEnd { stop_reason: "end_turn".into(), tokens: None })
        }

        /// A whole turn: a prompt, a reply, the end.
        fn turn(&mut self, prompt: &str, reply: &str) -> &mut Log {
            self.user(prompt).agent(reply).end()
        }
    }

    fn call(user_requested: bool) -> Call {
        Call {
            kind: FeedbackKind::Bug,
            subject: "agent_feedback".into(),
            expected: "The tool lists the thread".into(),
            actual: "It answered with an error".into(),
            workaround: String::new(),
            user_requested,
            turns: 1,
        }
    }

    fn tools() -> Vec<String> {
        vec!["agent_feedback".to_string(), "agent_thread_read".to_string()]
    }

    fn layers(user: Value) -> Layers {
        Layers { user, policy: json!({}), ..Default::default() }
    }

    fn auto() -> Layers {
        layers(json!({ "agent_feedback": "auto" }))
    }

    struct Fixture {
        root: PathBuf,
        env: Env,
        feedback: Feedback,
        tools: Vec<String>,
    }

    impl Fixture {
        fn new(name: &str) -> Fixture {
            let root = scratch(name);
            Fixture { env: env(&root, &[]), feedback: Feedback::new(&root), tools: tools(), root }
        }

        fn submit(&self, layers: &Layers, call: Call, thread: Option<&str>, records: &[Record]) -> Result<Outcome, String> {
            self.submit_at(layers, call, thread, records, 5_000_000)
        }

        fn submit_at(&self, layers: &Layers, call: Call, thread: Option<&str>, records: &[Record], now_ms: u64) -> Result<Outcome, String> {
            let sensitive = ["/Users/fake-user/work/acme".to_string(), "acme".to_string()];
            self.feedback.submit(&self.env, layers, &Input { call, source: FeedbackSource::Agent, thread, records, tool_call: Some("report"), sensitive: &sensitive, tools: &self.tools }, now_ms)
        }

        fn card(&self, layers: &Layers, call: Call, records: &[Record]) -> FeedbackRequest {
            match self.submit(layers, call, Some("thread-1"), records).unwrap() {
                Outcome::AwaitingApproval(request) => request,
                other => panic!("expected a card, got {other:?}"),
            }
        }

        fn file(&self) -> String {
            std::fs::read_to_string(reports_path(&self.root)).unwrap_or_default()
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn one_turn() -> Vec<Record> {
        let mut log = Log::default();
        log.user("please list the thread").agent("I will call the tool.").call("read", "agent_thread_read", "other", "failed").call("report", "mcp__agent__agent_feedback", "other", "in_progress");
        log.0
    }

    #[test]
    fn the_mode_is_when_i_ask_unless_saved_and_a_policy_only_lowers_it() {
        let read = |user: Value, policy: Value| mode(&Layers { user, policy, ..Default::default() });
        assert_eq!(read(json!({}), json!({})), (FeedbackMode::OnRequest, false));
        assert_eq!(read(json!({ "agent_feedback": "auto" }), json!({})), (FeedbackMode::Auto, false));
        assert_eq!(read(json!({ "agent_feedback": "off" }), json!({})), (FeedbackMode::Off, false));
        assert_eq!(read(json!({ "agent_feedback": "sometimes" }), json!({})), (FeedbackMode::OnRequest, false), "a value that is no mode is the default");
        assert_eq!(read(json!({ "agent_feedback": null }), json!({ "agent_feedback": null })), (FeedbackMode::OnRequest, false));
        // A policy locks the setting and can only lower it.
        assert_eq!(read(json!({ "agent_feedback": "auto" }), json!({ "agent_feedback": "off" })), (FeedbackMode::Off, true));
        assert_eq!(read(json!({ "agent_feedback": "auto" }), json!({ "agent_feedback": "on-request" })), (FeedbackMode::OnRequest, true));
        assert_eq!(read(json!({}), json!({ "agent_feedback": "auto" })), (FeedbackMode::OnRequest, true), "a policy never raises the mode");
        assert_eq!(read(json!({ "agent_feedback": "off" }), json!({ "agent_feedback": "auto" })), (FeedbackMode::Off, true));
        assert_eq!(read(json!({ "agent_feedback": "auto" }), json!({ "agent_feedback": 7 })), (FeedbackMode::Off, true), "a policy Agent cannot read as a mode turns feedback off");
        assert_eq!(serde_json::to_value([FeedbackMode::Off, FeedbackMode::OnRequest, FeedbackMode::Auto]).unwrap(), json!(["off", "on-request", "auto"]));
    }

    #[test]
    fn the_settings_say_what_is_in_force_and_why() {
        let fixture = Fixture::new("feedback-settings");
        let on = settings(&fixture.env, &auto());
        assert_eq!((on.mode, on.effective_mode, on.locked, on.off_because.as_deref()), (FeedbackMode::Auto, FeedbackMode::Auto, false, None));
        assert_eq!(on.reports_path, fixture.root.join("feedback").join("reports.json").display().to_string());
        let silenced = settings(&env(&fixture.root, &[("DO_NOT_TRACK", "1")]), &auto());
        assert_eq!((silenced.mode, silenced.effective_mode, silenced.off_because.as_deref()), (FeedbackMode::Auto, FeedbackMode::Off, Some("DO_NOT_TRACK is set")));
        let policy = settings(&fixture.env, &Layers { user: json!({ "agent_feedback": "auto" }), policy: json!({ "telemetry": false }), ..Default::default() });
        assert_eq!((policy.effective_mode, policy.telemetry.enabled, policy.locked), (FeedbackMode::Off, false, false));
    }

    #[test]
    fn feedback_is_off_whenever_telemetry_is_off_and_then_nothing_is_written() {
        let fixture = Fixture::new("feedback-opt-out");
        let records = one_turn();
        for (vars, user, policy, reason) in [
            (vec![("DO_NOT_TRACK", "1")], json!({ "agent_feedback": "auto" }), json!({}), "DO_NOT_TRACK is set"),
            (vec![("DO_NOT_TRACK", "1"), ("AGENT_TELEMETRY_ENABLED", "1")], json!({ "agent_feedback": "auto", "telemetry": true }), json!({}), "DO_NOT_TRACK is set"),
            (vec![("AGENT_TELEMETRY_ENABLED", "0")], json!({ "agent_feedback": "auto" }), json!({}), "AGENT_TELEMETRY_ENABLED is false"),
            (vec![], json!({ "agent_feedback": "auto", "telemetry": false }), json!({}), "settings.json sets telemetry to false"),
            (vec![("CI", "true")], json!({ "agent_feedback": "auto" }), json!({}), "CI says this is an automated run"),
        ] {
            let silenced = env(&fixture.root, &vars);
            let layers = Layers { user, policy, ..Default::default() };
            for requested in [false, true] {
                let input = Input { call: call(requested), source: FeedbackSource::Agent, thread: Some("thread-1"), records: &records, tool_call: None, sensitive: &[], tools: &fixture.tools };
                assert_eq!(fixture.feedback.submit(&silenced, &layers, &input, 1), Err(format!("Agent feedback is off on this machine: {reason}. Nothing was saved.")));
            }
        }
        let policy = Layers { user: json!({ "agent_feedback": "auto" }), policy: json!({ "telemetry": false }), ..Default::default() };
        assert!(fixture.submit(&policy, call(true), Some("thread-1"), &records).unwrap_err().starts_with("Agent feedback is off on this machine: "));
        assert!(!reports_path(&fixture.root).exists(), "a refused report touches no file");
        assert!(!fixture.root.join("feedback").exists());
    }

    #[test]
    fn off_refuses_every_report_and_when_i_ask_refuses_an_unrequested_one() {
        let fixture = Fixture::new("feedback-modes");
        let records = one_turn();
        let off = layers(json!({ "agent_feedback": "off" }));
        for requested in [false, true] {
            assert_eq!(fixture.submit(&off, call(requested), Some("thread-1"), &records), Err(OFF_MESSAGE.to_string()));
        }
        let when_asked = layers(json!({}));
        assert_eq!(fixture.submit(&when_asked, call(false), Some("thread-1"), &records), Err("Agent feedback is set to When I ask: save a report only when the user asks for one.".to_string()));
        let from_cli = Input { call: call(false), source: FeedbackSource::Cli, thread: None, records: &[], tool_call: None, sensitive: &[], tools: &fixture.tools };
        assert_eq!(
            fixture.feedback.submit(&fixture.env, &when_asked, &from_cli, 1),
            Err("Agent feedback is set to When I ask: ask your agent in a thread to save it, so you can approve what is saved.".to_string())
        );
        assert!(!reports_path(&fixture.root).exists());
        // A report the user asked for needs a thread turn to show its card in.
        for (thread, records) in [(None, records.as_slice()), (Some("thread-1"), &[][..])] {
            assert_eq!(fixture.submit(&when_asked, call(true), thread, records), Err(NO_TURN.to_string()));
        }
        assert!(!reports_path(&fixture.root).exists());
    }

    #[test]
    fn a_requested_report_becomes_a_card_and_nothing_is_saved_until_the_user_answers() {
        let fixture = Fixture::new("feedback-card");
        let records = one_turn();
        let outcome = fixture.submit(&layers(json!({})), call(true), Some("thread-1"), &records).unwrap();
        assert_eq!(outcome.for_agent(), json!({ "status": "awaiting_approval", "note": AWAITING_APPROVAL_NOTE }), "the agent learns nothing of the card");
        let Outcome::AwaitingApproval(card) = outcome else { panic!("expected a card") };
        assert_eq!((card.status, card.thread.as_str(), card.turn, card.created_at.as_str(), card.answered_at.as_deref()), (FeedbackStatus::Pending, "thread-1", 0, "1970-01-01T01:23:20Z", None));
        assert_eq!((card.id.len(), card.preview.kind, card.preview.subject.as_str()), (32, FeedbackKind::Bug, "agent_feedback"));
        let outline = card.preview.trace.as_ref().unwrap();
        assert_eq!((outline.turns, outline.text_turns, outline.truncated), (1, 0, false));
        assert_eq!(
            serde_json::to_value(&outline.entries).unwrap(),
            json!([{ "turn": 1, "type": "user", "length": 22 }, { "turn": 1, "type": "assistant", "length": 21 }, { "turn": 1, "type": "tool", "tool": "agent_thread_read", "outcome": "error", "duration_ms": 0 }]),
            "the call making the report is not listed"
        );
        let conversation = card.conversation_trace.as_ref().unwrap();
        assert_eq!((conversation.text_turns, conversation.entries[0].text.as_deref(), conversation.entries[1].text.as_deref()), (1, Some("please list the thread"), Some("I will call the tool.")));
        assert_eq!(fixture.feedback.reports(LIST_LIMIT).unwrap(), [], "nothing is saved until the user chooses Save");
        assert_eq!(fixture.feedback.requests(Some("thread-1")).unwrap(), std::slice::from_ref(&card));
        assert_eq!(fixture.feedback.requests(Some("thread-2")).unwrap(), []);
        assert_eq!(fixture.feedback.requests(None).unwrap(), [card]);
        assert!(!reports_path(&fixture.root).exists());
        assert!(Feedback::new(&fixture.root).requests(None).unwrap().is_empty());
    }

    #[test]
    fn save_keeps_what_the_card_showed_and_the_conversation_only_when_the_user_includes_it() {
        let fixture = Fixture::new("feedback-save");
        let (records, layers) = (one_turn(), layers(json!({})));
        let outlined = fixture.card(&layers, call(true), &records);
        let settled = fixture.feedback.answer(&fixture.env, &layers, &outlined.id, FeedbackAnswer::Save, false, 6_000_000).unwrap();
        assert_eq!((settled.request.status, settled.refused, settled.request.answered_at.as_deref()), (FeedbackStatus::Saved, None, Some("1970-01-01T01:40:00Z")));
        assert_eq!(settled.request.preview, outlined.preview, "the card keeps showing what was saved");
        assert_eq!(settled.request.conversation_trace, None, "the text the user did not include is not kept");
        assert!(!fixture.file().contains("please list the thread"), "{}", fixture.file());

        let with_text = fixture.card(&layers, call(true), &records);
        let settled = fixture.feedback.answer(&fixture.env, &layers, &with_text.id, FeedbackAnswer::Save, true, 7_000_000).unwrap();
        assert_eq!(settled.request.preview.trace, with_text.conversation_trace, "exactly the trace the card showed with the switch on");
        let reports = fixture.feedback.reports(LIST_LIMIT).unwrap();
        assert_eq!(
            reports.iter().map(|report| (report.id.as_str(), report.user_requested, report.trace.as_ref().map(|trace| trace.text_turns))).collect::<Vec<_>>(),
            [(with_text.id.as_str(), true, Some(1)), (outlined.id.as_str(), true, Some(0))]
        );
        let saved = &reports[1];
        assert_eq!((saved.thread.as_deref(), saved.turn, saved.created_at.as_str(), saved.source), (Some("thread-1"), Some(0), "1970-01-01T01:40:00Z", FeedbackSource::Agent));
        assert_eq!(
            (saved.kind, saved.subject.as_str(), saved.expected.as_str(), saved.actual.as_str(), saved.workaround.as_str()),
            (FeedbackKind::Bug, "agent_feedback", "The tool lists the thread", "It answered with an error", "")
        );
        assert_eq!(saved.trace, outlined.preview.trace);
        assert_eq!(read_reports(&fixture.root, 1).unwrap(), [reports[0].clone()], "the command reads the same file, newest first");
    }

    #[test]
    fn pending_conversations_stay_in_memory_even_when_another_report_is_saved() {
        let fixture = Fixture::new("feedback-memory");
        let records = one_turn();
        let card = fixture.card(&auto(), call(true), &records);
        fixture.submit(&auto(), call(false), Some("thread-1"), &records).unwrap();
        assert!(!fixture.file().contains("please list the thread"));
        assert!(!fixture.file().contains(&card.id));
        assert_eq!(fixture.feedback.requests(None).unwrap(), [card]);
        let reopened = Feedback::new(&fixture.root);
        assert!(reopened.requests(None).unwrap().is_empty());
        assert_eq!(reopened.reports(LIST_LIMIT).unwrap().len(), 1);
    }

    #[test]
    fn older_pending_cards_leave_disk_on_first_read_and_can_still_be_answered() {
        let fixture = Fixture::new("feedback-legacy");
        let layers = layers(json!({}));
        let card = fixture.card(&layers, call(true), &one_turn());
        fixture.feedback.write(&Stored { version: 1, requests: vec![card.clone()], reports: vec![] }).unwrap();
        let reopened = Feedback::new(&fixture.root);
        assert_eq!(reopened.requests(None).unwrap(), std::slice::from_ref(&card));
        assert!(!fixture.file().contains("please list the thread"));
        assert_eq!(reopened.requests(None).unwrap().len(), 1);
        reopened.answer(&fixture.env, &layers, &card.id, FeedbackAnswer::Save, false, 6_000_000).unwrap();
        assert!(!fixture.file().contains("please list the thread"));
        assert_eq!(Feedback::new(&fixture.root).requests(None).unwrap()[0].status, FeedbackStatus::Saved);
    }

    #[test]
    fn declining_saves_nothing_and_a_card_is_answered_once() {
        let fixture = Fixture::new("feedback-decline");
        let (records, layers) = (one_turn(), layers(json!({})));
        let card = fixture.card(&layers, call(true), &records);
        let settled = fixture.feedback.answer(&fixture.env, &layers, &card.id, FeedbackAnswer::Decline, true, 6_000_000).unwrap();
        assert_eq!((settled.request.status, settled.refused, settled.request.conversation_trace.is_none()), (FeedbackStatus::Declined, None, true));
        assert_eq!(settled.request.preview, card.preview, "a declined card keeps only the outline");
        assert!(!reports_path(&fixture.root).exists());
        assert_eq!(fixture.feedback.reports(LIST_LIMIT).unwrap(), []);
        assert!(!fixture.file().contains("please list the thread"));
        for answer in [FeedbackAnswer::Save, FeedbackAnswer::Decline] {
            assert_eq!(fixture.feedback.answer(&fixture.env, &layers, &card.id, answer, false, 7_000_000), Err("This feedback report was already answered.".to_string()));
        }
        assert_eq!(fixture.feedback.answer(&fixture.env, &layers, "no-such-card", FeedbackAnswer::Save, false, 7_000_000), Err("This feedback report no longer exists.".to_string()));
        assert_eq!(fixture.feedback.reports(LIST_LIMIT).unwrap(), []);
    }

    #[test]
    fn save_after_feedback_was_turned_off_closes_the_card_without_saving() {
        let fixture = Fixture::new("feedback-off-later");
        let records = one_turn();
        for (name, env_then, layers_then) in [
            ("the mode", env(&fixture.root, &[]), layers(json!({ "agent_feedback": "off" }))),
            ("the opt-out", env(&fixture.root, &[("DO_NOT_TRACK", "1")]), layers(json!({}))),
            ("the policy", env(&fixture.root, &[]), Layers { user: json!({}), policy: json!({ "telemetry": false }), ..Default::default() }),
        ] {
            let card = fixture.card(&layers(json!({})), call(true), &records);
            let settled = fixture.feedback.answer(&env_then, &layers_then, &card.id, FeedbackAnswer::Save, true, 6_000_000).unwrap();
            assert_eq!((settled.request.status, settled.refused.as_deref()), (FeedbackStatus::Cancelled, Some("Agent feedback is off, so this report was not saved.")), "{name}");
            assert_eq!(settled.request.conversation_trace, None, "{name}");
            assert_eq!(fixture.feedback.reports(LIST_LIMIT).unwrap(), [], "{name}");
            assert_eq!(
                fixture.feedback.answer(&fixture.env, &layers(json!({})), &card.id, FeedbackAnswer::Save, true, 7_000_000),
                Err("This feedback report was already answered.".to_string()),
                "{name}"
            );
        }
        // Declining still works while feedback is off. The turn above has shown its three cards, so this is the next.
        let mut next = Log::default();
        next.turn("first", "done").user("again");
        let card = fixture.card(&layers(json!({})), call(true), &next.0);
        let declined = fixture.feedback.answer(&fixture.env, &layers(json!({ "agent_feedback": "off" })), &card.id, FeedbackAnswer::Decline, false, 6_000_000).unwrap();
        assert_eq!((declined.request.status, declined.refused), (FeedbackStatus::Declined, None));
    }

    #[test]
    fn automatic_saves_an_unrequested_report_at_once_and_without_the_conversation() {
        let fixture = Fixture::new("feedback-auto");
        let records = one_turn();
        let outcome = fixture.submit(&auto(), call(false), Some("thread-1"), &records).unwrap();
        let Outcome::Saved(report) = &outcome else { panic!("expected a saved report, got {outcome:?}") };
        assert_eq!((report.user_requested, report.trace.as_ref(), report.thread.as_deref(), report.turn, report.source), (false, None, Some("thread-1"), Some(0), FeedbackSource::Agent));
        assert_eq!(outcome.for_agent()["note"], SAVED_NOTE);
        assert_eq!((outcome.for_agent()["status"].as_str(), outcome.for_agent()["id"].as_str()), (Some("saved"), Some(report.id.as_str())));
        assert_eq!(fixture.feedback.reports(LIST_LIMIT).unwrap(), std::slice::from_ref(report));
        assert_eq!(fixture.feedback.requests(None).unwrap(), [], "no card for a report nobody has to approve");
        assert!(!fixture.file().contains("please list the thread"), "an unprompted report never holds the conversation");
        // A requested report still goes through its card in Automatic.
        assert!(matches!(fixture.submit(&auto(), call(true), Some("thread-1"), &records), Ok(Outcome::AwaitingApproval(_))));
        // Outside a thread there is no turn: the report is saved with neither.
        let Outcome::Saved(loose) = fixture.submit(&auto(), call(false), None, &[]).unwrap() else { panic!("expected a saved report") };
        assert_eq!((loose.thread, loose.turn), (None, None));
    }

    #[test]
    fn a_turn_takes_three_reports_and_three_cards_and_an_hour_takes_ten_outside_a_turn() {
        let fixture = Fixture::new("feedback-limits");
        let mut log = Log::default();
        log.turn("first", "done").user("second").agent("working");
        let records = log.0.clone();
        for _ in 0..MAX_REPORTS_PER_TURN {
            fixture.submit(&auto(), call(false), Some("thread-1"), &records).unwrap();
            fixture.submit(&auto(), call(true), Some("thread-1"), &records).unwrap();
        }
        assert_eq!(fixture.submit(&auto(), call(false), Some("thread-1"), &records), Err("This turn already saved 3 agent feedback reports; nothing was saved.".to_string()));
        assert_eq!(fixture.submit(&auto(), call(true), Some("thread-1"), &records), Err("This turn already showed the user 3 agent feedback reports to approve; nothing was shown.".to_string()));
        // An answered card still counts: the limit is on what the turn showed.
        let shown = fixture.feedback.requests(None).unwrap();
        fixture.feedback.answer(&fixture.env, &auto(), &shown[0].id, FeedbackAnswer::Save, false, 5_000_001).unwrap();
        assert!(fixture.submit(&auto(), call(true), Some("thread-1"), &records).is_err());
        assert_eq!(fixture.feedback.reports(LIST_LIMIT).unwrap().len(), 4, "the approved report is not held to the unprompted limit");
        // Another thread and the next turn each count afresh.
        fixture.submit(&auto(), call(false), Some("thread-2"), &records).unwrap();
        log.end().user("third");
        fixture.submit(&auto(), call(false), Some("thread-1"), &log.0).unwrap();
        fixture.submit(&auto(), call(true), Some("thread-1"), &log.0).unwrap();

        // Outside any turn the limit is by the hour.
        for report in 0..MAX_REPORTS_OUTSIDE_TURNS_PER_HOUR as u64 {
            fixture.submit_at(&auto(), call(false), None, &[], 10 * HOUR_MS + report).unwrap();
        }
        assert_eq!(
            fixture.submit_at(&auto(), call(false), None, &[], 10 * HOUR_MS + 60_000),
            Err("This machine already saved 10 agent feedback reports outside a turn in the last hour; nothing was saved.".to_string())
        );
        fixture.submit_at(&auto(), call(false), None, &[], 11 * HOUR_MS + 1_000).unwrap();
    }

    #[test]
    fn a_report_is_scrubbed_of_secrets_paths_and_what_names_the_user_before_it_is_shown_or_stored() {
        let fixture = Fixture::new("feedback-scrub");
        let mut log = Log::default();
        log.user(&format!("Fix /Users/fake-user/work/acme/src/main.rs please, token {TOKEN}")).agent("It works on fake-host for fake-user in acme now.").call(
            "report",
            "agent_feedback",
            "other",
            "in_progress",
        );
        let leaky = Call {
            expected: format!("Reading {HOME}/work/acme/notes.md as fake-user works"),
            actual: format!("Got 401 with {TOKEN} from https://bot:hunter2@git.acme.dev/app.git"),
            workaround: "Mailed ops@acme.dev from fake-host with DB_PASSWORD=hunter2hunter2".into(),
            turns: 1,
            ..call(true)
        };
        let card = fixture.card(&layers(json!({})), leaky.clone(), &log.0);
        assert_eq!(card.preview.expected, "Reading [redacted]");
        assert_eq!(card.preview.actual, "Got 401 with [redacted] from [redacted]");
        assert_eq!(card.preview.workaround, "Mailed [redacted] from [redacted] with DB_PASSWORD=[redacted]");
        let conversation = card.conversation_trace.as_ref().unwrap();
        assert_eq!(conversation.entries.iter().map(|entry| entry.text.as_deref().unwrap()).collect::<Vec<_>>(), ["Fix [redacted]", "It works on [redacted] for [redacted] in [redacted] now."]);
        fixture.feedback.answer(&fixture.env, &layers(json!({})), &card.id, FeedbackAnswer::Save, true, 6_000_000).unwrap();
        fixture.submit(&auto(), Call { user_requested: false, ..leaky }, Some("thread-1"), &log.0).unwrap();
        let file = fixture.file();
        for private in [TOKEN, "FAKEfake", "hunter2", "fake-user", "fake-host", "acme", "main.rs", "notes.md", "ops@"] {
            assert!(!file.contains(private), "{private} reached the file: {file}");
        }
        assert_eq!(fixture.feedback.reports(LIST_LIMIT).unwrap().len(), 2);
    }

    #[test]
    fn a_field_too_long_and_a_turn_count_of_zero_are_refused_with_what_to_change() {
        let fixture = Fixture::new("feedback-invalid");
        let records = one_turn();
        let long = Call { actual: "é".repeat(301), ..call(true) };
        assert_eq!(
            fixture.submit(&auto(), long, Some("thread-1"), &records),
            Err("`actual` holds 301 characters and a feedback field holds 300 at most. Nothing was saved; shorten it and call again.".to_string())
        );
        assert!(fixture.submit(&auto(), Call { workaround: "é".repeat(300), ..call(false) }, Some("thread-1"), &records).is_ok(), "300 characters fit, whatever their bytes");
        assert_eq!(
            fixture.submit(&auto(), Call { turns: 0, ..call(true) }, Some("thread-1"), &records),
            Err("`turns` counts the turns the problem spans, this one included, so it is 1 or more. Nothing was saved.".to_string())
        );
        // The tool's arguments read as the agent sends them, and nothing else is taken.
        let parsed: Call = serde_json::from_value(json!({ "kind": "wrong_docs", "subject": "agent update", "expected": "a", "actual": "b" })).unwrap();
        assert_eq!(
            parsed,
            Call { kind: FeedbackKind::WrongDocs, subject: "agent update".into(), expected: "a".into(), actual: "b".into(), workaround: String::new(), user_requested: false, turns: 1 }
        );
        let asked: Call = serde_json::from_value(json!({ "kind": "bug", "subject": "x", "expected": "a", "actual": "b", "workaround": "c", "userRequested": true, "turns": 3 })).unwrap();
        assert_eq!((asked.user_requested, asked.turns, asked.workaround.as_str()), (true, 3, "c"));
        assert!(serde_json::from_value::<Call>(json!({ "kind": "praise", "subject": "x", "expected": "a", "actual": "b" })).is_err());
        assert!(serde_json::from_value::<Call>(json!({ "kind": "bug", "subject": "x", "expected": "a", "actual": "b", "conversation": "pasted" })).is_err());
        let schema = tool_schema();
        assert_eq!(schema["required"], json!(["kind", "subject", "expected", "actual"]));
        assert_eq!((schema["properties"]["expected"]["maxLength"].as_u64(), schema["properties"]["turns"]["minimum"].as_u64()), (Some(300), Some(1)));
        assert!(TOOL_DESCRIPTION.contains("nothing is sent") && TOOL_DESCRIPTION.contains("never quote"));
    }

    #[test]
    fn the_subject_is_one_of_agents_tools_one_of_its_commands_or_general() {
        let tools = tools();
        for (subject, stored) in [
            ("agent_feedback", "agent_feedback"),
            ("  agent_thread_read ", "agent_thread_read"),
            ("mcp__agent__agent_thread_read", "agent_thread_read"),
            ("agent.agent_feedback", "agent_feedback"),
            ("agent update", "agent update"),
            (" Agent feedback list ", "Agent feedback list"),
            ("Agent triage", "Agent triage"),
            ("agent triage", "general"),
            ("general", "general"),
            ("the git CLI in /Users/fake-user/work", "general"),
            ("agent_thread_reader", "general"),
            ("xagent_feedback", "general"),
            ("", "general"),
        ] {
            assert_eq!(resolve_subject(subject, &tools), stored, "{subject}");
        }
        assert_eq!(resolve_tool("server__read", &["read".to_string(), "server__read".to_string(), String::new()]).as_deref(), Some("server__read"), "the whole name before a suffix of it");
        assert_eq!(resolve_tool("a__thread_read", &["read".to_string(), "thread_read".to_string()]).as_deref(), Some("thread_read"), "the longest name wins");
    }

    fn outline(records: &[Record], asked: u32, with_text: bool) -> FeedbackTrace {
        build_trace(&turns_of(records), &TraceInput { asked, with_text, sensitive: &[], tools: &tools(), tool_call: Some("report") })
    }

    fn lines(trace: &FeedbackTrace) -> Vec<String> {
        trace
            .entries
            .iter()
            .map(|entry| match entry.kind {
                TraceEntryKind::Tool => format!("{} {} {:?} {:?}", entry.turn, entry.tool.as_deref().unwrap(), entry.outcome.unwrap(), entry.duration_ms),
                kind => format!("{} {kind:?} {} {:?}", entry.turn, entry.length.unwrap(), entry.text.as_deref()),
            })
            .collect()
    }

    #[test]
    fn the_outline_lists_who_spoke_and_which_tools_ran_and_how_they_ended() {
        let mut log = Log::default();
        log.user("run the tests").agent("Running ").agent("them now.").call("c1", "cargo test --workspace", "execute", "pending").update("c1", "in_progress", None).update(
            "c1",
            "completed",
            Some(json!({ "exit_code": 101 })),
        );
        log.call("c2", "Read /Users/fake-user/secret.txt", "read", "completed").call("c3", "mcp__github__create_issue", "other", "pending").update("c3", "failed", None);
        log.call("c4", "ls", "execute", "completed").update("c4", "completed", Some(json!({ "metadata": { "exitCode": 0 } }))).call("c5", "Think", "think", "in_progress").call(
            "c6",
            "Weird",
            "made up kind",
            "completed",
        );
        log.agent("Two failed.").end();
        let trace = outline(&log.0, 1, false);
        assert_eq!(
            lines(&trace),
            [
                "1 User 13 None",
                "1 Assistant 17 None",
                "1 shell Error Some(2000)",
                "1 read Ok Some(0)",
                "1 mcp Error Some(1000)",
                "1 shell Ok Some(1000)",
                "1 think Unfinished None",
                "1 other Ok Some(0)",
                "1 Assistant 11 None",
            ]
        );
        assert_eq!((trace.turns, trace.text_turns, trace.truncated), (1, 0, false));
        let text = serde_json::to_string(&trace).unwrap();
        for private in ["cargo", "secret.txt", "fake-user", "github", "create_issue", "run the tests", "Running"] {
            assert!(!text.contains(private), "{private} is in the outline: {text}");
        }
    }

    #[test]
    fn the_text_is_kept_for_the_turns_the_agent_named_and_the_outline_for_five() {
        let mut log = Log::default();
        for turn in 1..=7 {
            log.turn(&format!("prompt {turn}"), &format!("reply {turn}"));
        }
        let trace = outline(&log.0, 2, true);
        assert_eq!((trace.turns, trace.text_turns, trace.truncated), (5, 2, false));
        assert_eq!(
            lines(&trace),
            [
                "1 User 8 None",
                "1 Assistant 7 None",
                "2 User 8 None",
                "2 Assistant 7 None",
                "3 User 8 None",
                "3 Assistant 7 None",
                "4 User 8 Some(\"prompt 6\")",
                "4 Assistant 7 Some(\"reply 6\")",
                "5 User 8 Some(\"prompt 7\")",
                "5 Assistant 7 Some(\"reply 7\")",
            ]
        );
        assert_eq!(outline(&log.0, 2, false).text_turns, 0);
        // More turns than the thread has: all of them, and nothing was left out.
        let all = outline(&log.0, 30, true);
        assert_eq!((all.turns, all.text_turns, all.truncated), (7, 7, false));
        assert_eq!((trace_window(1), trace_window(5), trace_window(6), trace_window(500)), (5, 5, 6, 80));
        // A thread with fewer turns than the outline covers.
        let mut short = Log::default();
        short.turn("only", "one");
        let trace = outline(&short.0, 1, true);
        assert_eq!((trace.turns, trace.text_turns, lines(&trace).len()), (1, 1, 2));
        assert_eq!(outline(&[], 1, true), FeedbackTrace::default());
    }

    #[test]
    fn a_rewound_turn_a_replaced_history_and_a_subagents_own_calls_are_left_out() {
        let mut log = Log::default();
        log.turn("kept", "yes").turn("rewound", "gone");
        // Retires the second turn: its records are seq 4 to 7.
        log.push(Event::Rewind { from: 4 });
        log.user("after the rewind").call("task", "Explore", "subagent", "in_progress");
        log.push(Event::ToolCall {
            id: "inner".into(),
            title: "Read x".into(),
            kind: "read".into(),
            status: "completed".into(),
            input: Value::Null,
            content: Vec::new(),
            locations: Vec::new(),
            parent: "task".into(),
        });
        log.update("task", "completed", None).push(Event::Thought { text: "private reasoning".into() }).agent("done").end();
        // A turn the agent starts without a prompt, such as one a schedule woke.
        log.push(Event::TurnStart).agent("woke up").end();
        let trace = outline(&log.0, 9, true);
        assert_eq!(
            lines(&trace),
            [
                "1 User 4 Some(\"kept\")",
                "1 Assistant 3 Some(\"yes\")",
                "2 User 16 Some(\"after the rewind\")",
                "2 subagent Ok Some(2000)",
                "2 Assistant 4 Some(\"done\")",
                "3 Assistant 7 Some(\"woke up\")"
            ]
        );
        assert!(!serde_json::to_string(&trace).unwrap().contains("private reasoning"));

        // A replay puts the agent's own copy of the conversation in place of the rows before it.
        let mut replayed = Log::default();
        replayed.turn("old row", "old reply").push(Event::Replay).turn("replayed", "reply");
        assert_eq!(lines(&outline(&replayed.0, 5, true)), ["1 User 8 Some(\"replayed\")", "1 Assistant 5 Some(\"reply\")"]);
        // Text before any prompt still belongs to a turn.
        let mut headless = Log::default();
        headless.agent("hello").user("hi");
        assert_eq!(lines(&outline(&headless.0, 5, false)), ["1 Assistant 5 None", "2 User 2 None"]);
    }

    #[test]
    fn agents_own_tools_keep_their_names_and_the_call_making_the_report_is_not_listed() {
        let mut log = Log::default();
        log.user("report it").call("c1", "mcp__agent__agent_thread_read", "other", "completed").call("report", "mcp__agent__agent_feedback", "other", "in_progress").call(
            "c2",
            "agent_feedback",
            "other",
            "failed",
        );
        assert_eq!(lines(&outline(&log.0, 1, false)), ["1 User 9 None", "1 agent_thread_read Ok Some(0)", "1 agent_feedback Error Some(0)"]);
    }

    #[test]
    fn over_eighty_entries_tool_calls_go_first_and_over_sixteen_kilobytes_text_goes_first() {
        let mut busy = Log::default();
        busy.user("go");
        for call in 0..100 {
            busy.call(&format!("c{call}"), "ls", "execute", "completed");
        }
        busy.agent("done").end();
        let trace = outline(&busy.0, 1, false);
        assert_eq!((trace.entries.len(), trace.truncated), (MAX_ENTRIES, true));
        assert_eq!(
            (trace.entries[0].kind, trace.entries[79].kind, trace.entries.iter().filter(|entry| entry.kind == TraceEntryKind::Tool).count()),
            (TraceEntryKind::User, TraceEntryKind::Assistant, 78),
            "the messages stay; the oldest calls went"
        );

        // Messages alone past the cap: the oldest go.
        let mut chatty = Log::default();
        for turn in 0..90 {
            chatty.turn(&format!("prompt {turn}"), "ok");
        }
        let trace = outline(&chatty.0, 90, false);
        assert_eq!((trace.turns, trace.entries.len(), trace.truncated, trace.entries[0].turn), (80, MAX_ENTRIES, true, 41), "80 turns outlined of the 90 asked for");

        // Each message is cut to 1000 characters; forty of them still pass 16 kB, so the oldest lose their text.
        let mut wordy = Log::default();
        for turn in 0..20 {
            wordy.turn(&format!("{turn} {}", "word ".repeat(400)), &format!("{turn} {}", "reply ".repeat(400)));
        }
        let trace = outline(&wordy.0, 20, true);
        let size = serde_json::to_vec(&trace).unwrap().len();
        assert!(size <= TRACE_MAX_BYTES && size > TRACE_MAX_BYTES - 1_200, "{size}");
        assert_eq!((trace.turns, trace.entries.len(), trace.truncated), (20, 40, true));
        let kept: Vec<bool> = trace.entries.iter().map(|entry| entry.text.is_some()).collect();
        let first = kept.iter().position(|kept| *kept).unwrap();
        assert!(first > 0 && kept[first..].iter().all(|kept| *kept), "text goes oldest first: {kept:?}");
        assert_eq!(trace.text_turns as usize, (40 - first).div_ceil(2));
        assert_eq!(trace.entries[39].text.as_ref().unwrap().chars().count(), MAX_TEXT_CHARS);
    }

    #[test]
    fn the_file_is_private_whole_and_bounded() {
        let fixture = Fixture::new("feedback-file");
        let records = one_turn();
        fixture.submit(&auto(), call(false), Some("thread-1"), &records).unwrap();
        let path = reports_path(&fixture.root);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
            assert_eq!(std::fs::metadata(path.parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);
        }
        assert_eq!(std::fs::read_dir(path.parent().unwrap()).unwrap().count(), 1, "no temporary file is left");
        let stored: Value = serde_json::from_str(&fixture.file()).unwrap();
        assert_eq!((stored["version"].as_u64(), stored["reports"].as_array().map(Vec::len), stored["requests"].as_array().map(Vec::len)), (Some(1), Some(1), Some(0)));

        // Past its caps the file drops the oldest reports, and answered cards before waiting ones.
        let report = fixture.feedback.reports(1).unwrap().remove(0);
        let card = FeedbackRequest {
            id: String::new(),
            thread: "thread-9".into(),
            turn: 0,
            created_at: report.created_at.clone(),
            status: FeedbackStatus::Pending,
            preview: FeedbackPreview { kind: FeedbackKind::Other, subject: "general".into(), expected: String::new(), actual: String::new(), workaround: String::new(), trace: None },
            conversation_trace: None,
            answered_at: None,
        };
        let mut stored = Stored {
            version: 0,
            reports: (0..MAX_REPORTS + 5).map(|index| FeedbackReport { id: format!("report-{index}"), ..report.clone() }).collect(),
            requests: (0..MAX_REQUESTS + 3)
                .map(|index| FeedbackRequest { id: format!("card-{index}"), status: if index % 2 == 0 { FeedbackStatus::Declined } else { FeedbackStatus::Pending }, ..card.clone() })
                .collect(),
        };
        let mut unsaved = Vec::new();
        fixture.feedback.save(&mut stored, &mut unsaved, true).unwrap();
        assert!(fixture.feedback.load().unwrap().requests.is_empty());
        let kept = fixture.feedback.with_cards(&mut unsaved).unwrap();
        assert_eq!((kept.reports.len(), kept.reports[0].id.as_str(), kept.reports[MAX_REPORTS - 1].id.as_str()), (MAX_REPORTS, "report-5", "report-1004"));
        assert_eq!((kept.requests.len(), kept.requests[0].id.as_str(), kept.requests[1].id.as_str()), (MAX_REQUESTS, "card-1", "card-3"), "the three oldest answered cards went");
        assert_eq!(fixture.feedback.reports(LIST_LIMIT).unwrap().len(), LIST_LIMIT);
    }

    #[test]
    fn a_report_file_that_cannot_be_read_is_left_as_it_is() {
        let fixture = Fixture::new("feedback-broken");
        let path = reports_path(&fixture.root);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "{ not json").unwrap();
        let records = one_turn();
        assert_eq!(fixture.submit(&auto(), call(false), Some("thread-1"), &records), Err(NOT_SAVED.to_string()));
        assert_eq!(fixture.submit(&auto(), call(true), Some("thread-1"), &records), Err(NOT_SAVED.to_string()));
        assert!(fixture.feedback.answer(&fixture.env, &auto(), "any", FeedbackAnswer::Save, false, 1).unwrap_err().starts_with("Could not load the feedback report: "));
        assert!(fixture.feedback.reports(LIST_LIMIT).is_err() && fixture.feedback.requests(None).is_err() && read_reports(&fixture.root, 1).is_err());
        assert_eq!(fixture.file(), "{ not json", "the file a person may want to repair is not replaced");
        // No file at all is no reports, not an error.
        std::fs::remove_file(&path).unwrap();
        assert_eq!((fixture.feedback.reports(LIST_LIMIT).unwrap().len(), read_reports(&fixture.root, 5).unwrap().len()), (0, 0));
    }

    #[test]
    fn the_list_prints_each_report_as_the_command_shows_it() {
        let trace = FeedbackTrace {
            turns: 2,
            text_turns: 1,
            truncated: false,
            entries: vec![TraceEntry { turn: 1, kind: TraceEntryKind::User, tool: None, outcome: None, duration_ms: None, length: Some(4), text: None }],
        };
        let approved = FeedbackReport {
            id: "a".into(),
            thread: Some("thread-1".into()),
            turn: Some(3),
            created_at: "2026-12-20T17:05:11Z".into(),
            kind: FeedbackKind::MissingCapability,
            subject: "agent update".into(),
            expected: "A summary".into(),
            actual: "Nothing".into(),
            workaround: "Read the log".into(),
            user_requested: true,
            trace: Some(trace),
            source: FeedbackSource::Agent,
        };
        let unprompted =
            FeedbackReport { thread: None, turn: None, subject: String::new(), workaround: String::new(), user_requested: false, trace: None, kind: FeedbackKind::Bug, ..approved.clone() };
        assert_eq!(
            list_text(&[approved, unprompted]),
            "2026-12-20T17:05:11Z  thread-1  missing_capability  agent update  approved  local\n  expected: A summary\n  actual: Nothing\n  workaround: Read the log\n  trace: outline of 2 turns (1 entry), text of 1\n2026-12-20T17:05:11Z  -  bug  -  unprompted  local\n  expected: A summary\n  actual: Nothing\n"
        );
        assert_eq!(list_text(&[]), "");
        for kind in [FeedbackKind::Bug, FeedbackKind::Confusing, FeedbackKind::MissingCapability, FeedbackKind::WrongDocs, FeedbackKind::Other] {
            assert_eq!(json!(kind), json!(kind.name()));
        }
    }

    #[test]
    fn saving_the_mode_writes_the_setting_and_a_policy_refuses_the_change() {
        let fixture = Fixture::new("feedback-mode");
        let mut store = ade_core::store::Store::open(&fixture.root).unwrap();
        // The machine's own policy file must not decide this test.
        store.policy = ade_core::policy::Policy::default();
        set_mode(&mut store, FeedbackMode::Auto).unwrap();
        assert_eq!(mode(&Layers::of(&store)), (FeedbackMode::Auto, false));
        let saved: Value = serde_json::from_str(&std::fs::read_to_string(fixture.root.join("settings.json")).unwrap()).unwrap();
        assert_eq!(saved["agent_feedback"], "auto");
        set_mode(&mut store, FeedbackMode::Off).unwrap();
        assert_eq!(mode(&Layers::of(&store)), (FeedbackMode::Off, false));
        store.policy.settings = json!({ "agent_feedback": "off" });
        let refused = set_mode(&mut store, FeedbackMode::Auto).unwrap_err();
        assert!(refused.starts_with("The mode was not changed: ") && refused.contains("agent_feedback"), "{refused}");
        assert_eq!(mode(&Layers::of(&store)), (FeedbackMode::Off, true));
    }
}
