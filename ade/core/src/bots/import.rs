//! Reads what came out of Grok Bot: Markdown and text transcripts, JSON exports, a folder of both, and the copy the
//! Grok Bot app keeps on this computer. Everything read is data: nothing in it is run, followed or trusted, and what
//! the source does not say is reported as missing instead of guessed.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::routines::{Routine, configured};
use crate::log::redact;

/// One file of a package. A transcript of a year is a few MB.
const MAX_FILE: u64 = 64 << 20;
const MAX_FILES: usize = 5000;
const MAX_FOLDERS: usize = 6;

/// What the user gives Grok Bot to get every page of a conversation and its setup, in the form `read` checks.
pub const EXPORT_PROMPT: &str = "Export this conversation and your setup so that another app can read it. Write files, do not summarize, and never include passwords, tokens or keys.\n\n1. `transcript.md`: every message from the first to the last, oldest first, over all pages of the history. Start the file with these lines:\n\n# <title of the conversation>\nMessages: <total number of messages>\n\nThen one block for each message:\n\n### [<number>] <author> · <ISO 8601 time with offset>\nReply to: <number, only for a reply>\nAttachment: <file name, one line for each>\nTool: <name, only for a tool call or its result>\n\n<the full text>\n\nEnd the file with the line `<!-- end of transcript: <total> messages -->`. If you cannot reach a page, write `<!-- missing: <which messages and why> -->` in its place.\n2. `config.json`: {\"name\", \"description\", \"instructions\", \"memory\": [\"...\"], \"skills\": [{\"name\", \"text\"}], \"automations\": [{\"id\", \"name\", \"prompt\", \"trigger\": {\"type\", \"schedule\"}, \"timeZone\", \"isEnabled\", \"delivery\": {\"targets\": [\"...\"]}}]}. Leave out what you do not know; do not invent it.\n3. `attachments/`: the files the messages name.\n\nThen give me all of it as one ZIP file.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Role {
    #[default]
    User,
    Bot,
    /// A tool call or its result.
    Tool,
    /// What the app noted, such as a changed automation.
    Event,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default)]
pub struct Attachment {
    pub name: String,
    /// Where the package has it; empty when only its name came along.
    pub path: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
// Named apart from `bots::Message` for the web; the files hold no type names.
#[serde(default, rename = "ImportedMessage")]
pub struct Message {
    /// The source's id, or one made from the message itself, so the same message read again is the same one.
    pub id: String,
    /// The place the source gives it, counted from 1.
    pub seq: Option<u64>,
    pub author: String,
    pub role: Role,
    pub text: String,
    /// Milliseconds since the epoch.
    pub at: Option<u64>,
    pub reply_to: String,
    pub attachments: Vec<Attachment>,
    pub tool: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Completeness {
    /// The source says how many messages there are, and they are all here.
    Complete,
    /// Nothing says whether this is all.
    #[default]
    Unverified,
    Incomplete,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default)]
pub struct Conversation {
    pub id: String,
    pub title: String,
    pub messages: Vec<Message>,
    pub completeness: Completeness,
    /// What is missing or could not be checked, one sentence each.
    pub gaps: Vec<String>,
    /// The file it was read from.
    pub source: String,
    /// How many messages the source says it has.
    pub total: Option<u64>,
    /// Gaps the source itself named; they stay until an export without them.
    pub named_gaps: Vec<String>,
    /// The export has an end, and it was read.
    pub closed: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default)]
pub struct Text {
    pub name: String,
    pub text: String,
}

/// Everything found for one bot of the source.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default)]
pub struct Package {
    /// The bot's id in the source; empty for files that name none.
    pub id: String,
    pub name: String,
    pub role: String,
    pub instructions: String,
    pub memories: Vec<String>,
    pub skills: Vec<Text>,
    pub routines: Vec<Routine>,
    pub conversations: Vec<Conversation>,
    /// Files that were not read, with the reason.
    pub skipped: Vec<String>,
    /// The kinds of source, such as "Markdown transcript".
    pub formats: Vec<String>,
}

/// An id that stays the same between runs and versions of this app: FNV-1a.
pub fn fingerprint(text: &str) -> String {
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
    format!("m{hash:016x}")
}

/// Milliseconds since the epoch of an ISO 8601 time; a number is seconds or milliseconds. A time without an offset
/// names no moment, so it is read as UTC only to keep the order.
fn time(value: &Value) -> Option<u64> {
    if let Some(number) = value.as_f64() {
        return (number > 0.0).then_some(if number < 1e11 { (number * 1000.0) as u64 } else { number as u64 });
    }
    let text = value.as_str()?.trim();
    let text = text.split_once('[').map_or(text, |(before, _)| before);
    if let Ok(at) = text.parse::<jiff::Timestamp>() {
        return u64::try_from(at.as_millisecond()).ok();
    }
    let at = text.parse::<jiff::civil::DateTime>().ok().or_else(|| text.parse::<jiff::civil::Date>().ok().map(|date| date.at(0, 0, 0, 0)))?;
    u64::try_from(at.to_zoned_datetime(jiff::tz::TimeZone::UTC).ok()?.timestamp().as_millisecond()).ok()
}

fn string(value: &Value, keys: &[&str]) -> String {
    keys.iter()
        .find_map(|key| match &value[key] {
            Value::String(text) if !text.trim().is_empty() => Some(text.clone()),
            Value::Number(number) => Some(number.to_string()),
            _ => None,
        })
        .unwrap_or_default()
}

/// A message's text: a string, or a list of parts as chat exports have it.
fn body(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts.iter().map(body).filter(|text| !text.is_empty()).collect::<Vec<_>>().join("\n"),
        Value::Object(_) => body(if value["text"].is_null() { &value["content"] } else { &value["text"] }),
        _ => String::new(),
    }
}

fn role_of(name: &str) -> Option<Role> {
    Some(match name.trim().to_lowercase().as_str() {
        "user" | "human" | "you" | "me" => Role::User,
        "assistant" | "bot" | "agent" | "model" | "ai" | "grok" | "grok bot" => Role::Bot,
        "tool" | "function" | "tool_result" | "tool_call" => Role::Tool,
        "system" | "event" => Role::Event,
        _ => return None,
    })
}

