//! The mentions of a prompt: plain text the agent reads (`@src/main.rs`, `@thread:<id>`, `#12`, `/skill:review`), which a
//! sent prompt shows as chips (`composer-tokens.ts`).

use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MentionKind {
    File,
    Thread,
    PullRequest,
    Skill,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MentionRange {
    pub kind: MentionKind,
    pub value: String,
    pub range: Range<usize>,
}

/// Every mention of a prompt with its place; code is never a mention.
pub fn mention_ranges(text: &str) -> Vec<MentionRange> {
    let mut found = Vec::new();
    for prose in prose_ranges(text) {
        // A mention may start right after the code that ends just before this stretch only if a space follows the code.
        let open = text[..prose.start].chars().next_back().is_none_or(opens);
        found.extend(scan(&text[prose.clone()], prose.start).into_iter().filter(|mention| mention.range.start > prose.start || open));
    }
    found
}

/// A mention starts a word: at the start of the text, after white space or after an opening bracket or quote.
fn opens(before: char) -> bool {
    before.is_whitespace() || "([{\"'".contains(before)
}

/// The mentions of `text`, which holds no code; `base` is where it starts in the whole prompt.
fn scan(text: &str, base: usize) -> Vec<MentionRange> {
    let mut found = Vec::new();
    let mut from = 0;
    while from < text.len() {
        // The character before a mention may be the one that ended the last token, but no part of it.
        let start = if from == 0 && token(text).is_some() {
            Some(0)
        } else {
            text[from..].char_indices().find_map(|(at, char)| Some(from + at + char.len_utf8()).filter(|next| opens(char) && token(&text[*next..]).is_some()))
        };
        let Some(start) = start else { break };
        let token = token(&text[start..]).unwrap_or_default();
        let mention = classify(token);
        from = start + mention.as_ref().map_or(token.len(), |(_, length, _)| *length);
        if let Some((kind, length, value)) = mention {
            found.push(MentionRange { kind, value, range: base + start..base + start + length });
        }
    }
    found
}

fn run(text: &str, keep: impl Fn(char) -> bool) -> &str {
    &text[..text.find(|char| !keep(char)).unwrap_or(text.len())]
}

/// `prefix` and the characters after it that `keep` takes, at least one.
fn with<'a>(text: &'a str, prefix: &str, keep: impl Fn(char) -> bool) -> Option<&'a str> {
    let rest = run(text.strip_prefix(prefix)?, keep);
    (!rest.is_empty()).then(|| &text[..prefix.len() + rest.len()])
}

fn number<'a>(text: &'a str, prefix: &str, dash: bool) -> Option<&'a str> {
    let token = with(text, prefix, |char| char.is_ascii_digit())?;
    let next = text[token.len()..].chars().next();
    next.is_none_or(|char| !(char.is_alphanumeric() || char == '_' || dash && char == '-')).then_some(token)
}

fn token(text: &str) -> Option<&str> {
    let word = |char: char| char.is_ascii_alphanumeric() || "_.-".contains(char);
    let link = |char: char| !char.is_whitespace() && !"<>\"')]".contains(char);
    with(text, "agent://threads/", link)
        .or_else(|| with(text, "ade://session/", link))
        .or_else(|| with(text, "@thread:", word))
        .or_else(|| number(text, "@#", false))
        .or_else(|| with(text, "@", |char| !char.is_whitespace() && char != '@'))
        .or_else(|| number(text, "#", true))
        .or_else(|| with(text, "/skill:", word))
        .or_else(|| with(text, "$", word).filter(|token| token.as_bytes()[1].is_ascii_alphabetic()))
}

