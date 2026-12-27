//! A Claude Code, Codex or Pi session file read the way T3 Code's importer reads it
//! (`apps/server/src/project/AgentSessionScanner.ts`): the conversation the user saw, the agent's own session id and a
//! title. Tool calls, thoughts and attachments stay out; the resumed agent still has them in its own session.
//!
//! One rule is ADE's own (parity row WIN-38): the context Codex injects as user text, `<environment_context>`,
//! `<user_instructions>`, `# AGENTS.md instructions` and the like, is left out of the imported prompts. T3 Code keeps
//! it in the messages and skips it only for the title.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{BufRead, BufReader, Read};

use serde_json::Value;

use super::clock;

/// The most messages an imported thread keeps: the first prompt and the newest ones.
pub const MAX_IMPORTED_MESSAGES: usize = 200;
/// A session file with more records than this is not imported.
pub const MAX_IMPORT_RECORDS: usize = 100_000;
/// The most bytes of conversation records a session may hold while it is read.
pub const MAX_IMPORT_HISTORY_BYTES: u64 = 32 * 1024 * 1024;
const CLAUDE_SYNTHETIC_MODEL: &str = "<synthetic>";
/// T3 Code's background compaction sessions in Claude's folder hold none of the user's conversation.
const CLAUDE_COMPACTION_TITLE: &str = "T3 Code (background compaction)";
const MAX_TITLE_UNITS: usize = 100;
/// The title of a thread that names nothing better.
pub const FALLBACK_TITLE: &str = "Imported thread";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Source {
    Claude,
    Codex,
    Pi,
}

impl Source {
    pub const ALL: [Source; 3] = [Source::Claude, Source::Codex, Source::Pi];

    /// T3 Code's driver id, which is also the provider's id on the providers page.
    pub fn id(self) -> &'static str {
        match self {
            Source::Claude => "claudeAgent",
            Source::Codex => "codex",
            Source::Pi => "pi",
        }
    }

    pub fn from_id(id: &str) -> Option<Source> {
        Source::ALL.into_iter().find(|source| source.id() == id)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub role: Role,
    pub text: String,
    /// Milliseconds since the Unix epoch: the record's own time, else the file's.
    pub at: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Thread {
    pub session_id: String,
    pub title: String,
    pub model: Option<String>,
    /// The first prompt, then the newest messages: at most `MAX_IMPORTED_MESSAGES`.
    pub messages: Vec<Message>,
    /// The messages between the first prompt and the kept ones.
    pub omitted: usize,
}

#[derive(Debug, PartialEq)]
pub enum Parsed {
    /// No message at all: nothing to import and nothing lost.
    Empty,
    /// Not importable: no session id, no prompt, bare commands nothing answered, or only Claude Code's own errors.
    Rejected,
    Thread(Thread),
}

/// The session fields Claude repeats on its records, folded over the file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClaudeFields {
    session_id: Option<String>,
    title: Option<String>,
    custom_title: Option<String>,
    model: Option<String>,
}

impl ClaudeFields {
    fn fold(&mut self, record: &Value) {
        if claude_hidden(record) {
            return;
        }
        if let Some(model) = text_at(&record["message"]["model"]).filter(|model| *model != CLAUDE_SYNTHETIC_MODEL) {
            self.model = Some(model.to_string());
        }
        if let Some(id) = text_at(&record["sessionId"]) {
            self.session_id = Some(id.to_string());
        }
        if let Some(title) = record["aiTitle"].as_str().and_then(claude_title) {
            self.title = Some(title);
        }
        // Claude writes the AI title after a rename; an empty rename clears the custom one.
        if let Some(custom) = record["customTitle"].as_str() {
            self.custom_title = claude_title(custom);
        }
    }
}

/// What reading a session file kept: the records the parser needs, in order.
#[derive(Debug, Default)]
pub struct Snapshot {
    pub records: Vec<Value>,
    pub claude: ClaudeFields,
    /// Claude messages that fell out of the window of the newest ones.
    pub dropped: usize,
    /// The first working directory a record names.
    pub cwd: Option<String>,
}

/// Reads a session file record by record. None when T3 Code would not import it: a read error, more than
/// `MAX_IMPORT_RECORDS` records, or more than `MAX_IMPORT_HISTORY_BYTES` of conversation held at once.
pub fn read(source: Source, file: impl Read) -> Option<Snapshot> {
    let mut reader = BufReader::new(file);
    let mut line = Vec::new();
    let mut snapshot = Snapshot::default();
    let mut window = ClaudeWindow::default();
    let (mut count, mut held) = (0usize, 0u64);
    loop {
        line.clear();
        if reader.read_until(b'\n', &mut line).ok()? == 0 {
            break;
        }
        count += 1;
        if count > MAX_IMPORT_RECORDS {
            return None;
        }
        let Ok(record) = serde_json::from_slice::<Value>(&line) else { continue };
        if !record.is_object() {
            continue;
        }
        if snapshot.cwd.is_none() {
            snapshot.cwd = record_cwd(&record).map(str::to_string);
        }
        if source == Source::Claude {
            snapshot.claude.fold(&record);
        }
        if !retained(source, &record) {
            continue;
        }
        let bytes = line.len() as u64;
        held += bytes;
        if source == Source::Claude {
            held -= window.push(record, bytes);
        } else {
            snapshot.records.push(record);
        }
        if held > MAX_IMPORT_HISTORY_BYTES {
            return None;
        }
    }
    if source == Source::Claude {
        snapshot.dropped = window.dropped;
        snapshot.records = window.records();
    }
    Some(snapshot)
}

/// The newest Claude records and the first prompt: a long session holds only what the import shows.
#[derive(Default)]
struct ClaudeWindow {
    recent: VecDeque<(Value, u64, bool)>,
    seen_user: bool,
    first_user: Option<Value>,
    dropped: usize,
}