/// A row of Grok Bot's own transcript: `message`, `send-message`, `event`, `user-attachment` or `voice-call`.
fn grok_entry(entry: &Value) -> Option<Message> {
    let mut message = Message { id: string(entry, &["id"]), seq: entry["seq"].as_u64(), at: time(&entry["timestampMs"]), reply_to: string(entry, &["replyToId", "threadId"]), ..Message::default() };
    let attach = |message: &mut Message, value: &Value| {
        let name = string(value, &["file_name", "fileName", "name", "alt", "url"]);
        if !name.is_empty() {
            message.attachments.push(Attachment { name, path: String::new() });
        }
    };
    match entry["kind"].as_str()? {
        "message" => {
            message.role = role_of(&string(entry, &["role"])).unwrap_or(Role::User);
            message.text = body(&entry["content"]);
            // A message from or to another bot is that bot's word, not the user's.
            let (from, to) = (string(&entry["fromAgent"], &["name", "id"]), string(&entry["toAgent"], &["name", "id"]));
            message.author = if from.is_empty() { string(&entry["author"], &["name"]) } else { from.clone() };
            if !from.is_empty() {
                message.role = Role::Bot;
            }
            if !to.is_empty() {
                message.tool = format!("message to {to}");
            }
            for file in entry["attachments"].as_array().into_iter().flatten() {
                attach(&mut message, file);
            }
        }
        "send-message" => {
            let sent = &entry["message"];
            message.role = Role::Bot;
            message.text = match sent["type"].as_str().unwrap_or_default() {
                "text" => body(&sent["content"]),
                "widget" => {
                    let mut text = string(&sent["widget"], &["prompt"]);
                    for option in sent["widget"]["options"].as_array().into_iter().flatten() {
                        let label = if option.is_string() { body(option) } else { string(option, &["label", "title", "value"]) };
                        text.push_str(&format!("\n- {label}"));
                    }
                    let answer = string(entry, &["respondedValue"]);
                    if !answer.is_empty() {
                        text.push_str(&format!("\nThe user answered: {answer}"));
                    }
                    text
                }
                "attachment" => String::new(),
                other => {
                    message.role = Role::Event;
                    format!("Grok Bot showed a {other} card.")
                }
            };
            if sent["type"] == "attachment" {
                attach(&mut message, sent);
            }
            for image in sent["images"].as_array().into_iter().flatten() {
                attach(&mut message, image);
            }
        }
        "user-attachment" => {
            attach(&mut message, if entry["attachment"].is_object() { &entry["attachment"] } else { entry });
        }
        "event" => {
            message.role = Role::Event;
            let event = &entry["event"];
            message.text = [string(event, &["type"]), string(event, &["action"]), string(event, &["automationName"])].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(": ");
        }
        other => {
            message.role = Role::Event;
            message.text = format!("{other} (Grok Bot's copy holds no text of it)");
        }
    }
    Some(message)
}

/// A row of a chat export: a role or an author, and a text.
fn chat_entry(entry: &Value) -> Option<Message> {
    let named = string(entry, &["role", "type"]);
    let author = if entry["author"].is_object() { string(&entry["author"], &["name", "role"]) } else { string(entry, &["author", "sender", "name", "from"]) };
    let role = role_of(&named).or_else(|| role_of(&author))?;
    let text = body(["content", "text", "message", "body"].iter().map(|key| &entry[*key]).find(|value| !value.is_null())?);
    let mut message = Message {
        id: string(entry, &["id", "uuid", "message_id"]),
        seq: ["seq", "index", "number"].iter().find_map(|key| entry[*key].as_u64()),
        author,
        role,
        text,
        at: ["timestampMs", "timestamp", "created_at", "createdAt", "create_time", "time", "date"].iter().find_map(|key| time(&entry[*key])),
        reply_to: string(entry, &["reply_to", "replyTo", "parent_id", "parentId"]),
        attachments: Vec::new(),
        tool: string(entry, &["tool", "tool_name", "toolName"]),
    };
    for file in entry["attachments"].as_array().into_iter().chain(entry["files"].as_array()).flatten() {
        let name = if file.is_string() { body(file) } else { string(file, &["name", "file_name", "fileName", "filename", "url"]) };
        message.attachments.push(Attachment { name, path: string(file, &["path"]) });
    }
    // A call the message carries, kept beside its text.
    for call in entry["tool_calls"].as_array().into_iter().flatten() {
        let name = string(if call["function"].is_object() { &call["function"] } else { call }, &["name"]);
        message.text.push_str(&format!("\n[tool call: {name}]"));
    }
    Some(message)
}

/// A conversation out of JSON: `{entries}`, `{messages}` or a plain list. None when it is not a transcript.
fn conversation(value: &Value, source: &str) -> Option<Conversation> {
    let rows = value.as_array().or_else(|| value["entries"].as_array()).or_else(|| value["messages"].as_array())?;
    if rows.is_empty() {
        return None;
    }
    let grok = rows.iter().all(|row| row["kind"].is_string());
    let messages: Vec<Message> = rows.iter().filter_map(|row| if grok { grok_entry(row) } else { chat_entry(row) }).collect();
    if messages.is_empty() {
        return None;
    }
    let total = ["total", "message_count", "messageCount", "count"].iter().find_map(|key| value[*key].as_u64());
    let mut made =
        Conversation { id: string(value, &["id", "conversation_id", "agentId", "uuid"]), title: string(value, &["title", "name"]), source: source.into(), total, messages, ..Conversation::default() };
    made.closed = value["complete"].as_bool().unwrap_or(total.is_some());
    if rows.len() > made.messages.len() {
        made.named_gaps.push(format!("{} rows have no author or text this app knows.", rows.len() - made.messages.len()));
    }
    if value["hasMore"] == true || value["has_more"] == true || value["nextCursor"].is_string() || value["next_cursor"].is_string() {
        made.closed = false;
        made.named_gaps.push("The export says more pages follow.".into());
    }
    Some(made)
}

