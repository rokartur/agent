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

#[cfg(test)]
mod tests {
    use super::Direction::*;
    use super::*;

    fn list(pairs: &[(&str, &str)]) -> Vec<Entry> {
        pairs.iter().map(|(id, text)| Entry { id: id.to_string(), text: text.to_string() }).collect()
    }

    fn press(key: &str) -> Keystroke {
        Keystroke::parse_with_os(key, gpui_kit::OperatingSystem::Mac).unwrap()
    }

    /// The texts that `count` steps show from an empty composer.
    fn walk(entries: &[Entry], steps: &[Direction]) -> Vec<Option<String>> {
        let mut position: Option<Entry> = None;
        steps
            .iter()
            .map(|direction| {
                let current = position.as_ref().map_or(String::new(), |entry| entry.text.clone());
                let next = step(*direction, entries, position.as_ref(), &current)?;
                position = next;
                Some(position.as_ref().map_or(String::new(), |entry| entry.text.clone()))
            })
            .collect()
    }

    fn some(text: &str) -> Option<String> {
        Some(text.into())
    }

    #[test]
    fn empty_prompts_are_left_out_and_one_sent_twice_in_a_row_is_one() {
        let kept = entries(list(&[("a", "  one  "), ("b", "   "), ("c", "one"), ("d", "two"), ("e", "one")]));
        assert_eq!(kept, list(&[("c", "one"), ("d", "two"), ("e", "one")]));
    }

    #[test]
    fn the_arrows_go_back_and_forward_and_end_at_an_empty_composer() {
        let three = list(&[("1", "first"), ("2", "second\nline"), ("3", "third @src/main.rs")]);
        assert_eq!(walk(&three, &[Backward, Backward, Backward, Backward]), [some("third @src/main.rs"), some("second\nline"), some("first"), None]);
        assert_eq!(walk(&three, &[Backward, Backward, Forward, Forward]), [some("third @src/main.rs"), some("second\nline"), some("third @src/main.rs"), some("")]);
        assert_eq!(walk(&three, &[Forward]), [None]);
        assert_eq!(walk(&[], &[Backward]), [None]);
    }

    #[test]
    fn a_typed_draft_is_never_replaced_and_an_edited_recall_is_a_draft() {
        let one = list(&[("3", "third")]);
        assert_eq!(step(Backward, &one, None, "typing"), None);
        assert_eq!(step(Backward, &one, Some(&one[0]), "third!"), None);
        assert_eq!(step(Forward, &one, Some(&one[0]), "third!"), None);
    }

    #[test]
    fn a_thread_read_again_keeps_its_place_by_the_text() {
        let shown = Entry { id: "2".into(), text: "second".into() };
        let reread = list(&[("new-1", "first"), ("new-2", "second")]);
        assert_eq!(step(Backward, &reread, Some(&shown), "second"), Some(Some(reread[0].clone())));
        // Older prompts read in after the oldest was shown come next.
        let more = list(&[("0", "older"), ("2", "second")]);
        assert_eq!(step(Backward, &more, Some(&shown), "second"), Some(Some(more[0].clone())));
    }

    #[test]
    fn a_plain_arrow_and_the_clis_letters_step() {
        for key in ["up", "ctrl-p"] {
            assert_eq!(direction(&press(key)), Some(Backward));
        }
        for key in ["down", "ctrl-n"] {
            assert_eq!(direction(&press(key)), Some(Forward));
        }
        for key in ["alt-up", "shift-up", "cmd-down", "a", "p", "ctrl-up", "ctrl-alt-p", "ctrl-cmd-p"] {
            assert_eq!(direction(&press(key)), None, "{key}");
        }
    }

    #[test]
    fn the_search_runs_waits_or_takes_the_key() {
        let free = SearchState { offered: true, ..SearchState::default() };
        let key = press("ctrl-r");
        assert_eq!(search(&key, false, SearchState::default()), None);
        assert_eq!(search(&key, true, SearchState::default()), None);
        assert_eq!(search(&key, false, free), Some(Search::Run));
        assert_eq!(search(&key, false, SearchState { occupied: true, ..free }), Some(Search::Run));
        assert_eq!(search(&key, false, SearchState { waits: true, ..free }), Some(Search::Run));
        assert_eq!(search(&key, false, SearchState { occupied: true, waits: true, ..free }), Some(Search::Wait));
        assert_eq!(search(&key, true, free), Some(Search::Swallow));
        assert_eq!(search(&key, false, SearchState { occupied: true, waits: true, blocked: true, ..free }), Some(Search::Swallow));
        for other in ["cmd-r", "ctrl-shift-r", "ctrl-alt-r", "ctrl-p", "r"] {
            assert_eq!(search(&press(other), false, free), None, "{other}");
        }
    }
}