impl ClaudeWindow {
    /// Takes a record `retained` kept; returns the bytes it let go.
    fn push(&mut self, record: Value, bytes: u64) -> u64 {
        let first = !self.seen_user && claude_role(&record) == Some(Role::User);
        self.seen_user |= first;
        self.recent.push_back((record, bytes, first));
        if self.recent.len() <= MAX_IMPORTED_MESSAGES {
            return 0;
        }
        let Some((record, bytes, first)) = self.recent.pop_front() else { return 0 };
        if first {
            self.first_user = Some(record);
            return 0;
        }
        self.dropped += 1;
        bytes
    }

    fn records(self) -> Vec<Value> {
        let mut records: Vec<Value> = self.first_user.into_iter().collect();
        records.extend(self.recent.into_iter().map(|(record, _, _)| record));
        records
    }
}

/// Whether a record can matter to the conversation, so reading keeps it. The same rules as the parser's.
fn retained(source: Source, record: &Value) -> bool {
    match source {
        // Any Pi entry can be a link of the active branch.
        Source::Pi => true,
        Source::Claude => !claude_hidden(record) && claude_role(record).is_some() && !claude_visible_text(record).0.is_empty(),
        Source::Codex => {
            record_cwd(record).is_some()
                || matches!(record["type"].as_str(), Some("session_meta" | "turn_context"))
                || (record["type"] == "event_msg" && record["payload"]["type"] == "user_message")
                || (record["type"] == "response_item" && record["payload"]["type"] == "message" && matches!(record["payload"]["role"].as_str(), Some("user" | "assistant")))
        }
    }
}

/// The working directory a record names, at its top or in its payload.
pub fn record_cwd(record: &Value) -> Option<&str> {
    [&record["cwd"], &record["payload"]["cwd"]].into_iter().find_map(|cwd| cwd.as_str().filter(|cwd| !cwd.trim().is_empty()))
}

/// A Codex rollout started for a subagent, which is no conversation of the user's.
pub fn codex_subagent(record: &Value) -> bool {
    record["type"] == "session_meta" && record["payload"]["source"].as_object().is_some_and(|source| source.contains_key("subagent") || source.contains_key("subAgent"))
}

/// The conversation of `snapshot`. `fallback_id` names the session when the file does not (a Claude file is named by
/// its session id); `modified` dates the messages that carry no time.
pub fn parse(source: Source, snapshot: &Snapshot, fallback_id: &str, modified: u64) -> Parsed {
    let claude = &snapshot.claude;
    if source == Source::Claude && claude.custom_title.as_deref() == Some(CLAUDE_COMPACTION_TITLE) {
        return Parsed::Empty;
    }
    let records = &snapshot.records;
    // A Codex rollout file is named by its time as well, so only its metadata names a session to resume.
    let mut session_id = match source {
        Source::Codex => String::new(),
        Source::Pi => records.iter().find(|record| record["type"] == "session").and_then(|record| text_at(&record["id"])).unwrap_or(fallback_id).to_string(),
        Source::Claude => claude.session_id.clone().unwrap_or_else(|| fallback_id.to_string()),
    };
    // Pi titles a session by its last session_info on any branch; an empty name clears it.
    let saved_title = match source {
        Source::Pi => records.iter().rev().find(|record| record["type"] == "session_info").and_then(|record| text_at(&record["name"])).map(str::to_string),
        _ => claude.title.clone(),
    };
    let mut model = claude.model.clone();
    let canonical = if source == Source::Codex { codex_canonical_users(records) } else { HashSet::new() };
    let mut kept = Kept::default();
    let (mut has_codex_id, mut synthetic_reply, mut model_reply) = (false, false, false);

    let walked: Vec<&Value> = if source == Source::Pi { active_pi_branch(records) } else { records.iter().collect() };
    for (index, record) in walked.iter().enumerate() {
        let at = record["timestamp"].as_str().and_then(clock::parse_ms).unwrap_or(modified);
        match source {
            Source::Pi => {
                let role = match (record["type"].as_str(), record["message"]["role"].as_str()) {
                    (Some("message"), Some("user")) => Role::User,
                    (Some("message"), Some("assistant")) => Role::Assistant,
                    _ => continue,
                };
                let text = extract_text(&record["message"]["content"]);
                if !text.is_empty() {
                    kept.retain(source, Item { role, text, at, codex_response_user: false, serial: 0 }, None);
                }
            }
            Source::Claude => {
                let Some(role) = claude_role(record).filter(|_| !claude_hidden(record)) else { continue };
                let (text, title_text) = claude_visible_text(record);
                if text.is_empty() {
                    continue;
                }
                if role == Role::Assistant {
                    if text_at(&record["message"]["model"]) == Some(CLAUDE_SYNTHETIC_MODEL) {
                        synthetic_reply = true;
                    } else {
                        model_reply = true;
                    }
                }
                kept.retain(source, Item { role, text, at, codex_response_user: false, serial: 0 }, Some(title_text));
            }
            Source::Codex => {
                let payload = &record["payload"];
                match (record["type"].as_str(), payload["type"].as_str()) {
                    (Some("session_meta"), _) => {
                        if let Some(id) = text_at(&payload["id"]).or_else(|| text_at(&payload["session_id"])).filter(|_| !has_codex_id) {
                            session_id = id.to_string();
                            has_codex_id = true;
                        }
                    }
                    (Some("turn_context"), _) => {
                        if let Some(name) = text_at(&payload["model"]) {
                            model = Some(name.to_string());
                        }
                    }
                    (Some("event_msg"), Some("user_message")) => {
                        let text = payload["message"].as_str().unwrap_or_default();
                        if text.trim().is_empty() {
                            continue;
                        }
                        // Codex can write a prompt twice in two formats: drop the response copy of this turn.
                        kept.drop_response_copy(text.trim());
                        let Some(text) = without_codex_context(text) else { continue };
                        kept.retain(source, Item { role: Role::User, text, at, codex_response_user: false, serial: 0 }, None);
                    }
                    (Some("response_item"), Some("message")) => {
                        let role = match payload["role"].as_str() {
                            Some("user") => Role::User,
                            Some("assistant") => Role::Assistant,
                            _ => continue,
                        };
                        let text = extract_text(&payload["content"]);
                        if text.is_empty() || (role == Role::User && (canonical.contains(&index) || kept.has_event_copy(&text))) {
                            continue;
                        }
                        let text = if role == Role::User {
                            match without_codex_context(&text) {
                                Some(text) => text,
                                None => continue,
                            }
                        } else {
                            text
                        };
                        kept.retain(source, Item { role, text, at, codex_response_user: role == Role::User, serial: 0 }, None);
                    }
                    _ => {}
                }
            }
        }
    }

    if kept.messages.is_empty() && snapshot.dropped == 0 {
        return Parsed::Empty;
    }
    let Some(first) = kept.first_user.clone() else { return Parsed::Rejected };
    // A Claude session of bare commands such as `/clear` that nothing answered did nothing; nor did one whose only
    // replies are Claude Code's own errors.
    let bare = source == Source::Claude && kept.derived_title.is_none() && !kept.has_assistant;
    let only_errors = source == Source::Claude && snapshot.dropped == 0 && synthetic_reply && !model_reply;
    if session_id.trim().is_empty() || bare || only_errors {
        return Parsed::Rejected;
    }
    let first_kept = kept.messages.iter().any(|item| item.serial == first.serial);
    let messages: Vec<Message> = if first_kept {
        kept.messages.iter().map(Item::message).collect()
    } else {
        let skip = kept.messages.len().saturating_sub(MAX_IMPORTED_MESSAGES - 1);
        std::iter::once(first.message()).chain(kept.messages.iter().skip(skip).map(Item::message)).collect()
    };
    let title = claude.custom_title.clone().or(saved_title).or(kept.derived_title).or(kept.bare_title).unwrap_or_else(|| FALLBACK_TITLE.to_string());
    let omitted = (kept.count + snapshot.dropped).saturating_sub(messages.len());
    Parsed::Thread(Thread { session_id: session_id.trim().to_string(), title, model, messages, omitted })
}