/// `### [12] Ana · 2026-05-01T10:00:00Z`, `## User (2026-05-01 10:00)`, `**Assistant:**` or `User: text`.
fn heading(line: &str) -> Option<(Message, String)> {
    let trimmed = line.trim();
    let bare = trimmed.trim_start_matches('#').trim();
    let marked = trimmed.starts_with('#') || trimmed.starts_with("**");
    let bare = bare.replace("**", "");
    let mut rest = bare.trim();
    let mut message = Message::default();
    if let Some((number, after)) = rest.strip_prefix('[').and_then(|rest| rest.split_once(']'))
        && let Ok(seq) = number.trim().trim_start_matches('#').parse::<u64>()
    {
        (message.seq, message.id) = (Some(seq), seq.to_string());
        rest = after.trim();
    }
    // The time stands behind a dot, a dash or in brackets.
    let mut author = rest.to_string();
    let mut inline = String::new();
    for split in [" · ", " — ", " – ", " - ", " (", " @ ", " | "] {
        if let Some((before, after)) = rest.split_once(split) {
            let (stamp, tail) = match after.split_once(if split == " (" { "):" } else { ": " }) {
                Some((stamp, tail)) => (stamp, tail),
                None => (after, ""),
            };
            if let Some(at) = time(&Value::String(stamp.trim_end_matches([')', ':']).trim().replace(" UTC", "Z"))) {
                (author, message.at, inline) = (before.to_string(), Some(at), tail.trim().to_string());
                break;
            }
        }
    }
    if message.at.is_none()
        && let Some((before, after)) = rest.split_once(':')
    {
        (author, inline) = (before.to_string(), after.trim().to_string());
    }
    let author = author.trim().trim_end_matches(':').to_string();
    let role = role_of(&author);
    // A heading or a "Note: text" line inside a message is not a new one: it must name a role, or carry a number or a time.
    if author.is_empty() || author.chars().count() > 60 || (role.is_none() && !(marked && (message.seq.is_some() || message.at.is_some()))) {
        return None;
    }
    if role.is_some() && !marked && message.at.is_none() && !rest.contains(':') {
        return None;
    }
    message.role = role.unwrap_or_default();
    message.author = author;
    Some((message, inline))
}

fn comment(line: &str) -> Option<&str> {
    Some(line.trim().strip_prefix("<!--")?.strip_suffix("-->")?.trim())
}

/// A Markdown or text transcript. `bot` is the bot's name, so its messages are known without the word "assistant".
pub fn transcript(text: &str, source: &str, bot: &str) -> Option<Conversation> {
    let mut made = Conversation { source: source.into(), ..Conversation::default() };
    let mut pages: Option<(u64, u64)> = None;
    let mut fenced = false;
    let mut head = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        }
        if !fenced {
            if let Some(note) = comment(line) {
                if let Some(rest) = note.strip_prefix("end of transcript") {
                    made.closed = true;
                    made.total = made.total.or_else(|| rest.split_whitespace().find_map(|word| word.trim_matches(':').parse().ok()));
                    continue;
                }
                if let Some(why) = note.strip_prefix("missing:") {
                    made.named_gaps.push(format!("The export says a part is missing: {}", why.trim()));
                    continue;
                }
                if let Some((page, of)) = note.strip_prefix("page ").and_then(|rest| rest.split_once(['/', ' '])) {
                    let of = of.trim_start_matches("of ").trim();
                    if let (Ok(page), Ok(of)) = (page.trim().parse(), of.parse()) {
                        pages = Some((page, of));
                        continue;
                    }
                }
            }
            if made.messages.is_empty() {
                if let Some(title) = line.strip_prefix("# ")
                    && made.title.is_empty()
                {
                    made.title = title.trim().into();
                    continue;
                }
                if let Some(count) = line.trim().strip_prefix("Messages:") {
                    made.total = count.trim().parse().ok();
                    continue;
                }
            }
            // Under a numbered heading `Tool:` is a field; elsewhere it is the tool speaking.
            let field = head && line.trim().starts_with("Tool:") && made.messages.last().is_some_and(|message| message.seq.is_some());
            if let Some((mut message, inline)) = heading(line).filter(|_| !field) {
                if !bot.is_empty() && message.author.eq_ignore_ascii_case(bot) {
                    message.role = Role::Bot;
                }
                head = inline.is_empty();
                message.text = inline;
                made.messages.push(message);
                continue;
            }
        }
        let Some(message) = made.messages.last_mut() else { continue };
        // The lines right under a heading say what belongs to it.
        if head && !fenced {
            let field = |name: &str| line.trim().strip_prefix(name).map(|value| value.trim().to_string());
            if let Some(to) = field("Reply to:") {
                message.reply_to = to;
                continue;
            }
            if let Some(name) = field("Attachment:") {
                message.attachments.push(Attachment { name, path: String::new() });
                continue;
            }
            if let Some(tool) = field("Tool:") {
                (message.tool, message.role) = (tool, Role::Tool);
                continue;
            }
            head = line.trim().is_empty() && message.text.is_empty();
        }
        message.text.push('\n');
        message.text.push_str(line);
    }
    if made.messages.is_empty() {
        return None;
    }
    if fenced {
        made.named_gaps.push("The last message ends inside a code block, so the file was cut.".into());
        made.closed = false;
    }
    if let Some((page, of)) = pages.filter(|(page, of)| page < of) {
        made.named_gaps.push(format!("The export ends at page {page} of {of}."));
        made.closed = false;
    }
    Some(made)
}

