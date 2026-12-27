//! Markdown as @rokartur/ui reads it, rule for rule: lines into blocks, then a block's text into inline nodes. It is not
//! CommonMark, and an answer must not read otherwise here than it did on the web.

use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub enum Inline {
    Text(String),
    Code(String),
    Strong(Vec<Inline>),
    Em(Vec<Inline>),
    Del(Vec<Inline>),
    Link { href: String, title: Option<String>, children: Vec<Inline> },
    Image { src: String, alt: String, title: Option<String> },
    Footnote(String),
    Break,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlertKind {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub checked: Option<bool>,
    pub children: Vec<Block>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Heading { depth: usize, text: String },
    Paragraph(String),
    Code { language: String, meta: String, code: String, open: bool },
    Quote { alert: Option<AlertKind>, children: Vec<Block> },
    List { ordered: bool, start: usize, tight: bool, items: Vec<Item> },
    Table { align: Vec<Option<Align>>, head: Vec<String>, rows: Vec<Vec<String>> },
    Rule,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    /// The line it starts on, from 0, within what it was read from.
    pub line: usize,
    pub kind: Kind,
}

pub type Notes = HashMap<String, String>;

pub fn blocks(text: &str, notes: &mut Notes) -> Vec<Block> {
    read(&text.split('\n').collect::<Vec<_>>(), notes)
}

/// Up to three spaces before a mark, and what follows them.
fn margin(line: &str) -> Option<&str> {
    let rest = line.trim_start_matches(' ');
    (line.len() - rest.len() <= 3).then_some(rest)
}

fn blank(char: char) -> bool {
    matches!(char, ' ' | '\t')
}

/// The run of ticks or tildes that opens a fence, and its info.
fn fence(line: &str) -> Option<(&str, &str)> {
    let rest = margin(line)?;
    let mark = rest.chars().next().filter(|char| matches!(char, '`' | '~'))?;
    let count = rest.len() - rest.trim_start_matches(mark).len();
    (count >= 3).then(|| (&rest[..count], rest[count..].trim_start_matches(blank)))
}

fn closes(line: &str, marker: &str) -> bool {
    fence(line).is_some_and(|(close, info)| close.as_bytes()[0] == marker.as_bytes()[0] && close.len() >= marker.len() && info.trim_matches(blank).is_empty())
}

fn heading(line: &str) -> Option<(usize, &str)> {
    let rest = margin(line)?;
    let depth = rest.len() - rest.trim_start_matches('#').len();
    let text = &rest[depth..];
    if !(1..=6).contains(&depth) || !(text.is_empty() || text.starts_with(blank)) {
        return None;
    }
    let text = text.trim_matches(blank);
    let closed = text.trim_end_matches('#');
    // A run of # at the end belongs to the mark, not to the text, when a space parts them.
    Some((depth, if closed.len() < text.len() && (closed.is_empty() || closed.ends_with(blank)) { closed.trim_end_matches(blank) } else { text }))
}

fn rule(line: &str) -> bool {
    let Some(rest) = margin(line) else { return false };
    let Some(mark) = rest.chars().next().filter(|char| matches!(char, '-' | '*' | '_')) else { return false };
    rest.chars().all(|char| char == mark || blank(char)) && rest.chars().filter(|char| *char == mark).count() >= 3
}

fn quote(line: &str) -> Option<&str> {
    let rest = margin(line)?.strip_prefix('>')?;
    Some(rest.strip_prefix(' ').unwrap_or(rest))
}

fn footnote(line: &str) -> Option<(&str, &str)> {
    let (label, body) = margin(line)?.strip_prefix("[^")?.split_once("]:")?;
    let plain = !label.is_empty() && !label.contains(|char: char| char == ']' || char.is_whitespace());
    plain.then(|| (label, body.strip_prefix(blank).unwrap_or(body)))
}

/// A list item's first line.
#[derive(Clone, Copy)]
struct Mark<'t> {
    indent: usize,
    text: &'t str,
    spaces: Option<usize>,
    body: Option<&'t str>,
}

