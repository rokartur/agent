//! The conversation before a `/clear`, read-only over the new one (`session-previous.tsx`, `fresh-session.ts`), and the
//! prompts the composer recalls from both (`session-prompts.ts`).

use std::collections::VecDeque;
use std::rc::Rc;

use ade_core::event::Event;
use ade_host::ipc::previous::{PreviousHistory, PreviousRole};
use gpui_kit::{App, Global};

use super::rows::{Body, Row};

const BOUNDARY: &str = "New session";
const TRUNCATED: &str = "Earlier messages are available in the previous session.";
const MAX_THREADS: usize = 8;
const MAX_ROWS: usize = 250;
const MAX_CHARACTERS: usize = 128 * 1024;

/// Older servers cannot supply the preceding journal. A short-lived text preview stands in for them, never tool actions,
/// attachments or interactive frames.
#[derive(Default)]
struct Previews(VecDeque<(String, Vec<Rc<Row>>)>);

impl Global for Previews {}

fn boundary(id: i64) -> Body {
    Body::Divider(if id == -1 { BOUNDARY } else { TRUNCATED }.into())
}

/// Rows counted back from the boundary, whose ids then are -1, -2, … up the conversation.
fn numbered(bodies: Vec<Body>) -> Vec<Rc<Row>> {
    let mut rows: Vec<_> = bodies.into_iter().enumerate().map(|(ix, body)| Rc::new(Row { id: -1 - ix as i64, body })).collect();
    rows.reverse();
    rows
}

fn prompt(text: &str) -> Body {
    Body::User { text: text.into(), attachments: Vec::new(), seq: None, at: None }
}

/// Reading an old conversation cannot add events, change the live turn or make old prompts writable. Negative ids reserve
/// the read-only part of the list.
pub fn previous_rows(history: Option<&PreviousHistory>) -> Vec<Rc<Row>> {
    let mut bodies = vec![boundary(-1)];
    if let Some(history) = history {
        bodies.extend(history.rows.iter().rev().map(|row| match row.role {
            PreviousRole::User => prompt(&row.text),
            PreviousRole::Assistant => Body::Text(row.text.clone()),
        }));
        if history.truncated {
            bodies.push(boundary(0));
        }
    }
    numbered(bodies)
}

/// Keeps the text of session `source`'s conversation to show over the new one, `next`.
pub fn remember(source: &str, next: &str, rows: &[Rc<Row>], cx: &mut App) {
    if source.is_empty() || next.is_empty() || source == next {
        return;
    }
    let before = preview(source, cx);
    let mut bodies = vec![boundary(-1)];
    let mut room = MAX_CHARACTERS;
    // Backwards, so that a truncated preview is still the contiguous end of the conversation.
    for row in rows.iter().rev().chain(before.iter().rev()) {
        let (text, body) = match &row.body {
            Body::User { text, .. } => (text, prompt(text)),
            Body::Text(text) => (text, Body::Text(text.clone())),
            Body::Divider(text) if text == BOUNDARY => (text, Body::Divider(text.clone())),
            _ => continue,
        };
        let size = text.encode_utf16().count();
        if bodies.len() >= MAX_ROWS - 1 || size > room {
            bodies.push(boundary(0));
            break;
        }
        room -= size;
        bodies.push(body);
    }
    forget(next, cx);
    let previews = &mut cx.default_global::<Previews>().0;
    if previews.len() >= MAX_THREADS {
        previews.pop_front();
    }
    previews.push_back((next.into(), numbered(bodies)));
}

/// The kept text over session `id`, empty when there is none.
pub fn preview(id: &str, cx: &App) -> Vec<Rc<Row>> {
    cx.try_global::<Previews>().and_then(|previews| previews.0.iter().find(|(of, _)| of == id)).map(|(_, rows)| rows.clone()).unwrap_or_default()
}

pub fn forget(id: &str, cx: &mut App) {
    cx.default_global::<Previews>().0.retain(|(of, _)| of != id);
}

/// Whether `event` is the prompt `text` with `paths`, as the CLI names them: another attached terminal can start a turn
/// while the new conversation opens. The name follows `PromptDisplay::filename` of the CLI.
pub fn is_fresh_prompt(text: &str, paths: &[String], event: &Event) -> bool {
    let Event::User { text: sent, attachments, .. } = event else { return false };
    sent == text
        && attachments.len() == paths.len()
        && paths.iter().zip(attachments).enumerate().all(|(ix, (path, shown))| {
            let whole = path.split(['?', '#']).next().unwrap_or_default();
            let leaf: String = whole.rsplit(['\\', '/']).next().unwrap_or_default().chars().take(255).collect();
            if matches!(leaf.as_str(), "" | "." | "..") || leaf.chars().any(char::is_control) {
                return *shown == format!("Attachment {}", ix + 1) || *shown == format!("Image {}", ix + 1);
            }
            *shown == leaf
        })
}

/// A sent prompt for the arrow up in the composer: its row and its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prompt {
    pub row: i64,
    pub text: String,
}