/// Gives each message an id, hides credentials, and says what the source leaves open.
fn settle(conversation: &mut Conversation) {
    let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    conversation.title = redact(conversation.title.trim());
    for message in &mut conversation.messages {
        message.text = redact(message.text.trim());
        message.author = redact(&message.author);
        message.tool = redact(&message.tool);
        for file in &mut message.attachments {
            file.name = redact(&file.name);
        }
        if message.id.is_empty() {
            // Not by its role, which a fuller export may know better.
            let key = format!("{}|{}|{}", message.author, message.at.unwrap_or(0), message.text);
            let count = seen.entry(key.clone()).or_default();
            *count += 1;
            message.id = fingerprint(&format!("{key}|{count}"));
        }
    }
    if conversation.id.is_empty() {
        // The first message does not change when an export is taken again; the title and the file's name may.
        let first = conversation.messages.first().map(|message| format!("{}|{}", message.id, message.text)).unwrap_or_default();
        conversation.id = fingerprint(&first);
    }
    if conversation.title.is_empty() {
        let first = conversation.messages.iter().find(|message| message.role == Role::User && !message.text.is_empty());
        conversation.title = first.map_or("Conversation", |message| message.text.lines().next().unwrap_or("Conversation")).chars().take(80).collect();
    }
    check(conversation);
}