impl Mark<'_> {
    fn ordered(&self) -> bool {
        self.text.len() > 1
    }

    /// Where its own text starts, which further lines must reach to belong to it.
    fn content(&self) -> usize {
        let spaces = self.spaces.unwrap_or(1);
        self.indent + self.text.len() + if spaces > 4 || self.body.is_none_or(str::is_empty) { 1 } else { spaces }
    }
}

fn item(line: &str) -> Option<Mark<'_>> {
    let rest = line.trim_start_matches(' ');
    let digits = rest.len() - rest.trim_start_matches(|char: char| char.is_ascii_digit()).len();
    let marks: &[char] = if digits == 0 { &['-', '*', '+'] } else { &['.', ')'] };
    if digits > 9 || !rest[digits..].starts_with(marks) {
        return None;
    }
    let (text, after) = rest.split_at(digits + 1);
    let body = after.trim_start_matches(blank);
    let spaces = after.len() - body.len();
    if spaces == 0 && !after.is_empty() {
        return None;
    }
    Some(Mark { indent: line.len() - rest.len(), text, spaces: (spaces > 0).then_some(spaces), body: (spaces > 0).then_some(body) })
}

fn delimiter(line: &str) -> bool {
    let trimmed = line.trim_matches(' ');
    let inner = trimmed.strip_prefix('|').unwrap_or(trimmed);
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    !inner.is_empty()
        && inner.split('|').all(|cell| {
            let cell = cell.trim_matches(' ');
            let dashes = cell.strip_prefix(':').unwrap_or(cell);
            let dashes = dashes.strip_suffix(':').unwrap_or(dashes);
            !dashes.is_empty() && dashes.bytes().all(|byte| byte == b'-')
        })
}

fn table_starts(lines: &[&str], at: usize) -> bool {
    lines[at].contains('|') && lines.get(at + 1).is_some_and(|next| delimiter(next) && row(lines[at]).len() == row(next).len())
}

fn row(line: &str) -> Vec<String> {
    let line = line.trim();
    let line = line.strip_prefix('|').unwrap_or(line);
    let mut cells = vec![String::new()];
    let mut before = None;
    for (at, char) in line.char_indices() {
        if char != '|' {
            cells.last_mut().expect("never empty").push(char);
        } else if before == Some('\\') {
            let cell = cells.last_mut().expect("never empty");
            cell.pop();
            cell.push('|');
        } else if at + 1 < line.len() {
            cells.push(String::new());
        }
        before = Some(char);
    }
    cells.iter().map(|cell| cell.trim().into()).collect()
}

fn alignment(cell: &str) -> Option<Align> {
    match (cell.starts_with(':'), cell.ends_with(':')) {
        (true, true) => Some(Align::Center),
        (false, true) => Some(Align::Right),
        (true, false) => Some(Align::Left),
        (false, false) => None,
    }
}

fn starts_block(lines: &[&str], at: usize) -> bool {
    let line = lines[at];
    fence(line).is_some() || heading(line).is_some() || rule(line) || quote(line).is_some() || footnote(line).is_some() || item(line).is_some() || table_starts(lines, at)
}

fn alert(line: &str) -> Option<AlertKind> {
    let name = line.strip_prefix("[!")?.trim_end_matches(blank).strip_suffix(']')?.to_ascii_lowercase();
    Some(match name.as_str() {
        "note" => AlertKind::Note,
        "tip" => AlertKind::Tip,
        "important" => AlertKind::Important,
        "warning" => AlertKind::Warning,
        "caution" => AlertKind::Caution,
        _ => return None,
    })
}

