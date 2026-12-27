//! Long pastes stay out of the way, as in cli/src/tui/editor.rs: more than 3 lines show in the field as one
//! `[Pasted text #1 +12 lines]` tag, and the message carries the text. The tag is ordinary text of the field, so its
//! undo and selection stay the field's; what each tag stands for is kept here, in memory only. Everything that leaves
//! the field (a message, the stored draft, the stash) is written out in full first, so nothing depends on this window.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::rc::Rc;
use std::sync::LazyLock;

use gpui_kit::{App, Global, Keystroke};
use onig::Regex;

use super::markdown::Edit;
use super::tokens::regex;

/// A paste of more lines than this becomes a tag.
const PASTE_LINES: usize = 3;
/// The lines of a paste the box over the field shows.
const PREVIEW_LINES: usize = 6;

/// What the tags of one composer stand for.
pub type Pastes = BTreeMap<String, String>;

static TAG: LazyLock<Regex> = LazyLock::new(|| regex(r"\[Pasted text #([0-9]+) \+[0-9]+ lines\]"));

#[derive(Default)]
struct Composers(HashMap<String, Rc<RefCell<Pastes>>>);

impl Global for Composers {}

/// The pastes of a session's composer. They outlive its field, which comes and goes with the tab.
pub fn pastes_of(session: &str, cx: &mut App) -> Rc<RefCell<Pastes>> {
    cx.default_global::<Composers>().0.entry(session.into()).or_default().clone()
}

/// The lines as Rust counts them: the last line break ends a line and starts none.
fn lines_of(text: &str) -> Vec<&str> {
    text.strip_suffix('\n').unwrap_or(text).split('\n').collect()
}

fn tags(text: &str) -> impl Iterator<Item = Range<usize>> {
    TAG.find_iter(text).map(|(start, end)| start..end)
}

/// The text with what `other` answers in the place of each tag.
fn replace_tags(text: &str, other: impl Fn(&str) -> Option<String>) -> String {
    let (mut next, mut at) = (String::new(), 0);
    for tag in tags(text) {
        let Some(other) = other(&text[tag.clone()]) else { continue };
        next.push_str(&text[at..tag.start]);
        next.push_str(&other);
        at = tag.end;
    }
    next.push_str(&text[at..]);
    next
}

/// The text with every tag written out.
pub fn expand(text: &str, pastes: &Pastes) -> String {
    replace_tags(text, |tag| pastes.get(tag).cloned())
}

/// The stored text of a draft as the field showed it: a paste it holds in full is its tag again.
pub fn fold(text: &str, pastes: &Pastes) -> String {
    pastes.iter().fold(text.to_string(), |folded, (tag, paste)| folded.replace(paste, tag))
}

/// Forgets the pastes of a message that was sent, but the ones a draft still `shown` has.
pub fn drop_sent(sent: &str, pastes: &mut Pastes, shown: &str) {
    for tag in tags(sent) {
        if !shown.contains(&sent[tag.clone()]) {
            pastes.remove(&sent[tag]);
        }
    }
}

/// The text with other characters in the place of each tag: a tag is part of one word, whatever spaces it has.
pub fn mask_tags(text: &str, pastes: &Pastes) -> String {
    replace_tags(text, |tag| pastes.contains_key(tag).then(|| "x".repeat(tag.len())))
}

/// A text with each tag as one character it does not have.
pub struct AsOne {
    pub text: String,
    pub caret: usize,
    tags: Vec<(String, String)>,
}

impl AsOne {
    /// A part of the text with its tags again.
    pub fn whole(&self, part: &str) -> String {
        self.tags.iter().fold(part.to_string(), |whole, (tag, one)| whole.replace(one, tag))
    }
}

