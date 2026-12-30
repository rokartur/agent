//! What the word under the caret asks for: `/` commands, `$` skills, `:` a skill's text, `@` files and other context,
//! `#` pull requests. After T3 Code's `packages/shared/src/composerTrigger.ts` at
//! 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026 T3 Tools Inc. MIT license in
//! ade/web/public/licenses/t3-code-MIT.txt.

use std::ops::Range;
use std::sync::LazyLock;

use onig::Regex;

use super::tokens::regex;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TriggerKind {
    Command,
    Skill,
    Expand,
    Mention,
    PullRequest,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Trigger {
    pub kind: TriggerKind,
    /// What was typed after the trigger character.
    pub query: String,
    /// The token in the text, trigger character included: what a pick replaces.
    pub range: Range<usize>,
    /// Whether only white space comes before the token: commands of the agent run only from there.
    pub at_start: bool,
}

// `$5`, `$10k`, `$5-10`, `$20/month`, `$1,000+`, with the punctuation that ends a sentence: money, not a skill.
static MONEY: LazyLock<Regex> = LazyLock::new(|| regex(r"\A[0-9][0-9.,]*[kKmMbB]?(?:[\-–][0-9][0-9.,]*[kKmMbB]?)?(?:/\p{L}+)?\+?[.,;:!?)\]]*\z"));
// `@table.tsx:266-271`, `@terminal-1:12`: lines of something already named, not a search.
static LINE_REFERENCE: LazyLock<Regex> = LazyLock::new(|| regex(r":[0-9]+(?:-[0-9]+)?\z"));
static PULL_REQUEST: LazyLock<Regex> = LazyLock::new(|| regex(r"\A(?:[\p{L}\p{N}][\p{L}\p{M}\p{N}_\-]*)?\z"));

/// The trigger the caret is in. The token runs from the last white space to the caret.
pub fn detect_trigger(text: &str, caret: usize) -> Option<Trigger> {
    let before = &text[..caret.min(text.len())];
    let start = before.rfind(char::is_whitespace).map_or(0, |at| at + before[at..].chars().next().map_or(1, char::len_utf8));
    let token = &before[start..];
    let found = |kind, start: usize, query: &str| Some(Trigger { kind, query: query.into(), range: start..before.len(), at_start: before[..start].trim().is_empty() });
    if let Some(query) = token.strip_prefix('/') {
        // A second slash or a backslash makes it a path.
        return if before.starts_with('!') || query.contains(['/', '\\']) { None } else { found(TriggerKind::Command, start, query) };
    }
    if let Some(query) = token.strip_prefix('$') {
        return if MONEY.find(query).is_some() { None } else { found(TriggerKind::Skill, start, query) };
    }
    if let Some(query) = token.strip_prefix('@') {
        return if !query.starts_with("thread:") && LINE_REFERENCE.find(query).is_some() { None } else { found(TriggerKind::Mention, start, query) };
    }
    if let Some(query) = token.strip_prefix(':') {
        return if query.chars().next().is_none_or(|first| first.is_alphanumeric() || first == '_' || first == '-') { found(TriggerKind::Expand, start, query) } else { None };
    }
    // `#12`, and `(#12` in a sentence.
    let opened = usize::from(token.starts_with(['(', '[', '{']));
    let query = token[opened..].strip_prefix('#')?;
    if PULL_REQUEST.find(query).is_some() { found(TriggerKind::PullRequest, start + opened, query) } else { None }
}

/// `text` with `replacement` over the trigger's token, and where the caret goes. A replacement that ends in a space
/// takes the place of one space after the token, so picking in the middle of a sentence does not leave two.
pub fn replace_trigger(text: &str, range: &Range<usize>, replacement: &str) -> (String, usize) {
    let after = &text[range.end..];
    let after = if replacement.ends_with(' ') { after.strip_prefix(' ').unwrap_or(after) } else { after };
    (format!("{}{replacement}{after}", &text[..range.start]), range.start + replacement.len())
}

/// A slash skill runs only at the beginning: the prompt before it becomes its arguments, and what follows the caret stays.
pub fn insert_skill_command(text: &str, range: &Range<usize>, command: &str) -> (String, usize) {
    let before = text[..range.start].trim_end();
    (format!("{command}{before}{}", &text[range.end..]), command.len() + before.len())
}