fn read(lines: &[&str], notes: &mut Notes) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        let (line, start) = (lines[at], at);
        if line.trim().is_empty() {
            at += 1;
            continue;
        }
        let kind = if let Some((marker, info)) = fence(line) {
            let end = (at + 1..lines.len()).find(|at| closes(lines[*at], marker));
            let body = &lines[at + 1..end.unwrap_or(lines.len())];
            at = end.map_or(lines.len(), |end| end + 1);
            let mut words = info.split_whitespace();
            let language = words.next().unwrap_or_default().into();
            let code = body.iter().flat_map(|line| [*line, "\n"]).collect();
            Kind::Code { language, meta: words.collect::<Vec<_>>().join(" "), code, open: end.is_none() }
        } else if let Some((depth, text)) = heading(line) {
            at += 1;
            Kind::Heading { depth, text: text.into() }
        } else if rule(line) {
            at += 1;
            Kind::Rule
        } else if quote(line).is_some() {
            let mut inner: Vec<&str> = Vec::new();
            while at < lines.len() {
                let quoted = quote(lines[at]);
                let lazy = quoted.is_none() && !lines[at].trim().is_empty() && inner.last().is_some_and(|line| !line.trim().is_empty()) && !starts_block(lines, at);
                if quoted.is_none() && !lazy {
                    break;
                }
                inner.push(quoted.unwrap_or_else(|| lines[at].trim()));
                at += 1;
            }
            let alert = inner.first().and_then(|line| alert(line));
            Kind::Quote { alert, children: read(&inner[usize::from(alert.is_some())..], notes) }
        } else if let Some((label, body)) = footnote(line) {
            let mut body = vec![body];
            at += 1;
            while at < lines.len() && (lines[at].starts_with("    ") || lines[at].starts_with('\t')) {
                body.push(lines[at].trim());
                at += 1;
            }
            notes.insert(label.into(), body.join("\n"));
            continue;
        } else if let Some(mark) = item(line) {
            list(lines, &mut at, mark, notes)
        } else if table_starts(lines, at) {
            let head = row(line);
            let align = row(lines[at + 1]).iter().map(|cell| alignment(cell)).collect();
            let mut rows = Vec::new();
            at += 2;
            while at < lines.len() && !lines[at].trim().is_empty() && !starts_block(lines, at) {
                let mut cells = row(lines[at]);
                cells.resize(head.len(), String::new());
                rows.push(cells);
                at += 1;
            }
            Kind::Table { align, head, rows }
        } else {
            let mut paragraph = vec![line.trim_start()];
            at += 1;
            while at < lines.len() && !lines[at].trim().is_empty() && !starts_block(lines, at) {
                paragraph.push(lines[at].trim_start());
                at += 1;
            }
            Kind::Paragraph(paragraph.join("\n").trim_end().into())
        };
        blocks.push(Block { line: start, kind });
    }
    blocks
}

fn list(lines: &[&str], at: &mut usize, first: Mark, notes: &mut Notes) -> Kind {
    let mut items = Vec::new();
    let (mut tight, mut blank_before) = (true, false);
    while *at < lines.len() {
        let Some(mark) = item(lines[*at]) else { break };
        if mark.ordered() != first.ordered() || mark.text.as_bytes().last() != first.text.as_bytes().last() || !items.is_empty() && mark.indent >= first.content() {
            break;
        }
        tight &= !blank_before;
        let indent = mark.content();
        let mut body = vec![mark.body.unwrap_or_default()];
        *at += 1;
        while *at < lines.len() {
            let line = lines[*at];
            let empty = line.trim().is_empty();
            let indented = line.len() - line.trim_start().len() >= indent;
            let lazy = !empty && body.last().is_some_and(|line| !line.trim().is_empty()) && !starts_block(lines, *at);
            if !empty && !indented && !lazy {
                break;
            }
            body.push(if empty {
                ""
            } else if indented {
                line.get(indent..).unwrap_or_else(|| line.trim_start())
            } else {
                line.trim()
            });
            *at += 1;
        }
        blank_before = false;
        while body.len() > 1 && body.last().is_some_and(|line| line.trim().is_empty()) {
            body.pop();
            blank_before = true;
        }
        if body.windows(2).skip(1).any(|pair| pair[0].trim().is_empty() && !pair[1].trim().is_empty()) {
            tight = false;
        }
        let task = body[0].strip_prefix('[').and_then(|rest| {
            let mark = rest.chars().next().filter(|mark| matches!(mark, ' ' | 'x' | 'X'))?;
            let text = rest[1..].strip_prefix(']')?;
            text.starts_with(blank).then(|| (mark != ' ', text.trim_start_matches(blank)))
        });
        if let Some((_, text)) = task {
            body[0] = text;
        }
        items.push(Item { checked: task.map(|(checked, _)| checked), children: read(&body, notes) });
    }
    let start = first.text[..first.text.len() - 1].parse().unwrap_or(1);
    Kind::List { ordered: first.ordered(), start, tight, items }
}