/// The last `count` sent prompts, oldest first, without empty ones and repeats, and whether there are more.
pub fn sent_prompts(rows: &[Rc<Row>], count: usize) -> (Vec<Prompt>, bool) {
    let mut found: Vec<Prompt> = Vec::new();
    for row in rows.iter().rev() {
        let Some(text) = row.prompt().map(str::trim).filter(|text| !text.is_empty()) else { continue };
        if found.last().is_some_and(|last| last.text == text) {
            continue;
        }
        if found.len() == count {
            found.reverse();
            return (found, true);
        }
        found.push(Prompt { row: row.id, text: text.into() });
    }
    found.reverse();
    (found, false)
}

#[cfg(test)]
mod tests {
    use ade_host::ipc::previous::PreviousRow;
    use gpui_kit::TestAppContext;
    use serde_json::json;

    use super::super::rows::tests::event;
    use super::*;

    fn row(id: i64, body: Body) -> Rc<Row> {
        Rc::new(Row { id, body })
    }

    fn told(rows: &[Rc<Row>]) -> Vec<(i64, String)> {
        rows.iter()
            .map(|row| {
                let text = match &row.body {
                    Body::User { text, attachments, .. } => format!("user: {text} {}", attachments.len()),
                    Body::Text(text) => format!("text: {text}"),
                    Body::Divider(text) => text.clone(),
                    other => format!("{other:?}"),
                };
                (row.id, text)
            })
            .collect()
    }

    #[test]
    fn a_prompt_of_another_client_does_not_confirm_the_first_send() {
        let sent = |text: &str, attachments: &[&str]| event(json!({"type": "user", "text": text, "attachments": attachments}));
        let paths = vec!["/tmp/test/pear.txt".to_string()];
        assert!(is_fresh_prompt("My draft", &paths, &sent("My draft", &["pear.txt"])));
        assert!(!is_fresh_prompt("My draft", &paths, &sent("Another client", &["pear.txt"])));
        assert!(!is_fresh_prompt("My draft", &paths, &sent("My draft", &[])));
        assert!(!is_fresh_prompt("My draft", &paths, &sent("My draft", &["other.txt"])));
        assert!(is_fresh_prompt("My draft", &["C:\\test\\pear.txt#note".to_string()], &sent("My draft", &["pear.txt"])));
        assert!(!is_fresh_prompt("My draft", &paths, &event(json!({"type": "turn_start"}))));
    }

    #[test]
    fn a_restored_boundary_has_only_text() {
        assert_eq!(told(&previous_rows(None)), [(-1, BOUNDARY.to_string())]);
        let said = |role, text: &str| PreviousRow { role, text: text.into() };
        let history = PreviousHistory { rows: vec![said(PreviousRole::User, "Turn before clear"), said(PreviousRole::Assistant, "Prior answer")], truncated: true, changes: None };
        let expected = [(-4, TRUNCATED), (-3, "user: Turn before clear 0"), (-2, "text: Prior answer"), (-1, BOUNDARY)];
        assert_eq!(told(&previous_rows(Some(&history))), expected.map(|(id, text)| (id, text.to_string())));
    }

    #[gpui_kit::test]
    fn a_clear_keeps_the_text_above_it_and_no_file_frame_or_call(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let first = Body::User { text: "first".into(), attachments: vec!["private.md".into()], seq: None, at: None };
            let source = [row(0, first), row(1, Body::Html { html: "<b>frame</b>".into(), app: None }), row(3, Body::Text("answer".into()))];
            remember("source", "next", &source, cx);
            assert!(preview("source", cx).is_empty());
            let expected = [(-3, "user: first 0"), (-2, "text: answer"), (-1, BOUNDARY)];
            assert_eq!(told(&preview("next", cx)), expected.map(|(id, text)| (id, text.to_string())));
            // The one after it has the text of both.
            remember("next", "third", &[row(0, prompt("next"))], cx);
            assert_eq!(told(&preview("third", cx)).iter().map(|(_, text)| text.as_str()).collect::<Vec<_>>(), ["user: first 0", "text: answer", BOUNDARY, "user: next 0", BOUNDARY]);
            forget("next", cx);
            assert!(preview("next", cx).is_empty());
        });
    }

    #[gpui_kit::test]
    fn a_long_history_keeps_its_last_whole_messages(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let large = [row(1, Body::Text("a".repeat(300_000))), row(2, Body::Text("newest".into()))];
            remember("old", "old", &large, cx);
            assert!(preview("old", cx).is_empty());
            remember("old", "bounded", &large, cx);
            assert_eq!(told(&preview("bounded", cx)), [(-3, TRUNCATED), (-2, "text: newest"), (-1, BOUNDARY)].map(|(id, text)| (id, text.to_string())));
        });
    }

    #[test]
    fn sent_prompts_come_in_pages_across_a_clear() {
        let rows = [
            row(-4, prompt("Read @src/file.ts")),
            row(-3, Body::Text("unrelated answer".into())),
            row(-2, prompt("Earlier user")),
            row(-1, Body::Divider(BOUNDARY.into())),
            row(1, prompt("  Earlier user  ")),
            row(3, prompt("")),
            row(5, prompt("Newest")),
        ];
        let said = |row, text: &str| Prompt { row, text: text.into() };
        assert_eq!(sent_prompts(&rows, 2), (vec![said(1, "Earlier user"), said(5, "Newest")], true));
        assert_eq!(sent_prompts(&rows, 4), (vec![said(-4, "Read @src/file.ts"), said(1, "Earlier user"), said(5, "Newest")], false));
    }
}
