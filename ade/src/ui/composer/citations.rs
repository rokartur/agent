//! A reply quoted in the draft, after T3 Code's citations at 3f4e5a2 (`AssistantCitationChip.tsx`,
//! `packages/shared/src/assistantCitations.ts`, `lib/assistantTextSelection.ts`): the quote is a Markdown block quote, plain
//! text the agent reads, so the draft, the stash, the queue and a copy and paste all keep it. The window remembers where a
//! quote came from and draws it as a chip that leads back there; the comment on a quote is what is typed under it.
//! Copyright (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::LazyLock;

use gpui_kit::{App, Global};
use onig::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::markdown::Edit;
use super::tokens::{fences, lines_of, regex};
use crate::storage;

/// Where a quote was taken from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Source {
    pub session: String,
    /// The id of the quoted row, for the thread to reveal.
    pub row: i64,
    /// The prompts up to and including the quoted turn.
    pub turns: u64,
    /// The quote is how a response starts, and the message replies to that response.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reply: bool,
}

/// A quote the window knows the source of: what its chip shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Quote {
    /// Its lines, from the first `>` to the end of the last one.
    pub range: Range<usize>,
    pub source: Source,
    pub label: String,
    /// Something is typed under the quote.
    pub commented: bool,
}

/// T3 Code's `assistantCitationLabel`: a chip shows this much of a quote.
const LABEL_CHARS: usize = 64;
/// T3 Code's `RESPONSE_OPENING_LENGTH`: how much of a response a reply carries, enough to recognise it.
const REPLY_OPENING_CHARS: usize = 300;
/// A quote longer than this is not one a selection may hold (`CITATION_MAX_CHARS`).
pub const MAX_CHARS: usize = 8_000;
/// A draft longer than this shows no chips, as it shows no styles.
const QUOTES_LIMIT: usize = 20_000;

/// The first `max` characters of `text`, with `…` when something was cut.
fn cut(text: &str, max: usize) -> String {
    let mut units = 0;
    let end = text.char_indices().find(|(_, letter)| {
        units += letter.len_utf16();
        units > max
    });
    end.map_or(text.into(), |(end, _)| format!("{}…", text[..end].trim_end()))
}

/// `text` as block-quote lines, as a citation is written.
pub fn quote_markdown(text: &str) -> String {
    text.split('\n').map(|line| if line.is_empty() { ">".into() } else { format!("> {line}") }).collect::<Vec<_>>().join("\n")
}

/// The text a quote's lines quote.
fn text_of_quote(markdown: &str) -> String {
    let unquoted = |line: &str| line.strip_prefix('>').map_or(line, |line| line.strip_prefix(' ').unwrap_or(line)).to_string();
    markdown.split('\n').map(unquoted).collect::<Vec<_>>().join("\n")
}

/// What a chip says of a quote: its text on one line, cut at 64 characters.
pub fn label(text: &str) -> String {
    cut(&text.split_whitespace().collect::<Vec<_>>().join(" "), LABEL_CHARS)
}

/// How a response starts: what a reply to it quotes.
pub fn reply_opening(text: &str) -> String {
    cut(text.trim(), REPLY_OPENING_CHARS)
}

/// The draft with the quote in it as a block of its own, and the caret under it, where its comment is typed. A citation
/// goes where the caret is; a reply's quote goes before the whole draft, the caret after it.
pub fn insert_quote(draft: &str, caret: usize, markdown: &str, reply: bool) -> Edit {
    if reply {
        let text = format!("{markdown}\n\n{}", draft.trim_start_matches('\n'));
        let end = text.len();
        return Edit::at(text, end);
    }
    let before = draft[..caret].trim_end_matches('\n').trim_end_matches([' ', '\t']);
    let head = format!("{before}{}{markdown}\n\n", if before.is_empty() { "" } else { "\n\n" });
    Edit::at(format!("{head}{}", draft[caret..].trim_start_matches('\n')), head.len())
}