/// Reads a block's text; `notes` are the footnotes the document defines, as only those become marks.
pub fn inline(text: &str, notes: &Notes) -> Vec<Inline> {
    let mut nodes = Vec::new();
    let mut buffer = String::new();
    let mut at = 0;
    let before = |at: usize| text[..at].chars().next_back();
    let after = |at: usize| text[at..].chars().next();
    let word = |char: Option<char>| char.is_some_and(char::is_alphanumeric);
    let solid = |char: Option<char>| char.is_some_and(|char| !char.is_whitespace());
    while let Some(char) = after(at) {
        let rest = &text[at..];
        let (node, end) = match char {
            '\\' if rest[1..].starts_with('\n') => (Inline::Break, at + 2),
            '\\' if rest[1..].starts_with(|next: char| next.is_ascii_punctuation()) => {
                buffer.push_str(&rest[1..2]);
                at += 2;
                continue;
            }
            '\n' => {
                let hard = buffer.ends_with("  ");
                buffer.truncate(buffer.trim_end().len());
                if !hard {
                    buffer.push('\n');
                    at += 1;
                    continue;
                }
                (Inline::Break, at + 1)
            }
            '`' => {
                let run = rest.len() - rest.trim_start_matches('`').len();
                let Some(close) = code_close(text, at + run, run) else {
                    buffer.push_str(&rest[..run]);
                    at += run;
                    continue;
                };
                let value = text[at + run..close].replace('\n', " ");
                let padded = value.len() > 1 && value.starts_with(' ') && value.ends_with(' ') && !value.trim().is_empty();
                (Inline::Code(if padded { value[1..value.len() - 1].into() } else { value }), close + run)
            }
            '!' if rest[1..].starts_with('[')
                && let Some(link) = link(text, at + 1) =>
            {
                (Inline::Image { src: link.href, alt: link.label.into(), title: link.title }, link.end)
            }
            '[' if let Some(label) = rest.strip_prefix("[^").and_then(|rest| rest.split_once(']')).map(|(label, _)| label).filter(|label| notes.contains_key(*label)) => {
                (Inline::Footnote(label.into()), at + label.len() + 3)
            }
            '[' if let Some(link) = link(text, at) => (Inline::Link { href: link.href, title: link.title, children: inline(link.label, notes) }, link.end),
            '~' if rest[1..].starts_with('~')
                && let Some(close) = text[at + 2..].find("~~").map(|close| close + at + 2).filter(|close| *close > at + 2 && solid(after(at + 2)) && solid(before(*close))) =>
            {
                (Inline::Del(inline(&text[at + 2..close], notes)), close + 2)
            }
            '*' | '_' => {
                let run = rest.len() - rest.trim_start_matches(char).len();
                let opens = solid(after(at + run)) && !(char == '_' && word(before(at)));
                let close = if opens && run <= 3 { emphasis_close(text, at + run, char, run) } else { None };
                let Some(close) = close else {
                    buffer.push_str(&rest[..run]);
                    at += run;
                    continue;
                };
                let inner = inline(&text[at + run..close], notes);
                let node = match run {
                    1 => Inline::Em(inner),
                    2 => Inline::Strong(inner),
                    _ => Inline::Strong(vec![Inline::Em(inner)]),
                };
                (node, close + run)
            }
            'h' | 'H'
                if before(at).is_none_or(|char| char.is_whitespace() || char == '(')
                    && let Some(length) = url(rest) =>
            {
                let href = &rest[..length];
                (Inline::Link { href: href.into(), title: None, children: vec![Inline::Text(href.into())] }, at + length)
            }
            _ => {
                buffer.push(char);
                at += char.len_utf8();
                continue;
            }
        };
        if !buffer.is_empty() {
            nodes.push(Inline::Text(std::mem::take(&mut buffer)));
        }
        nodes.push(node);
        at = end;
    }
    if !buffer.is_empty() {
        nodes.push(Inline::Text(buffer));
    }
    nodes
}

