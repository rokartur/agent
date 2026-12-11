//! The history page: Claude Code and Codex sessions found in their own folders, searchable, each imported into a new
//! ADE session whose agent resumes the provider's session by its id.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::*;
use serde_json::Value;

use crate::event::{Event, Record};
use crate::session::Session;
use crate::store::{SessionMeta, Store};
use crate::ui::arc::{self, TEXT, Variant};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Provider {
    Claude,
    Codex,
}

/// A provider session file and what it names.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub provider: Provider,
    pub path: PathBuf,
    pub title: String,
    pub cwd: String,
    /// Modified, in ms since the Unix epoch.
    pub updated: u64,
}

/// A provider session read whole: its id, folder and conversation.
#[derive(Debug, Default, PartialEq)]
pub struct Conversation {
    pub id: String,
    pub cwd: String,
    pub events: Vec<Event>,
}

/// The session files under `home`'s `.claude/projects` and `.codex/sessions` with a prompt, newest first.
pub fn list(home: &Path) -> Vec<Found> {
    let mut files = Vec::new();
    collect(&home.join(".claude/projects"), &mut files);
    let claude = files.len();
    collect(&home.join(".codex/sessions"), &mut files);
    let mut found = Vec::new();
    for (at, path) in files.into_iter().enumerate() {
        let provider = if at < claude { Provider::Claude } else { Provider::Codex };
        let Ok(conversation) = read(provider, &path) else { continue };
        let Some(title) = conversation.events.iter().find_map(|event| match event {
            Event::User { text, .. } => Some(text.lines().next().unwrap_or_default().chars().take(80).collect()),
            _ => None,
        }) else {
            continue;
        };
        let updated = std::fs::metadata(&path).and_then(|meta| meta.modified()).ok().and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |at| at.as_millis() as u64);
        found.push(Found { provider, path, title, cwd: conversation.cwd, updated });
    }
    found.sort_by_key(|found| std::cmp::Reverse(found.updated));
    found
}

fn collect(dir: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "jsonl") {
            files.push(path);
        }
    }
}

/// The conversation in a provider's session file: the user's prompts, the agent's text and thoughts, each turn closed.
/// shortcut: tool calls and their output stay out; the resumed agent still has them in its own session.
pub fn read(provider: Provider, path: &Path) -> Result<Conversation, String> {
    let text = std::fs::read_to_string(path).map_err(|error| format!("Cannot read {}: {error}", path.display()))?;
    let mut conversation = Conversation::default();
    for line in text.lines() {
        let Ok(line) = serde_json::from_str::<Value>(line) else { continue };
        match provider {
            Provider::Claude => claude_line(&line, &mut conversation),
            Provider::Codex => codex_line(&line, &mut conversation),
        }
    }
    if conversation.id.is_empty() {
        return Err(format!("{} names no session id", path.display()));
    }
    if conversation.events.iter().any(|event| matches!(event, Event::User { .. })) {
        conversation.events.push(Event::TurnEnd { stop_reason: "end_turn".into(), tokens: None });
    }
    Ok(conversation)
}