/// The places of every block quote of the text. Lines of a code block are code.
pub fn quote_blocks(text: &str) -> Vec<Range<usize>> {
    let code = fences(text);
    let mut blocks: Vec<Range<usize>> = Vec::new();
    let mut open = false;
    for line in lines_of(text) {
        let quoted = line.text.starts_with('>') && !code.iter().any(|fence| fence.start <= line.start && line.start <= fence.end);
        match blocks.last_mut() {
            Some(block) if quoted && open => block.end = line.end(),
            _ if quoted => blocks.push(line.start..line.end()),
            _ => {}
        }
        open = quoted;
    }
    blocks
}

static PARAGRAPH_END: LazyLock<Regex> = LazyLock::new(|| regex(r"\n[ \t]*\n"));

/// The draft with the comment of the quote that ends at `end` selected: the paragraph under it. A quote with nothing under
/// it, or with another quote there, gets an empty line for it.
pub fn comment_place(draft: &str, end: usize) -> Edit {
    let next = draft[end..].trim_start_matches('\n');
    if next.is_empty() || next.starts_with('>') {
        let head = format!("{}\n\n", &draft[..end]);
        return Edit::at(if next.is_empty() { head.clone() } else { format!("{head}\n\n{next}") }, head.len());
    }
    let start = draft.len() - next.len();
    Edit { text: draft.into(), start, end: PARAGRAPH_END.find(next).map_or(draft.len(), |(stop, _)| start + stop) }
}

/// The draft with this comment under the quote that ends at `end`, in place of the one there if it `replaces` it, and the
/// caret after it. A comment is one paragraph, so the empty lines in it go.
pub fn with_comment(draft: &str, end: usize, comment: &str, replaces: bool) -> Edit {
    let comment = comment.trim().lines().filter(|line| !line.trim().is_empty()).collect::<Vec<_>>().join("\n");
    let place = comment_place(draft, end);
    let rest = if replaces { &place.text[place.end..] } else { &place.text[place.start..] };
    let rest = rest.trim_start_matches('\n');
    let head = format!("{}{comment}", &place.text[..place.start]);
    let gap = if rest.is_empty() || comment.is_empty() { "" } else { "\n\n" };
    Edit::at(format!("{head}{gap}{rest}"), head.len())
}

/// The draft without the quote and the blank line that set it apart. What was typed stays.
pub fn remove_quote(draft: &str, block: &Range<usize>) -> Edit {
    let after = &draft[block.end..];
    let after = after.strip_prefix("\n\n").or_else(|| after.strip_prefix('\n')).unwrap_or(after);
    let before = &draft[..block.start];
    let before = if after.is_empty() { before.trim_end_matches('\n') } else { before };
    Edit::at(format!("{before}{after}"), before.len())
}

/// The quotes of a draft the window knows the source of, in the order they are written.
pub fn quotes_of(text: &str, source_of: impl Fn(&str) -> Option<Source>) -> Vec<Quote> {
    if text.len() > QUOTES_LIMIT || !text.contains('>') {
        return Vec::new();
    }
    let quote = |range: Range<usize>| {
        let markdown = &text[range.clone()];
        let place = comment_place(text, range.end);
        Some(Quote { source: source_of(markdown)?, label: label(&text_of_quote(markdown)), commented: place.start != place.end, range })
    };
    quote_blocks(text).into_iter().filter_map(quote).collect()
}

/// The key a quote is remembered by: 53 bits of its lines as 14 hex digits (cyrb53 over UTF-16, as the stored ones). It
/// stands for the text without holding any of it, so the list of sources can be stored where a session's draft could not.
fn key(markdown: &str) -> String {
    let (mut high, mut low) = (0xdeadbeef_u32, 0x41c6ce57_u32);
    for unit in markdown.encode_utf16() {
        high = (high ^ u32::from(unit)).wrapping_mul(2654435761);
        low = (low ^ u32::from(unit)).wrapping_mul(1597334677);
    }
    high = (high ^ (high >> 16)).wrapping_mul(2246822507) ^ (low ^ (low >> 13)).wrapping_mul(3266489909);
    low = (low ^ (low >> 16)).wrapping_mul(2246822507) ^ (high ^ (high >> 13)).wrapping_mul(3266489909);
    format!("{:014x}", (u64::from(low & 0x1f_ffff) << 32) + u64::from(high))
}

