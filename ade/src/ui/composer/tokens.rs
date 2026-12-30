//! The mentions of a prompt: what the composer highlights in a draft, lists as chips above it, and what a sent prompt
//! draws in the thread. A mention is plain text the agent reads (`@src/main.rs`, `@thread:<id>`, `#12`,
//! `/skill:review`), so the draft, the stored prompt and the chips never disagree. Every offset is one of bytes.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::LazyLock;

use onig::{Regex, Region, SearchOptions};
use percent_encoding::percent_decode_str;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MentionKind {
    File,
    Thread,
    PullRequest,
    Skill,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mention {
    pub kind: MentionKind,
    pub value: String,
    pub range: Range<usize>,
}

/// A piece of a prompt: text, or a mention with what it names.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Text(String),
    Mention { kind: MentionKind, text: String, value: String },
}

/// The folders of the projects the window knows, by path, with their names.
pub type Projects = BTreeMap<String, String>;

pub(super) fn regex(source: &str) -> Regex {
    Regex::new(source).unwrap_or_else(|error| panic!("{source}: {error}"))
}

/// The groups of the first match in `text` from `from` on.
pub(super) fn search(regex: &Regex, text: &str, from: usize) -> Option<Vec<Option<Range<usize>>>> {
    let mut region = Region::new();
    regex.search_with_options(text, from, text.len(), SearchOptions::SEARCH_OPTION_NONE, Some(&mut region))?;
    Some((0..region.len()).map(|group| region.pos(group).map(|(start, end)| start..end)).collect())
}

/// A line of a text, its newline left out.
#[derive(Clone, Copy, Debug)]
pub struct Line<'a> {
    pub start: usize,
    pub text: &'a str,
}

impl Line<'_> {
    pub fn end(&self) -> usize {
        self.start + self.text.len()
    }
}

pub fn lines_of(text: &str) -> impl Iterator<Item = Line<'_>> {
    let mut start = 0;
    text.split('\n').map(move |text| {
        let line = Line { start, text };
        start += text.len() + 1;
        line
    })
}

/// A fenced code block of the text, by its lines. No place includes a line's newline.
#[derive(Clone, Debug, PartialEq)]
pub struct Fence {
    /// The opening fence line.
    pub start: usize,
    pub open_end: usize,
    /// The spaces before the fence, and the fence itself (three or more backticks or tildes).
    pub indent: String,
    pub marker: String,
    /// What follows the opening fence, trimmed: the language and its metadata.
    pub info: String,
    pub info_start: usize,
    /// The lines between the fences, empty for none. An unclosed block runs to the end of the text.
    pub body: Range<usize>,
    /// The closing fence line, when the block has one.
    pub close: Option<Range<usize>>,
    /// The end of the block: of its closing fence, or of the text.
    pub end: usize,
}

impl Fence {
    pub fn info_end(&self) -> usize {
        self.info_start + self.info.len()
    }
}

/// The indentation, the fence and the rest of a fence line.
fn fence_line(line: &str) -> Option<(&str, &str, &str)> {
    let rest = line.trim_start_matches(' ');
    let indent = line.len() - rest.len();
    let mark = rest.chars().next().filter(|mark| matches!(mark, '`' | '~'))?;
    let after = rest.trim_start_matches(mark);
    let length = rest.len() - after.len();
    (indent <= 3 && length >= 3).then_some((&line[..indent], &rest[..length], after))
}

