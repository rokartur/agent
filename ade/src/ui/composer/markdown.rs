//! Markdown in the composer. The field holds the Markdown itself, so the agent gets exactly what was typed: these
//! functions only say how a key edits that text, and how its pieces are styled. After T3 Code's
//! `ComposerPromptEditorTiptap.tsx` and `composer-code-languages.ts` at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
//! Copyright (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use std::ops::Range;
use std::sync::LazyLock;

use onig::Regex;

use super::tokens::{Fence, Line, MentionKind, fences, lines_of, mention_ranges, regex, scan_mentions, search};

/// A new value for the field with its selection.
#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    pub text: String,
    pub start: usize,
    pub end: usize,
}

impl Edit {
    pub fn at(text: impl Into<String>, caret: usize) -> Edit {
        Edit { text: text.into(), start: caret, end: caret }
    }
}

pub fn line_at(text: &str, position: usize) -> Line<'_> {
    let start = text[..position].rfind('\n').map_or(0, |at| at + 1);
    let end = text[position..].find('\n').map_or(text.len(), |at| position + at);
    Line { start, text: &text[start..end] }
}

fn is_blank(text: &str) -> bool {
    text.trim().is_empty()
}

/// The fenced block the caret is in, its fences included.
pub fn fence_at(text: &str, caret: usize) -> Option<Fence> {
    fences(text).into_iter().find(|fence| caret >= fence.start && caret <= fence.end)
}

/// The sign of a list item at the start of `line` with its indentation, `- ` or `12. `: where each ends.
fn list_sign(line: &str) -> Option<(usize, usize)> {
    let rest = line.trim_start();
    let indent = line.len() - rest.len();
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let sign = match (digits, rest.as_bytes().get(digits)?) {
        (0, b'-' | b'*' | b'+') => 1,
        (1..=9, b'.' | b')') => digits + 1,
        _ => return None,
    };
    Some((indent, indent + sign))
}

/// The marker of a list item or quote line, the marker its next line starts with, and the item's indentation.
fn block_marker(line: &str) -> Option<(usize, String, &str)> {
    if let Some((indent, sign)) = list_sign(line).filter(|(_, sign)| line[*sign..].starts_with(' ')) {
        let (space, mark) = (&line[..indent], &line[indent..sign]);
        let rest = &line.as_bytes()[sign + 1..];
        if mark.len() == 1 && rest.len() >= 4 && rest[0] == b'[' && matches!(rest[1], b' ' | b'x' | b'X') && rest[2] == b']' && rest[3] == b' ' {
            return Some((sign + 5, format!("{space}{mark} [ ] "), space));
        }
        let next = match mark[..mark.len() - 1].parse::<u64>() {
            Ok(number) => format!("{space}{}{} ", number + 1, &mark[mark.len() - 1..]),
            Err(_) => line[..sign + 1].to_string(),
        };
        return Some((sign + 1, next, space));
    }
    let quote = quote_mark(line, &[' '])?;
    Some((quote, line[..quote].to_string(), ""))
}

/// Where the quote signs at the start of a line end, each with one of `spaces` after it.
fn quote_mark(line: &str, spaces: &[char]) -> Option<usize> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    let mut at = indent;
    while line[at..].starts_with('>') {
        at += 1;
        at += usize::from(line[at..].starts_with(spaces));
    }
    (indent <= 3 && at > indent).then_some(at)
}

/// A new line typed in a list item or a quote: the next item with its marker (the next number, an unchecked task), the
/// rest of the line moved into it. From an empty item it leaves the list, a nested one moving out a level first. None
/// where a plain new line is right: outside a list, in the marker itself, in a code block.
pub fn continue_block(text: &str, start: usize, end: usize) -> Option<Edit> {
    if fence_at(text, start).is_some() {
        return None;
    }
    let line = line_at(text, start);
    let (marker, next, indent) = block_marker(line.text).filter(|(marker, ..)| start - line.start >= *marker)?;
    if is_blank(&line.text[marker..]) {
        if indent.is_empty() {
            return Some(Edit::at(format!("{}{}", &text[..line.start], &text[line.end()..]), line.start));
        }
        let cut = if indent.starts_with('\t') { 1 } else { indent.chars().take(2).map(char::len_utf8).sum() };
        return Some(Edit::at(format!("{}{}", &text[..line.start], &text[line.start + cut..]), start - cut));
    }
    let caret = start + 1 + next.len();
    Some(Edit::at(format!("{}\n{next}{}", &text[..start], text[end..].trim_start_matches([' ', '\t'])), caret))
}