/// The text with each tag as one character and the caret in it. None without a tag.
pub fn tags_as_one(text: &str, caret: usize, pastes: &Pastes) -> Option<AsOne> {
    let mut found: Vec<(String, String)> = Vec::new();
    // Private use characters, those the text does not have.
    let mut free = ('\u{e000}'..='\u{f8ff}').filter(|one| !text.contains(*one));
    for tag in tags(text).map(|tag| &text[tag]) {
        if pastes.contains_key(tag) && !found.iter().any(|(known, _)| known == tag) {
            found.push((tag.into(), free.next()?.to_string()));
        }
    }
    if found.is_empty() {
        return None;
    }
    let one = |part: &str| replace_tags(part, |tag| Some(found.iter().find(|(known, _)| known == tag)?.1.clone()));
    let caret = one(&text[..whole_tags(text, caret..caret, pastes).start]).len();
    Some(AsOne { text: one(text), caret, tags: found })
}

/// `range` where it cuts no tag: a caret inside one is after it, and a selection has all of each tag it reaches.
pub fn whole_tags(text: &str, range: Range<usize>, pastes: &Pastes) -> Range<usize> {
    let mut whole = range.clone();
    if pastes.is_empty() {
        return whole;
    }
    for tag in tags(text) {
        if !pastes.contains_key(&text[tag.clone()]) || tag.start >= range.end || tag.end <= range.start {
            continue;
        }
        if range.is_empty() {
            return tag.end..tag.end;
        }
        whole = whole.start.min(tag.start)..whole.end.max(tag.end);
    }
    whole
}

/// A tag for `paste` that no text of this composer uses, its undo steps included.
fn new_tag(shown: &str, paste: &str, pastes: &Pastes) -> String {
    let used = TAG.captures_iter(shown).filter_map(|tag| tag.at(1)?.parse::<u64>().ok()).max().unwrap_or(0);
    let lines = lines_of(paste).len();
    (used + 1..).map(|number| format!("[Pasted text #{number} +{lines} lines]")).find(|tag| !pastes.contains_key(tag)).expect("a number is free")
}

/// The place of the tag the caret is in or next to and what it stands for; with a selection, the tag that holds all of it.
pub fn paste_at<'a>(text: &str, range: &Range<usize>, pastes: &'a Pastes) -> Option<(Range<usize>, &'a str)> {
    if pastes.is_empty() {
        return None;
    }
    tags(text).filter(|tag| tag.start <= range.start && range.end <= tag.end).find_map(|tag| Some((tag.clone(), pastes.get(&text[tag])?.as_str())))
}

/// What a paste writes and over what: a new tag, the text itself where the same paste is pressed again at its tag, or
/// None for a short one, which is the field's own.
pub fn paste_edit(field: &str, selection: Range<usize>, pasted: &str, pastes: &mut Pastes) -> Option<(Range<usize>, String)> {
    let text = pasted.replace("\r\n", "\n").replace('\r', "\n");
    if lines_of(&text).len() <= PASTE_LINES {
        return None;
    }
    if selection.is_empty()
        && let Some((at, _)) = paste_at(field, &selection, pastes).filter(|(_, paste)| *paste == text)
    {
        return Some((at, text));
    }
    let tag = new_tag(field, &text, pastes);
    let over = whole_tags(field, selection, pastes);
    pastes.insert(tag.clone(), text);
    Some((over, tag))
}

/// The box over the field: the first lines of a paste and how many it leaves out.
pub fn preview(text: &str) -> (Vec<&str>, usize) {
    let mut lines = lines_of(text);
    // One hidden line would cost the same row as its "… more" note.
    let shown = if lines.len() > PREVIEW_LINES + 1 { PREVIEW_LINES } else { lines.len() };
    let more = lines.len() - shown;
    lines.truncate(shown);
    (lines, more)
}

/// What a key does at a tag: the edit, and whether the key still goes to the field once the caret is out of the tag, or
/// the selection has all of it.
#[derive(Clone, Debug, PartialEq)]
pub struct AtTag {
    pub edit: Edit,
    pub keep: bool,
}