/// Every fenced block, as CommonMark closes them: by a fence of the same character, at least as long, with nothing
/// after it.
pub fn fences(text: &str) -> Vec<Fence> {
    let mut blocks = Vec::new();
    let mut open: Option<Fence> = None;
    for line in lines_of(text) {
        let found = fence_line(line.text);
        if let Some(mut block) = open.take() {
            let closes = found.is_some_and(|(_, marker, rest)| marker.as_bytes()[0] == block.marker.as_bytes()[0] && marker.len() >= block.marker.len() && rest.trim().is_empty());
            if closes {
                block.body.end = block.body.start.max(line.start - 1);
                (block.close, block.end) = (Some(line.start..line.end()), line.end());
                blocks.push(block);
            } else {
                open = Some(block);
            }
            continue;
        }
        // A backtick fence cannot have a backtick in its info string: that line is inline code.
        let Some((indent, marker, rest)) = found.filter(|(_, marker, rest)| !marker.starts_with('`') || !rest.contains('`')) else { continue };
        open = Some(Fence {
            start: line.start,
            open_end: line.end(),
            indent: indent.into(),
            marker: marker.into(),
            info: rest.trim().into(),
            info_start: line.start + indent.len() + marker.len() + (rest.len() - rest.trim_start().len()),
            body: text.len().min(line.end() + 1)..text.len(),
            close: None,
            end: text.len(),
        });
    }
    blocks.extend(open);
    blocks
}

const TRAILING: &[char] = &['.', ',', ';', ':', '!', '?', ')', ']', '}', '\'', '"'];

// A mention starts a word: at the start of the text, after white space or after an opening bracket or quote.
static MENTION: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r##"(\A|[\s(\[{"'])((?:agent://threads/|ade://session/)[^\s<>"')\]]+|@thread:[A-Za-z0-9_.\-]+|@#[0-9]+(?![\p{L}\p{N}_])|@[^\s@]+|#[0-9]+(?![\p{L}\p{N}_\-])|/skill:[A-Za-z0-9_.\-]+|\$[A-Za-z][A-Za-z0-9_.\-]*)"##,
    )
});

fn opens_word(before: char) -> bool {
    before.is_whitespace() || "([{\"'".contains(before)
}

/// What a token names: its kind, how many of its bytes are the mention, and its value.
fn classify(token: &str) -> Option<(MentionKind, usize, String)> {
    for scheme in ["agent://threads/", "ade://session/"] {
        if let Some(rest) = token.strip_prefix(scheme) {
            let link = rest.trim_end_matches(['.', ',', ';', ':', '!', '?']);
            let id = link.split(['?', '#']).next().filter(|id| !id.is_empty())?;
            let value = percent_decode_str(id).decode_utf8().map_or_else(|_| id.to_string(), |id| id.into_owned());
            return Some((MentionKind::Thread, scheme.len() + link.len(), value));
        }
    }
    let named = |prefix: &str, kind| {
        let text = token.trim_end_matches(['.', '-']);
        let value = text.strip_prefix(prefix).filter(|value| !value.is_empty())?;
        Some((kind, text.len(), value.to_string()))
    };
    if token.starts_with("@thread:") {
        return named("@thread:", MentionKind::Thread);
    }
    if let Some(number) = token.strip_prefix("@#").filter(|number| number.bytes().all(|byte| byte.is_ascii_digit())) {
        return Some((MentionKind::PullRequest, token.len(), number.into()));
    }
    if token.starts_with('@') {
        let text = token.trim_end_matches(TRAILING);
        return (text.len() > 1).then(|| (MentionKind::File, text.len(), text[1..].to_string()));
    }
    if let Some(number) = token.strip_prefix('#') {
        return Some((MentionKind::PullRequest, token.len(), number.into()));
    }
    named(if token.starts_with("/skill:") { "/skill:" } else { "$" }, MentionKind::Skill)
}

/// The mentions of `text`, which holds no code; `base` is where `text` starts in the whole prompt.
pub fn scan_mentions(text: &str, base: usize) -> Vec<Mention> {
    let (mut found, mut from) = (Vec::new(), 0);
    while let Some(groups) = search(&MENTION, text, from) {
        let Some(token) = groups[2].clone() else { break };
        let length = match classify(&text[token.clone()]) {
            Some((kind, length, value)) => {
                found.push(Mention { kind, value, range: base + token.start..base + token.start + length });
                length
            }
            None => token.len(),
        };
        // The character before the next mention may be the one that ended this token.
        from = token.start + length;
    }
    found
}