/// What a token names, and how much of it is the mention: punctuation after it is the sentence's.
fn classify(token: &str) -> Option<(MentionKind, usize, String)> {
    let mention = |kind, text: &str, value: &str| (!value.is_empty()).then(|| (kind, text.len(), value.to_string()));
    for prefix in ["agent://threads/", "ade://session/"] {
        if token.starts_with(prefix) {
            let text = token.trim_end_matches(['.', ',', ';', ':', '!', '?']);
            let id = text.get(prefix.len()..)?.split(['?', '#']).next()?;
            return mention(MentionKind::Thread, text, &percent_encoding::percent_decode_str(id).decode_utf8().unwrap_or(id.into()));
        }
    }
    if let Some(id) = token.strip_prefix("@#")
        && id.bytes().all(|byte| byte.is_ascii_digit())
    {
        return mention(MentionKind::PullRequest, token, id);
    }
    let text = token.trim_end_matches(['.', '-']);
    if token.starts_with("@thread:") {
        return mention(MentionKind::Thread, text, text.get("@thread:".len()..)?);
    }
    if token.starts_with('@') {
        let text = token.trim_end_matches(|char| ".,;:!?)]}'\"".contains(char));
        return mention(MentionKind::File, text, text.get(1..)?);
    }
    if let Some(id) = token.strip_prefix('#') {
        return mention(MentionKind::PullRequest, token, id);
    }
    mention(MentionKind::Skill, text, text.strip_prefix("/skill:").or_else(|| text.strip_prefix('$'))?)
}

/// The stretches of `text` outside fenced blocks and inline code.
fn prose_ranges(text: &str) -> Vec<Range<usize>> {
    let mut prose = Vec::new();
    let mut at = 0;
    for fence in fences(text) {
        if fence.start > at {
            outside_code(text, at..fence.start, &mut prose);
        }
        at = text.len().min(fence.end + 1);
    }
    if at < text.len() {
        outside_code(text, at..text.len(), &mut prose);
    }
    prose
}

fn outside_code(text: &str, part: Range<usize>, prose: &mut Vec<Range<usize>>) {
    let bytes = text.as_bytes();
    let ticks = |at: usize| bytes[at..part.end].iter().take_while(|byte| **byte == b'`').count();
    let (mut from, mut at) = (part.start, part.start);
    while at < part.end {
        let open = ticks(at);
        if open == 0 {
            at += 1;
            continue;
        }
        // The same number of ticks closes it, on the same line.
        let mut end = at + open;
        let mut closed = None;
        while end < part.end && bytes[end] != b'\n' {
            let run = ticks(end);
            if run == open {
                closed = Some(end + run);
                break;
            }
            end += run.max(1);
        }
        let Some(end) = closed else {
            at += 1;
            continue;
        };
        if at > from {
            prose.push(from..at);
        }
        (from, at) = (end, end);
    }
    if from < part.end {
        prose.push(from..part.end);
    }
}

/// Every fenced block, as CommonMark closes them: by a fence of the same character, at least as long, with nothing after
/// it. An unclosed block runs to the end of the text.
fn fences(text: &str) -> Vec<Range<usize>> {
    let mut blocks = Vec::new();
    let mut open: Option<(usize, char, usize)> = None;
    let mut start = 0;
    for line in text.split('\n') {
        let end = start + line.len();
        let body = line.trim_start_matches(' ');
        let marker = body.chars().next().filter(|char| line.len() - body.len() < 4 && "`~".contains(*char));
        let length = marker.map_or(0, |marker| run(body, |char| char == marker).len());
        let info = &body[length..];
        match (open, marker.filter(|_| length >= 3)) {
            (Some((from, with, least)), Some(marker)) if marker == with && length >= least && info.trim().is_empty() => {
                blocks.push(from..end);
                open = None;
            }
            // A backtick fence cannot have a backtick in its info string: that line is inline code.
            (None, Some(marker)) if marker == '~' || !info.contains('`') => open = Some((start, marker, length)),
            _ => {}
        }
        start = end + 1;
    }
    blocks.extend(open.map(|(from, ..)| from..text.len()));
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(text: &str) -> Vec<String> {
        mention_ranges(text).into_iter().map(|mention| format!("{:?} {}", mention.kind, mention.value)).collect()
    }

    #[test]
    fn a_mention_starts_a_word_and_leaves_the_sentences_punctuation() {
        assert_eq!(values("(@src/a.rs), $review-pr. #12 and @thread:ab-1. mail@me.com"), ["File src/a.rs", "Skill review-pr", "PullRequest 12", "Thread ab-1"]);
        assert_eq!(values("agent://threads/a%20b?x=1, @#7 #8a $5"), ["Thread a b", "PullRequest 7"]);
    }

    #[test]
    fn code_has_no_mentions() {
        assert_eq!(values("`@a.rs` @b.rs ``@c ` @d`` `x`@e.rs\n```\n@f.rs\n```\n@g.rs"), ["File b.rs", "File g.rs"]);
        assert_eq!(values("~~~\n@a.rs"), Vec::<String>::new());
    }
}