const INDENT: &str = "  ";

/// Tab and Shift+Tab over the selected lines: in a code block they indent by two spaces and always stay in the field;
/// in a list they nest the items, and answer None when there is nothing to move, so Tab can leave the field.
pub fn indent_lines(text: &str, start: usize, end: usize, outdent: bool) -> Option<Edit> {
    let first = line_at(text, start).start;
    // A selection that ends at the start of a line does not take that line.
    let last = line_at(text, if end > start && text[..end].ends_with('\n') { end - 1 } else { end }).end();
    let lines: Vec<Line> = lines_of(&text[first..last]).map(|line| Line { start: line.start + first, ..line }).collect();
    let fence = fence_at(text, start);
    let in_code = fence.as_ref().is_some_and(|fence| first >= fence.body.start && last <= fence.body.end && fence.open_end < first);
    if !in_code && (fence.is_some() || !lines.iter().all(|line| list_sign(line.text).is_some_and(|(_, sign)| line.text[sign..].starts_with(' ')))) {
        return None;
    }
    // Where each line changes, and by how much.
    let mut changes: Vec<(usize, usize)> = Vec::new();
    for line in &lines {
        if !outdent {
            // Blank lines of a wider selection stay blank.
            if !is_blank(line.text) || lines.len() == 1 {
                changes.push((line.start, INDENT.len()));
            }
            continue;
        }
        let removed = if line.text.starts_with('\t') { 1 } else { line.text.bytes().take(2).take_while(|byte| *byte == b' ').count() };
        if removed > 0 {
            changes.push((line.start, removed));
        }
    }
    if changes.is_empty() {
        return in_code.then(|| Edit { text: text.into(), start, end });
    }
    let (mut next, mut at) = (String::new(), 0);
    for (place, size) in &changes {
        next.push_str(&text[at..*place]);
        if outdent {
            at = place + size;
        } else {
            next.push_str(INDENT);
            at = *place;
        }
    }
    next.push_str(&text[at..]);
    let moved = |position: usize, sticks: bool| {
        let mut result = position;
        for (place, size) in &changes {
            if !outdent {
                result += if position > *place || (position == *place && !sticks) { *size } else { 0 };
            } else {
                result -= position.saturating_sub(*place).min(*size);
            }
        }
        result
    };
    // The start of a selection that begins a line stays there, so the selection still covers the whole line.
    Some(Edit { text: next, start: moved(start, start != end), end: moved(end, false) })
}

/// T3 Code's `SURROUND_CLOSE`: the characters that wrap a selection instead of replacing it.
const SURROUND: [(&str, &str); 11] = [("(", ")"), ("[", "]"), ("{", "}"), ("'", "'"), ("\"", "\""), ("“", "”"), ("`", "`"), ("<", ">"), ("«", "»"), ("*", "*"), ("_", "_")];

/// A typed opening character around the selection, which stays selected. None across a mention, as in T3 Code.
pub fn surround(text: &str, start: usize, end: usize, typed: &str) -> Option<Edit> {
    let (_, closer) = SURROUND.iter().find(|(opener, _)| *opener == typed).filter(|_| start != end)?;
    if mention_ranges(text, None).iter().any(|mention| mention.range.start < end && mention.range.end > start) {
        return None;
    }
    Some(Edit { text: format!("{}{typed}{}{closer}{}", &text[..start], &text[start..end], &text[end..]), start: start + typed.len(), end: end + typed.len() })
}