static INLINE_CODE: LazyLock<Regex> = LazyLock::new(|| regex(r"(`+)(?!`)[^\n]*?[^`\n]\1(?!`)"));

/// The stretches of `text` outside fenced blocks and inline code.
pub fn prose_ranges(text: &str) -> Vec<Range<usize>> {
    let mut prose = Vec::new();
    let mut outside = |start: usize, end: usize| {
        let part = &text[start..end];
        let mut from = 0;
        while let Some(code) = search(&INLINE_CODE, part, from).and_then(|groups| groups[0].clone()) {
            if code.start > from {
                prose.push(start + from..start + code.start);
            }
            from = code.end;
        }
        if from < part.len() {
            prose.push(start + from..end);
        }
    };
    let mut at = 0;
    for fence in fences(text) {
        if fence.start > at {
            outside(at, fence.start);
        }
        at = text.len().min(fence.end + 1);
    }
    if at < text.len() {
        outside(at, text.len());
    }
    prose
}

/// The known folders written in full in `text[range]`: the project menu inserts the path with any spaces it has.
fn folders(text: &str, range: &Range<usize>, paths: &[&String]) -> Vec<Mention> {
    let (mut found, mut at) = (Vec::new(), range.start);
    while at < range.end {
        let rest = &text[at..range.end];
        let first = rest.chars().next().expect("the range is not empty");
        let opens = text[..at].chars().next_back().is_none_or(char::is_whitespace) && (matches!(first, '/' | '\\') || rest[first.len_utf8()..].starts_with(':'));
        let path = paths.iter().find(|path| opens && rest.starts_with(path.as_str()) && text[at + path.len()..].chars().next().is_none_or(char::is_whitespace));
        match path {
            Some(path) => {
                found.push(Mention { kind: MentionKind::File, value: path.to_string(), range: at..at + path.len() });
                at += path.len();
            }
            None => at += first.len_utf8(),
        }
    }
    found
}

/// Every mention of a prompt with its place; code is never a mention.
pub fn mention_ranges(text: &str, projects: Option<&Projects>) -> Vec<Mention> {
    let mut paths: Vec<&String> = projects.into_iter().flat_map(|projects| projects.keys()).filter(|path| !path.is_empty()).collect();
    paths.sort_by_key(|path| std::cmp::Reverse(path.len()));
    let mut all = Vec::new();
    for range in prose_ranges(text) {
        // A mention may start right after the code that ends just before this stretch only if a space follows the code.
        let after_word = text[..range.start].chars().next_back().is_some_and(|before| !opens_word(before));
        let mut mentions = scan_mentions(&text[range.clone()], range.start);
        mentions.retain(|mention| mention.range.start > range.start || !after_word);
        if !paths.is_empty() {
            let folders = folders(text, &range, &paths);
            mentions.retain(|mention| !folders.iter().any(|folder| folder.range.contains(&mention.range.start)));
            mentions.extend(folders);
            mentions.sort_by_key(|mention| mention.range.start);
        }
        all.extend(mentions);
    }
    all
}

/// A prompt as text and mentions, in order; the parts' texts join back into the prompt.
pub fn prompt_parts(text: &str, projects: Option<&Projects>) -> Vec<Part> {
    let (mut parts, mut at) = (Vec::new(), 0);
    for Mention { kind, value, range } in mention_ranges(text, projects) {
        if range.start > at {
            parts.push(Part::Text(text[at..range.start].into()));
        }
        at = range.end;
        parts.push(Part::Mention { kind, text: text[range].into(), value });
    }
    if at < text.len() {
        parts.push(Part::Text(text[at..].into()));
    }
    parts
}

/// The text without the mention at `range`, and without one of the spaces that set it apart.
pub fn remove_mention(text: &str, range: Range<usize>) -> String {
    let (before, after) = (&text[..range.start], &text[range.end..]);
    let (before, after) = match after.strip_prefix(' ') {
        Some(after) => (before, after),
        None => (before.strip_suffix(' ').unwrap_or(before), after),
    };
    format!("{before}{after}")
}
