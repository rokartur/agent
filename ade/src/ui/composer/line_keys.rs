//! The keys of a terminal line in the message field, as `cli/src/tui/editor.rs` has them. Punctuation belongs to the
//! word, and a word motion never crosses a hard line break. A paste tag is one character of the word it touches, and none
//! of these keys leaves half of one.

use std::ops::Range;

use gpui_kit::Keystroke;

use super::markdown::{Edit, line_at};
use super::pastes::{Pastes, expand, fold, mask_tags, whole_tags};

const MAC: bool = cfg!(target_os = "macos");

/// What a key made of the text, and the text it removed for the kill ring: Ctrl+Y puts it back.
#[derive(Clone, Debug, PartialEq)]
pub struct LineEdit {
    pub edit: Edit,
    pub killed: String,
}

pub fn line_edit(key: &Keystroke, text: &str, selection: Range<usize>, pastes: &Pastes) -> Option<LineEdit> {
    let (held, name) = (&key.modifiers, key.key.as_str());
    let removes = matches!(name, "backspace" | "delete");
    if held.shift && !(removes && (held.alt || held.control)) {
        return None;
    }
    let ctrl = held.control && !held.alt && !held.platform;
    let alt = held.alt && !held.control && !held.platform;
    let cmd = held.platform && !held.control && !held.alt;
    let plain = !held.control && !held.platform && !held.alt;
    if !(ctrl || alt || cmd || plain && matches!(name, "home" | "end")) {
        return None;
    }
    let Range { start, end } = whole_tags(text, selection, pastes);
    let words = mask_tags(text, pastes);
    let line_start = line_at(text, start).start;
    let line_end = line_at(text, end).end();
    let cursor = |at| Some(LineEdit { edit: Edit::at(text, at), killed: String::new() });
    let remove = |range: Range<usize>| Some(LineEdit { edit: Edit::at(format!("{}{}", &text[..range.start], &text[range.end..]), range.start), killed: text[range].into() });
    // Off macOS Ctrl+A selects the whole message, as in every field there.
    if ctrl && !MAC && name == "a" {
        return None;
    }
    if (plain && name == "home") || (cmd && name == "left") || (ctrl && name == "a") {
        return cursor(line_start);
    }
    if (plain && name == "end") || (cmd && name == "right") || (ctrl && name == "e") {
        return cursor(line_end);
    }
    let back = ((ctrl || alt) && name == "left") || (alt && name == "b");
    let forward = ((ctrl || alt) && name == "right") || (alt && name == "f");
    let word_ahead = ((alt || ctrl) && name == "delete") || is_option_key(key, "d", "∂");
    if word_ahead && start != end {
        return remove(start..end);
    }
    if forward || word_ahead {
        let ahead = &words[end..line_end];
        let word = ahead.find(|letter: char| !letter.is_whitespace()).unwrap_or(ahead.len());
        let at = end + ahead[word..].find(char::is_whitespace).map_or(ahead.len(), |space| word + space);
        return if word_ahead { remove(start..at) } else { cursor(at) };
    }
    let word = ((alt || ctrl) && name == "backspace") || (ctrl && matches!(name, "w" | "h"));
    let head = (cmd && name == "backspace") || (ctrl && name == "u");
    let tail = ctrl && name == "k";
    if (word || head || tail) && start != end {
        return remove(start..end);
    }
    if tail {
        return remove(start..line_end);
    }
    if head {
        // At the start of a line it joins the lines, and a line break is no kill.
        return if start == line_start { remove(start.saturating_sub(1)..start).map(|edit| LineEdit { killed: String::new(), ..edit }) } else { remove(line_start..start) };
    }
    if back || word {
        let behind = words[line_start..start].trim_end();
        let at = line_start + behind.char_indices().rfind(|(_, letter)| letter.is_whitespace()).map_or(0, |(at, space)| at + space.len_utf8());
        return if word { remove(at..start) } else { cursor(at) };
    }
    None
}

const KILLS: usize = 32;

/// The removed texts of one field, newest last, as the CLI's editor keeps them: Ctrl+Y writes the newest, then Alt+Y puts
/// the one before it in its place, round and round. A paste is kept written out, because its tag stands for nothing once
/// the message is sent.
#[derive(Default)]
pub struct KillRing {
    ring: Vec<String>,
    /// The text the last yank left, where it wrote and which of the ring: it holds while the field shows exactly that.
    yanked: Option<(String, Range<usize>, usize)>,
}

impl KillRing {
    pub fn push(&mut self, killed: &str, pastes: &Pastes) {
        if killed.is_empty() {
            return;
        }
        self.ring.push(expand(killed, pastes));
        if self.ring.len() > KILLS {
            self.ring.remove(0);
        }
    }

