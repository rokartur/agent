//! The keys CodeMirror gives an editor and the kit's editor lacks: whole lines move, copy, go and turn into comments, and
//! a word grows into all its copies. Each works out what changes in the text; the editor carries it out.

use std::ops::Range;

use gpui_kit::component::input::EditorState;
use gpui_kit::{App, Context, Keystroke, Window};
use unicode_segmentation::UnicodeSegmentation as _;

/// A selected piece of the text, and whether the caret is at its start.
type Selection = (Range<usize>, bool);

/// Edits in the text as it is, in order and apart from each other, and the selections after them, the active one first.
#[derive(Debug, Default, PartialEq, Eq)]
struct Change {
    edits: Vec<(Range<usize>, String)>,
    selections: Vec<Selection>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    MoveLine {
        down: bool,
    },
    CopyLine {
        down: bool,
    },
    BlankLine,
    DeleteLine,
    SelectLine,
    Comment,
    NextSame,
    AllSame,
    Bracket,
    /// The start or the end of the text.
    Edge {
        end: bool,
        extend: bool,
    },
}

/// `mac` is a Mac's keyboard; there Ctrl+L selects the line, elsewhere Alt+L.
pub fn key(keystroke: &Keystroke, mac: bool, cx: &App) -> Option<Key> {
    let held = &keystroke.modifiers;
    let main = held.secondary(cx);
    Some(match (keystroke.key.as_str(), main, held.shift, held.alt) {
        (key @ ("up" | "down"), false, false, true) if !held.control => Key::MoveLine { down: key == "down" },
        (key @ ("up" | "down"), false, true, true) if !held.control => Key::CopyLine { down: key == "down" },
        ("enter", true, false, false) => Key::BlankLine,
        ("k", true, true, false) => Key::DeleteLine,
        ("l", true, true, false) => Key::AllSame,
        ("l", false, false, alt) if if mac { held.control && !alt } else { alt && !held.control } => Key::SelectLine,
        ("/", true, _, false) => Key::Comment,
        ("d", true, false, false) => Key::NextSame,
        ("\\" | "|", true, true, false) => Key::Bracket,
        (key @ ("home" | "end"), true, extend, false) => Key::Edge { end: key == "end", extend },
        _ => return None,
    })
}

/// Does what the key asks for, if there is anything to do.
pub fn press(key: Key, language: &str, editor: &mut EditorState, window: &mut Window, cx: &mut Context<EditorState>) {
    let text = editor.value();
    let selections = editor.selections();
    let change = match key {
        Key::MoveLine { down } => move_line(&text, &selections, down),
        Key::CopyLine { down } => copy_line(&text, &selections, down),
        Key::BlankLine => blank_line(&text, &selections),
        Key::DeleteLine => delete_line(&text, &selections),
        Key::SelectLine => Some(select_line(&text, &selections)),
        Key::Comment => comment(&text, &selections, language),
        Key::NextSame => next_same(&text, &selections),
        Key::AllSame => all_same(&text, &selections),
        Key::Bracket => bracket(&text, &selections),
        Key::Edge { end, extend } => Some(edge(&text, &selections, end, extend)),
    };
    let Some(change) = change else { return };
    if change.edits.is_empty() {
        editor.set_selections(change.selections, cx);
    } else {
        // One step to undo, whatever number of lines it was.
        editor.begin_undo_group();
        for (range, text) in change.edits.into_iter().rev() {
            editor.set_selected_range(range, cx);
            editor.replace(text, window, cx);
        }
        editor.set_selections(change.selections, cx);
        editor.end_undo_group();
    }
    cx.notify();
}

/// The line `at` is in, without its end.
pub(super) fn line(text: &str, at: usize) -> Range<usize> {
    text[..at].rfind('\n').map_or(0, |end| end + 1)..text[at..].find('\n').map_or(text.len(), |end| at + end)
}