/// Enter at a fenced block, none of which sends the prompt: after an opening fence it opens the block and adds the
/// closing fence; inside it keeps the line's indentation; after two blank lines at the end of the block, or after a
/// closing fence, it leaves the block. None outside a block and with a selection.
pub fn enter_at_fence(text: &str, start: usize, end: usize) -> Option<Edit> {
    if start != end {
        return None;
    }
    let all = fences(text);
    let index = all.iter().position(|fence| start >= fence.start && start <= fence.end)?;
    let fence = &all[index];
    let line = line_at(text, start);
    let at_line_end = is_blank(&text[start..line.end()]);

    if line.start == fence.start {
        if !at_line_end || start < fence.info_start {
            return None;
        }
        let opened = format!("{}\n{}", &text[..line.end()], fence.indent);
        // A fence typed above other text closes at once, so that text stays outside the block.
        let closing = if fence.close.is_some() { String::new() } else { format!("\n{}{}", fence.indent, fence.marker) };
        return Some(Edit::at(format!("{opened}{closing}{}", &text[line.end()..]), opened.len()));
    }

    if fence.close.as_ref().is_some_and(|close| close.start == line.start) {
        if !at_line_end {
            return None;
        }
        // The editor added a closing fence when the block opened. One typed by hand above it closes the block first and
        // leaves the added one opening a block of its own: that one goes.
        let dangling = all.get(index + 1).filter(|added| added.close.is_none() && added.start == fence.end + 1 && added.info.is_empty() && added.marker[..1] == fence.marker[..1]);
        let rest = dangling.map_or(line.end(), |added| added.open_end);
        return Some(Edit::at(format!("{}\n{}", &text[..line.end()], &text[rest..]), line.end() + 1));
    }

    let previous = (line.start > fence.body.start).then(|| line_at(text, line.start - 1));
    if let Some(previous) = previous.filter(|previous| is_blank(line.text) && is_blank(previous.text) && is_blank(&text[line.end().min(fence.body.end)..fence.body.end])) {
        let kept = &text[..fence.open_end.max(previous.start.saturating_sub(1))];
        let closed = format!("{kept}\n{}{}\n", fence.indent, fence.marker);
        let after = fence.close.as_ref().map_or("", |close| &text[close.end..]);
        return Some(Edit::at(format!("{closed}{}", after.strip_prefix('\n').unwrap_or(after)), closed.len()));
    }
    let indent = &line.text[..line.text.len() - line.text.trim_start_matches([' ', '\t']).len()];
    Some(Edit::at(format!("{}\n{indent}{}", &text[..start], &text[start..]), start + 1 + indent.len()))
}

/// The smallest replacement that turns `before` into `after`, so the field's undo history takes an edit as one typed
/// change: the range of `before` it replaces and what goes there.
pub fn diff_edit<'a>(before: &str, after: &'a str) -> Option<(Range<usize>, &'a str)> {
    if before == after {
        return None;
    }
    let max = before.len().min(after.len());
    let mut prefix = before.bytes().zip(after.bytes()).take_while(|(a, b)| a == b).count();
    // Never half of a character.
    while !before.is_char_boundary(prefix) || !after.is_char_boundary(prefix) {
        prefix -= 1;
    }
    let mut suffix = before.bytes().rev().zip(after.bytes().rev()).take(max - prefix).take_while(|(a, b)| a == b).count();
    while !before.is_char_boundary(before.len() - suffix) || !after.is_char_boundary(after.len() - suffix) {
        suffix -= 1;
    }
    Some((prefix..before.len() - suffix, &after[prefix..after.len() - suffix]))
}

/// T3 Code's `CODE_BLOCK_LANGUAGES`: an id and its label.
pub const CODE_LANGUAGES: [(&str, &str); 43] = [
    ("", "Plain text"),
    ("asm", "Assembly"),
    ("bash", "Bash"),
    ("c", "C"),
    ("cpp", "C++"),
    ("csharp", "C#"),
    ("css", "CSS"),
    ("dart", "Dart"),
    ("diff", "Diff"),
    ("dockerfile", "Dockerfile"),
    ("elixir", "Elixir"),
    ("go", "Go"),
    ("graphql", "GraphQL"),
    ("haskell", "Haskell"),
    ("html", "HTML"),
    ("java", "Java"),
    ("javascript", "JavaScript"),
    ("json", "JSON"),
    ("jsx", "JSX"),
    ("kotlin", "Kotlin"),
    ("lua", "Lua"),
    ("markdown", "Markdown"),
    ("php", "PHP"),
    ("powershell", "PowerShell"),
    ("python", "Python"),
    ("r", "R"),
    ("ruby", "Ruby"),
    ("rust", "Rust"),
    ("scala", "Scala"),
    ("scss", "SCSS"),
    ("sql", "SQL"),
    ("svelte", "Svelte"),
    ("swift", "Swift"),
    ("systemverilog", "SystemVerilog"),
    ("toml", "TOML"),
    ("tsx", "TSX"),
    ("typescript", "TypeScript"),
    ("verilog", "Verilog"),
    ("vhdl", "VHDL"),
    ("vue", "Vue"),
    ("xml", "XML"),
    ("yaml", "YAML"),
    ("zig", "Zig"),
];