#[derive(Clone, Debug)]
struct Item {
    role: Role,
    text: String,
    at: u64,
    /// A Codex `response_item` prompt, which an `event_msg` copy of the same prompt replaces.
    codex_response_user: bool,
    serial: usize,
}

impl Item {
    fn message(&self) -> Message {
        Message { role: self.role, text: self.text.clone(), at: self.at }
    }
}

#[derive(Default)]
struct Kept {
    messages: VecDeque<Item>,
    first_user: Option<Item>,
    derived_title: Option<String>,
    /// Names a session whose only request was a bare command, such as `/review`.
    bare_title: Option<String>,
    has_assistant: bool,
    /// Every message kept, the ones the window let go included.
    count: usize,
    serial: usize,
}

impl Kept {
    fn retain(&mut self, source: Source, mut item: Item, title_text: Option<String>) {
        self.serial += 1;
        item.serial = self.serial;
        if item.role == Role::User {
            if self.first_user.is_none() {
                self.first_user = Some(item.clone());
            }
            if self.derived_title.is_none() {
                self.derived_title = derive_title(source, title_text.as_deref().unwrap_or(&item.text));
                if self.bare_title.is_none() {
                    self.bare_title = derive_title(source, &item.text);
                }
            }
        }
        self.has_assistant |= item.role == Role::Assistant;
        self.count += 1;
        self.messages.push_back(item);
        if self.messages.len() > MAX_IMPORTED_MESSAGES {
            self.messages.pop_front();
        }
    }

    /// Removes this turn's `response_item` copy of `text`, the prompt an `event_msg` is about to add.
    fn drop_response_copy(&mut self, text: &str) {
        for index in (0..self.messages.len()).rev() {
            let item = &self.messages[index];
            if item.role == Role::Assistant {
                return;
            }
            if item.codex_response_user && item.text.trim() == text {
                if self.first_user.as_ref().is_some_and(|first| first.serial == item.serial) {
                    self.first_user = None;
                }
                self.messages.remove(index);
                self.count -= 1;
                return;
            }
        }
    }

    /// Whether this turn already holds the `event_msg` form of a `response_item` prompt.
    fn has_event_copy(&self, text: &str) -> bool {
        let text = text.trim();
        for item in self.messages.iter().rev() {
            if item.role == Role::Assistant {
                return false;
            }
            if item.role == Role::User && !item.codex_response_user && item.text.trim() == text {
                return true;
            }
        }
        false
    }
}

/// The `response_item` prompts of a Codex file that repeat an `event_msg` prompt of their turn, by record index.
fn codex_canonical_users(records: &[Value]) -> HashSet<usize> {
    let mut canonical = HashSet::new();
    let mut texts: HashSet<String> = HashSet::new();
    let mut responses: Vec<(usize, String, String)> = Vec::new();
    let mut finish = |texts: &mut HashSet<String>, responses: &mut Vec<(usize, String, String)>| {
        let turns: HashSet<&str> = responses.iter().filter(|(_, _, text)| texts.contains(text)).map(|(_, turn, _)| turn.as_str()).collect();
        canonical.extend(responses.iter().filter(|(_, turn, _)| turns.contains(turn.as_str())).map(|(index, _, _)| *index));
        texts.clear();
        responses.clear();
    };
    for (index, record) in records.iter().enumerate() {
        let payload = &record["payload"];
        match (record["type"].as_str(), payload["type"].as_str(), payload["role"].as_str()) {
            (Some("response_item"), Some("message"), Some("assistant")) => finish(&mut texts, &mut responses),
            (Some("event_msg"), Some("user_message"), _) => {
                if let Some(text) = payload["message"].as_str().map(str::trim).filter(|text| !text.is_empty()) {
                    texts.insert(text.to_string());
                }
            }
            (Some("response_item"), Some("message"), Some("user")) => {
                let turn = text_at(&payload["internal_chat_message_metadata_passthrough"]["turn_id"]);
                let text = extract_text(&payload["content"]);
                if let Some(turn) = turn.filter(|_| !text.is_empty()) {
                    responses.push((index, turn.to_string(), text.trim().to_string()));
                }
            }
            _ => {}
        }
    }
    finish(&mut texts, &mut responses);
    canonical
}