/// The lines of the selections, those that meet as one. One that ends at the start of a line leaves that line out.
fn blocks(text: &str, selections: &[Selection]) -> Vec<Range<usize>> {
    let mut ranges: Vec<Range<usize>> = selections.iter().map(|(range, _)| range.clone()).collect();
    ranges.sort_by_key(|range| range.start);
    let mut blocks: Vec<Range<usize>> = Vec::new();
    for range in ranges {
        let mut end = line(text, range.end);
        if !range.is_empty() && range.end == end.start {
            end = line(text, range.end - 1);
        }
        let start = line(text, range.start).start;
        match blocks.last_mut() {
            Some(last) if last.end + 1 >= start => last.end = last.end.max(end.end),
            _ => blocks.push(start..end.end),
        }
    }
    blocks
}

/// Where a place in the text is after the edits. `after` puts it behind what was written right there.
fn moved(at: usize, edits: &[(Range<usize>, String)], after: bool) -> usize {
    let mut shift = 0isize;
    for (range, text) in edits {
        if range.start > at || range.start == at && !(after && range.is_empty()) {
            break;
        }
        if range.end > at {
            return (range.start as isize + shift) as usize + if after { text.len() } else { 0 };
        }
        shift += text.len() as isize - range.len() as isize;
    }
    (at as isize + shift) as usize
}

fn all_moved(edits: Vec<(Range<usize>, String)>, selections: &[Selection], after: bool) -> Option<Change> {
    let selections = selections.iter().map(|(range, reversed)| (moved(range.start, &edits, after)..moved(range.end, &edits, after), *reversed)).collect();
    (!edits.is_empty()).then_some(Change { edits, selections })
}

fn move_line(text: &str, selections: &[Selection], down: bool) -> Option<Change> {
    let mut edits = Vec::new();
    let mut after = selections.to_vec();
    for block in blocks(text, selections) {
        if if down { block.end == text.len() } else { block.start == 0 } {
            continue;
        }
        let other = line(text, if down { block.end + 1 } else { block.start - 1 });
        let size = other.len() + 1;
        if down {
            edits.push((block.start..block.start, format!("{}\n", &text[other.clone()])));
            edits.push((block.end..other.end, String::new()));
        } else {
            edits.push((other.start..block.start, String::new()));
            edits.push((block.end..block.end, format!("\n{}", &text[other])));
        }
        for ((range, _), (now, _)) in selections.iter().zip(&mut after) {
            // The end may be the start of the line below the block, which stays in the text's bounds.
            if range.start >= block.start && range.start <= block.end {
                let place = |at: usize| if down { (at + size).min(text.len()) } else { at - size };
                *now = place(range.start)..place(range.end);
            }
        }
    }
    (!edits.is_empty()).then_some(Change { edits, selections: after })
}

fn copy_line(text: &str, selections: &[Selection], down: bool) -> Option<Change> {
    let edits = blocks(text, selections).into_iter().map(|block| if down { (block.start..block.start, format!("{}\n", &text[block])) } else { (block.end..block.end, format!("\n{}", &text[block])) });
    all_moved(edits.collect(), selections, down)
}

fn delete_line(text: &str, selections: &[Selection]) -> Option<Change> {
    let edits = blocks(text, selections).into_iter().filter_map(|block| {
        let (start, end) = if block.start > 0 { (block.start - 1, block.end) } else { (0, (block.end + 1).min(text.len())) };
        (start < end).then(|| (start..end, String::new()))
    });
    // The caret goes to the same letter of the line below, which then comes up.
    let below = |(range, reversed): &Selection| {
        let head = if *reversed { range.start } else { range.end };
        let here = line(text, head);
        let letters = text[here.start..head].graphemes(true).count();
        let next = if here.end == text.len() { here.end..here.end } else { line(text, here.end + 1) };
        let at = next.start + text[next].graphemes(true).take(letters).map(str::len).sum::<usize>();
        (at..at, false)
    };
    let carets: Vec<Selection> = selections.iter().map(below).collect();
    all_moved(edits.collect(), &carets, false)
}

