//! Characters that draw nothing, shown as `U+200B` codes: a zero-width space, a text direction override or a run of
//! Unicode tags can hide a prompt injection or change what code says. Only what the terminal draws and what is copied
//! off the screen carry the codes; the model, the tools and a sent prompt keep the text as it was.

use std::cell::Cell;
use std::fmt::Write;
use unicode_segmentation::UnicodeSegmentation;

/// Set to 0 in a terminal it turns the codes off in the sessions that terminal is attached to.
pub const ENV: &str = "AGENT_SHOW_HIDDEN_CHARACTERS";

/// Around each code, so it gets its own color and ends a link, unlike a `U+200B` somebody typed. Control characters:
/// they measure nothing and are never drawn or copied.
pub const CODE_START: char = '\u{2}';
pub const CODE_END: char = '\u{3}';

/// England, Scotland and Wales: the only flags spelled in tags that terminals draw. Any other tags after a black flag are hidden text.
const TAG_FLAGS: [&str; 3] = [
    "\u{1F3F4}\u{E0067}\u{E0062}\u{E0065}\u{E006E}\u{E0067}\u{E007F}",
    "\u{1F3F4}\u{E0067}\u{E0062}\u{E0073}\u{E0063}\u{E0074}\u{E007F}",
    "\u{1F3F4}\u{E0067}\u{E0062}\u{E0077}\u{E006C}\u{E0073}\u{E007F}",
];

thread_local! {
    static SHOWN: Cell<bool> = const { Cell::new(true) };
}

/// Turns the codes on or off for this thread's frames; true when that changes them.
pub fn set_shown(shown: bool) -> bool {
    SHOWN.replace(shown) != shown
}

/// What a thread that draws rows for this one passes to its own `set_shown`.
pub fn are_shown() -> bool {
    SHOWN.get()
}

pub fn opted_out(env: impl Fn(&str) -> Option<String>) -> bool {
    env(ENV).is_some_and(|value| matches!(value.trim().to_ascii_lowercase().as_str(), "0" | "false" | "off" | "no"))
}

/// `text` with a code in place of each hidden character, or None when it has nothing to look at.
pub fn reveal(text: &str) -> Option<String> {
    if text.is_ascii() || !SHOWN.get() || !text.chars().any(invisible) {
        return None;
    }
    let mut out = String::with_capacity(text.len() * 2);
    for (at, c) in text.char_indices() {
        if hidden(text, at, c) {
            write!(out, "{CODE_START}U+{:04X}{CODE_END}", c as u32).expect("a String takes every write");
        } else {
            out.push(c);
        }
    }
    Some(out)
}

/// `text` with the codes, for output that does not go through a frame.
pub fn visible(text: String) -> String {
    reveal(&text).map_or(text, |shown| shown.replace([CODE_START, CODE_END], ""))
}

/// `text` in the steps the cursor takes: graphemes, and each hidden character on its own, so it can be deleted alone; true for the hidden ones.
pub fn steps(text: &str) -> Vec<(&str, bool)> {
    let looked_at = !text.is_ascii() && SHOWN.get();
    let mut steps = Vec::new();
    for (start, grapheme) in text.grapheme_indices(true) {
        let mut rest = start;
        if looked_at && grapheme.chars().any(invisible) {
            for (at, c) in grapheme.char_indices().map(|(at, c)| (start + at, c)).filter(|&(at, c)| hidden(text, at, c)) {
                steps.extend([(&text[rest..at], false), (&text[at..at + c.len_utf8()], true)]);
                rest = at + c.len_utf8();
            }
        }
        steps.push((&text[rest..start + grapheme.len()], false));
    }
    steps.retain(|(step, _)| !step.is_empty());
    steps
}