const KEY: &str = "ade:composer-citations:v1";
/// The newest quotes are remembered; an older one is then only its text.
const REMEMBERED: usize = 400;

/// Where the quotes of this window's drafts came from: what turns one back into a chip after a session switch, a stash, a
/// paste or a restart. Never the quoted text, and a private session's quote is kept in memory only.
struct Sources {
    /// The oldest first.
    list: Vec<(String, Source)>,
    memory_only: BTreeSet<String>,
}

impl Global for Sources {}

fn sources(cx: &mut App) -> &mut Sources {
    if !cx.has_global::<Sources>() {
        // Another version's value reads as empty.
        let stored: Map<String, Value> = storage::load(KEY, cx).unwrap_or_default();
        let mut list: Vec<_> = stored.into_iter().filter_map(|(key, source)| Some((key, serde_json::from_value(source).ok()?))).collect();
        list.drain(..list.len().saturating_sub(REMEMBERED));
        cx.set_global(Sources { list, memory_only: BTreeSet::new() });
    }
    cx.global_mut::<Sources>()
}

/// Remembers where the quote with these lines came from. `persist` is false for a private session.
pub fn remember(markdown: &str, source: Source, persist: bool, cx: &mut App) {
    let known = sources(cx);
    let key = key(markdown);
    // Quoted again: it is the newest.
    known.list.retain(|(other, _)| *other != key);
    if persist {
        known.memory_only.remove(&key)
    } else {
        known.memory_only.insert(key.clone())
    };
    known.list.push((key, source));
    known.list.drain(..known.list.len().saturating_sub(REMEMBERED));
    let stored = known.list.iter().filter(|(key, _)| !known.memory_only.contains(key));
    let stored: Map<String, Value> = stored.filter_map(|(key, source)| Some((key.clone(), serde_json::to_value(source).ok()?))).collect();
    storage::save(KEY, &stored, cx);
}