const LANGUAGE_ALIASES: [(&str, &str); 19] = [
    ("assembly", "asm"),
    ("cs", "csharp"),
    ("c#", "csharp"),
    ("c++", "cpp"),
    ("js", "javascript"),
    ("md", "markdown"),
    ("plaintext", ""),
    ("py", "python"),
    ("rb", "ruby"),
    ("rs", "rust"),
    ("s", "asm"),
    ("sh", "bash"),
    ("shell", "bash"),
    ("sv", "systemverilog"),
    ("system-verilog", "systemverilog"),
    ("text", ""),
    ("ts", "typescript"),
    ("txt", ""),
    ("yml", "yaml"),
];

/// The language an info string names: its first word.
pub fn language_of_info(info: &str) -> &str {
    info.split_whitespace().next().unwrap_or_default()
}

/// The place of `language` in `CODE_LANGUAGES`.
pub fn code_language(language: &str) -> Option<usize> {
    let key = language.to_lowercase();
    let id = LANGUAGE_ALIASES.iter().find(|(alias, _)| *alias == key).map_or(key.as_str(), |(_, id)| id);
    CODE_LANGUAGES.iter().position(|(known, _)| *known == id)
}

/// The language as the picker names it; one it does not know stays as typed.
pub fn code_language_label(language: &str) -> &str {
    code_language(language).map_or(language, |at| CODE_LANGUAGES[at].1)
}

/// The languages whose name or id holds `query`, the one an alias (`ts`, `yml`) names first.
pub fn filter_code_languages(query: &str) -> Vec<(&'static str, &'static str)> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return CODE_LANGUAGES.to_vec();
    }
    let aliased = code_language(&needle);
    let matches = CODE_LANGUAGES.iter().enumerate().filter(|(at, (id, label))| Some(*at) != aliased && (label.to_lowercase().contains(&needle) || id.contains(&needle)));
    aliased.map(|at| CODE_LANGUAGES[at]).into_iter().chain(matches.map(|(_, language)| *language)).collect()
}

/// The block's opening fence with `language` in place of its first word, the rest of the info string kept. Plain text
/// (`""`) clears the language, unless more follows that would then be read as one.
pub fn set_fence_language(text: &str, caret: usize, language: &str) -> Option<Edit> {
    let fence = fence_at(text, caret)?;
    let rest = &fence.info[language_of_info(&fence.info).len()..];
    let info = match (language, is_blank(rest)) {
        ("", true) => String::new(),
        ("", false) => format!("text{rest}"),
        _ => format!("{language}{rest}"),
    };
    let moved = if caret >= fence.info_end() { caret - fence.info.len() + info.len() } else { caret.min(fence.info_start + info.len()) };
    Some(Edit::at(format!("{}{info}{}", &text[..fence.info_start], &text[fence.info_end()..]), moved))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    Heading,
    Quote,
    Marker,
    Task,
    TaskDone,
    Rule,
    Fence,
    CodeBlock,
    Code,
    Strong,
    Em,
    Strike,
    Link,
    Url,
    Mention(MentionKind),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub range: Range<usize>,
    /// What a mention names.
    pub value: String,
}

// One alternative per inline style, the leftmost match wins; emphasis opens before and closes after a non-space.
static INLINE: LazyLock<Regex> = LazyLock::new(|| {
    regex(concat!(
        r"(`+)(?!`)[^\n]*?[^`\n]\1(?!`)|\*\*(?=\S)[^\n]*?\S\*\*|__(?=\S)[^\n]*?\S__(?![\p{L}\p{N}])|~~(?=\S)[^\n]*?\S~~",
        r"|\*(?=[^\s*])[^\n*]*?[^\s*]\*(?!\*)|_(?=[^\s_])[^\n_]*?[^\s_]_(?![\p{L}\p{N}_])|\[[^\]\n]+\]\([^)\s]+\)|https?://[^\s<>]+"
    ))
});