/// Whether `c`, at byte `at` of `text`, draws nothing and changes nothing next to it either. Writing that needs such a
/// character keeps it: joiners in emoji and in Arabic or Indic words, variation selectors after what they vary, flags.
/// Direction marks (U+200E, U+200F, U+061C) always show: terminals draw text in its stored order, so they do nothing
/// there, while in an editor or a browser they can reorder what a line of code seems to say.
fn hidden(text: &str, at: usize, c: char) -> bool {
    if !invisible(c) {
        return false;
    }
    let end = at + c.len_utf8();
    // The cursor marker may stand between a character and its neighbor.
    let before = text[..at].chars().rev().find(|c| !c.is_control()).unwrap_or(' ');
    let after = text[end..].chars().find(|c| !c.is_control()).unwrap_or(' ');
    let needed = match c {
        // One joiner between two characters is spelling, a run of them is not.
        '\u{200C}' | '\u{200D}' if [before, after].iter().any(|c| matches!(c, '\u{200C}' | '\u{200D}')) => false,
        '\u{200C}' => joins(before) || joins(after),
        '\u{200D}' => joins(before) || joins(after) || joins_emoji(text, at, end),
        '\u{FE0E}' | '\u{FE0F}' => emoji(before) || (matches!(before, '0'..='9' | '#' | '*') && after == '\u{20E3}'),
        '\u{FE00}'..='\u{FE0D}' => varies(before),
        '\u{E0100}'..='\u{E01EF}' => han(before),
        '\u{180B}'..='\u{180F}' => matches!(before, '\u{1807}' | '\u{180A}' | '\u{1820}'..='\u{18AA}'),
        // Hangul fillers stand in for the missing part of an old Korean syllable.
        '\u{115F}' => matches!(after, '\u{1161}'..='\u{11A7}'),
        '\u{1160}' => matches!(before, '\u{1100}'..='\u{115E}'),
        '\u{E0020}'..='\u{E007F}' => TAG_FLAGS.iter().any(|flag| (1..=6).any(|tag| at.checked_sub(4 * tag).and_then(|start| text.get(start..)).is_some_and(|text| text.starts_with(flag)))),
        _ => false,
    };
    !needed
}

/// Characters Unicode lets a font leave out, plus the line separators and annotation marks terminals also draw as nothing.
fn invisible(c: char) -> bool {
    matches!(
        c,
        '\u{AD}'
            | '\u{34F}'
            | '\u{61C}'
            | '\u{115F}'..='\u{1160}'
            | '\u{17B4}'..='\u{17B5}'
            | '\u{180B}'..='\u{180F}'
            | '\u{200B}'..='\u{200F}'
            | '\u{2028}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}'
            | '\u{3164}'
            | '\u{FE00}'..='\u{FE0F}'
            | '\u{FEFF}'
            | '\u{FFA0}'
            | '\u{FFF0}'..='\u{FFFB}'
            | '\u{1BCA0}'..='\u{1BCA3}'
            | '\u{1D173}'..='\u{1D17A}'
            | '\u{E0000}'..='\u{E0FFF}'
    )
}

/// Letters whose shape a zero-width joiner or non-joiner changes: Arabic and its relatives, Indic, Myanmar, Khmer, Mongolian and the like.
fn joins(c: char) -> bool {
    matches!(
        c,
        '\u{620}'..='\u{DFF}'
            | '\u{1000}'..='\u{109F}'
            | '\u{1780}'..='\u{18AF}'
            | '\u{1900}'..='\u{1C4F}'
            | '\u{A800}'..='\u{ABFF}'
            | '\u{FB50}'..='\u{FDFF}'
            | '\u{FE70}'..='\u{FEFE}'
            | '\u{10A00}'..='\u{11FFF}'
            | '\u{1E900}'..='\u{1E95F}'
    ) && !invisible(c)
}

/// Whether the joiner at `at..end` makes one emoji of the ones around it, as in 👩‍💻: a grapheme then runs across it.
fn joins_emoji(text: &str, at: usize, end: usize) -> bool {
    // The emoji before may carry a skin tone or a variation selector.
    let start = text[..at].char_indices().rev().take(2).last().map_or(at, |(start, _)| start);
    let stop = end + text[end..].chars().next().map_or(0, char::len_utf8);
    stop > end && !text[start..stop].grapheme_indices(true).any(|(cut, _)| start + cut == end)
}

/// Characters with a text and an emoji form, digits aside.
fn emoji(c: char) -> bool {
    matches!(c, '©' | '®' | '‼' | '⁉' | '\u{2100}'..='\u{2BFF}' | '〰' | '〽' | '㊗' | '㊙' | '\u{1F000}'..='\u{1FAFF}')
}

/// Characters with standard variants other than emoji: math signs, CJK, Myanmar and Phags-pa letters, hieroglyphs.
fn varies(c: char) -> bool {
    matches!(c, '\u{1000}'..='\u{109F}' | '\u{2200}'..='\u{22FF}' | '\u{2A00}'..='\u{2AFF}' | '\u{3001}'..='\u{303F}' | '\u{A840}'..='\u{A877}' | '\u{AA60}'..='\u{AA7F}' | '\u{FF01}'..='\u{FF1F}' | '\u{13000}'..='\u{1345F}')
        || han(c)
}

