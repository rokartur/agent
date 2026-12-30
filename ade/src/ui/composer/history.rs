//! Sent prompts recalled with the arrows, after T3 Code's `composerPromptHistory.ts` and `composerCommandKey.ts` at 3f4e5a2:
//! Up in an empty composer brings back the last prompt of the thread, again the one before it; Down goes forward and ends
//! at an empty composer. A recalled prompt that is edited is a draft like any other. Copyright (c) 2026 T3 Tools Inc. MIT
//! license in ade/web/public/licenses/t3-code-MIT.txt.

use gpui_kit::Keystroke;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    pub text: String,
}

/// The entry the composer shows, with the text it was given: an edit of that text ends the recall.
pub type Position = Entry;

/// The prompts worth recalling: none that is empty, and a prompt sent twice in a row once.
pub fn entries(messages: impl IntoIterator<Item = Entry>) -> Vec<Entry> {
    let mut entries: Vec<Entry> = Vec::new();
    for Entry { id, text } in messages {
        let text = text.trim();
        match entries.last_mut() {
            _ if text.is_empty() => {}
            Some(last) if last.text == text => last.id = id,
            _ => entries.push(Entry { id, text: text.into() }),
        }
    }
    entries
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Backward,
    Forward,
}

/// The prompt one step back or forward; None when the key is not for the history: a draft that was typed, or the oldest
/// prompt already shown. Forward from the newest is an empty composer: `Some(None)`.
pub fn step(direction: Direction, entries: &[Entry], position: Option<&Position>, current: &str) -> Option<Option<Position>> {
    // A thread that was read again has new ids: the same text is the same prompt.
    let active = position.filter(|position| position.text == current).and_then(|position| {
        let by_id = entries.iter().position(|entry| entry.id == position.id);
        by_id.or_else(|| entries.iter().rposition(|entry| entry.text == position.text))
    });
    match (direction, active) {
        (Direction::Backward, None) if !current.is_empty() => None,
        (Direction::Backward, None) => entries.last().map(|entry| Some(entry.clone())),
        (Direction::Backward, Some(active)) => active.checked_sub(1).map(|before| Some(entries[before].clone())),
        (Direction::Forward, None) => None,
        (Direction::Forward, Some(active)) => Some(entries.get(active + 1).cloned()),
    }
}

/// The way an arrow, or the CLI's Ctrl+P and Ctrl+N, steps through the history; None with any other modifier.
pub fn direction(key: &Keystroke) -> Option<Direction> {
    let held = &key.modifiers;
    if held.shift || held.alt || held.platform {
        return None;
    }
    match (held.control, key.key.as_str()) {
        (true, "p") | (false, "up") => Some(Direction::Backward),
        (true, "n") | (false, "down") => Some(Direction::Forward),
        _ => None,
    }
}

/// What Ctrl+R, the CLI's key for `/history`, does in the field of a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Search {
    Run,
    /// Behind the running turn: the server says the command waits for one.
    Wait,
    /// The key is taken and does nothing: it is held, or a command is already in flight. A held key must neither open the
    /// search twice nor reach the window's Reload, which has the same key off macOS.
    Swallow,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SearchState {
    /// The server lists a `history` command.
    pub offered: bool,
    /// A turn runs, or a message is on its way.
    pub occupied: bool,
    /// The server's policy for the command: it waits for the turn to end.
    pub waits: bool,
    /// A command is in flight, or the field takes no input.
    pub blocked: bool,
}

/// None leaves the key to the window: the server offers no `history` command, or the key is another.
pub fn search(key: &Keystroke, repeated: bool, state: SearchState) -> Option<Search> {
    let held = &key.modifiers;
    if !state.offered || key.key != "r" || !held.control || held.platform || held.alt || held.shift {
        return None;
    }
    Some(match state {
        _ if repeated || state.blocked => Search::Swallow,
        _ if state.occupied && state.waits => Search::Wait,
        _ => Search::Run,
    })
}