fn inline_kind(found: &str) -> TokenKind {
    match found.as_bytes() {
        [b'`', ..] => TokenKind::Code,
        [b'*', b'*', ..] | [b'_', b'_', ..] => TokenKind::Strong,
        [b'~', ..] => TokenKind::Strike,
        [b'[', ..] => TokenKind::Link,
        [b'h', ..] => TokenKind::Url,
        _ => TokenKind::Em,
    }
}

/// Three or more of one of `-*_`, with spaces between them alone.
fn is_rule(line: &str) -> bool {
    let rest = line.trim_start_matches(' ');
    let Some(mark) = rest.chars().next().filter(|mark| "-*_".contains(*mark)) else { return false };
    line.len() - rest.len() <= 3 && rest.chars().all(|c| c == mark || c == ' ' || c == '\t') && rest.matches(mark).count() >= 3
}

fn is_heading(line: &str) -> bool {
    let rest = line.trim_start_matches(' ');
    let title = rest.trim_start_matches('#');
    let signs = rest.len() - title.len();
    line.len() - rest.len() <= 3 && (1..=6).contains(&signs) && title.starts_with([' ', '\t']) && !is_blank(title)
}

struct Tokens<'a> {
    text: &'a str,
    found: Vec<Token>,
}

impl Tokens<'_> {
    fn push(&mut self, kind: TokenKind, range: Range<usize>) {
        if !range.is_empty() {
            self.found.push(Token { kind, range, value: String::new() });
        }
    }

    /// Mentions of a stretch with no Markdown in it, which `first` starts the line of.
    fn plain(&mut self, range: Range<usize>, first: usize) {
        let before = self.text[first..range.start].chars().next_back();
        let glued = before.is_some_and(|before| !before.is_whitespace() && !"([{\"'".contains(before));
        for mention in scan_mentions(&self.text[range.clone()], range.start) {
            if mention.range.start != range.start || !glued {
                self.found.push(Token { kind: TokenKind::Mention(mention.kind), range: mention.range, value: mention.value });
            }
        }
    }

    fn inline(&mut self, range: Range<usize>) {
        let piece = &self.text[range.clone()];
        let (mut from, mut at) = (0, 0);
        while let Some(found) = search(&INLINE, piece, at).and_then(|groups| groups[0].clone()) {
            let mut text = &piece[found.clone()];
            // An underscore inside a word (`snake_case`) is not emphasis.
            if text.starts_with('_') && piece[..found.start].chars().next_back().is_some_and(char::is_alphanumeric) {
                at = found.start + 1;
                continue;
            }
            let kind = inline_kind(text);
            if kind == TokenKind::Url {
                text = text.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '}', '\'', '"']);
            }
            self.plain(range.start + from..range.start + found.start, range.start);
            from = found.start + text.len();
            self.push(kind, range.start + found.start..range.start + from);
            at = from;
        }
        self.plain(range.start + from..range.end, range.start);
    }

    fn prose_line(&mut self, line: Line) {
        if is_rule(line.text) {
            return self.push(TokenKind::Rule, line.start..line.end());
        }
        if is_heading(line.text) {
            return self.push(TokenKind::Heading, line.start..line.end());
        }
        let mut at = quote_mark(line.text, &[' ', '\t']).unwrap_or(0);
        self.push(TokenKind::Quote, line.start..line.start + at);
        if let Some((indent, sign)) = list_sign(&line.text[at..]).filter(|(_, sign)| line.text[at + sign..].starts_with([' ', '\t'])) {
            self.push(TokenKind::Marker, line.start + at + indent..line.start + at + sign + 1);
            at += sign + 1;
            if let [b'[', mark @ (b' ' | b'x' | b'X'), b']', b' ' | b'\t', ..] = line.text.as_bytes()[at..] {
                self.push(if mark == b' ' { TokenKind::Task } else { TokenKind::TaskDone }, line.start + at..line.start + at + 4);
                at += 4;
            }
        }
        self.inline(line.start + at..line.end());
    }

    fn lines(&mut self, range: Range<usize>, mut each: impl FnMut(&mut Self, Line)) {
        let text = self.text;
        for line in lines_of(&text[range.clone()]) {
            each(self, Line { start: line.start + range.start, text: line.text });
        }
    }
}

