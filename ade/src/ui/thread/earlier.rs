//! The conversation before a `/clear`, read-only over the new one (`session-previous.tsx`, `fresh-session.ts`), and the
//! prompts the composer recalls from both (`session-prompts.ts`).

use std::collections::VecDeque;
use std::rc::Rc;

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