/// Pi keeps abandoned branches in its file: the active one runs from the last entry back to the root.
fn active_pi_branch(records: &[Value]) -> Vec<&Value> {
    let entries: Vec<&Value> = records.iter().filter(|record| record["type"] != "session").collect();
    // Version 1 files predate the tree and are linear.
    let Some(leaf) = entries.last().copied().filter(|leaf| leaf["id"].is_string()) else { return entries };
    let by_id: HashMap<&str, &Value> = entries.iter().filter_map(|entry| Some((entry["id"].as_str()?, *entry))).collect();
    let mut branch = Vec::new();
    let mut entry = Some(leaf);
    while let Some(current) = entry.filter(|_| branch.len() < entries.len()) {
        branch.push(current);
        entry = current["parentId"].as_str().filter(|id| !id.is_empty()).and_then(|id| by_id.get(id).copied());
    }
    branch.reverse();
    branch
}

/// A trimmed, non-empty string.
fn text_at(value: &Value) -> Option<&str> {
    value.as_str().map(str::trim).filter(|text| !text.is_empty())
}

/// Leading blank lines and trailing whitespace off.
fn trim_blank_lines(text: &str) -> &str {
    let lead = text.len() - text.trim_start().len();
    let start = text[..lead].rfind('\n').map_or(0, |newline| newline + 1);
    text[start..].trim_end()
}