/// The length of the bare address `text` starts with, without the punctuation of the sentence around it.
fn url(text: &str) -> Option<usize> {
    let scheme = ["http://", "https://"].into_iter().find(|scheme| text.starts_with(scheme))?.len();
    let end = text.find(|char: char| char.is_whitespace() || char == '<').unwrap_or(text.len());
    let length = text[..end].trim_end_matches(['.', ',', ':', ';', '"', '\'', ')', ']', '!', '?', '*', '_', '~']).len();
    (length > scheme).then_some(length)
}

fn code_close(text: &str, from: usize, length: usize) -> Option<usize> {
    let mut at = from + text[from..].find('`')?;
    loop {
        let end = text.len() - text[at..].trim_start_matches('`').len();
        if end - at == length {
            return Some(at);
        }
        at = end + text[end..].find('`')?;
    }
}

/// The closer is a run of the same length that follows a non-space; code spans in between are skipped.
fn emphasis_close(text: &str, from: usize, mark: char, length: usize) -> Option<usize> {
    let mut at = from;
    while let Some(char) = text[at..].chars().next() {
        if char != '`' && char != mark {
            at += char.len_utf8();
            continue;
        }
        let end = text.len() - text[at..].trim_start_matches(char).len();
        if char == '`' {
            at = code_close(text, end, end - at).map_or(end, |close| close + end - at);
            continue;
        }
        let flanked = text[..at].chars().next_back().is_some_and(|char| !char.is_whitespace()) && !(mark == '_' && text[end..].starts_with(char::is_alphanumeric));
        if end - at == length && flanked {
            return Some(at);
        }
        at = end;
    }
    None
}

struct Link<'t> {
    label: &'t str,
    href: String,
    title: Option<String>,
    end: usize,
}

/// `[label](href "title")` at the "[": nested brackets count, the label keeps its own syntax.
fn link(text: &str, start: usize) -> Option<Link<'_>> {
    let mut depth = 0;
    let mut close = None;
    let mut chars = text[start..].char_indices();
    while let Some((at, char)) = chars.next() {
        match char {
            '\\' => drop(chars.next()),
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(start + at);
                    break;
                }
            }
            _ => {}
        }
    }
    let close = close?;
    let rest = text[close + 1..].strip_prefix('(')?.trim_start();
    let rest = rest.strip_prefix('<').unwrap_or(rest);
    let stops = |char: char| char.is_whitespace() || matches!(char, '(' | ')' | '<' | '>');
    let mut length = 0;
    loop {
        let after = &rest[length..];
        length += after.find(stops).unwrap_or(after.len());
        // One pair of parentheses may stand in an address, as in Wikipedia's.
        let Some(inner) = rest[length..].strip_prefix('(') else { break };
        let end = inner.find(stops)?;
        if !inner[end..].starts_with(')') {
            return None;
        }
        length += end + 2;
    }
    let href = rest[..length].to_string();
    let rest = rest[length..].strip_prefix('>').unwrap_or(&rest[length..]);
    let spaced = rest.trim_start();
    let quote = spaced.chars().next().filter(|char| matches!(char, '"' | '\'')).filter(|_| spaced.len() < rest.len());
    let (title, rest) = match quote.and_then(|quote| spaced[1..].split_once(quote)) {
        Some((title, rest)) => (Some(title.into()), rest.trim_start()),
        None => (None, spaced),
    };
    let rest = rest.strip_prefix(')')?;
    Some(Link { label: &text[start + 1..close], href, title, end: text.len() - rest.len() })
}