fn claude_line(line: &Value, conversation: &mut Conversation) {
    if conversation.id.is_empty() {
        conversation.id = line["sessionId"].as_str().unwrap_or_default().to_string();
    }
    if conversation.cwd.is_empty() {
        conversation.cwd = line["cwd"].as_str().unwrap_or_default().to_string();
    }
    if line["isMeta"] == true || line["isSidechain"] == true {
        return;
    }
    let blocks: Vec<(&str, &str)> = match &line["message"]["content"] {
        Value::String(text) => vec![("text", text.as_str())],
        Value::Array(blocks) => blocks
            .iter()
            .filter_map(|block| match block["type"].as_str()? {
                "text" => Some(("text", block["text"].as_str()?)),
                "thinking" => Some(("thinking", block["thinking"].as_str()?)),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    match line["type"].as_str() {
        Some("user") if !blocks.is_empty() => prompt(conversation, blocks.iter().map(|(_, text)| *text).collect::<Vec<_>>().join("\n")),
        Some("assistant") => {
            for (kind, text) in blocks {
                let text = text.to_string();
                conversation.events.push(if kind == "thinking" { Event::Thought { text } } else { Event::AgentText { text } });
            }
        }
        _ => {}
    }
}

fn codex_line(line: &Value, conversation: &mut Conversation) {
    let payload = &line["payload"];
    if line["type"] == "session_meta" {
        conversation.id = payload["id"].as_str().unwrap_or_default().to_string();
        conversation.cwd = payload["cwd"].as_str().unwrap_or_default().to_string();
        return;
    }
    if line["type"] != "response_item" || payload["type"] != "message" {
        return;
    }
    let texts = payload["content"].as_array().into_iter().flatten().filter_map(|block| block["text"].as_str());
    match payload["role"].as_str() {
        // Codex sends AGENTS.md and the environment as user messages of their own, in tags.
        Some("user") => {
            let text: Vec<&str> = texts.filter(|text| !text.starts_with('<') && !text.starts_with("# AGENTS.md instructions")).collect();
            if !text.is_empty() {
                prompt(conversation, text.join("\n"));
            }
        }
        Some("assistant") => conversation.events.extend(texts.map(|text| Event::AgentText { text: text.to_string() })),
        _ => {}
    }
}

/// Closes the turn before, if any, and opens one on `text`.
fn prompt(conversation: &mut Conversation, text: String) {
    if conversation.events.iter().any(|event| matches!(event, Event::User { .. })) {
        conversation.events.push(Event::TurnEnd { stop_reason: "end_turn".into(), tokens: None });
    }
    conversation.events.extend([Event::User { text, attachments: Vec::new() }, Event::TurnStart]);
}

/// Imports `found` as a new session: its log holds the conversation and its agent resumes the provider's session.
pub fn import(store: &mut Store, found: &Found) -> Result<SessionMeta, String> {
    let conversation = read(found.provider, &found.path)?;
    let command = match found.provider {
        Provider::Claude => vec!["claude-agent-acp".to_string()],
        Provider::Codex => vec!["codex".to_string(), "app-server".to_string()],
    };
    let meta = SessionMeta { agent_session: conversation.id, title: found.title.clone(), updated: found.updated, ..Session::new_meta(&conversation.cwd, command) };
    let (mut log, _) = store.open_session(&meta.id)?;
    let records: Vec<Record> = conversation.events.into_iter().enumerate().map(|(seq, event)| Record { seq: seq as u64, at: found.updated, event }).collect();
    log.append(&records)?;
    store.save_session(meta.clone())?;
    Ok(meta)
}

pub enum HistoryEvent {
    Open(String),
    Close,
}

impl EventEmitter<HistoryEvent> for HistoryPage {}

pub struct HistoryPage {
    store: Rc<RefCell<Store>>,
    search: Entity<InputState>,
    found: Option<Vec<Found>>,
    error: Option<SharedString>,
    _search: Subscription,
    _load: Task<()>,
}

impl HistoryPage {
    pub fn new(store: Rc<RefCell<Store>>, window: &mut Window, cx: &mut Context<HistoryPage>) -> HistoryPage {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search titles and folders"));
        let searched = cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
            if let InputEvent::Change = event {
                cx.notify();
            }
        });
        let home = PathBuf::from(std::env::var_os("HOME").expect("HOME is set"));
        let listed = cx.background_spawn(async move { list(&home) });
        let load = cx.spawn(async move |this, cx| {
            let found = listed.await;
            let _ = this.update(cx, |this, cx| {
                this.found = Some(found);
                cx.notify();
            });
        });
        HistoryPage { store, search, found: None, error: None, _search: searched, _load: load }
    }

    fn resume(&mut self, found: &Found, cx: &mut Context<HistoryPage>) {
        let imported = import(&mut self.store.borrow_mut(), found);
        match imported {
            Ok(meta) => cx.emit(HistoryEvent::Open(meta.id)),
            Err(error) => {
                self.error = Some(error.into());
                cx.notify();
            }
        }
    }
}

impl Render for HistoryPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<HistoryPage>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let header = h_flex()
            .gap_2()
            .child(div().flex_1().text_lg().font_semibold().child("History"))
            .child(arc::button("close-history", Variant::Ghost, "Done").on_click(cx.listener(|_, _, _, cx| cx.emit(HistoryEvent::Close))));
        let mut page = v_flex().id("history-page").size_full().p_4().gap_3().overflow_y_scroll().child(header).child(Input::new(&self.search));
        if let Some(error) = &self.error {
            page = page.child(div().text_size(TEXT).text_color(theme.danger).child(error.clone()));
        }
        let Some(found) = &self.found else {
            return page.child(div().text_size(TEXT).text_color(theme.muted_foreground).child("Reading the Claude Code and Codex sessions"));
        };
        let query = self.search.read(cx).value().to_lowercase();
        let shown: Vec<Found> = found.iter().filter(|found| found.title.to_lowercase().contains(&query) || found.cwd.to_lowercase().contains(&query)).take(200).cloned().collect();
        if shown.is_empty() {
            return page.child(div().text_size(TEXT).text_color(theme.muted_foreground).child("No Claude Code or Codex session matches."));
        }
        for (at, found) in shown.into_iter().enumerate() {
            let provider = if found.provider == Provider::Claude { "Claude Code" } else { "Codex" };
            let detail = format!("{provider}, {}, {}", found.cwd, crate::wake::date(found.updated / 1000));
            let title = found.title.clone();
            let resume = arc::button(("history-resume", at), Variant::Secondary, "Resume in a new chat").on_click(cx.listener(move |this, _, _, cx| this.resume(&found, cx)));
            page = page.child(
                h_flex()
                    .gap_2()
                    .text_size(TEXT)
                    .child(v_flex().flex_1().min_w_0().child(div().truncate().child(title)).child(div().truncate().text_color(theme.muted_foreground).child(detail)))
                    .child(resume),
            );
        }
        page
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn fixture() -> Found {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/claude-history.jsonl");
        Found { provider: Provider::Claude, path, title: "Why does the parser drop the last line?".into(), cwd: "/tmp/ade-import".into(), updated: 1_000 }
    }

    #[::core::prelude::v1::test]
    fn a_claude_session_file_imports_into_a_log_with_its_messages_in_order() {
        let root = std::env::temp_dir().join(format!("ade-m12-import-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut store = Store::open(&root).unwrap();
        let meta = import(&mut store, &fixture()).unwrap();
        assert_eq!((meta.agent_session.as_str(), meta.cwd.as_str()), ("5f0c0c1e-1111-4222-8333-944455556666", "/tmp/ade-import"));
        assert_eq!(meta.command, ["claude-agent-acp"]);
        let user = |text: &str| Event::User { text: text.into(), attachments: Vec::new() };
        let agent = |text: &str| Event::AgentText { text: text.into() };
        let end = || Event::TurnEnd { stop_reason: "end_turn".into(), tokens: None };
        let expected = [
            user("Why does the parser drop the last line?"),
            Event::TurnStart,
            Event::Thought { text: "The loop stops early.".into() },
            agent("The loop ends before the last line."),
            agent("Fixed: it reads to the end now."),
            end(),
            user("Thanks, add a test."),
            Event::TurnStart,
            agent("Added."),
            end(),
        ];
        let (_, records) = store.open_session(&meta.id).unwrap();
        assert_eq!(records.into_iter().map(|record| record.event).collect::<Vec<_>>(), expected);
        assert_eq!(store.session(&meta.id).unwrap().title, "Why does the parser drop the last line?");
    }

    #[::core::prelude::v1::test]
    fn a_codex_rollout_keeps_the_prompts_and_drops_the_injected_context() {
        let path = std::env::temp_dir().join(format!("ade-m12-rollout-{}.jsonl", std::process::id()));
        let message = |role: &str, texts: &[&str]| serde_json::json!({"type": "response_item", "payload": {"type": "message", "role": role, "content": texts.iter().map(|text| serde_json::json!({"type": "input_text", "text": text})).collect::<Vec<_>>()}});
        let lines = [
            serde_json::json!({"type": "session_meta", "payload": {"id": "019a", "cwd": "/tmp/repo"}}),
            message("developer", &["You are Codex"]),
            message("user", &["# AGENTS.md instructions for /tmp/repo", "<environment_context>x</environment_context>"]),
            message("user", &["Review the diff"]),
            message("assistant", &["Two findings."]),
        ];
        std::fs::write(&path, lines.iter().map(|line| line.to_string() + "\n").collect::<String>()).unwrap();
        let conversation = read(Provider::Codex, &path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!((conversation.id.as_str(), conversation.cwd.as_str()), ("019a", "/tmp/repo"));
        let end = Event::TurnEnd { stop_reason: "end_turn".into(), tokens: None };
        assert_eq!(conversation.events, [Event::User { text: "Review the diff".into(), attachments: Vec::new() }, Event::TurnStart, Event::AgentText { text: "Two findings.".into() }, end]);
    }
}
