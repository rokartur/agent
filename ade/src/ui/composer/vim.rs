//! Vim's keys in the message field, mirroring `vim_normal_key` in cli/src/tui/editor.rs, so both composers read keys the
//! same way. Words are runs without spaces and never cross a line.

use std::ops::Range;

use super::markdown::{Edit, line_at};
use super::pastes::{Pastes, expand, tags_as_one};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Vim {
    pub normal: bool,
    /// The first key of an operator that waits for its second.
    pub pending: Option<char>,
    pub register: String,
}

/// What a key did: the field's text and selection, or `undo` for the field's own undo, and the state after it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Step {
    pub vim: Vim,
    pub edit: Option<Edit>,
    pub undo: bool,
}

/// `run` on a text whose paste tags are one character each, as they are to every other key: half a tag would stand for
/// nothing. The register keeps what a tag stands for, so it can be put anywhere, and after the message is sent.
pub fn on_tags(pastes: &Pastes, vim: &Vim, text: &str, caret: usize, run: impl Fn(&Vim, &str, usize) -> Step) -> Step {
    let Some(tags) = tags_as_one(text, caret, pastes) else { return run(vim, text, caret) };
    let mut step = run(vim, &tags.text, tags.caret);
    step.vim.register = expand(&tags.whole(&step.vim.register), pastes);
    step.edit = step.edit.map(|edit| {
        let at = |index: usize| tags.whole(&edit.text[..index]).len();
        Edit { text: tags.whole(&edit.text), start: at(edit.start), end: at(edit.end) }
    });
    step
}

fn back(text: &str, at: usize) -> usize {
    text[..at].char_indices().next_back().map_or(0, |(before, _)| before)
}

fn next(text: &str, at: usize) -> usize {
    text[at..].chars().next().map_or(at, |letter| at + letter.len_utf8())
}

/// Esc in INSERT: the caret stands on the last character, not after it.
pub fn normal(vim: &Vim, text: &str, caret: usize) -> Step {
    let line = line_at(text, caret);
    let at = if caret == line.end() && caret > line.start { back(text, caret) } else { caret };
    Step { vim: Vim { normal: true, pending: None, ..vim.clone() }, edit: Some(Edit::at(text, at)), undo: false }
}

/// One typed character in NORMAL mode. The named keys and every shortcut stay the field's.
pub fn key(vim: &Vim, key: char, text: &str, caret: usize) -> Step {
    let line = line_at(text, caret);
    let (start, end) = (line.start, line.end());
    let word_end = {
        let ahead = &text[caret..end];
        let word = ahead.len() - ahead.trim_start().len();
        caret + ahead[word..].find(char::is_whitespace).map_or(ahead.len(), |space| word + space)
    };
    let indent = end - line.text.trim_start().len();
    let after = if caret < end { next(text, caret) } else { end };
    let done = |at: usize, text: String, insert: bool, register: Option<&str>| Step {
        vim: Vim { normal: !insert, pending: None, register: register.filter(|cut| !cut.is_empty()).unwrap_or(&vim.register).into() },
        edit: Some(Edit::at(text, at)),
        undo: false,
    };
    let go = |at: usize| done(at, text.into(), false, None);
    let insert = |at: usize| done(at, text.into(), true, None);
    let without = |range: Range<usize>| format!("{}{}", &text[..range.start], &text[range.end..]);
    let with = |at: usize, new: &str| format!("{}{new}{}", &text[..at], &text[at..]);
    let cut = |range: Range<usize>, insert: bool| done(range.start, without(range.clone()), insert, Some(&text[range]));
    // Backspace: a character, or at a line start the line break before it.
    let backspace = || {
        let at = back(text, caret);
        done(at, without(at..caret), false, None)
    };
    // The column stays, as far as the other line has it.
    let column = |row: usize| {
        let other = line_at(text, row);
        let letters = text[start..caret].chars().count();
        go(other.start + other.text.char_indices().nth(letters).map_or(other.text.len(), |(at, _)| at))
    };

    if let Some(first) = vim.pending {
        return match (first, key) {
            ('g', 'g') => go(0),
            ('d', 'd') => {
                let last = end == text.len();
                // The line goes with one line break; the caret opens the line that takes its place.
                let from = if last && start > 0 { start - 1 } else { start };
                let at = if last && start > 0 { line_at(text, start - 1).start } else { start };
                done(at, without(from..if last { end } else { end + 1 }), false, Some(line.text))
            }
            ('c', 'c') => cut(start..end, true),
            ('y', 'y') => Step { edit: None, ..done(caret, String::new(), false, Some(line.text)) },
            ('d' | 'c', 'w') => cut(caret..word_end, first == 'c'),
            ('d' | 'c', '$') => cut(caret..end, first == 'c'),
            // As in the terminal, a line start joins the line to the one before it.
            ('d', '0') if caret > start => cut(start..caret, false),
            ('d', '0') => backspace(),
            _ => Step { vim: Vim { pending: None, ..vim.clone() }, ..Step::default() },
        };
    }

    match key {
        'h' => go(back(text, caret)),
        'l' => go(next(text, caret)),
        'k' if start > 0 => column(start - 1),
        'j' if end < text.len() => column(end + 1),
        'k' | 'j' => go(caret),
        'w' => go(word_end),
        'b' => {
            let behind = text[start..caret].trim_end();
            go(start + behind.char_indices().rfind(|(_, letter)| letter.is_whitespace()).map_or(0, |(at, space)| at + space.len_utf8()))
        }
        'e' => go(if word_end > start { back(text, word_end) } else { start }),
        '0' => go(start),
        '^' => go(indent),
        '$' => go(end),
        'G' => go(line_at(text, text.len()).start),
        'i' => insert(caret),
        'I' => insert(indent),
        'a' => insert(after),
        'A' => insert(end),
        'o' => done(end + 1, with(end, "\n"), true, None),
        'O' => done(start, with(start, "\n"), true, None),
        'x' => done(caret, without(caret..next(text, caret)), false, None),
        'X' => backspace(),
        'D' => cut(caret..end, false),
        'C' => cut(caret..end, true),
        'p' => done(after + vim.register.len(), with(after, &vim.register), false, None),
        'P' => done(caret + vim.register.len(), with(caret, &vim.register), false, None),
        'u' => Step { vim: vim.clone(), edit: None, undo: true },
        'J' if end < text.len() => {
            let rest = text[end + 1..].trim_start_matches(|space: char| space.is_whitespace() && space != '\n');
            let space = if end > start && !rest.is_empty() && !rest.starts_with('\n') { " " } else { "" };
            done(caret, format!("{}{space}{rest}", &text[..end]), false, None)
        }
        'J' => go(caret),
        'd' | 'c' | 'y' | 'g' => Step { vim: Vim { pending: Some(key), ..vim.clone() }, ..Step::default() },
        // A key NORMAL mode does not know must not type itself.
        _ => Step { vim: vim.clone(), ..Step::default() },
    }
}
