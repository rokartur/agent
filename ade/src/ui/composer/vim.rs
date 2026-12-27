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

#[cfg(test)]
mod tests {
    use super::*;

    fn start() -> Vim {
        Vim { normal: true, ..Vim::default() }
    }

    /// Types `keys` in NORMAL mode; `|` marks the caret in the text given and returned.
    fn typed(marked: &str, keys: &str, mut vim: Vim) -> (String, Vim) {
        let mut at = marked.find('|').unwrap();
        let mut text = marked.replacen('|', "", 1);
        for letter in keys.chars() {
            let step = key(&vim, letter, &text, at);
            vim = step.vim;
            if let Some(edit) = step.edit {
                (text, at) = (edit.text, edit.start);
            }
        }
        (format!("{}|{}", &text[..at], &text[at..]), vim)
    }

    #[test]
    fn it_does_what_the_clis_own_test_types() {
        // cli/src/tui/tests/app.rs: vim_mode_toggle_esc_to_normal_and_motions_and_operators
        let text = "alpha beta gamma";
        let escaped = normal(&Vim::default(), text, text.len());
        assert!(escaped.vim.normal);
        assert_eq!(escaped.edit.unwrap().start, text.len() - 1);
        assert_eq!(typed("alpha beta gamm|a", "0dw", start()).0, "| beta gamma");
        let (shown, vim) = typed("alpha beta gamm|a", "dd", start());
        assert_eq!((shown.as_str(), vim.register.as_str()), ("|", text));
        assert_eq!(typed("|", "p", vim).0, "alpha beta gamma|");
    }

    #[test]
    fn the_keys_of_normal_mode() {
        for (before, keys, after) in [
            ("ab|c", "h", "a|bc"),
            ("|abc", "l", "a|bc"),
            ("one\ntw|o", "k", "on|e\ntwo"),
            ("lon|g\na\nlast", "j", "long\na|\nlast"),
            ("|a.b c", "w", "a.b| c"),
            ("a b.c|", "b", "a |b.c"),
            ("|alpha beta", "e", "alph|a beta"),
            ("  on|e", "0", "|  one"),
            ("  on|e", "^", "  |one"),
            ("o|ne\ntwo", "$", "one|\ntwo"),
            ("one\nt|wo", "gg", "|one\ntwo"),
            ("|one\ntwo", "G", "one\n|two"),
            ("a|bc", "x", "a|c"),
            ("a|\nb", "x", "a|b"),
            ("ab|", "x", "ab|"),
            ("a\n|b", "X", "a|b"),
            ("|ab", "X", "|ab"),
            ("a\n|b", "d0", "a|b"),
            ("ab|c", "X", "a|c"),
            ("on|e two\nthree", "D", "on|\nthree"),
            ("one t|wo", "d$", "one t|"),
            ("one t|wo", "d0", "|wo"),
            ("one\nt|wo\nthree", "dd", "one\n|three"),
            ("one\nt|wo", "dd", "|one"),
            ("|\none", "dd", "|one"),
            ("|one\n  two", "J", "|one two"),
            ("o|ne two", "yyP", "oone two|ne two"),
            ("🙂|a", "h", "|🙂a"),
            ("|🙂a", "x", "|a"),
            ("a|b", "dzx", "a|"),
        ] {
            let (shown, vim) = typed(before, keys, start());
            assert_eq!((shown.as_str(), vim.normal, vim.pending), (after, true, None), "{before} {keys}");
        }
    }

    #[test]
    fn the_keys_that_go_on_in_insert() {
        for (before, keys, after) in [
            ("a|b", "i", "a|b"),
            ("  a|b", "I", "  |ab"),
            ("a|b", "a", "ab|"),
            ("|ab\nc", "A", "ab|\nc"),
            ("a|b\nc", "o", "ab\n|\nc"),
            ("a\nb|c", "O", "a\n|\nbc"),
            ("one t|wo", "C", "one t|"),
            ("|one two", "cw", "| two"),
            ("on|e\ntwo", "cc", "|\ntwo"),
            ("one t|wo", "c$", "one t|"),
        ] {
            let (shown, vim) = typed(before, keys, start());
            assert_eq!((shown.as_str(), vim.normal, vim.pending), (after, false, None), "{before} {keys}");
        }
    }

    #[test]
    fn undo_is_the_fields_and_an_unknown_key_types_nothing() {
        assert_eq!(key(&start(), 'u', "a", 0), Step { vim: start(), edit: None, undo: true });
        assert_eq!(key(&start(), 'Z', "a", 0), Step { vim: start(), edit: None, undo: false });
    }

    #[test]
    fn a_paste_tag_is_one_character_and_the_register_keeps_what_it_stands_for() {
        let tag = "[Pasted text #1 +4 lines]";
        let pastes = Pastes::from([(tag.to_string(), "a\nb\nc\nd".to_string())]);
        let text = format!("see {tag} now");
        let press = |letter: char, caret: usize, vim: &Vim| on_tags(&pastes, vim, &text, caret, |vim, text, caret| key(vim, letter, text, caret));
        assert_eq!(press('l', 4, &start()).edit.unwrap().start, 4 + tag.len());
        assert_eq!(press('h', 4 + tag.len(), &start()).edit.unwrap().start, 4);
        assert_eq!(press('x', 4, &start()).edit, Some(Edit::at("see  now", 4)));
        let cut = press('D', 4, &start());
        assert_eq!(cut.edit, Some(Edit::at("see ", 4)));
        assert_eq!(cut.vim.register, "a\nb\nc\nd now");
        assert!(press('p', 0, &Vim { register: "+".into(), ..start() }).edit.unwrap().text.contains(tag));
        // Esc after a tag at the end stands on the tag, not in it.
        assert_eq!(on_tags(&pastes, &Vim::default(), &format!("see {tag}"), 4 + tag.len(), normal).edit.unwrap().start, 4);
        // A tag nobody pasted is text like any other.
        assert_eq!(on_tags(&Pastes::new(), &start(), tag, 0, |vim, text, caret| key(vim, 'x', text, caret)).edit.unwrap().text, tag[1..]);
    }
}