    fn write(&mut self, text: &str, over: Range<usize>, index: usize, pastes: &Pastes) -> Edit {
        let killed = fold(&self.ring[index], pastes);
        let at = over.start + killed.len();
        let text = format!("{}{killed}{}", &text[..over.start], &text[over.end..]);
        self.yanked = Some((text.clone(), over.start..at, index));
        Edit::at(text, at)
    }

    /// Ctrl+Y and Alt+Y. None leaves the key to the field: with nothing removed it is the platform's own (redo, `¥`).
    pub fn key(&mut self, key: &Keystroke, text: &str, selection: Range<usize>, pastes: &Pastes) -> Option<Edit> {
        let held = &key.modifiers;
        if held.control && !held.alt && !held.platform && !held.shift && key.key == "y" {
            let newest = self.ring.len().checked_sub(1)?;
            return Some(self.write(text, whole_tags(text, selection, pastes), newest, pastes));
        }
        if !is_option_key(key, "y", "¥") || self.ring.len() < 2 {
            return None;
        }
        let (_, over, index) = self.yanked.take_if(|(left, ..)| left == text)?;
        let before = if index == 0 { self.ring.len() } else { index } - 1;
        Some(self.write(text, over, before, pastes))
    }
}

/// Option with `letter`, or with Shift too for `Shift+P`, and nothing else. macOS types `symbol` with it on most layouts;
/// where it types a character of the language, as `ó` on the Polish one or `₺` on the Turkish, the character stays text.
pub fn is_option_key(key: &Keystroke, letter: &str, symbol: &str) -> bool {
    let held = &key.modifiers;
    let (shift, letter) = letter.strip_prefix("Shift+").map_or((false, letter), |letter| (true, letter));
    held.alt
        && !held.control
        && !held.platform
        && held.shift == shift
        && key.key.eq_ignore_ascii_case(letter)
        && (!MAC || key.key_char.as_deref().is_none_or(|typed| typed == symbol || typed.eq_ignore_ascii_case(letter)))
}