/// A tag is one character to the arrows, Backspace and Delete, as in the CLI, and nothing is typed inside one: half a
/// tag would stand for nothing. The keys that delete words and lines are in `line_keys`.
pub fn paste_key(key: &Keystroke, text: &str, selection: Range<usize>, pastes: &Pastes) -> Option<AtTag> {
    let held = &key.modifiers;
    // Option types letters of many languages on macOS, as AltGr does elsewhere.
    let letter = types(key).is_some();
    if !letter && (held.control || held.alt || held.platform) {
        return None;
    }
    if !selection.is_empty() {
        let whole = whole_tags(text, selection.clone(), pastes);
        let deletes = matches!(key.key.as_str(), "backspace" | "delete");
        return (whole != selection && (letter || deletes)).then(|| AtTag { edit: Edit { text: text.into(), start: whole.start, end: whole.end }, keep: true });
    }
    let (caret, (at, _)) = (selection.start, paste_at(text, &selection, pastes)?);
    let go = |to, keep| Some(AtTag { edit: Edit::at(text, to), keep });
    match key.key.as_str() {
        "backspace" if caret > at.start => {}
        "delete" if caret < at.end => {}
        "left" if !held.shift && caret > at.start => return go(at.start, false),
        "right" if !held.shift && caret < at.end => return go(at.end, false),
        _ => return if letter && caret > at.start && caret < at.end { go(at.end, true) } else { None },
    }
    Some(AtTag { edit: Edit::at(format!("{}{}", &text[..at.start], &text[at.end..]), at.start), keep: false })
}

