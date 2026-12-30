//! What the sessions in the background tell the user: a system notification, a toast and a line for a screen reader
//! (`session-notifications.ts`, `turn-announcements.ts`).

use std::collections::HashMap;

use ade_core::activity::{Entry, Kind};
use gpui_kit::{App, Window};

use crate::i18n::tr;
use crate::ui::data;
use crate::ui::kit::toast_stack::{self, Toast, show};
use crate::ui::nav::{self, Go};
use crate::{host, query};

/// What each session waits with, so that a request or an end is told once.
pub type Waiting = HashMap<String, String>;

/// What waits now, and the entries that did not before. The first look at the feed tells of nothing.
pub fn attention_changes(previous: Option<&Waiting>, entries: &[Entry]) -> (Waiting, Vec<Entry>) {
    let (mut waiting, mut fresh) = (Waiting::new(), Vec::new());
    for entry in entries {
        if !entry.unread || entry.kind == Kind::NewWorktree {
            continue;
        }
        // An unanswered request may change title or timestamp. Only alert once until it is answered.
        let key = if entry.kind == Kind::NeedsYou { "needs_you".into() } else { format!("{:?}:{}", entry.kind, entry.at) };
        if previous.is_some_and(|previous| previous.get(&entry.id) != Some(&key)) {
            fresh.push(entry.clone());
        }
        waiting.insert(entry.id.clone(), key);
    }
    (waiting, fresh)
}

/// The line a screen reader hears of the sessions that are not on screen; None when there are none.
pub fn background_line(fresh: &[Entry], active: Option<&str>) -> Option<String> {
    let line = |entry: &Entry| {
        let state = match entry.kind {
            Kind::NeedsYou => "Needs your input",
            Kind::Failed => "Failed",
            _ => "Finished",
        };
        format!("{}: {state}", entry.title)
    };
    let lines: Vec<String> = fresh.iter().filter(|entry| Some(entry.id.as_str()) != active).map(line).collect();
    (!lines.is_empty()).then(|| lines.join(". "))
}

/// `next` as it is said after `last`: VoiceOver, Narrator and Orca skip words equal to the last ones, so a repeat ends
/// with a no-break space.
pub fn said_again(last: &str, next: String) -> String {
    if last == next { next + "\u{a0}" } else { next }
}

/// Shows the session a notification names. The list is asked anew first: ids survive moves between projects and panes,
/// and a stale click must not show the session that happens to be in front.
pub fn open(id: String, window: &mut Window, cx: &mut App) {
    let list = host::call(|app| async { ade_host::window::sessions(app).await }, cx);
    window
        .spawn(cx, async move |cx| {
            let list = list.await;
            let _ = cx.update(|window, cx| {
                let known = list.iter().any(|session| session.id == id);
                query::set(data::SESSIONS, list, cx);
                if known {
                    nav::go(Go::Reveal(id), window, cx);
                } else {
                    show(Toast::warning(tr("This session is no longer available.", cx)), window, cx);
                }
            });
        })
        .detach();
}

/// The toast of an entry; its button shows the session.
pub fn toast(entry: &Entry, cx: &App) -> Toast {
    let (kind, words) = match entry.kind {
        Kind::Failed => (toast_stack::Kind::Error, "Failed"),
        Kind::NeedsYou => (toast_stack::Kind::Warning, "Needs you"),
        _ => (toast_stack::Kind::Success, "Finished"),
    };
    let id = entry.id.clone();
    Toast::new(kind, entry.title.clone()).description(tr(words, cx)).action(tr("Open session", cx), move |_, window, cx| open(id.clone(), window, cx))
}