/// The text of a message's content: a string, or its text blocks joined by lines.
fn extract_text(content: &Value) -> String {
    match content {
        Value::String(text) => trim_blank_lines(text).to_string(),
        Value::Array(blocks) => blocks
            .iter()
            .filter(|block| matches!(block["type"].as_str(), Some("text" | "input_text" | "output_text")))
            .map(|block| trim_blank_lines(block["text"].as_str().unwrap_or_default()))
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn claude_hidden(record: &Value) -> bool {
    record["isSidechain"] == true || record["isMeta"] == true || record["isCompactSummary"] == true || record["attachment"]["isMeta"] == true
}

/// Claude Code keeps a prompt sent during a turn as a queued command, not a user turn.
fn claude_role(record: &Value) -> Option<Role> {
    match record["type"].as_str() {
        Some("user") => Some(Role::User),
        Some("assistant") => Some(Role::Assistant),
        Some("attachment") if record["attachment"]["type"] == "queued_command" && record["attachment"]["commandMode"] == "prompt" => Some(Role::User),
        _ => None,
    }
}

/// What a Claude record shows, and the part of it that may name the thread.
fn claude_visible_text(record: &Value) -> (String, String) {
    let content = if record["type"] == "attachment" { &record["attachment"]["prompt"] } else { &record["message"]["content"] };
    let text = extract_text(content);
    if claude_role(record) == Some(Role::User) { claude_user_text(&text) } else { (text.clone(), text) }
}

/// A saved title, unless it is the raw markup of a user turn, such as the command that opened the session.
fn claude_title(title: &str) -> Option<String> {
    let trimmed = title.trim();
    (!trimmed.is_empty() && claude_user_text(trimmed).0 == trimmed).then(|| trimmed.to_string())
}

const CLAUDE_SCRATCH_REMINDER: &str = "The user started this session without choosing a project folder, so your working directory is a scratch workspace the app created for it:";

/// What a Claude user turn shows the user typed, and the part of it that may name the thread. Claude Code records its
/// own UI as user turns: slash commands, `!` runs and their output, task notifications.
fn claude_user_text(text: &str) -> (String, String) {
    // Claude Desktop puts this reminder before the prompt of a session without a folder.
    if let Some(rest) = text.strip_prefix("<system-reminder>") {
        let body = rest.trim_start();
        if body.starts_with(CLAUDE_SCRATCH_REMINDER)
            && let Some(close) = body.find("</system-reminder>")
        {
            let after = &body[close + "</system-reminder>".len()..];
            let request = after.strip_prefix("\r\n").or_else(|| after.strip_prefix('\n')).unwrap_or(after);
            return (request.to_string(), request.to_string());
        }
    }
    let output_end = leading_blocks(text, &["local-command-stdout", "local-command-stderr", "local-command-caveat", "bash-stdout", "bash-stderr"]);
    let interrupted = text == "[Request interrupted by user]" || text == "[Request interrupted by user for tool use]";
    if output_end == text.len() || text.starts_with("<task-notification>") || claude_shell_output(text) || interrupted {
        return (String::new(), String::new());
    }
    if let Some(input) = text.strip_prefix("<bash-input>").and_then(|rest| rest.strip_suffix("</bash-input>")) {
        return (format!("!{input}"), String::new());
    }
    if let Some(command) = claude_command(text) {
        return command;
    }
    let title_from = if output_end > 0 { output_end } else { leading_blocks(text, &["command-name", "command-message", "command-args"]) };
    (text.to_string(), text[title_from..].to_string())
}

/// Shell output can print closing tags itself, so a whole envelope is judged by its outer tags.
fn claude_shell_output(text: &str) -> bool {
    if text.starts_with("<bash-stderr>") {
        return text.ends_with("</bash-stderr>");
    }
    if !text.starts_with("<bash-stdout>") {
        return false;
    }
    if text.ends_with("</bash-stdout>") {
        return true;
    }
    text.ends_with("</bash-stderr>") && text.match_indices("</bash-stdout>").any(|(at, close)| text[at + close.len()..].trim_start().starts_with("<bash-stderr>"))
}

/// A slash command as typed, from its `<command-*>` blocks: `/name args`, and its arguments as the part that may
/// name the thread. None for other text.
fn claude_command(text: &str) -> Option<(String, String)> {
    if !(text.starts_with("<command-name>") || text.starts_with("<command-message>")) || leading_blocks(text, &["command-name", "command-message", "command-args"]) != text.len() {
        return None;
    }
    let inner = |tag: &str, plain: bool| -> Option<&str> {
        let open = format!("<{tag}>");
        let start = text.find(&open)? + open.len();
        let end = text[start..].find(&format!("</{tag}>"))? + start;
        let body = &text[start..end];
        (!plain || !body.contains('<')).then_some(body)
    };
    let name = inner("command-name", true).map(str::trim).filter(|name| !name.is_empty()).map(str::to_string);
    let name = name.unwrap_or_else(|| format!("/{}", inner("command-message", true).map(str::trim).unwrap_or_default()));
    let args = inner("command-args", false).map(str::trim).unwrap_or_default();
    let shown = if args.is_empty() { name } else { format!("{name} {args}") };
    Some((shown, args.to_string()))
}

/// Where the run of `<tag>…</tag>` blocks of `tags` at the start of `text` ends, each with the whitespace after it.
fn leading_blocks(text: &str, tags: &[&str]) -> usize {
    let mut end = 0;
    while let Some(block) = tag_block(text, end, tags, false) {
        end = block + (text[block..].len() - text[block..].trim_start().len());
    }
    end
}

/// The end of one `<tag>…</tag>` block of `tags` at byte `at`, up to the first closing tag. The opening tag may take
/// attributes when `attributes`.
fn tag_block(text: &str, at: usize, tags: &[&str], attributes: bool) -> Option<usize> {
    let rest = text.get(at..)?.strip_prefix('<')?;
    for tag in tags {
        let Some(after) = rest.strip_prefix(tag) else { continue };
        let open = if after.starts_with('>') {
            1
        } else if attributes && after.starts_with(char::is_whitespace) {
            after.find('>')? + 1
        } else {
            continue;
        };
        let body = at + 1 + tag.len() + open;
        let close = format!("</{tag}>");
        return text[body..].find(&close).map(|end| body + end + close.len());
    }
    None
}

fn skip_space(text: &str, at: usize) -> usize {
    at + (text[at..].len() - text[at..].trim_start().len())
}

/// The context Codex records as user text ahead of the request.
const CODEX_CONTEXT_TAGS: [&str; 6] = ["recommended_plugins", "environment_context", "user_instructions", "INSTRUCTIONS", "in-app-browser-context", "external_codex_apps_open_page"];
/// What Codex adds before a request that the title skips but the import keeps: attached images, `/review`'s outcome.
const CODEX_TITLE_TAGS: [&str; 2] = ["image", "user_action"];
const AGENTS_MD: &str = "# AGENTS.md instructions";
const CODEX_REQUEST: &str = "## My request for Codex:";

/// Where the leading blocks Codex adds to a prompt end: its context, and when `all` also images and request headings.
fn codex_preamble_end(text: &str, all: bool) -> usize {
    let mut end = 0;
    loop {
        let at = skip_space(text, end);
        let next = if let Some(block) = tag_block(text, at, &CODEX_CONTEXT_TAGS, true) {
            block
        } else if let Some(block) = tag_block(text, at, &CODEX_TITLE_TAGS, true).filter(|_| all) {
            block
        } else if let Some(rest) = text[at..].strip_prefix(AGENTS_MD).filter(|rest| !rest.starts_with(|char: char| char.is_ascii_alphanumeric() || char == '_')) {
            at + AGENTS_MD.len() + rest.find('\n').unwrap_or(rest.len())
        } else if all && text[at..].starts_with(CODEX_REQUEST) {
            at + CODEX_REQUEST.len()
        } else {
            return end;
        };
        end = next;
    }
}

/// A Codex prompt without the context Codex injected before it; None when nothing else is left.
fn without_codex_context(text: &str) -> Option<String> {
    let rest = &text[codex_preamble_end(text, false)..];
    let rest = rest.strip_prefix("\r\n").or_else(|| rest.strip_prefix('\n')).unwrap_or(rest);
    (!rest.trim().is_empty()).then(|| if rest.len() == text.len() { text.to_string() } else { trim_blank_lines(rest).to_string() })
}

/// Where the reminders, editor context and Claude Desktop project context Claude adds before a prompt end.
fn claude_preamble_end(text: &str) -> usize {
    let mut end = 0;
    loop {
        let at = skip_space(text, end);
        if let Some(block) = tag_block(text, at, &["system-reminder", "ide_opened_file", "ide_selection"], false) {
            end = block;
            continue;
        }
        let Some(rest) = text[at..].strip_prefix("<project id=\"chan_") else { return end };
        let Some(quote) = rest.find('"').filter(|quote| *quote > 0 && !rest[..*quote].contains(char::is_whitespace)) else { return end };
        let Some(body) = rest[quote..].strip_prefix("\" type=\"project\">") else { return end };
        let body_at = text.len() - body.len();
        end = body.find("</project>").map_or(text.len(), |close| body_at + close + "</project>".len());
    }
}

/// An agent-started prompt wrapped in `<wake …>`, unwrapped.
fn unwrap_wake(text: &str) -> String {
    let at = skip_space(text, 0);
    let Some(rest) = text[at..].strip_prefix("<wake") else { return text.to_string() };
    let open = if rest.starts_with('>') {
        1
    } else if rest.starts_with(char::is_whitespace) {
        match rest.find('>') {
            Some(close) => close + 1,
            None => return text.to_string(),
        }
    } else {
        return text.to_string();
    };
    let body = at + "<wake".len() + open;
    match text[body..].find("</wake>") {
        Some(end) => format!("{}{}", &text[body..body + end], &text[body + end + "</wake>".len()..]),
        None => text[body..].to_string(),
    }
}

/// Where the `@file` blocks Pi puts before a request end; each names an absolute path.
fn pi_files_end(text: &str) -> usize {
    let mut end = 0;
    while let Some(next) = pi_file_block(text, end) {
        end = next;
    }
    end
}

fn pi_file_block(text: &str, at: usize) -> Option<usize> {
    let rest = text[at..].strip_prefix("<file name=\"")?;
    let quote = rest.find(['"', '\n'])?;
    let path = &rest[..quote];
    if quote == 0 || !rest[quote..].starts_with("\">") || !absolute(path) {
        return None;
    }
    let body_at = at + "<file name=\"".len() + quote + 2;
    let body = &text[body_at..];
    let lines = body.strip_prefix('\n').and_then(|rest| rest.find("\n</file>")).map(|end| body_at + 2 + end);
    let image = || body.starts_with("[Image").then(|| body.find('<').map(|end| body_at + end)).flatten();
    let close = lines.or_else(image).unwrap_or(body_at);
    let after = text[close..].strip_prefix("</file>")?;
    let end = text.len() - after.len();
    if after.starts_with('\n') {
        Some(end + 1)
    } else if after.is_empty() {
        Some(end)
    } else {
        None
    }
}

fn absolute(path: &str) -> bool {
    let bytes = path.as_bytes();
    path.starts_with('/') || path.starts_with("\\\\") || (bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && matches!(bytes[2], b'\\' | b'/'))
}

/// A Pi prompt as typed: without its `@file` blocks, and `/skill:name request` as the request.
fn pi_request_text(text: &str) -> String {
    let request = &text[pi_files_end(text)..];
    let Some(rest) = request.strip_prefix("<skill name=\"") else { return request.to_string() };
    let Some((name, rest)) = rest.split_once("\" location=\"").filter(|(name, _)| !name.is_empty() && !name.contains('"')) else { return request.to_string() };
    let Some(quote) = rest.find('"').filter(|quote| *quote > 0) else { return request.to_string() };
    let Some(body) = rest[quote..].strip_prefix("\">\n") else { return request.to_string() };
    for (close, _) in body.match_indices("\n</skill>") {
        let after = &body[close + "\n</skill>".len()..];
        if after.is_empty() {
            return format!("/skill:{name}");
        }
        if let Some(asked) = after.strip_prefix("\n\n").filter(|asked| !asked.is_empty()) {
            let asked = asked.trim();
            return if asked.is_empty() { format!("/skill:{name}") } else { asked.to_string() };
        }
    }
    request.to_string()
}

/// The title a prompt gives its thread: its first line without what the agent added before it, at most 100
/// UTF-16 units, cut between characters that are drawn together.
pub fn derive_title(source: Source, text: &str) -> Option<String> {
    // Codex records each `!` shell run as a whole prompt in this envelope.
    if source == Source::Codex && text.trim_start().starts_with("<user_shell_command>") {
        return None;
    }
    let request = match source {
        Source::Codex => text[codex_preamble_end(text, true)..].to_string(),
        Source::Claude => text[claude_preamble_end(text)..].to_string(),
        Source::Pi => pi_request_text(text),
    };
    let request = unwrap_wake(&request);
    let line = request.trim().split('\n').next().unwrap_or_default();
    let units: usize = line.chars().map(char::len_utf16).sum();
    if units <= MAX_TITLE_UNITS {
        let line = line.trim();
        return (!line.is_empty()).then(|| line.to_string());
    }
    let (mut title, mut length) = (String::new(), 0);
    for cluster in clusters(line) {
        let size: usize = cluster.chars().map(char::len_utf16).sum();
        if length + size > MAX_TITLE_UNITS {
            break;
        }
        title.push_str(cluster);
        length += size;
    }
    let title = title.trim();
    (!title.is_empty()).then(|| title.to_string())
}

/// `text` in clusters a cut must not split: a character with the marks, joiners and selectors after it, and a flag's
/// two regional indicators. Close to Unicode's grapheme clusters for what titles hold.
fn clusters(text: &str) -> Vec<&str> {
    let extends =
        |char: char| matches!(char as u32, 0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE00..=0xFE0F | 0xFE20..=0xFE2F | 0x1F3FB..=0x1F3FF | 0xE0020..=0xE007F | 0x200D);
    let regional = |char: char| (0x1F1E6..=0x1F1FF).contains(&(char as u32));
    let mut clusters = Vec::new();
    let mut start = 0;
    let mut previous: Option<char> = None;
    let mut regional_run = 0;
    for (at, char) in text.char_indices() {
        let joined = previous == Some('\u{200D}');
        let pair = regional(char) && regional_run % 2 == 1;
        if at > 0 && !extends(char) && !joined && !pair {
            clusters.push(&text[start..at]);
            start = at;
        }
        regional_run = if regional(char) { regional_run + 1 } else { 0 };
        previous = Some(char);
    }
    if start < text.len() {
        clusters.push(&text[start..]);
    }
    clusters
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn snapshot(source: Source, lines: &[Value]) -> Snapshot {
        let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
        read(source, text.as_bytes()).expect("readable")
    }

    fn thread(parsed: Parsed) -> Thread {
        match parsed {
            Parsed::Thread(thread) => thread,
            other => panic!("expected a thread, got {other:?}"),
        }
    }

    fn texts(thread: &Thread) -> Vec<(Role, &str)> {
        thread.messages.iter().map(|message| (message.role, message.text.as_str())).collect()
    }

    fn claude_user(text: &str) -> Value {
        json!({"type": "user", "sessionId": "c1", "cwd": "/w/app", "timestamp": "2026-12-01T10:00:00Z", "message": {"role": "user", "content": text}})
    }

    fn claude_reply(text: &str) -> Value {
        json!({"type": "assistant", "sessionId": "c1", "message": {"role": "assistant", "model": "claude-x", "content": [{"type": "text", "text": text}, {"type": "tool_use", "name": "Bash"}]}})
    }

    #[test]
    fn a_claude_session_keeps_prompts_and_replies_without_tools() {
        let lines = [
            claude_user("<system-reminder>be nice</system-reminder>\nFix the login bug\nplease"),
            claude_reply("Looking"),
            json!({"type": "user", "isMeta": true, "message": {"content": "hidden"}}),
            json!({"type": "user", "isSidechain": true, "message": {"content": "side"}}),
            json!({"type": "assistant", "message": {"model": "claude-x", "content": [{"type": "thinking", "thinking": "hmm"}]}}),
            claude_user("<local-command-stdout>ok</local-command-stdout>"),
            claude_user("<bash-input>ls</bash-input>"),
            claude_reply("Done"),
        ];
        let snapshot = snapshot(Source::Claude, &lines);
        assert_eq!(snapshot.cwd.as_deref(), Some("/w/app"));
        let thread = thread(parse(Source::Claude, &snapshot, "file-id", 5));
        assert_eq!(thread.session_id, "c1");
        assert_eq!(thread.title, "Fix the login bug");
        assert_eq!(thread.model.as_deref(), Some("claude-x"));
        assert_eq!(
            texts(&thread),
            [(Role::User, "<system-reminder>be nice</system-reminder>\nFix the login bug\nplease"), (Role::Assistant, "Looking"), (Role::User, "!ls"), (Role::Assistant, "Done")]
        );
        assert_eq!(thread.messages[0].at, clock::parse_ms("2026-12-01T10:00:00Z").unwrap());
        assert_eq!(thread.messages[1].at, 5, "a record without a time takes the file's");
    }

    #[test]
    fn claude_titles_prefer_a_rename_then_the_ai_title() {
        let mut lines = vec![claude_user("first prompt"), claude_reply("ok"), json!({"type": "summary", "aiTitle": "AI named"})];
        let named = thread(parse(Source::Claude, &snapshot(Source::Claude, &lines), "f", 0));
        assert_eq!(named.title, "AI named");
        lines.push(json!({"type": "custom-title", "customTitle": "Mine"}));
        assert_eq!(thread(parse(Source::Claude, &snapshot(Source::Claude, &lines), "f", 0)).title, "Mine");
        lines.push(json!({"type": "custom-title", "customTitle": ""}));
        assert_eq!(thread(parse(Source::Claude, &snapshot(Source::Claude, &lines), "f", 0)).title, "AI named", "an empty rename clears the custom title");
    }

    #[test]
    fn claude_sessions_that_did_nothing_are_not_imported() {
        let bare = [claude_user("<command-name>/clear</command-name>\n<command-message>clear</command-message>\n<command-args></command-args>")];
        assert_eq!(parse(Source::Claude, &snapshot(Source::Claude, &bare), "f", 0), Parsed::Rejected);
        let errors = [claude_user("hi"), json!({"type": "assistant", "message": {"model": "<synthetic>", "content": "Invalid API key"}})];
        assert_eq!(parse(Source::Claude, &snapshot(Source::Claude, &errors), "f", 0), Parsed::Rejected);
        assert_eq!(parse(Source::Claude, &snapshot(Source::Claude, &[json!({"type": "summary"})]), "f", 0), Parsed::Empty);
        let compaction = [claude_user("x"), claude_reply("y"), json!({"type": "t", "customTitle": "T3 Code (background compaction)"})];
        assert_eq!(parse(Source::Claude, &snapshot(Source::Claude, &compaction), "f", 0), Parsed::Empty);
    }

    #[test]
    fn a_command_with_arguments_is_shown_as_typed_and_names_the_thread() {
        let lines = [claude_user("<command-message>review</command-message>\n<command-name>/review</command-name>\n<command-args>the auth module</command-args>"), claude_reply("ok")];
        let thread = thread(parse(Source::Claude, &snapshot(Source::Claude, &lines), "f", 0));
        assert_eq!(texts(&thread)[0], (Role::User, "/review the auth module"));
        assert_eq!(thread.title, "the auth module");
    }

    #[test]
    fn a_long_claude_session_keeps_the_first_prompt_and_the_newest_messages() {
        let mut lines = vec![claude_user("the very first")];
        for turn in 0..150 {
            lines.push(claude_reply(&format!("reply {turn}")));
            lines.push(claude_user(&format!("prompt {turn}")));
        }
        let snapshot = snapshot(Source::Claude, &lines);
        assert_eq!(snapshot.records.len(), MAX_IMPORTED_MESSAGES + 1);
        let thread = thread(parse(Source::Claude, &snapshot, "f", 0));
        assert_eq!(thread.messages.len(), MAX_IMPORTED_MESSAGES);
        assert_eq!(thread.messages[0].text, "the very first");
        assert_eq!(thread.messages.last().unwrap().text, "prompt 149");
        assert_eq!(thread.omitted, 301 - MAX_IMPORTED_MESSAGES);
        assert_eq!(thread.title, "the very first");
    }

    fn codex(kind: &str, payload: Value) -> Value {
        json!({"type": kind, "timestamp": "2026-12-02T08:00:00.000Z", "payload": payload})
    }

    #[test]
    fn a_codex_rollout_resumes_by_its_meta_id_and_drops_injected_context() {
        let lines = [
            codex("session_meta", json!({"id": "019a-codex", "cwd": "/w/api", "source": "cli"})),
            codex("turn_context", json!({"model": "gpt-5-codex", "cwd": "/w/api"})),
            codex(
                "response_item",
                json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": "# AGENTS.md instructions for /w/api\n\n<INSTRUCTIONS>\nbe terse\n</INSTRUCTIONS>"}]}),
            ),
            codex("response_item", json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": "<environment_context>\n  <cwd>/w/api</cwd>\n</environment_context>"}]})),
            codex(
                "response_item",
                json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": "Add pagination"}], "internal_chat_message_metadata_passthrough": {"turn_id": "t1"}}),
            ),
            codex("event_msg", json!({"type": "user_message", "message": "Add pagination"})),
            codex("response_item", json!({"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "Added."}]})),
            codex("event_msg", json!({"type": "user_message", "message": "Now tests"})),
            codex("response_item", json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": "Now tests"}]})),
            codex("response_item", json!({"type": "function_call", "name": "shell"})),
            codex("response_item", json!({"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "Tested."}]})),
        ];
        let snapshot = snapshot(Source::Codex, &lines);
        assert_eq!(snapshot.cwd.as_deref(), Some("/w/api"));
        let thread = thread(parse(Source::Codex, &snapshot, "rollout-2026-12-02T08-00-00-019a", 0));
        assert_eq!(thread.session_id, "019a-codex");
        assert_eq!(thread.model.as_deref(), Some("gpt-5-codex"));
        assert_eq!(texts(&thread), [(Role::User, "Add pagination"), (Role::Assistant, "Added."), (Role::User, "Now tests"), (Role::Assistant, "Tested.")]);
        assert_eq!(thread.title, "Add pagination");
    }

    #[test]
    fn a_codex_prompt_after_injected_context_keeps_the_request() {
        let text = "<environment_context>\n<cwd>/w</cwd>\n</environment_context>\nreal request";
        assert_eq!(without_codex_context(text).as_deref(), Some("real request"));
        assert_eq!(without_codex_context("<image>pic</image> what is this").as_deref(), Some("<image>pic</image> what is this"));
        assert_eq!(without_codex_context("<user_instructions>x</user_instructions>"), None);
        assert_eq!(derive_title(Source::Codex, "<image name=\"a\">x</image>\n## My request for Codex:\nShip it"), Some("Ship it".into()));
        assert_eq!(derive_title(Source::Codex, "<user_shell_command>ls</user_shell_command>"), None);
    }

    #[test]
    fn a_codex_rollout_without_an_id_is_not_imported() {
        let lines = [codex("event_msg", json!({"type": "user_message", "message": "hi"}))];
        assert_eq!(parse(Source::Codex, &snapshot(Source::Codex, &lines), "rollout-x", 0), Parsed::Rejected);
    }

    #[test]
    fn a_codex_subagent_rollout_is_recognized() {
        assert!(codex_subagent(&codex("session_meta", json!({"id": "x", "source": {"subagent": {"review": true}}}))));
        assert!(!codex_subagent(&codex("session_meta", json!({"id": "x", "source": "cli"}))));
    }

    #[test]
    fn pi_follows_the_active_branch_and_its_session_name() {
        let lines = [
            json!({"type": "session", "id": "pi-1", "cwd": "/w/pi"}),
            json!({"type": "message", "id": "a", "parentId": null, "timestamp": "2026-12-03T00:00:00Z", "message": {"role": "user", "content": "<file name=\"/w/pi/a.txt\">\nbody\n</file>\nexplain a.txt"}}),
            json!({"type": "message", "id": "b", "parentId": "a", "message": {"role": "assistant", "content": [{"type": "text", "text": "abandoned"}]}}),
            json!({"type": "message", "id": "c", "parentId": "a", "message": {"role": "assistant", "content": [{"type": "text", "text": "kept"}]}}),
            json!({"type": "session_info", "id": "d", "parentId": "c", "name": "Pi named"}),
        ];
        let snapshot = snapshot(Source::Pi, &lines);
        assert_eq!(snapshot.cwd.as_deref(), Some("/w/pi"));
        let thread = thread(parse(Source::Pi, &snapshot, "fallback", 0));
        assert_eq!(thread.session_id, "pi-1");
        assert_eq!(thread.title, "Pi named");
        assert_eq!(texts(&thread), [(Role::User, "<file name=\"/w/pi/a.txt\">\nbody\n</file>\nexplain a.txt"), (Role::Assistant, "kept")]);
        assert_eq!(derive_title(Source::Pi, "<file name=\"/w/pi/a.txt\">\nbody\n</file>\nexplain a.txt"), Some("explain a.txt".into()));
        assert_eq!(derive_title(Source::Pi, "<skill name=\"git\" location=\"/s\">\nsteps\n</skill>\n\ncommit this"), Some("commit this".into()));
        assert_eq!(derive_title(Source::Pi, "<skill name=\"git\" location=\"/s\">\nsteps\n</skill>"), Some("/skill:git".into()));
    }

    #[test]
    fn titles_skip_what_the_agent_added_and_stop_at_100_units() {
        assert_eq!(derive_title(Source::Claude, "<ide_opened_file>a.rs</ide_opened_file> <project id=\"chan_1\" type=\"project\">ctx</project>\nAsk"), Some("Ask".into()));
        assert_eq!(derive_title(Source::Claude, "<wake reason=\"timer\">check the build</wake>"), Some("check the build".into()));
        let long = "a".repeat(99) + "👍🏽 tail";
        assert_eq!(derive_title(Source::Claude, &long), Some("a".repeat(99)), "the emoji and its skin tone are not split");
        let flags = "x".repeat(98) + "🇵🇱🇵🇱";
        assert_eq!(derive_title(Source::Claude, &flags), Some("x".repeat(98)));
        assert_eq!(derive_title(Source::Claude, "   \n  "), None);
    }

    #[test]
    fn oversized_and_unreadable_files_are_refused() {
        let many: String = (0..=MAX_IMPORT_RECORDS).map(|_| "{}\n").collect();
        assert!(read(Source::Codex, many.as_bytes()).is_none());
        let broken = "not json\n{\"type\":\"session_meta\",\"payload\":{\"id\":\"x\",\"cwd\":\"/w\"}}\n";
        assert_eq!(read(Source::Codex, broken.as_bytes()).unwrap().records.len(), 1, "a broken line is skipped, not fatal");
    }
}
