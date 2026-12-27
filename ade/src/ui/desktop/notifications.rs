//! What the sessions in the background tell the user: a system notification, a toast and a line for a screen reader
//! (`session-notifications.ts`, `turn-announcements.ts`).

use std::collections::HashMap;

use ade_core::activity::{Entry, Kind};
use ade_core::event::{Event, Record};
use gpui_kit::{App, Window};

use crate::i18n::tr;
use crate::prefs::Announcements;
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

/// What a turn of the session on screen adds to its state, for a screen reader. `pending` is the reply so far, kept
/// between calls: it is read once it is whole. Thoughts, tool arguments and raw results are never read.
pub fn detail_speech(records: &[Record], level: Announcements, pending: &mut String) -> String {
    let mut spoken = Vec::new();
    for Record { event, .. } in records {
        if level == Announcements::Status || matches!(event, Event::TurnStart | Event::Replay) {
            pending.clear();
            continue;
        }
        match event {
            Event::AgentText { text } => pending.push_str(text),
            Event::TurnEnd { .. } | Event::Permission { .. } | Event::Question { .. } | Event::ToolCall { .. } => {
                let whole = std::mem::take(pending);
                if !whole.trim().is_empty() {
                    spoken.push(whole.trim().to_string());
                }
            }
            _ => {}
        }
        if let (Announcements::Everything, Event::ToolCall { title, .. }) = (level, event) {
            spoken.push(title.clone());
        }
    }
    spoken.join(". ")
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

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn entry(kind: Kind) -> Entry {
        Entry { id: "a01ff".into(), title: "Build".into(), project: "A".into(), kind, at: 1, ago: "now".into(), unread: true, reply: String::new() }
    }

    #[test]
    fn startup_is_silent_and_requests_only_repeat_after_an_answer() {
        let asks = entry(Kind::NeedsYou);
        let (waiting, fresh) = attention_changes(None, std::slice::from_ref(&asks));
        assert!(fresh.is_empty());
        assert!(attention_changes(Some(&waiting), &[Entry { title: "New".into(), at: 2, ..asks.clone() }]).1.is_empty());
        let (answered, _) = attention_changes(Some(&waiting), &[Entry { unread: false, ..asks.clone() }]);
        assert!(answered.is_empty());
        assert_eq!(attention_changes(Some(&answered), std::slice::from_ref(&asks)).1, [asks]);
        let done = entry(Kind::Finished);
        let (first, fresh) = attention_changes(Some(&waiting), std::slice::from_ref(&done));
        assert_eq!(fresh, std::slice::from_ref(&done));
        assert!(attention_changes(Some(&first), std::slice::from_ref(&done)).1.is_empty());
        assert_eq!(attention_changes(Some(&first), &[Entry { at: 5, ..done }]).1.len(), 1);
        assert!(attention_changes(Some(&first), &[entry(Kind::NewWorktree)]).1.is_empty());
    }

    #[test]
    fn only_sessions_in_the_background_are_said_and_a_repeat_is_heard() {
        let fresh = [entry(Kind::NeedsYou), Entry { id: "b".into(), title: "Test".into(), ..entry(Kind::Failed) }];
        assert_eq!(background_line(&fresh, None).unwrap(), "Build: Needs your input. Test: Failed");
        assert_eq!(background_line(&fresh, Some("a01ff")).unwrap(), "Test: Failed");
        assert_eq!(background_line(&fresh[..1], Some("a01ff")), None);
        assert_eq!(said_again("A", "A".into()), "A\u{a0}");
        assert_eq!(said_again("A\u{a0}", "A".into()), "A");
    }

    #[test]
    fn reading_never_includes_hidden_reasoning_tool_input_or_replay_and_waits_for_chunks() {
        let records = |events: Vec<Event>| events.into_iter().enumerate().map(|(seq, event)| Record { seq: seq as u64, at: 1, event }).collect::<Vec<_>>();
        let text = |text: &str| Event::AgentText { text: text.into() };
        let tool = || serde_json::from_value::<Event>(serde_json::json!({ "type": "tool_call", "title": "Read", "kind": "read", "id": "a", "input": "secret", "content": [], "locations": [], "status": "pending" })).unwrap();
        let chunks = records(vec![text("Public "), Event::Thought { text: "Private".into() }, text("answer")]);
        let mut pending = String::new();
        for (level, said) in [(Announcements::Status, ""), (Announcements::Messages, "Public answer"), (Announcements::Everything, "Public answer. Read")] {
            assert_eq!(detail_speech(&chunks, level, &mut pending), "");
            assert_eq!(detail_speech(&records(vec![tool()]), level, &mut pending), said);
        }
        detail_speech(&chunks, Announcements::Messages, &mut pending);
        assert_eq!(detail_speech(&records(vec![Event::Replay, tool()]), Announcements::Messages, &mut pending), "");
    }
}