fn han(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '\u{20000}'..='\u{3FFFD}')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(text: &str) -> String {
        visible(text.into())
    }

    #[test]
    fn characters_that_draw_nothing_show_as_codes() {
        for (text, codes) in [
            ("a\u{200B}b", "aU+200Bb"),
            ("\u{FEFF}fn main", "U+FEFFfn main"),
            ("/*\u{202E} } \u{2066}if admin\u{2069}*/", "/*U+202E } U+2066if adminU+2069*/"),
            ("ok\u{E0041}\u{E0001}", "okU+E0041U+E0001"),
            ("soft\u{AD}hyphen", "softU+00ADhyphen"),
            ("x\u{2060}y\u{2028}z\u{3164}", "xU+2060yU+2028zU+3164"),
            ("ab\u{200D}c\u{200C}d", "abU+200DcU+200Cd"),
            ("a\u{FE0F}1\u{FE0F} \u{FE0F}", "aU+FE0F1U+FE0F U+FE0F"),
        ] {
            assert_eq!(shown(text), codes);
        }
        for text in ["", "plain\ttext\r\n", "zażółć → 日本語 ąę", "\u{A0}\u{3000}"] {
            assert_eq!(shown(text), text);
        }
    }

    #[test]
    fn emoji_keep_the_characters_that_build_them() {
        let emoji = ["👨‍👩‍👧‍👦", "👩‍💻", "👩🏽‍💻", "❤️‍🔥", "👁️‍🗨️", "🏳️‍🌈", "🏴‍☠️", "🧑‍🤝‍🧑", "🐈‍⬛", "☀️ ☎︎ ℹ️ ©️ Ⓜ️ 🅰️", "1️⃣#️⃣*️⃣", "🇵🇱", "🏴󠁧󠁢󠁥󠁮󠁧󠁿🏴󠁧󠁢󠁳󠁣󠁴󠁿🏴󠁧󠁢󠁷󠁬󠁳󠁿"];
        for text in emoji {
            assert_eq!(shown(text), text);
        }
        // What only looks like part of an emoji still shows.
        assert_eq!(shown("👩\u{200D} \u{200D}💻"), "👩U+200D U+200D💻");
        assert_eq!(shown("😀\u{FE0F}\u{FE0F}\u{E0100}"), "😀\u{FE0F}U+FE0FU+E0100");
        assert_eq!(shown("\u{1F3F4}\u{E0067}\u{E0062}\u{E007F}"), "\u{1F3F4}U+E0067U+E0062U+E007F");
        assert_eq!(shown(&format!("{}\u{E0067}", TAG_FLAGS[0])), format!("{}U+E0067", TAG_FLAGS[0]));
    }

    #[test]
    fn scripts_keep_the_joiners_and_variants_they_are_written_with() {
        let words = ["می‌خواهم", "۲۰‌ساله CPU‌ها", "ه‍ ", "क्‍ष क्‌ष", "ശ്രീ അവന്‍ ", "ශ්‍රී", "ᠠ᠋ᠨ᠎ᠠ", "葛\u{E0100}城", "≨\u{FE00}"];
        for text in words {
            assert_eq!(shown(text), text);
        }
        assert_eq!(shown("می\u{200C}\u{200C}خ"), "میU+200CU+200Cخ");
        assert_eq!(shown("א\u{200F}!"), "אU+200F!");
    }

    #[test]
    fn a_hidden_character_is_a_step_of_its_own_and_an_emoji_one_step() {
        assert_eq!(steps("a\u{200D}b\u{200B}👩‍💻\u{E0041}"), [("a", false), ("\u{200D}", true), ("b", false), ("\u{200B}", true), ("👩‍💻", false), ("\u{E0041}", true)]);
        set_shown(false);
        assert_eq!(steps("a\u{200D}b"), [("a\u{200D}", false), ("b", false)]);
        assert_eq!(shown("a\u{200B}b"), "a\u{200B}b");
        set_shown(true);
    }

    #[test]
    fn the_environment_turns_the_codes_off() {
        for (value, off) in [(Some("0"), true), (Some(" False "), true), (Some("1"), false), (None, false)] {
            assert_eq!(opted_out(|name| value.filter(|_| name == ENV).map(String::from)), off, "{value:?}");
        }
    }
}