/// The styled pieces of the text, in order; what lies between them is plain.
pub fn tokenize(text: &str) -> Vec<Token> {
    let mut tokens = Tokens { text, found: Vec::new() };
    let mut at = 0;
    for fence in fences(text) {
        tokens.lines(at..fence.start, Tokens::prose_line);
        tokens.push(TokenKind::Fence, fence.start..fence.open_end);
        let body = fence.open_end..fence.close.as_ref().map_or(text.len(), |close| close.start);
        tokens.lines(body, |tokens, line| tokens.push(TokenKind::CodeBlock, line.start..line.end()));
        if let Some(close) = fence.close {
            tokens.push(TokenKind::Fence, close);
        }
        at = fence.end;
    }
    tokens.lines(at..text.len(), Tokens::prose_line);
    tokens.found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn next(text: &str) -> Option<(String, usize)> {
        same(continue_block(text, text.len(), text.len()))
    }

    /// The text and the caret of an edit that selects nothing.
    fn same(edit: Option<Edit>) -> Option<(String, usize)> {
        edit.map(|edit| {
            assert_eq!(edit.start, edit.end);
            (edit.text, edit.start)
        })
    }

    fn some(text: &str, caret: usize) -> Option<(String, usize)> {
        Some((text.into(), caret))
    }

    #[test]
    fn a_new_line_in_a_list_starts_the_next_item() {
        for (before, after) in [
            ("- one", "- one\n- "),
            ("* one", "* one\n* "),
            ("1. one", "1. one\n2. "),
            ("9) nine", "9) nine\n10) "),
            ("  - a", "  - a\n  - "),
            ("- [x] done", "- [x] done\n- [ ] "),
            ("> quote", "> quote\n> "),
        ] {
            assert_eq!(next(before), some(after, after.len()));
        }
        // The rest of a split item goes with the new one.
        assert_eq!(same(continue_block("- one two", 5, 5)), some("- one\n- two", 8));
        assert_eq!(same(continue_block("- one two", 5, 9)), some("- one\n- ", 8));
    }

    #[test]
    fn an_empty_item_ends_the_list_and_a_nested_one_moves_out_first() {
        assert_eq!(next("- one\n- "), some("- one\n", 6));
        assert_eq!(next("- a\n  - "), some("- a\n- ", 6));
        assert_eq!(next("> "), some("", 0));
        assert_eq!(next("- [ ] "), some("", 0));
        for plain in ["plain", "-not a list", "```\n- in code"] {
            assert_eq!(next(plain), None);
        }
        assert_eq!(continue_block("- one", 1, 1), None);
    }

    fn edit(text: &str, start: usize, end: usize) -> Option<Edit> {
        Some(Edit { text: text.into(), start, end })
    }

    #[test]
    fn tab_nests_list_items_and_shift_tab_moves_them_back() {
        assert_eq!(indent_lines("- a\n- b", 7, 7, false), edit("- a\n  - b", 9, 9));
        assert_eq!(indent_lines("- a\n  - b", 9, 9, true), edit("- a\n- b", 7, 7));
        assert_eq!(indent_lines("- a\n\t- b", 8, 8, true), edit("- a\n- b", 7, 7));
        assert_eq!(indent_lines("- a\n- b\n- c", 5, 11, false), edit("- a\n  - b\n  - c", 7, 15));
        assert_eq!(indent_lines("- a", 3, 3, true), None);
        assert_eq!(indent_lines("plain", 5, 5, false), None);
        assert_eq!(indent_lines("- a\nplain", 2, 9, false), None);
    }

    #[test]
    fn in_a_code_block_tab_indents_the_lines_and_never_leaves_the_field() {
        let code = "```\nfoo\nbar\n```";
        assert_eq!(indent_lines(code, 4, 11, false), edit("```\n  foo\n  bar\n```", 4, 15));
        assert_eq!(indent_lines("```\n  foo\n  bar\n```", 6, 15, true), edit(code, 4, 11));
        assert_eq!(indent_lines(code, 5, 5, true), edit(code, 5, 5));
        assert_eq!(indent_lines(code, 5, 5, false), edit("```\n  foo\nbar\n```", 7, 7));
    }

    #[test]
    fn a_typed_opening_character_wraps_the_selection_and_keeps_it() {
        for (typed, wrapped) in [("*", "say *hello*"), ("(", "say (hello)"), ("`", "say `hello`"), ("<", "say <hello>")] {
            assert_eq!(surround("say hello", 4, 9, typed), edit(wrapped, 5, 10));
        }
        assert_eq!(surround("say hello", 4, 4, "*"), None);
        assert_eq!(surround("say hello", 4, 9, "a"), None);
        // Across a mention.
        assert_eq!(surround("see @src/a.ts now", 4, 13, "*"), None);
        assert_eq!(surround("see @src/a.ts now", 0, 6, "("), None);
    }

    #[test]
    fn the_block_around_the_caret_is_found_with_its_language() {
        let text = "a\n```ts\nx\n```\nb";
        let found = |text: &str, caret| fence_at(text, caret).map(|fence| (fence.info.clone(), fence.info_start, fence.close.is_some()));
        assert_eq!(found(text, 8), Some(("ts".into(), 5, true)));
        assert_eq!(found(text, 3), Some(("ts".into(), 5, true)));
        assert_eq!((found(text, 0), found(text, text.len())), (None, None));
        assert_eq!(found("~~~\nx", 4), Some((String::new(), 3, false)));
        assert_eq!(found("```js title=a\nx", 15), Some(("js title=a".into(), 3, false)));
        // A shorter or another fence closes nothing.
        assert!(!found("````\n```\nx", 9).unwrap().2);
        assert!(!found("```\n~~~\nx", 8).unwrap().2);
    }

    #[test]
    fn enter_opens_a_block_goes_on_in_it_and_leaves_it() {
        let enter = |text: &str, at| same(enter_at_fence(text, at, at));
        for (text, at, after, caret) in [
            ("```ts", 5, "```ts\n\n```", 6),
            ("```\nafter", 3, "```\n\n```\nafter", 4),
            ("  ```", 5, "  ```\n  \n  ```", 8),
            ("```\n  foo\n```", 9, "```\n  foo\n  \n```", 12),
            ("```\ncode", 8, "```\ncode\n", 9),
            ("```\na\n\n\nb\n```", 6, "```\na\n\n\n\nb\n```", 7),
            ("```\ncode\n```", 12, "```\ncode\n```\n", 13),
            // A closing fence typed above the one the editor added takes its place.
            ("```\ncode\n```\n```", 12, "```\ncode\n```\n", 13),
            ("```\ncode\n```\n```\nafter", 12, "```\ncode\n```\n\nafter", 13),
            // Two blank lines leave the block.
            ("```\ncode\n\n\n```", 10, "```\ncode\n```\n", 13),
            ("```\ncode\n\n", 10, "```\ncode\n```\n", 13),
            ("```\ncode\n\n\n```\nafter", 10, "```\ncode\n```\nafter", 13),
        ] {
            assert_eq!(enter(text, at), some(after, caret), "{text:?}");
        }
        assert_eq!(enter("plain", 5), None);
        assert_eq!(enter("```\ncode\n```\nafter", 18), None);
        assert_eq!(enter_at_fence("```\ncode\n```", 4, 8), None);
    }

    #[test]
    fn a_picked_language_replaces_only_the_first_word_of_the_info() {
        assert_eq!(same(set_fence_language("```ts\nx\n```", 7, "python")), some("```python\nx\n```", 11));
        assert_eq!(same(set_fence_language("```\nx\n```", 4, "rust")), some("```rust\nx\n```", 8));
        assert_eq!(same(set_fence_language("```ts\nx\n```", 7, "")), some("```\nx\n```", 5));
        assert_eq!(set_fence_language("```ts title=\"a\"\nx", 17, "python").unwrap().text, "```python title=\"a\"\nx");
        assert_eq!(set_fence_language("```ts title=\"a\"\nx", 17, "").unwrap().text, "```text title=\"a\"\nx");
        assert_eq!(set_fence_language("plain", 2, "rust"), None);
    }

    #[test]
    fn languages_are_found_by_their_aliases() {
        assert_eq!(["ts", "PY", "", "nim"].map(code_language_label), ["TypeScript", "Python", "Plain text", "nim"]);
        assert_eq!(filter_code_languages("ts").iter().map(|(id, _)| *id).collect::<Vec<_>>(), ["typescript", "tsx"]);
        assert_eq!(filter_code_languages("  ").len(), 43);
        assert!(filter_code_languages("zzz").is_empty());
    }

    fn styled(text: &str) -> Vec<(TokenKind, &str)> {
        tokenize(text).into_iter().map(|token| (token.kind, &text[token.range])).collect()
    }

    #[test]
    fn block_markers_are_styled() {
        use TokenKind::*;
        assert_eq!(styled("# Title"), [(Heading, "# Title")]);
        assert_eq!(styled("- item"), [(Marker, "- ")]);
        assert_eq!(styled("12. item"), [(Marker, "12. ")]);
        assert_eq!(styled("- [ ] todo"), [(Marker, "- "), (Task, "[ ] ")]);
        assert_eq!(styled("- [x] done"), [(Marker, "- "), (TaskDone, "[x] ")]);
        assert_eq!(styled("> quoted"), [(Quote, "> ")]);
        assert_eq!(styled("---"), [(Rule, "---")]);
        assert_eq!(styled("#nospace"), []);
        assert_eq!(styled("```ts\n**a** @b\n```"), [(Fence, "```ts"), (CodeBlock, "**a** @b"), (Fence, "```")]);
        assert_eq!(styled("```\nopen"), [(Fence, "```"), (CodeBlock, "open")]);
    }

    #[test]
    fn inline_markdown_is_styled_and_unfinished_markers_are_text() {
        use TokenKind::*;
        assert_eq!(styled("a **b** c"), [(Strong, "**b**")]);
        assert_eq!(styled("a __b__ c"), [(Strong, "__b__")]);
        assert_eq!(styled("a *b* _c_"), [(Em, "*b*"), (Em, "_c_")]);
        assert_eq!(styled("a ~~b~~"), [(Strike, "~~b~~")]);
        assert_eq!(styled("a `**b**` c"), [(Code, "`**b**`")]);
        assert_eq!(styled("[text](https://a.b)"), [(Link, "[text](https://a.b)")]);
        assert_eq!(styled("ż see https://a.b/c."), [(Url, "https://a.b/c")]);
        for text in ["**open", "snake_case_name", "2 * 3 * 4", "`open"] {
            assert_eq!(styled(text), [], "{text}");
        }
    }

    #[test]
    fn mentions_are_marked() {
        use TokenKind::Mention;
        assert_eq!(
            styled("see @src/a.ts and #12 /skill:review $fix @thread:s-1"),
            [
                (Mention(MentionKind::File), "@src/a.ts"),
                (Mention(MentionKind::PullRequest), "#12"),
                (Mention(MentionKind::Skill), "/skill:review"),
                (Mention(MentionKind::Skill), "$fix"),
                (Mention(MentionKind::Thread), "@thread:s-1"),
            ]
        );
        assert_eq!(styled("- @a.ts"), [(TokenKind::Marker, "- "), (Mention(MentionKind::File), "@a.ts")]);
    }

    #[test]
    fn the_smallest_edit_between_two_texts_never_cuts_a_character() {
        assert_eq!(diff_edit("same", "same"), None);
        assert_eq!(diff_edit("- one", "- one\n- "), Some((5..5, "\n- ")));
        assert_eq!(diff_edit("say word now", "say *word* now"), Some((4..8, "*word*")));
        assert_eq!(diff_edit("- a\n- ", "- a\n"), Some((4..6, "")));
        assert_eq!(diff_edit("aaa", "aa"), Some((2..3, "")));
        assert_eq!(diff_edit("a😀b", "a😁b"), Some((1..5, "😁")));
        assert_eq!(diff_edit("😀", "😀😀"), Some((4..4, "😀")));
        for (before, after) in [("```\ncode", "```\ncode\n```"), ("  - a\n  - b", "- a\n- b"), ("abcabc", "abc"), ("x", "")] {
            let (range, insert) = diff_edit(before, after).unwrap();
            assert_eq!(format!("{}{insert}{}", &before[..range.start], &before[range.end..]), after);
        }
    }
}