/// The quotes of a draft whose source the window knows.
pub fn known_quotes(text: &str, cx: &mut App) -> Vec<Quote> {
    let known = &sources(cx).list;
    quotes_of(text, |markdown| {
        let key = key(markdown);
        known.iter().find(|(other, _)| *other == key).map(|(_, source)| source.clone())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blocks(text: &str) -> Vec<&str> {
        quote_blocks(text).into_iter().map(|range| &text[range]).collect()
    }

    fn source(row: i64, reply: bool) -> Source {
        Source { session: "s".into(), row, turns: 2, reply }
    }

    #[test]
    fn a_quote_is_a_markdown_block_quote() {
        assert_eq!(quote_markdown("one\n\ntwo"), "> one\n>\n> two");
        assert_eq!(text_of_quote("> one\n>\n>two"), "one\n\ntwo");
        assert_eq!(label("  one\n two "), "one two");
        assert_eq!(label(&"a".repeat(65)), format!("{}…", "a".repeat(64)));
        assert_eq!(label(&format!("{}😀", "a".repeat(63))), format!("{}…", "a".repeat(63)));
        assert_eq!(reply_opening(&format!("{} b", "a".repeat(300))), format!("{}…", "a".repeat(300)));
    }

    #[test]
    fn a_quote_goes_where_the_caret_is_and_a_replys_before_the_draft() {
        assert_eq!(insert_quote("", 0, "> q", false), Edit::at("> q\n\n", 5));
        assert_eq!(insert_quote("before after", 7, "> q", false), Edit::at("before\n\n> q\n\nafter", 13));
        assert_eq!(insert_quote("before \n\nafter", 9, "> q", false), Edit::at("before\n\n> q\n\nafter", 13));
        assert_eq!(insert_quote("\ntyped", 2, "> q", true), Edit::at("> q\n\ntyped", 10));
    }

    #[test]
    fn quoted_lines_are_blocks_but_not_in_code() {
        assert_eq!(blocks("> one\n> two\n\ntext\n> three"), ["> one\n> two", "> three"]);
        assert_eq!(blocks("```\n> code\n```\n> a quote"), ["> a quote"]);
        assert!(blocks("a > b").is_empty());
    }

    #[test]
    fn the_quotes_the_window_knows_are_the_chips() {
        let source_of = |markdown: &str| match markdown {
            "> one\n> two" => Some(source(7, false)),
            "> opening" => Some(source(9, true)),
            _ => None,
        };
        let text = "> opening\n\nreply\n\n> one\n> two\n\n> typed by hand\n";
        let quotes = quotes_of(text, source_of);
        assert_eq!(quotes.iter().map(|quote| (quote.label.as_str(), quote.source.row, quote.commented)).collect::<Vec<_>>(), [("opening", 9, true), ("one two", 7, false)]);
        assert!(quotes_of("> one\n> two and more\n", source_of).is_empty());
        assert!(quotes_of(&format!("> one\n> two\n\n{}", "x".repeat(20_001)), source_of).is_empty());
    }

    #[test]
    fn a_removed_quote_takes_the_blank_line_that_set_it_apart() {
        let remove = |text: &str| remove_quote(text, &quote_blocks(text)[0]);
        assert_eq!(remove("intro\n\n> q\n\ncomment"), Edit::at("intro\n\ncomment", 7));
        assert_eq!(remove("> q\n\n"), Edit::at("", 0));
        assert_eq!(remove("intro\n\n> q\n\n"), Edit::at("intro", 5));
    }

    #[test]
    fn the_comment_of_a_quote_is_the_paragraph_under_it() {
        let place = |text: &str| comment_place(text, quote_blocks(text)[0].end);
        let text = "> q\n\nfirst line\nsecond line\n\nanother paragraph";
        assert_eq!(&text[place(text).start..place(text).end], "first line\nsecond line");
        assert_eq!(place("> q"), Edit::at("> q\n\n", 5));
        assert_eq!(place("> q\n\n"), Edit::at("> q\n\n", 5));
        // Between two quotes the comment gets room of its own.
        let between = place("> first\n\n> second\n\n");
        assert_eq!(between, Edit::at("> first\n\n\n\n> second\n\n", 9));
        assert_eq!(blocks(&between.text), ["> first", "> second"]);
    }

    #[test]
    fn a_comment_is_written_under_its_quote_alone() {
        let write = |draft: &str, comment: &str, replaces: bool| {
            let edit = with_comment(draft, quote_blocks(draft)[0].end, comment, replaces);
            (edit.text.clone(), edit.text[..edit.start].len())
        };
        assert_eq!(write("> a\n\n", "Why?", false), ("> a\n\nWhy?".into(), 9));
        assert_eq!(write("> a\n\nWhy?", "How?", true), ("> a\n\nHow?".into(), 9));
        // What followed the quote before it had a comment stays, and so does the next quote.
        assert_eq!(write("> a\n\nThe rest", "Why?", false).0, "> a\n\nWhy?\n\nThe rest");
        assert_eq!(write("> a\n\n> b\n\nTwo", "One", true).0, "> a\n\nOne\n\n> b\n\nTwo");
        assert_eq!(write("> a\n\nWhy?\n\nThe rest", "", true).0, "> a\n\nThe rest");
        // An empty line would end the comment there.
        assert_eq!(write("> a\n\n", " One\n\n  \nTwo\n", false).0, "> a\n\nOne\nTwo");
    }

    #[test]
    fn a_key_says_nothing_of_the_text() {
        assert_eq!(key("> one"), key("> one"));
        assert_ne!(key("> one"), key("> one "));
        assert_eq!(key("> the secret plan").len(), 14);
        // Computed by the web interface's `citationKey`, whose stored keys this one reads.
        assert_eq!([key(""), key("> żółw 😀")], ["0bdcb81aee8d83", "0e9d07210072dc"]);
    }
}