/// While text streams, closes what the model has opened but not finished, so `**bo` is bold instead of asterisks.
pub fn complete(text: &str) -> String {
    if text.split('\n').filter(|line| fence(line).is_some()).count() % 2 == 1 {
        return text.into();
    }
    let (head, tail) = text.split_at(text.rfind("\n\n").map_or(0, |at| at + 1));
    let mut open: Vec<(&str, usize)> = Vec::new();
    let mut at = 0;
    while let Some(char) = tail[at..].chars().next() {
        let rest = &tail[at..];
        if char == '\\' {
            at += 1 + rest[1..].chars().next().map_or(0, char::len_utf8);
            continue;
        }
        if char == '`' {
            let Some(close) = rest[1..].find('`') else {
                open.push(("`", at));
                break;
            };
            at += close + 2;
            continue;
        }
        let marker = ["**", "~~", "*"].into_iter().find(|marker| rest.starts_with(marker));
        let first = || tail[..at].rsplit('\n').next().is_none_or(|line| line.trim().is_empty());
        match marker {
            Some(marker) if !(marker == "*" && first() && rest[1..].starts_with(' ')) => {
                if open.last().is_some_and(|(last, _)| *last == marker) {
                    open.pop();
                } else {
                    open.push((marker, at));
                }
                at += marker.len();
            }
            _ => at += char.len_utf8(),
        }
    }
    let mut body = tail.to_string();
    for (marker, at) in open.into_iter().rev() {
        if body[at + marker.len()..].trim().is_empty() {
            body.replace_range(at..at + marker.len(), "");
        } else {
            body.truncate(body.trim_end().len());
            body.push_str(marker);
        }
    }
    // An unfinished image shows its alt text and an unfinished link its label.
    if let Some((at, label)) = unfinished(&body)
        && body[..at].matches('`').count() % 2 == 0
    {
        let target = if body[..at].ends_with('!') { "streamdown:incomplete-image" } else { "streamdown:incomplete-link" };
        let link = format!("[{label}]({target})");
        body.replace_range(at.., &link);
    }
    format!("{head}{body}")
}