/// The character a key types; None for a named key and a shortcut.
pub fn types(key: &Keystroke) -> Option<&str> {
    let held = &key.modifiers;
    if held.platform || (held.control && !held.alt) || matches!(key.key.as_str(), "enter" | "tab" | "escape" | "backspace" | "delete") {
        return None;
    }
    key.key_char.as_deref().filter(|typed| typed.chars().count() == 1 && !typed.chars().any(char::is_control))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONG: &str = "one\ntwo\nthree\nfour";
    const TAG: &str = "[Pasted text #1 +4 lines]";

    fn one() -> Pastes {
        Pastes::from([(TAG.to_string(), LONG.to_string())])
    }

    fn pasted(text: &str, block: &str, pastes: &mut Pastes) -> String {
        let (over, insert) = paste_edit(text, text.len()..text.len(), block, pastes).unwrap();
        format!("{}{insert}{}", &text[..over.start], &text[over.end..])
    }

    fn typed(name: &str) -> Keystroke {
        let key = Keystroke::parse_with_os(name, gpui_kit::OperatingSystem::Mac).unwrap();
        if key.key.chars().count() == 1 && !key.modifiers.control && !key.modifiers.platform { Keystroke { key_char: Some(key.key.clone()), ..key } } else { key }
    }

    #[test]
    fn a_long_paste_is_one_tag_that_is_written_out_in_what_leaves_the_field() {
        let mut pastes = Pastes::new();
        assert_eq!(paste_edit("", 0..0, "one\ntwo\nthree\n", &mut pastes), None);
        let first = pasted("look: ", &LONG.replace('\n', "\r\n"), &mut pastes);
        assert_eq!(first, format!("look: {TAG}"));
        let both = pasted(&format!("{first} "), "a\nb\nc\nd\ne\n", &mut pastes);
        assert_eq!(both, format!("look: {TAG} [Pasted text #2 +5 lines]"));
        assert_eq!(expand(&both, &pastes), format!("look: {LONG} a\nb\nc\nd\ne\n"));
        assert_eq!(expand("[Pasted text #9 +9 lines]", &pastes), "[Pasted text #9 +9 lines]");
    }

    #[test]
    fn the_same_paste_at_its_tag_writes_it_out() {
        let (mut pastes, text) = (one(), format!("x {TAG} y"));
        let end = 2 + TAG.len();
        assert_eq!(paste_edit(&text, end..end, LONG, &mut pastes), Some((2..end, LONG.into())));
        assert_eq!(paste_edit(&text, 0..0, LONG, &mut pastes).unwrap().1, "[Pasted text #2 +4 lines]");
        assert_eq!(paste_edit(&text, 5..5, "a\nb\nc\nd", &mut pastes).unwrap().1, "[Pasted text #3 +4 lines]");
    }

    #[test]
    fn a_sent_message_forgets_its_pastes() {
        let mut pastes = one();
        pastes.insert("[Pasted text #2 +4 lines]".into(), "a\nb\nc\nd".into());
        assert_eq!(fold(&format!("see {LONG} and $& more"), &pastes), format!("see {TAG} and $& more"));
        drop_sent(&format!("see {TAG}"), &mut pastes, "");
        assert_eq!(pastes.keys().collect::<Vec<_>>(), ["[Pasted text #2 +4 lines]"]);
        assert_eq!(pasted("", LONG, &mut pastes), TAG);
        drop_sent(&format!("see {TAG}"), &mut pastes, &format!("again {TAG}"));
        assert!(pastes.contains_key(TAG));
    }

    #[test]
    fn a_selection_that_cuts_a_tag_takes_all_of_it() {
        let (pastes, text) = (one(), format!("ab{TAG}cd"));
        let end = 2 + TAG.len();
        assert_eq!(whole_tags(&text, 1..4, &pastes), 1..end);
        assert_eq!(whole_tags(&text, 6..end + 1, &pastes), 2..end + 1);
        assert_eq!(whole_tags(&text, 6..6, &pastes), end..end);
        for range in [0..2, 2..2, end..end, 2..end] {
            assert_eq!(whole_tags(&text, range.clone(), &pastes), range);
        }
        let key = |name: &str| paste_key(&typed(name), &text, 1..4, &pastes);
        for name in ["backspace", "delete", "x"] {
            assert_eq!(key(name), Some(AtTag { edit: Edit { text: text.clone(), start: 1, end }, keep: true }));
        }
        let polish = Keystroke { key_char: Some("ó".into()), ..Keystroke::parse("alt-o").unwrap() };
        assert_eq!(paste_key(&polish, &text, 1..4, &pastes).unwrap().edit.end, end);
        for name in ["cmd-c", "ctrl-c", "left"] {
            assert_eq!(key(name), None);
        }
    }

    #[test]
    fn a_tag_is_one_character_to_the_arrows_backspace_and_delete() {
        let (pastes, text) = (one(), format!("ab{TAG}cd"));
        let end = 2 + TAG.len();
        let key = |name: &str, at: usize| paste_key(&typed(name), &text, at..at, &pastes).map(|step| (step.edit.text == text, step.edit.start, step.keep));
        assert_eq!(key("backspace", end), Some((false, 2, false)));
        assert_eq!(key("delete", 2), Some((false, 2, false)));
        assert_eq!(key("left", end), Some((true, 2, false)));
        assert_eq!(key("right", 2), Some((true, end, false)));
        assert_eq!(key("x", 5), Some((true, end, true)));
        for (name, at) in [("backspace", 2), ("delete", end), ("x", end), ("x", 2), ("enter", 5), ("shift-left", end)] {
            assert_eq!(key(name, at), None, "{name} {at}");
        }
        assert!(paste_at(&text, &(0..end), &pastes).is_none());
    }

    #[test]
    fn the_box_shows_the_first_six_lines_and_how_many_are_left() {
        let lines: Vec<String> = (1..=12).map(|line| format!("line {line}")).collect();
        assert_eq!(preview(&lines.join("\n")), (lines[..6].iter().map(String::as_str).collect(), 6));
        assert_eq!(preview(&format!("{}\n", lines[..7].join("\n"))), (lines[..7].iter().map(String::as_str).collect(), 0));
    }
}