/// Ctrl+_, which terminals and keyboards also send as Ctrl+Shift+-: the CLI's undo on every system.
pub fn is_undo_key(key: &Keystroke) -> bool {
    let held = &key.modifiers;
    held.control && !held.alt && !held.platform && (key.key == "_" || (held.shift && key.key == "-"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TAG: &str = "[Pasted text #1 +4 lines]";
    const LONG: &str = "one\ntwo\nthree\nfour";

    fn press(key: &str) -> Keystroke {
        Keystroke::parse_with_os(key, gpui_kit::OperatingSystem::Mac).unwrap()
    }

    fn option(letter: &str, types: &str) -> Keystroke {
        Keystroke { key_char: Some(types.into()), ..press(&format!("alt-{letter}")) }
    }

    fn done(text: &str, at: usize, killed: &str) -> Option<LineEdit> {
        Some(LineEdit { edit: Edit::at(text, at), killed: killed.into() })
    }

    #[test]
    fn the_next_word_goes_and_the_end_of_the_line_stops_it() {
        let none = Pastes::new();
        for key in [press("alt-d"), option("d", "∂"), press("alt-delete"), press("ctrl-delete")] {
            assert_eq!(line_edit(&key, "one two\nthree", 3..3, &none), done("one\nthree", 3, " two"));
            assert_eq!(line_edit(&key, "one\ntwo", 3..3, &none), done("one\ntwo", 3, ""));
            assert_eq!(line_edit(&key, "one two", 0..5, &none), done("wo", 0, "one t"));
        }
        // AltGr on Windows is Ctrl+Alt: it types a letter.
        assert_eq!(line_edit(&press("ctrl-alt-d"), "one two", 0..0, &none), None);
        assert_eq!(line_edit(&press("left"), "one two", 3..3, &none), None);
        assert_eq!(line_edit(&press("shift-home"), "one two", 3..3, &none), None);
    }

    #[test]
    fn the_caret_goes_by_words_and_to_the_ends_of_its_line() {
        let none = Pastes::new();
        let caret = |key: &str, at: usize| line_edit(&press(key), "żó one\n two  end", at..at, &none).map(|edit| edit.edit.start);
        assert_eq!(caret("home", 12), Some(9));
        assert_eq!(caret("cmd-right", 2), Some(8));
        assert_eq!(caret("ctrl-e", 9), Some(18));
        assert_eq!(caret("alt-left", 8), Some(5));
        assert_eq!(caret("alt-b", 5), Some(0));
        assert_eq!(caret("ctrl-left", 10), Some(9));
        assert_eq!(caret("alt-f", 9), Some(13));
        assert_eq!(caret("alt-right", 8), Some(8));
    }

    #[test]
    fn a_line_break_joined_by_the_line_kill_is_no_removed_text() {
        assert_eq!(line_edit(&press("ctrl-u"), "a\nb", 2..2, &Pastes::new()), done("ab", 1, ""));
        assert_eq!(line_edit(&press("cmd-backspace"), "a\nbc", 3..3, &Pastes::new()), done("a\nc", 2, "b"));
        assert_eq!(line_edit(&press("ctrl-k"), "abc\nd", 1..1, &Pastes::new()), done("a\nd", 1, "bc"));
    }

    #[test]
    fn the_last_removed_text_comes_back_and_then_the_ones_before_it() {
        let (mut ring, none) = (KillRing::default(), Pastes::new());
        let (yank, older) = (press("ctrl-y"), option("y", "¥"));
        // Nothing was removed: the key is the platform's own.
        assert_eq!(ring.key(&yank, "text", 0..0, &none), None);
        for killed in ["first", "", "second"] {
            ring.push(killed, &none);
        }
        assert_eq!(ring.key(&yank, "a  b", 2..2, &none), Some(Edit::at("a second b", 8)));
        assert_eq!(ring.key(&older, "a second b", 8..8, &none), Some(Edit::at("a first b", 7)));
        assert_eq!(ring.key(&older, "a first b", 7..7, &none), Some(Edit::at("a second b", 8)));
        assert_eq!(ring.key(&older, "edited since", 0..0, &none), None);
    }

    #[test]
    fn a_control_underscore_undoes() {
        for (key, undoes) in [("ctrl-shift-_", true), ("ctrl-_", true), ("ctrl-shift--", true), ("ctrl--", false), ("ctrl-alt-_", false)] {
            assert_eq!(is_undo_key(&press(key)), undoes, "{key}");
        }
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn a_character_of_the_language_stays_text() {
        for (letter, symbol, others) in [("o", "ø", ["ó", "œ"]), ("t", "†", ["₺", "ţ"])] {
            assert!(is_option_key(&option(letter, symbol), letter, symbol));
            assert!(is_option_key(&option(letter, letter), letter, symbol));
            for other in others {
                assert!(!is_option_key(&option(letter, other), letter, symbol));
            }
        }
        assert!(!is_option_key(&press("alt-shift-p"), "p", "π"));
        assert!(is_option_key(&press("alt-shift-p"), "Shift+P", "∏"));
        assert!(!is_option_key(&press("alt-p"), "Shift+P", "∏"));
    }

    #[test]
    fn a_key_that_deletes_or_passes_a_word_takes_a_tag_whole() {
        let pastes = Pastes::from([(TAG.to_string(), LONG.to_string())]);
        let text = format!("Look: {TAG} now");
        let end = 6 + TAG.len();
        let edit = |key: &str, range: Range<usize>| line_edit(&press(key), &text, range, &pastes);
        for key in ["alt-backspace", "alt-shift-backspace", "ctrl-backspace", "ctrl-w"] {
            assert_eq!(edit(key, end..end), done("Look:  now", 6, TAG));
            // From inside the tag, and with half of it selected.
            assert_eq!(edit(key, 12..12).unwrap().edit.text, "Look:  now");
            assert_eq!(edit(key, 12..end + 2).unwrap().edit.text, "Look: ow");
        }
        for key in ["alt-d", "ctrl-delete"] {
            assert_eq!(edit(key, 5..5), done("Look: now", 5, &format!(" {TAG}")));
        }
        assert_eq!(edit("alt-left", end..end).unwrap().edit.start, 6);
        assert_eq!(edit("alt-right", 6..6).unwrap().edit.start, end);
        assert_eq!(edit("ctrl-k", 12..12).unwrap().edit.text, format!("Look: {TAG}"));
        assert_eq!(edit("ctrl-u", 12..12).unwrap().edit.text, " now");
        // Text that only looks like a tag is words.
        assert_eq!(line_edit(&press("ctrl-w"), &text, end..end, &Pastes::new()).unwrap().edit.text, "Look: [Pasted text #1 +4  now");
    }

    #[test]
    fn a_yank_gives_the_tag_while_the_draft_has_the_paste_and_the_text_after() {
        let mut pastes = Pastes::from([(TAG.to_string(), LONG.to_string())]);
        let mut ring = KillRing::default();
        ring.push(&format!("see {TAG}"), &pastes);
        assert_eq!(ring.key(&press("ctrl-y"), &format!("a {TAG}"), 4..4, &pastes).unwrap().text, format!("a {TAG}see {TAG}"));
        pastes.clear();
        assert_eq!(ring.key(&press("ctrl-y"), "", 0..0, &pastes).unwrap().text, format!("see {LONG}"));
    }
}
