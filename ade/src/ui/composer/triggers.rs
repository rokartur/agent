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

#[cfg(test)]
mod tests {
    use super::TriggerKind::*;
    use super::*;

    fn at(text: &str) -> Option<(TriggerKind, String, usize, bool)> {
        detect_trigger(text, text.len()).map(|trigger| {
            assert_eq!(trigger.range.end, text.len());
            (trigger.kind, trigger.query, trigger.range.start, trigger.at_start)
        })
    }

    #[test]
    fn a_slash_opens_the_commands_and_a_path_does_not() {
        assert_eq!(at("/"), Some((Command, "".into(), 0, true)));
        assert_eq!(at("  /rev"), Some((Command, "rev".into(), 2, true)));
        assert_eq!(at("/skill:rev"), Some((Command, "skill:rev".into(), 0, true)));
        assert_eq!(at("please /mo"), Some((Command, "mo".into(), 7, false)));
        assert_eq!(at("line one\n/mo"), Some((Command, "mo".into(), 9, false)));
        for path in ["!echo /rev", "!!echo /rev", "/usr/bin", "see /src/main", "C:\\dir /a\\b", "src/main", "", "hello", "/model "] {
            assert_eq!(at(path), None, "{path}");
        }
    }

    #[test]
    fn the_caret_decides_which_token_is_read() {
        let query = |caret| detect_trigger("/model later", caret).map(|trigger| (trigger.query, trigger.range));
        assert_eq!(query(6), Some(("model".into(), 0..6)));
        assert_eq!(query(3), Some(("mo".into(), 0..3)));
        assert_eq!(query(9), None);
        assert_eq!(detect_trigger("@a", 0), None);
    }

    #[test]
    fn a_dollar_opens_the_skills_unless_it_is_money() {
        assert_eq!(at("$"), Some((Skill, "".into(), 0, true)));
        assert_eq!(at("run $rev"), Some((Skill, "rev".into(), 4, false)));
        for money in ["$5", "$10k", "$5-10", "$20/month", "$1,000+", "$3.50", "$12.", "$40)", "a$b"] {
            assert_eq!(at(&format!("costs {money}")), None, "{money}");
        }
    }

    #[test]
    fn a_colon_expands_a_skill_only_at_the_start_of_a_word() {
        assert_eq!(at(":"), Some((Expand, "".into(), 0, true)));
        assert_eq!(at("use :rev-2"), Some((Expand, "rev-2".into(), 4, false)));
        for text in ["12:30", "note:", ":)", "::"] {
            assert_eq!(at(text), None, "{text}");
        }
    }

    #[test]
    fn an_at_sign_opens_the_mentions_and_a_hash_the_pull_requests() {
        assert_eq!(at("@"), Some((Mention, "".into(), 0, true)));
        assert_eq!(at("see @src/ma"), Some((Mention, "src/ma".into(), 4, false)));
        assert_eq!(at("@thread:ab"), Some((Mention, "thread:ab".into(), 0, true)));
        assert_eq!(at("@#12"), Some((Mention, "#12".into(), 0, true)));
        assert_eq!(at("#"), Some((PullRequest, "".into(), 0, true)));
        assert_eq!(at("fixes #12"), Some((PullRequest, "12".into(), 6, false)));
        assert_eq!(at("(#fix-menu"), Some((PullRequest, "fix-menu".into(), 1, false)));
        for text in ["@table.tsx:266-271", "@terminal-1:12", "mail@host", "##", "a#1"] {
            assert_eq!(at(text), None, "{text}");
        }
    }

    #[test]
    fn a_pick_takes_the_place_of_the_token() {
        assert_eq!(replace_trigger("see @ma now", &(4..7), "@src/main.rs "), ("see @src/main.rs now".into(), 17));
        assert_eq!(replace_trigger("/mo  rest", &(0..3), "/model "), ("/model  rest".into(), 7));
        assert_eq!(replace_trigger("/mo", &(0..3), "/model "), ("/model ".into(), 7));
        assert_eq!(replace_trigger("a /model b", &(2..8), ""), ("a  b".into(), 2));
    }

    #[test]
    fn a_slash_skill_takes_the_prompt_as_its_arguments() {
        let draft = "check pears /rev today";
        let trigger = detect_trigger(draft, 16).unwrap();
        assert_eq!(insert_skill_command(draft, &trigger.range, "/skill:review "), ("/skill:review check pears today".into(), 25));
    }
}