/// Where the text ends in `[label`, `[label]` + `(` or `[label](addr`, and the label.
fn unfinished(text: &str) -> Option<(usize, String)> {
    for (at, _) in text.match_indices('[') {
        let rest = &text[at + 1..];
        match rest.split_once(']') {
            None => return Some((at, rest.into())),
            Some((label, target)) => {
                let image = text[..at].ends_with('!');
                if target.strip_prefix('(').is_some_and(|target| !target.contains(|char: char| char == ')' || !image && char.is_whitespace())) {
                    return Some((at, label.into()));
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{Align, Block, Inline, Item, Kind, Notes, blocks, complete, inline, unfinished};

    fn kinds(text: &str) -> Vec<Kind> {
        blocks(text, &mut Notes::new()).into_iter().map(|block| block.kind).collect()
    }

    fn text(text: &str) -> Inline {
        Inline::Text(text.into())
    }

    fn paragraph(line: usize, text: &str) -> Block {
        Block { line, kind: Kind::Paragraph(text.into()) }
    }

    #[test]
    fn blocks_keep_the_line_they_start_on() {
        let found = blocks("# One #\n\nText\nmore\n***\n```rs title=\"a.rs\"\nfn a\n\n```\nEnd", &mut Notes::new());
        assert_eq!(
            found,
            [
                Block { line: 0, kind: Kind::Heading { depth: 1, text: "One".into() } },
                paragraph(2, "Text\nmore"),
                Block { line: 4, kind: Kind::Rule },
                Block { line: 5, kind: Kind::Code { language: "rs".into(), meta: "title=\"a.rs\"".into(), code: "fn a\n\n".into(), open: false } },
                paragraph(9, "End"),
            ]
        );
        assert_eq!(kinds("```py\nx"), [Kind::Code { language: "py".into(), meta: String::new(), code: "x\n".into(), open: true }]);
    }

    #[test]
    fn lists_nest_loosen_and_hold_tasks() {
        let nested = Kind::List { ordered: true, start: 3, tight: true, items: vec![Item { checked: None, children: vec![paragraph(0, "b")] }] };
        assert_eq!(
            kinds("- [x] a\n  3. b\n- [ ] c"),
            [Kind::List {
                ordered: false,
                start: 1,
                tight: true,
                items: vec![Item { checked: Some(true), children: vec![paragraph(0, "a"), Block { line: 1, kind: nested }] }, Item { checked: Some(false), children: vec![paragraph(0, "c")] }],
            }]
        );
        assert!(matches!(&kinds("- a\n\n- b")[..], [Kind::List { tight: false, items, .. }] if items.len() == 2));
        assert_eq!(kinds("- a\n* b").len(), 2);
    }

    #[test]
    fn tables_quotes_and_footnotes() {
        assert_eq!(
            kinds("| a | b\\|c |\n|:-:|--:|\n| 1 |\nx | y"),
            [Kind::Table { align: vec![Some(Align::Center), Some(Align::Right)], head: vec!["a".into(), "b|c".into()], rows: vec![vec!["1".into(), String::new()], vec!["x".into(), "y".into()]] }]
        );
        assert!(matches!(&kinds("> [!TIP]\n> text\nlazy")[..], [Kind::Quote { alert: Some(super::AlertKind::Tip), children }] if *children == [paragraph(0, "text\nlazy")]));
        let mut notes = Notes::new();
        assert_eq!(blocks("a[^1]\n\n[^1]: one\n    two", &mut notes).len(), 1);
        assert_eq!(notes["1"], "one\ntwo");
        assert_eq!(inline("a[^1] [^2]", &notes), [text("a"), Inline::Footnote("1".into()), text(" [^2]")]);
    }

    #[test]
    fn inline_marks() {
        let read = |text: &str| inline(text, &Notes::new());
        assert_eq!(
            read("**b *i* c** `` a`b `` ~~x~~"),
            [Inline::Strong(vec![text("b "), Inline::Em(vec![text("i")]), text(" c")]), text(" "), Inline::Code("a`b".into()), text(" "), Inline::Del(vec![text("x")])]
        );
        assert_eq!(read("snake_case_name 2 * 3 * 4"), [text("snake_case_name 2 * 3 * 4")]);
        assert_eq!(read("a  \nb\\\nc\nd"), [text("a"), Inline::Break, text("b"), Inline::Break, text("c\nd")]);
        assert_eq!(read("\\*a\\*"), [text("*a*")]);
        let link = |href: &str, label: &str| Inline::Link { href: href.into(), title: None, children: vec![text(label)] };
        assert_eq!(read("see https://a.b/c. (http://x.y)"), [text("see "), link("https://a.b/c", "https://a.b/c"), text(". ("), link("http://x.y", "http://x.y"), text(")")]);
        assert_eq!(read("[a](<b> \"t\") [w](x_(y))"), [Inline::Link { href: "b".into(), title: Some("t".into()), children: vec![text("a")] }, text(" "), link("x_(y)", "w")]);
        assert_eq!(read("![alt](a.png) [no](a b)"), [Inline::Image { src: "a.png".into(), alt: "alt".into(), title: None }, text(" [no](a b)")]);
    }

    #[test]
    fn unfinished_syntax_is_closed_while_text_streams() {
        for (open, closed) in [
            ("some **bo", "some **bo**"),
            ("some **", "some "),
            ("a `co", "a `co`"),
            ("* item *em", "* item *em*"),
            ("done **b**\n\nnext ~~x", "done **b**\n\nnext ~~x~~"),
            ("see [lab", "see [lab](streamdown:incomplete-link)"),
            ("see [lab](http://a", "see [lab](streamdown:incomplete-link)"),
            ("![al](a.pn", "![al](streamdown:incomplete-image)"),
            ("```\n**a", "```\n**a"),
        ] {
            assert_eq!(complete(open), closed);
        }
        assert_eq!(unfinished("[a](b) c"), None);
    }
}