/// Whether `settle` made this id, because the source gave the conversation none.
fn guessed(id: &str) -> bool {
    let hash = id.split('-').next().unwrap_or_default();
    hash.len() == 17 && hash.starts_with('m') && hash[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Whether two conversations that begin alike are one: the messages they share say the same, but for a few that were
/// edited or cut.
fn agrees(old: &Conversation, new: &Conversation) -> bool {
    let known: std::collections::HashMap<&str, &str> = old.messages.iter().map(|message| (message.id.as_str(), message.text.as_str())).collect();
    let shared: Vec<bool> = new.messages.iter().filter_map(|message| known.get(message.id.as_str()).map(|text| text.starts_with(message.text.as_str()) || message.text.starts_with(text))).collect();
    let apart = shared.iter().filter(|same| !**same).count();
    apart == 0 || 2 * apart < shared.len() - 1
}

/// Puts `new` into `all`: into the conversation it is a part or a newer copy of, or as one of its own. Returns how many
/// messages were added.
pub fn join(all: &mut Vec<Conversation>, mut new: Conversation) -> usize {
    let made = guessed(&new.id);
    let base = if made { new.id.split('-').next().unwrap_or_default().to_string() } else { new.id.clone() };
    let same = |known: &&mut Conversation| if made { known.id.split('-').next() == Some(&base) && agrees(known, &new) } else { known.id == new.id };
    if let Some(known) = all.iter_mut().find(same) {
        return merge(known, &new);
    }
    // Two histories that only start with the same message keep apart.
    let mut n = 1;
    while all.iter().any(|known| known.id == new.id) {
        n += 1;
        new.id = format!("{base}-{n}");
    }
    let added = new.messages.len();
    all.push(new);
    added
}

/// Works out the gaps from the messages that are here now, so a second export that fills one closes it.
fn check(conversation: &mut Conversation) {
    let mut gaps = conversation.named_gaps.clone();
    let messages = &conversation.messages;
    let mut missing = 0;
    let seqs: Vec<u64> = messages.iter().filter_map(|message| message.seq).collect();
    if seqs.len() == messages.len() && !seqs.is_empty() {
        let mut before = 0;
        for seq in &seqs {
            if *seq > before + 1 {
                let (from, to) = (before + 1, seq - 1);
                missing += to - from + 1;
                gaps.push(if from == to { format!("Message {from} is missing.") } else { format!("Messages {from} to {to} are missing.") });
            }
            before = before.max(*seq);
        }
    }
    if let Some(total) = conversation.total {
        let count = messages.len() as u64;
        if count < total && missing < total - count {
            gaps.push(format!("The export says it has {total} messages; {count} are here."));
            missing = total - count;
        }
    }
    let absent: Vec<&str> = messages.iter().flat_map(|message| &message.attachments).filter(|file| file.path.is_empty()).map(|file| file.name.as_str()).collect();
    let untimed = messages.iter().filter(|message| message.at.is_none()).count();
    conversation.completeness = if missing > 0 || !conversation.named_gaps.is_empty() {
        Completeness::Incomplete
    } else if conversation.closed && conversation.total.is_some() {
        Completeness::Complete
    } else if conversation.total.is_some() {
        gaps.push("The export has no end mark, so its last message may be cut.".into());
        Completeness::Incomplete
    } else {
        gaps.push("The source does not say how many messages there are, so nobody can tell whether this is all.".into());
        Completeness::Unverified
    };
    if !absent.is_empty() {
        let shown = absent.iter().take(5).copied().collect::<Vec<_>>().join(", ");
        gaps.push(format!("{} attachments came without their file: {shown}{}", absent.len(), if absent.len() > 5 { ", …" } else { "" }));
    }
    if untimed > 0 {
        gaps.push(format!("{untimed} messages have no time."));
    }
    // A long cache has a gap every few messages; the count says more than the list.
    let extra = gaps.len().saturating_sub(12);
    if extra > 0 {
        gaps.truncate(12);
        gaps.push(format!("{extra} more gaps, {missing} messages missing in all."));
    }
    conversation.gaps = gaps;
}

/// Adds what `new` has and `old` lacks, in the order of the conversation. Returns how many messages were added. Read
/// twice, or again after an interruption, it adds nothing.
pub fn merge(old: &mut Conversation, new: &Conversation) -> usize {
    let mut added = 0;
    let known: std::collections::HashMap<String, usize> = old.messages.iter().enumerate().map(|(index, message)| (message.id.clone(), index)).collect();
    // A message without a time or a number goes right behind the one it followed in the new export.
    let mut behind: Option<usize> = None;
    let mut inserted: Vec<(Option<usize>, Message)> = Vec::new();
    for message in &new.messages {
        match known.get(&message.id) {
            Some(index) => {
                behind = Some(*index);
                let kept = &mut old.messages[*index];
                // A longer text of the same message is the finished one; its files may have come this time.
                if message.text.len() > kept.text.len() {
                    kept.text.clone_from(&message.text);
                }
                // `User` is also what a message has whose author the source did not explain.
                if kept.role == Role::User {
                    kept.role = message.role;
                }
                kept.at = kept.at.or(message.at);
                kept.seq = kept.seq.or(message.seq);
                for (slot, new) in [(&mut kept.author, &message.author), (&mut kept.reply_to, &message.reply_to), (&mut kept.tool, &message.tool)] {
                    if slot.is_empty() {
                        slot.clone_from(new);
                    }
                }
                for file in &message.attachments {
                    match kept.attachments.iter_mut().find(|known| known.name == file.name) {
                        Some(known) if known.path.is_empty() => known.path.clone_from(&file.path),
                        Some(_) => {}
                        None => kept.attachments.push(file.clone()),
                    }
                }
            }
            None => {
                added += 1;
                inserted.push((behind, message.clone()));
            }
        }
    }
    let mut merged: Vec<Message> = inserted.iter().filter(|(after, _)| after.is_none()).map(|(_, message)| message.clone()).collect();
    if old.messages.is_empty() || added == new.messages.len() {
        // Nothing in common to stand on: the older conversation keeps its place.
        merged = std::mem::take(&mut old.messages).into_iter().chain(merged).collect();
    } else {
        for (index, message) in std::mem::take(&mut old.messages).into_iter().enumerate() {
            merged.push(message);
            merged.extend(inserted.iter().filter(|(after, _)| *after == Some(index)).map(|(_, message)| message.clone()));
        }
    }
    if merged.iter().all(|message| message.seq.is_some()) {
        merged.sort_by_key(|message| message.seq);
    } else if merged.iter().all(|message| message.at.is_some()) {
        merged.sort_by_key(|message| message.at);
    }
    old.messages = merged;
    old.total = new.total.max(old.total);
    old.closed = new.closed;
    old.named_gaps.clone_from(&new.named_gaps);
    if !new.title.is_empty() {
        old.title.clone_from(&new.title);
    }
    check(old);
    added
}

/// The key a `.blob` file of Grok Bot's local copy is for: its name is the key in base32.
fn blob_key(name: &str) -> Option<String> {
    let mut bits = 0u32;
    let mut have = 0;
    let mut out = Vec::new();
    for byte in name.bytes() {
        let value = match byte.to_ascii_lowercase() {
            letter @ b'a'..=b'z' => letter - b'a',
            digit @ b'2'..=b'7' => digit - b'2' + 26,
            _ => return None,
        };
        bits = (bits << 5) | u32::from(value);
        have += 5;
        if have >= 8 {
            have -= 8;
            out.push((bits >> have) as u8);
            bits &= (1 << have) - 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Where the Grok Bot app keeps its copy on this computer, when it is installed.
pub fn local_copy(home: &Path) -> Option<PathBuf> {
    let folder = if cfg!(target_os = "macos") {
        home.join("Library/Application Support/Grok Bot")
    } else if cfg!(windows) {
        home.join("AppData/Roaming/Grok Bot")
    } else {
        home.join(".config/Grok Bot")
    };
    Some(folder.join("sand-client-persistence")).filter(|folder| folder.is_dir())
}

#[derive(Default)]
struct Files {
    list: Vec<PathBuf>,
    skipped: Vec<String>,
}

fn walk(folder: &Path, depth: usize, files: &mut Files) -> Result<(), String> {
    let mut entries: Vec<_> = std::fs::read_dir(folder).map_err(|error| format!("Cannot read {}: {error}", folder.display()))?.flatten().collect();
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        let (path, Ok(kind)) = (entry.path(), entry.file_type()) else { continue };
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name == "__MACOSX" {
            continue;
        }
        if kind.is_symlink() {
            // A link in a package could point at any file of this computer.
            files.skipped.push(format!("{name}: a link, which is not followed."));
        } else if kind.is_dir() && depth < MAX_FOLDERS {
            walk(&path, depth + 1, files)?;
        } else if kind.is_file() {
            if files.list.len() >= MAX_FILES {
                return Err(format!("There are more than {MAX_FILES} files here. Choose the export's own folder."));
            }
            files.list.push(path);
        }
    }
    Ok(())
}

fn text_of(path: &Path) -> Result<String, String> {
    let size = path.metadata().map_err(|error| error.to_string())?.len();
    if size > MAX_FILE {
        return Err(format!("larger than {} MB", MAX_FILE >> 20));
    }
    String::from_utf8(std::fs::read(path).map_err(|error| error.to_string())?).map_err(|_| "not UTF-8 text".into())
}

/// Takes a setup file: `config.json`, `automations.json`, or the whole export in one JSON.
fn configure(package: &mut Package, value: &Value) -> bool {
    let fields = [("name", &mut package.name), ("description", &mut package.role), ("instructions", &mut package.instructions)];
    let mut found = false;
    let setup = value["automations"].is_array() || value["instructions"].is_string() || value["memory"].is_array() || value["skills"].is_array() || value["memories"].is_array();
    if !setup {
        return false;
    }
    for (key, slot) in fields {
        let text = string(value, &[key]);
        if !text.is_empty() && slot.is_empty() {
            *slot = redact(text.trim());
            found = true;
        }
    }
    for memory in value["memory"].as_array().into_iter().chain(value["memories"].as_array()).flatten() {
        let text = redact(body(memory).trim());
        if !text.is_empty() {
            package.memories.push(text);
            found = true;
        }
    }
    for skill in value["skills"].as_array().into_iter().flatten() {
        let name = if skill.is_string() { body(skill) } else { string(skill, &["name", "id"]) };
        package.skills.push(Text { name: redact(&name), text: redact(&string(skill, &["text", "content", "body"])) });
        found = true;
    }
    for automation in value["automations"].as_array().into_iter().flatten() {
        package.routines.push(configured(automation));
        found = true;
    }
    found
}

/// Reads the app's local copy: the bots, their routines and as much of each conversation as the app keeps.
fn read_copy(files: &Files) -> Result<Vec<Package>, String> {
    let mut packages: Vec<Package> = Vec::new();
    let mut transcripts = Vec::new();
    let mut routines = Vec::new();
    for path in files.list.iter().filter(|path| path.extension().is_some_and(|kind| kind == "blob")) {
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let Some(key) = blob_key(&name) else { continue };
        let wanted = key.ends_with(".roster.last-roster") || key.ends_with(".automations.last-listed") || key.contains(".transcript.replicas.");
        if !wanted {
            continue;
        }
        let Ok(value) = text_of(path).and_then(|text| serde_json::from_str::<Value>(&text).map_err(|error| error.to_string())) else { continue };
        let value = &value["value"];
        if key.ends_with(".last-roster") {
            for row in value["rows"].as_array().into_iter().flatten().filter(|row| row["isGroup"] != true) {
                let role = string(row, &["title", "description"]);
                packages.push(Package { id: string(row, &["id"]), name: string(row, &["name"]), role: role.lines().next().unwrap_or_default().chars().take(200).collect(), ..Package::default() });
            }
        } else if key.ends_with(".last-listed") {
            for agent in value["agents"].as_array().into_iter().flatten() {
                routines.extend(agent["automations"].as_array().into_iter().flatten().map(|automation| (string(agent, &["agentId"]), configured(automation))));
            }
        } else if let Some((_, id)) = key.split_once(".transcript.replicas.")
            && let Some(mut read) = conversation(value, "Grok Bot's copy on this computer")
        {
            read.id = id.to_lowercase();
            read.closed = false;
            transcripts.push(read);
        }
    }
    let mut at = |id: &str| -> usize {
        packages.iter().position(|package| package.id.eq_ignore_ascii_case(id)).unwrap_or_else(|| {
            packages.push(Package { id: id.into(), name: "Unknown bot".into(), ..Package::default() });
            packages.len() - 1
        })
    };
    let owners: Vec<usize> = transcripts.iter().map(|read| at(&read.id)).collect();
    let runs: Vec<usize> = routines.iter().map(|(id, _)| at(id)).collect();
    for (mut read, owner) in transcripts.into_iter().zip(owners) {
        read.title.clone_from(&packages[owner].name);
        settle(&mut read);
        packages[owner].conversations.push(read);
    }
    for ((_, routine), owner) in routines.into_iter().zip(runs) {
        packages[owner].routines.push(routine);
    }
    packages.retain(|package| !package.conversations.is_empty() || !package.routines.is_empty());
    for package in &mut packages {
        package.formats.push("Grok Bot's copy on this computer".into());
        package.skipped.push("Instructions, memory and skills are not in this copy. Export them from Grok Bot to add them.".into());
    }
    if packages.is_empty() { Err("Grok Bot's copy on this computer holds no conversation. Open the bot in Grok Bot first, or import an export.".into()) } else { Ok(packages) }
}

/// Reads a file or a folder. Each package is one bot; a single file or a folder of transcripts is one.
pub fn read(path: &Path) -> Result<Vec<Package>, String> {
    let mut files = Files::default();
    if path.is_dir() {
        walk(path, 0, &mut files)?
    } else {
        files.list.push(path.to_path_buf())
    }
    if files.list.iter().any(|path| path.extension().is_some_and(|kind| kind == "blob")) {
        return read_copy(&files);
    }
    let mut package = Package::default();
    let mut texts: Vec<(PathBuf, String)> = Vec::new();
    let mut others: Vec<PathBuf> = Vec::new();
    for file in &files.list {
        let kind = file.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        let name = file.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        let shown = file.strip_prefix(path).unwrap_or(file).to_string_lossy().replace('\\', "/");
        let shown = if shown.is_empty() { name.clone() } else { shown };
        let attached = shown.split('/').any(|part| part == "attachments" || part == "files");
        if attached || !matches!(kind.as_str(), "md" | "markdown" | "txt" | "json" | "jsonl") {
            others.push(file.clone());
            continue;
        }
        let text = match text_of(file) {
            Ok(text) => text,
            Err(why) => {
                files.skipped.push(format!("{shown}: {why}."));
                continue;
            }
        };
        if kind == "json" || kind == "jsonl" {
            let parsed = if kind == "jsonl" {
                text.lines().filter(|line| !line.trim().is_empty()).map(serde_json::from_str).collect::<Result<Vec<Value>, _>>().map(Value::Array)
            } else {
                serde_json::from_str::<Value>(&text)
            };
            let value = match parsed {
                Ok(value) => value,
                Err(error) => {
                    files.skipped.push(format!("{shown}: not whole JSON ({error}). The file may be cut."));
                    continue;
                }
            };
            let value = if value["value"].is_object() { &value["value"] } else { &value };
            let list: Vec<&Value> = match value["conversations"].as_array() {
                Some(list) => list.iter().collect(),
                None => vec![value],
            };
            let before = package.conversations.len();
            package.conversations.extend(list.into_iter().filter_map(|value| conversation(value, &shown)));
            let set = configure(&mut package, value);
            if package.conversations.len() == before && !set {
                files.skipped.push(format!("{shown}: not an export this app knows."));
            } else {
                note(&mut package.formats, "JSON export");
            }
        } else if name.starts_with("instructions") || name == "agents.md" {
            package.instructions = redact(text.trim());
        } else if name.starts_with("memory") || name.starts_with("memories") {
            package.memories.extend(text.lines().filter_map(|line| line.trim().strip_prefix(['-', '*'])).map(|line| redact(line.trim())).filter(|line| !line.is_empty()));
        } else if name == "skill.md" || shown.split('/').any(|part| part == "skills") {
            let folder = file.parent().and_then(Path::file_name).unwrap_or_default().to_string_lossy().into_owned();
            let stem = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            package.skills.push(Text { name: if name == "skill.md" { folder } else { stem }, text: redact(&text) });
        } else {
            texts.push((file.clone(), text));
        }
    }
    // After the setup, which may come later in the folder: a transcript names the bot by its name.
    for (file, text) in texts {
        let shown = file.strip_prefix(path).ok().filter(|rest| !rest.as_os_str().is_empty()).unwrap_or(&file).to_string_lossy().into_owned();
        match transcript(&text, &shown, &package.name) {
            Some(read) => {
                package.conversations.push(read);
                note(&mut package.formats, "Markdown or text transcript");
            }
            None => files.skipped.push(format!("{shown}: no message found. A transcript names the author of each message, such as \"User:\".")),
        }
    }
    for conversation in &mut package.conversations {
        for attachment in conversation.messages.iter_mut().flat_map(|message| &mut message.attachments) {
            let wanted = Path::new(&attachment.name).file_name().unwrap_or_default().to_os_string();
            // Only a file of the package itself; a path the export names is never opened.
            attachment.path = others.iter().find(|file| file.file_name() == Some(&wanted)).map(|file| file.to_string_lossy().into_owned()).unwrap_or_default();
        }
        settle(conversation);
    }
    // Two files of one conversation, such as its pages, are one conversation.
    let mut whole: Vec<Conversation> = Vec::new();
    for conversation in std::mem::take(&mut package.conversations) {
        join(&mut whole, conversation);
    }
    package.conversations = whole;
    package.skipped = files.skipped;
    if package.conversations.is_empty() && package.routines.is_empty() && package.instructions.is_empty() && package.memories.is_empty() && package.skills.is_empty() {
        let why = package.skipped.first().map(|why| format!(" {why}")).unwrap_or_default();
        return Err(format!("There is no conversation or setup of a bot here.{why}"));
    }
    Ok(vec![package])
}

fn note(formats: &mut Vec<String>, format: &str) {
    if !formats.iter().any(|known| known == format) {
        formats.push(format.into());
    }
}

/// Copies the files the messages name into `folder`, so the history does not depend on the export staying where it is.
pub fn keep_attachments(conversation: &mut Conversation, folder: &Path) -> Result<(), String> {
    for (index, attachment) in conversation.messages.iter_mut().flat_map(|message| &mut message.attachments).enumerate() {
        if attachment.path.is_empty() || Path::new(&attachment.path).starts_with(folder) {
            continue;
        }
        // Both names come from the source: neither may lead out of the folder.
        let name: String = attachment.name.rsplit(['/', '\\']).next().unwrap_or_default().chars().map(|c| if c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ') { c } else { '_' }).collect();
        let to = folder.join(format!("{}-{index}-{name}", fingerprint(&conversation.id)));
        std::fs::create_dir_all(folder).map_err(|error| format!("Cannot create {}: {error}", folder.display()))?;
        std::fs::copy(&attachment.path, &to).map_err(|error| format!("Cannot copy {name}: {error}"))?;
        attachment.path = to.to_string_lossy().into_owned();
    }
    Ok(())
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use serde_json::json;

    pub fn scratch(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("ade-bots-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn sample(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/grok-bot").join(name)
    }

    fn one(path: &Path) -> Package {
        read(path).unwrap().remove(0)
    }

    #[test]
    fn a_whole_export_keeps_order_authors_files_replies_and_setup() {
        let package = one(&sample("export"));
        let conversation = &package.conversations[0];
        assert_eq!((conversation.title.as_str(), conversation.messages.len(), conversation.completeness), ("Lighthouse release notes", 160, Completeness::Complete), "{:?}", conversation.gaps);
        assert!(conversation.messages.iter().enumerate().all(|(index, message)| message.seq == Some(index as u64 + 1) && message.at.is_some()));
        let roles: Vec<Role> = [5, 6, 14].map(|n: usize| conversation.messages[n - 1].role).into();
        assert_eq!(roles, [Role::User, Role::Bot, Role::Tool], "the bot is known by its name");
        assert_eq!(conversation.messages[9].reply_to, "9");
        assert!(Path::new(&conversation.messages[8].attachments[0].path).ends_with("attachments/outline.txt"));
        assert_eq!((package.name.as_str(), package.memories.len(), package.skills.len(), package.routines.len()), ("Scribe", 1, 1, 3));
    }

    #[test]
    fn a_cut_export_is_never_complete_and_the_whole_one_fills_it_without_a_repeat() {
        let cut = one(&sample("cut")).conversations.remove(0);
        assert_eq!(cut.completeness, Completeness::Incomplete);
        assert!(cut.gaps[0].contains("160 messages; 100 are here"), "{:?}", cut.gaps);
        let whole = one(&sample("export")).conversations.remove(0);
        let mut merged = Conversation { id: whole.id.clone(), ..cut };
        assert_eq!(merge(&mut merged, &whole), 60);
        assert_eq!(merge(&mut merged, &whole), 0, "an import that was interrupted and starts again repeats nothing");
        assert_eq!((merged.messages.len(), merged.completeness), (160, Completeness::Complete));
        assert!(merged.messages.windows(2).all(|pair| pair[0].seq < pair[1].seq));
    }

    #[test]
    fn a_fuller_export_says_who_the_bot_is() {
        let cut = one(&sample("cut")).conversations.remove(0);
        let whole = one(&sample("export")).conversations.remove(0);
        let role = |read: &Conversation| read.messages.iter().find(|message| message.id == "63").unwrap().role;
        assert_eq!((role(&cut), role(&whole)), (Role::User, Role::Bot));
        let mut all = vec![cut.clone()];
        join(&mut all, whole.clone());
        assert_eq!((all.len(), role(&all[0])), (1, Role::Bot));
        let mut all = vec![whole];
        join(&mut all, cut);
        assert_eq!((all.len(), role(&all[0])), (1, Role::Bot), "in either order");
    }

    #[test]
    fn two_histories_that_begin_alike_stay_apart_and_each_goes_on_as_itself() {
        let folder = scratch("alike");
        std::fs::write(folder.join("a.md"), "[1] User: Hi\n[2] Bot: Hello\n[3] User: Mondays\n").unwrap();
        std::fs::write(folder.join("b.md"), "[1] User: Hi\n[2] Bot: Good day\n[3] User: Fridays\n").unwrap();
        let mut all = one(&folder).conversations;
        assert_eq!(all.iter().map(|read| read.messages.len()).collect::<Vec<_>>(), [3, 3]);
        assert_ne!(all[0].id, all[1].id);
        std::fs::remove_file(folder.join("a.md")).unwrap();
        std::fs::write(folder.join("b.md"), "[1] User: Hi\n[2] Bot: Good day\n[3] User: Fridays\n[4] Bot: Noted\n").unwrap();
        let again = one(&folder).conversations.remove(0);
        assert_eq!(join(&mut all, again), 1);
        assert_eq!((all.len(), all[1].messages.len(), all[0].messages.len()), (2, 4, 3));
    }

    #[test]
    fn names_from_the_source_neither_leave_the_folder_nor_carry_a_credential() {
        let folder = scratch("names");
        let key = "sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789";
        std::fs::create_dir_all(folder.join("attachments")).unwrap();
        std::fs::write(folder.join("attachments/plan.txt"), "x").unwrap();
        let export = json!({"id": "../../outside", "title": format!("Use {key}"), "messages": [{"id": "1", "role": "user", "author": key, "content": "Hi", "attachments": [{"name": "plan.txt"}]}]});
        std::fs::write(folder.join("all.json"), export.to_string()).unwrap();
        let mut read = one(&folder).conversations.remove(0);
        assert!(!serde_json::to_string(&read).unwrap().contains("abcdefghijklmnop"));
        let kept = folder.join("kept/files");
        keep_attachments(&mut read, &kept).unwrap();
        let path = PathBuf::from(&read.messages[0].attachments[0].path);
        assert_eq!(path.parent(), Some(kept.as_path()));
        assert!(path.exists());
    }

    #[test]
    fn a_folder_with_only_a_skill_is_a_package() {
        let folder = scratch("skill");
        std::fs::create_dir_all(folder.join("skills/release")).unwrap();
        std::fs::write(folder.join("skills/release/SKILL.md"), "Tag it.").unwrap();
        assert_eq!(one(&folder).skills[0].name, "release");
    }

    #[test]
    fn several_conversations_of_a_json_export_stay_apart_and_say_what_is_missing() {
        let folder = scratch("json");
        let export = json!({"conversations": [
            {"id": "a", "title": "One", "total": 2, "messages": [{"id": "1", "role": "user", "content": "Hi"}, {"id": "2", "role": "assistant", "content": [{"type": "text", "text": "Hello"}]}]},
            {"id": "b", "title": "Two", "messages": [{"id": "1", "role": "user", "content": "My key is sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789"}], "has_more": true},
        ]});
        std::fs::write(folder.join("all.json"), export.to_string()).unwrap();
        std::fs::write(folder.join("half.json"), "{\"messages\": [").unwrap();
        let package = one(&folder);
        let states: Vec<_> = package.conversations.iter().map(|read| (read.id.as_str(), read.completeness)).collect();
        assert_eq!(states, [("a", Completeness::Complete), ("b", Completeness::Incomplete)]);
        assert!(!package.conversations[1].messages[0].text.contains("abcdefghijklmnop"), "a credential does not come along");
        assert!(package.skipped[0].contains("half.json: not whole JSON"));
    }

    #[test]
    fn plain_text_without_numbers_reads_and_stays_unverified() {
        let read = transcript("User: first line\nsecond line\n\nAssistant: ok\nNote: not a new author\n", "a.txt", "").unwrap();
        assert_eq!(read.messages.len(), 2);
        assert!(read.messages[0].text.contains("second line") && read.messages[1].text.contains("Note: not"));
        let folder = scratch("text");
        std::fs::write(folder.join("a.txt"), "User: hi\nAssistant: ok\n").unwrap();
        assert_eq!(one(&folder).conversations[0].completeness, Completeness::Unverified);
    }

    #[cfg(unix)]
    #[test]
    fn a_package_cannot_reach_files_outside_it() {
        let folder = scratch("links");
        let secret = folder.join("secret.txt");
        std::fs::write(&secret, "User: private\n").unwrap();
        let package = folder.join("package");
        std::fs::create_dir(&package).unwrap();
        std::os::unix::fs::symlink(&secret, package.join("link.txt")).unwrap();
        std::fs::write(package.join("a.md"), "### [1] User\nAttachment: ../secret.txt\n\nhi\n").unwrap();
        let read = one(&package);
        assert!(read.skipped[0].contains("a link"));
        assert_eq!((read.conversations.len(), read.conversations[0].messages[0].attachments[0].path.as_str()), (1, ""));
    }

    #[test]
    fn the_apps_own_copy_gives_bots_routines_and_partial_conversations() {
        let folder = scratch("copy");
        let blob = |key: &str, value: Value| {
            let (mut name, mut bits, mut have) = (String::new(), 0u32, 0);
            for byte in key.bytes() {
                (bits, have) = ((bits << 8) | u32::from(byte), have + 8);
                while have >= 5 {
                    have -= 5;
                    name.push(b"abcdefghijklmnopqrstuvwxyz234567"[(bits >> have) as usize & 31] as char);
                    bits &= (1 << have) - 1;
                }
            }
            if have > 0 {
                name.push(b"abcdefghijklmnopqrstuvwxyz234567"[(bits << (5 - have)) as usize & 31] as char);
            }
            std::fs::write(folder.join(format!("{name}.blob")), json!({"value": value}).to_string()).unwrap();
        };
        blob("x.roster.last-roster", json!({"rows": [{"id": "B1", "name": "Scribe", "title": "Notes"}, {"id": "g", "name": "All", "isGroup": true}]}));
        blob("x.automations.last-listed", json!({"agents": [{"agentId": "B1", "automations": [{"id": "a", "name": "Digest", "prompt": "x", "trigger": {"type": "cron", "schedule": "0 8 * * *"}}]}]}));
        blob(
            "x.transcript.replicas.b1",
            json!({"entries": [{"kind": "message", "seq": 4, "id": "m4", "role": "user", "content": "hi", "timestampMs": 1_780_000_000_000u64}, {"kind": "send-message", "seq": 7, "id": "m7", "message": {"type": "text", "content": "hello"}}]}),
        );
        let package = one(&folder);
        assert_eq!((package.name.as_str(), package.routines.len(), package.conversations.len()), ("Scribe", 1, 1));
        let read = &package.conversations[0];
        assert_eq!(read.completeness, Completeness::Incomplete);
        assert!(read.gaps[0].contains("1 to 3") && read.gaps[1].contains("5 to 6"), "{:?}", read.gaps);
        assert_eq!(read.messages[1].role, Role::Bot);
    }
}