/// A new line under each caret's own, with its indent.
fn blank_line(text: &str, selections: &[Selection]) -> Option<Change> {
    let mut lines: Vec<(Range<usize>, bool)> = selections.iter().enumerate().map(|(at, (range, _))| (line(text, range.end), at == 0)).collect();
    lines.sort_by_key(|(line, active)| (line.start, !active));
    lines.dedup_by_key(|(line, _)| line.start);
    let edits: Vec<_> = lines.iter().map(|(line, _)| (line.end..line.end, format!("\n{}", &text[line.start..line.start + indent(&text[line.clone()])]))).collect();
    let mut carets: Vec<_> = lines.iter().map(|(line, active)| (*active, moved(line.end, &edits, true))).collect();
    carets.sort_by_key(|(active, _)| !active);
    let selections = carets.into_iter().map(|(_, at)| (at..at, false)).collect();
    Some(Change { edits, selections })
}

fn select_line(text: &str, selections: &[Selection]) -> Change {
    Change { edits: Vec::new(), selections: blocks(text, selections).into_iter().map(|block| (block.start..(block.end + 1).min(text.len()), false)).collect() }
}

fn edge(text: &str, selections: &[Selection], end: bool, extend: bool) -> Change {
    let to = if end { text.len() } else { 0 };
    let kept = selections.first().filter(|_| extend).map(|(range, reversed)| if *reversed { range.end } else { range.start });
    let from = kept.unwrap_or(to);
    Change { edits: Vec::new(), selections: vec![(from.min(to)..from.max(to), to < from)] }
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// How a language marks a comment: up to the end of the line, or from one mark to the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Marks {
    Line(&'static str),
    Around(&'static str, &'static str),
}

fn marks(language: &str) -> Option<Marks> {
    Some(match language {
        "js" | "mjs" | "cjs" | "jsx" | "ts" | "mts" | "cts" | "tsx" | "c" | "h" | "ino" | "cpp" | "c++" | "cc" | "cxx" | "hpp" | "h++" | "hh" | "hxx" | "cs" | "java" | "kt" | "kts" | "swift"
        | "go" | "rs" | "php" | "scala" | "dart" | "groovy" | "gradle" | "jenkinsfile" | "sass" | "scss" | "less" | "styl" | "proto" | "d" | "m" | "mm" | "zig" | "glsl" | "vert" | "frag" | "v"
        | "sv" | "svh" | "json5" | "jsonc" | "fs" | "pas" => Marks::Line("//"),
        "sh" | "bash" | "zsh" | "fish" | "ksh" | "pkgbuild" | "py" | "pyw" | "bzl" | "bazel" | "build" | "rb" | "gemfile" | "rakefile" | "jbuilder" | "podspec" | "yaml" | "yml" | "toml"
        | "dockerfile" | "containerfile" | "makefile" | "mk" | "cmake" | "pl" | "pm" | "r" | "ps1" | "psd1" | "psm1" | "jl" | "nix" | "conf" | "properties" | "ini" | "in" | "tcl" | "ex" | "exs"
        | "coffee" | "cr" | "graphql" | "gql" | "tf" | "hcl" | "gitignore" | "dockerignore" | "editorconfig" | "env" => Marks::Line("#"),
        "sql" | "lua" | "hs" | "elm" | "vhd" | "vhdl" | "ada" => Marks::Line("--"),
        "clj" | "cljs" | "cljc" | "edn" | "lisp" | "el" | "cl" | "scm" | "ss" | "rkt" | "asm" | "s" | "wat" | "wast" => Marks::Line(";"),
        "tex" | "ltx" | "sty" | "cls" | "erl" | "hrl" => Marks::Line("%"),
        "vb" | "vbs" | "bas" => Marks::Line("'"),
        "css" => Marks::Around("/*", "*/"),
        "ml" | "mli" => Marks::Around("(*", "*)"),
        "html" | "htm" | "xhtml" | "xml" | "xsl" | "xsd" | "svg" | "plist" | "vue" | "svelte" | "astro" | "md" | "markdown" | "mkd" | "handlebars" | "hbs" => Marks::Around("<!--", "-->"),
        _ => return None,
    })
}

fn comment(text: &str, selections: &[Selection], language: &str) -> Option<Change> {
    match marks(language)? {
        Marks::Line(mark) => comment_lines(text, selections, mark),
        Marks::Around(open, close) => comment_around(text, selections, open, close),
    }
}

fn comment_lines(text: &str, selections: &[Selection], mark: &str) -> Option<Change> {
    struct Line {
        start: usize,
        indent: usize,
        /// Where the mark goes: as deep as the shallowest line of its selection.
        depth: usize,
        empty: bool,
        single: bool,
        marked: bool,
    }
    let mut ranges: Vec<Range<usize>> = selections.iter().map(|(range, _)| range.clone()).collect();
    ranges.sort_by_key(|range| range.start);
    let mut lines: Vec<Line> = Vec::new();
    for range in ranges {
        let first = lines.len();
        let mut at = range.start;
        while at <= range.end {
            let here = line(text, at);
            at = here.end + 1;
            if lines.last().is_some_and(|last| here.start <= last.start) || !range.is_empty() && range.end <= here.start {
                continue;
            }
            let words = &text[here.clone()];
            let indent = indent(words);
            lines.push(Line { start: here.start, indent, depth: indent, empty: indent == words.len(), single: false, marked: words[indent..].starts_with(mark) });
        }
        if let Some(depth) = lines[first..].iter().filter(|line| !line.empty).map(|line| line.indent).min() {
            lines[first..].iter_mut().filter(|line| !line.empty).for_each(|line| line.depth = depth);
        }
        if let [only] = &mut lines[first..] {
            only.single = true;
        }
    }
    if lines.iter().any(|line| !line.marked && (!line.empty || line.single)) {
        let edits = lines.iter().filter(|line| line.single || !line.empty).map(|line| (line.start + line.depth..line.start + line.depth, format!("{mark} "))).collect();
        return all_moved(edits, selections, true);
    }
    let edits = lines.iter().filter(|line| line.marked).map(|line| {
        let start = line.start + line.indent;
        let end = start + mark.len();
        (start..end + usize::from(text[end..].starts_with(' ')), String::new())
    });
    all_moved(edits.collect(), selections, false)
}

fn comment_around(text: &str, selections: &[Selection], open: &str, close: &str) -> Option<Change> {
    let blocks: Vec<Range<usize>> = blocks(text, selections).into_iter().map(|block| block.start + indent(&text[line(text, block.start)])..block.end).collect();
    let marked = blocks.iter().map(|block| {
        let words = text[block.clone()].trim_end();
        let inside = words.strip_prefix(open)?.strip_suffix(close)?;
        let (from, to) = (block.start + open.len(), block.start + words.len() - close.len());
        let blank = usize::from(inside.starts_with(char::is_whitespace));
        let tail = usize::from(inside.len() > blank && inside.ends_with(char::is_whitespace));
        Some([(block.start..from + blank, String::new()), (to - tail..to + close.len(), String::new())])
    });
    let marked: Vec<_> = marked.collect();
    if marked.iter().all(Option::is_some) {
        return all_moved(marked.into_iter().flatten().flatten().collect(), selections, false);
    }
    let edits: Vec<_> = blocks
        .iter()
        .zip(&marked)
        .filter(|(_, marked)| marked.is_none())
        .flat_map(|(block, _)| [(block.start..block.start, format!("{open} ")), (block.end..block.end, format!(" {close}"))])
        .collect();
    // A caret at the end of the line stays before the closing mark.
    let place = |at: usize| {
        let ends = blocks.iter().any(|block| block.end == at && block.start != at);
        moved(at, &edits, !ends)
    };
    let selections = selections.iter().map(|(range, reversed)| (place(range.start)..place(range.end), *reversed)).collect();
    Some(Change { edits, selections })
}

fn in_word(letter: char) -> bool {
    letter.is_alphanumeric() || letter == '_'
}

/// The word around a place, or right before or after it.
fn word(text: &str, at: usize) -> Range<usize> {
    let start = at - text[..at].chars().rev().take_while(|letter| in_word(*letter)).map(char::len_utf8).sum::<usize>();
    start..at + text[at..].chars().take_while(|letter| in_word(*letter)).map(char::len_utf8).sum::<usize>()
}

/// A bare caret takes its word first; then each press adds the next place with the same text, from the start again at the
/// end. A whole word only finds whole words.
fn next_same(text: &str, selections: &[Selection]) -> Option<Change> {
    if selections.iter().any(|(range, _)| range.is_empty()) {
        let words: Vec<Selection> = selections.iter().map(|(range, reversed)| if range.is_empty() { (word(text, range.start), false) } else { (range.clone(), *reversed) }).collect();
        return (words != selections).then_some(Change { edits: Vec::new(), selections: words });
    }
    let (active, _) = selections.first()?;
    let wanted = &text[active.clone()];
    if selections.iter().any(|(range, _)| &text[range.clone()] != wanted) {
        return None;
    }
    let whole = word(text, active.end) == *active;
    let from = selections.iter().map(|(range, _)| range.end).max()?;
    let fits = |start: usize| !whole || word(text, start) == (start..start + wanted.len());
    let free = |start: usize| selections.iter().all(|(range, _)| range.start != start);
    let next = text[from..].match_indices(wanted).map(|(at, _)| from + at).find(|at| fits(*at));
    let next = next.or_else(|| text[..from].match_indices(wanted).map(|(at, _)| at).find(|at| free(*at) && fits(*at)))?;
    // The new one is the active one, so that it scrolls into sight.
    let selections = std::iter::once((next..next + wanted.len(), false)).chain(selections.iter().cloned()).collect();
    Some(Change { edits: Vec::new(), selections })
}

fn all_same(text: &str, selections: &[Selection]) -> Option<Change> {
    let [(only, _)] = selections else { return None };
    if only.is_empty() {
        return None;
    }
    let mut same: Vec<Selection> = text.match_indices(&text[only.clone()]).map(|(at, found)| (at..at + found.len(), false)).take(1001).collect();
    if same.len() > 1000 {
        return None;
    }
    same.sort_by_key(|(range, _)| range.start != only.start);
    Some(Change { edits: Vec::new(), selections: same })
}

/// The caret jumps to the other bracket of the pair it touches.
fn bracket(text: &str, selections: &[Selection]) -> Option<Change> {
    const PAIRS: [(char, char); 3] = [('(', ')'), ('[', ']'), ('{', '}')];
    let other = |at: usize| {
        let before = text[..at].chars().next_back().map(|letter| (letter, at - letter.len_utf8()));
        let next = text[at..].chars().next().map(|letter| (letter, at));
        let closes = |letter: char| PAIRS.iter().any(|(_, close)| *close == letter);
        // The pair that ends here comes first, then the one that starts here, then those the caret is just inside of.
        [(before, true), (next, false), (before, false), (next, true)].into_iter().find_map(|(found, closing)| {
            let (letter, place) = found.filter(|(letter, _)| closes(*letter) == closing)?;
            let (open, close) = PAIRS.into_iter().find(|(open, close)| [*open, *close].contains(&letter))?;
            let mut depth = 0;
            let mut ends = |found: char| {
                depth += i32::from(found == open) - i32::from(found == close);
                depth == 0
            };
            // From outside of the pair it lands outside, from inside inside.
            if closing {
                text[..=place].char_indices().rev().find(|(_, found)| ends(*found)).map(|(start, _)| start + usize::from(place == at))
            } else {
                text[place..].char_indices().find(|(_, found)| ends(*found)).map(|(end, _)| place + end + usize::from(place == at))
            }
        })
    };
    let carets: Vec<Option<usize>> = selections.iter().map(|(range, reversed)| other(if *reversed { range.start } else { range.end })).collect();
    if carets.iter().all(Option::is_none) {
        return None;
    }
    let selections = carets.into_iter().zip(selections).map(|(at, was)| at.map_or_else(|| was.clone(), |at| (at..at, false))).collect();
    Some(Change { edits: Vec::new(), selections })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `|` is a caret, `<…>` a selection with the caret at its end; the first is the active one.
    fn read(marked: &str) -> (String, Vec<Selection>) {
        let (mut text, mut selections, mut start) = (String::new(), Vec::new(), 0);
        for letter in marked.chars() {
            match letter {
                '|' => selections.push((text.len()..text.len(), false)),
                '<' => start = text.len(),
                '>' => selections.push((start..text.len(), false)),
                _ => text.push(letter),
            }
        }
        (text, selections)
    }

    fn after(marked: &str, press: impl Fn(&str, &[Selection]) -> Option<Change>) -> Option<String> {
        let (mut text, selections) = read(marked);
        let mut change = press(&text, &selections)?;
        for (range, new) in change.edits.into_iter().rev() {
            text.replace_range(range, &new);
        }
        change.selections.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
        for (range, _) in change.selections {
            if range.is_empty() {
                text.insert(range.start, '|');
            } else {
                text.insert(range.end, '>');
                text.insert(range.start, '<');
            }
        }
        Some(text)
    }

    #[test]
    fn lines_move_and_their_selection_goes_along() {
        let down = |marked| after(marked, |text, selections| move_line(text, selections, true));
        let up = |marked| after(marked, |text, selections| move_line(text, selections, false));
        assert_eq!(down("o|ne\ntwo\nthree").unwrap(), "two\no|ne\nthree");
        assert_eq!(up("one\ntwo\nthr|ee").unwrap(), "one\nthr|ee\ntwo");
        assert_eq!(down("<one\ntw>o\nthree").unwrap(), "three\n<one\ntw>o");
        // The line a selection only touches with its end stays.
        assert_eq!(up("zero\n<one\n>two").unwrap(), "<one\n>zero\ntwo");
        assert_eq!((down("one\ntw|o"), up("on|e\ntwo")), (None, None));
    }

    #[test]
    fn copied_lines_leave_the_caret_in_the_one_the_arrow_points_at() {
        assert_eq!(after("a|b\nc", |text, selections| copy_line(text, selections, true)).unwrap(), "ab\na|b\nc");
        assert_eq!(after("a|b\nc", |text, selections| copy_line(text, selections, false)).unwrap(), "a|b\nab\nc");
        assert_eq!(after("ab|", |text, selections| copy_line(text, selections, false)).unwrap(), "ab|\nab");
    }

    #[test]
    fn a_deleted_line_hands_its_caret_to_the_next() {
        assert_eq!(after("one\ntw|o\nthree", delete_line).unwrap(), "one\nth|ree");
        assert_eq!(after("on|e\ntwo", delete_line).unwrap(), "tw|o");
        assert_eq!(after("one\ntw|o", delete_line).unwrap(), "one|");
        assert_eq!(after("on|e", delete_line).unwrap(), "|");
        assert_eq!(after("|", delete_line), None);
    }

    #[test]
    fn a_blank_line_goes_under_with_the_indent() {
        assert_eq!(after("  a|b\nc", blank_line).unwrap(), "  ab\n  |\nc");
        assert_eq!(after("|a\nb|", blank_line).unwrap(), "a\n|\nb\n|");
        assert_eq!(after("a|b\nc", |text, selections| Some(select_line(text, selections))).unwrap(), "<ab\n>c");
    }

    #[test]
    fn the_caret_goes_to_an_edge_of_the_text_and_can_select_the_way() {
        let edge = |marked, end, extend| after(marked, |text, selections| Some(edge(text, selections, end, extend))).unwrap();
        assert_eq!((edge("a\nb|\nc", false, false), edge("a\n<b>\nc", true, false)), ("|a\nb\nc".into(), "a\nb\nc|".into()));
        assert_eq!((edge("a\nb|\nc", false, true), edge("a\n<b>\nc", true, true)), ("<a\nb>\nc".into(), "a\n<b\nc>".into()));
        assert_eq!(super::edge("ab", &[(1..1, false)], false, true).selections, [(0..1, true)]);
    }

    #[test]
    fn comments_go_on_and_off() {
        let toggled = |marked, language: &str| after(marked, |text, selections| comment(text, selections, language));
        assert_eq!(toggled("  a|b", "rs").unwrap(), "  // a|b");
        assert_eq!(toggled("  // a|b", "rs").unwrap(), "  a|b");
        // The marks stand in one column, an empty line gets none, and one plain line is enough to mark all.
        assert_eq!(toggled("<  a\n\n    b>", "py").unwrap(), "<  # a\n\n  #   b>");
        assert_eq!(toggled("<#a\nb>", "py").unwrap(), "# <#a\n# b>");
        assert_eq!(toggled("|", "py").unwrap(), "# |");
        assert_eq!(toggled("  p|", "html").unwrap(), "  <!-- p| -->");
        assert_eq!(toggled("  a|b", "css").unwrap(), "  /* a|b */");
        assert_eq!(toggled("  /* a|b */", "css").unwrap(), "  a|b");
        assert_eq!(toggled("ab|", "css").unwrap(), "/* ab| */");
        assert_eq!(toggled("a|b", "txt"), None);
    }

    #[test]
    fn a_word_grows_into_its_copies() {
        assert_eq!(after("a na|me names name", next_same).unwrap(), "a <name> names name");
        assert_eq!(after("a <name> names name", next_same).unwrap(), "a <name> names <name>");
        assert_eq!(after("a <name> names <name>", next_same), None);
        assert_eq!(after("name <name>", next_same).unwrap(), "<name> <name>");
        // A piece of a word finds pieces of words.
        assert_eq!(after("<na>me names", next_same).unwrap(), "<na>me <na>mes");
        assert_eq!(after("a - |", next_same), None);
        assert_eq!(after("ab <ab> abc", all_same).unwrap(), "<ab> <ab> <ab>c");
    }

    #[test]
    fn the_caret_jumps_between_brackets() {
        assert_eq!(after("f|(a[1], (b))", bracket).unwrap(), "f(a[1], (b))|");
        assert_eq!(after("f(a[1], (b))|", bracket).unwrap(), "f|(a[1], (b))");
        assert_eq!(after("(|[a])", bracket).unwrap(), "([a]|)");
        assert_eq!((after("(|a)", bracket).unwrap(), after("(a|)", bracket).unwrap()), ("(a|)".into(), "(|a)".into()));
        assert_eq!((after("f|", bracket), after("(|", bracket)), (None, None));
    }

    #[gpui_kit::test]
    fn the_keys_are_codemirrors(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            let os = cx.platform_info().os;
            let key = |stroke: &'static str| super::key(&Keystroke::parse_with_os(stroke, os).unwrap(), cfg!(target_os = "macos"), cx);
            assert_eq!(key("alt-up"), Some(Key::MoveLine { down: false }));
            assert_eq!(key("shift-alt-down"), Some(Key::CopyLine { down: true }));
            assert_eq!([key("secondary-/"), key("secondary-d"), key(if cfg!(target_os = "macos") { "ctrl-l" } else { "alt-l" })], [Some(Key::Comment), Some(Key::NextSame), Some(Key::SelectLine)]);
            assert_eq!([key("up"), key("secondary-alt-up"), key("d"), key("secondary-shift-d")], [None; 4]);
        });
    }
}
