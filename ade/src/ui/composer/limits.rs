//! The limits of one message (`composer-limits.ts`), after T3 Code's `composerSubmission.ts` and `textPaste.ts`.
//! Characters are counted in UTF-16 units, as the web and T3 Code count them.
//!
//! Copyright (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use std::ops::Range;

use super::attachments::LIMITS;

pub const MAX_PROMPT_CHARS: usize = 120_000;
/// A paste this large, in characters or in bytes, is attached as a file instead of filling the field.
const PASTE_ATTACHMENT_BYTES: usize = 32 * 1024;

pub const PASTE_REJECTED: (&str, &str) = ("Pasted text is too large for this message", "Remove some text or an attachment, then paste again.");

pub fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

/// `1,234,567`.
pub fn grouped(number: usize) -> String {
    let digits = number.to_string();
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// Why the prompt cannot be sent as long as it is. Counted as it is sent: without the space around it.
pub fn length_problem(text: &str) -> Option<String> {
    let excess = units(text.trim()).checked_sub(MAX_PROMPT_CHARS).filter(|excess| *excess > 0)?;
    let characters = if excess == 1 { "character" } else { "characters" };
    Some(format!("Prompt is {} {characters} over the {}-character limit. Shorten or split it before sending.", grouped(excess), grouped(MAX_PROMPT_CHARS)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paste {
    Inline,
    Attachment,
    Reject,
}

/// Where `pasted` goes that replaces `selected` of `value`: into the field, into a file when it is large or would push
/// the prompt over its limit, or nowhere when it fits neither way. `files` are those the message already holds.
pub fn paste_disposition(pasted: &str, value: &str, selected: Range<usize>, files: usize) -> Paste {
    if pasted.is_empty() {
        return Paste::Inline;
    }
    let over_limit = units(value) - units(&value[selected]) + units(pasted) > MAX_PROMPT_CHARS;
    if !over_limit && pasted.len() < PASTE_ATTACHMENT_BYTES {
        return Paste::Inline;
    }
    // Larger than a file of a message may be: it fits neither as text nor as an attachment.
    if pasted.len() as u64 > LIMITS.other {
        return Paste::Reject;
    }
    match (files < LIMITS.files, over_limit) {
        (true, _) => Paste::Attachment,
        (false, true) => Paste::Reject,
        (false, false) => Paste::Inline,
    }
}

/// `pasted-text.txt`, then `pasted-text-2.txt`: a name no file of the message has yet.
pub fn pasted_file_name<'a>(existing: impl Iterator<Item = &'a str>) -> String {
    let names: Vec<String> = existing.map(str::to_lowercase).collect();
    let candidates = std::iter::once("pasted-text.txt".to_string()).chain((2..).map(|number| format!("pasted-text-{number}.txt")));
    candidates.into_iter().find(|name| !names.contains(name)).expect("a list of names has an end")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prompt_over_the_limit_says_by_how_much() {
        assert_eq!(length_problem(&format!("  {}  ", "a".repeat(MAX_PROMPT_CHARS))), None);
        assert_eq!(length_problem(&"a".repeat(MAX_PROMPT_CHARS + 1)).unwrap(), "Prompt is 1 character over the 120,000-character limit. Shorten or split it before sending.");
        assert!(length_problem(&"a".repeat(MAX_PROMPT_CHARS + 1234)).unwrap().starts_with("Prompt is 1,234 characters over"));
        assert_eq!([grouped(999), grouped(1000), grouped(1_234_567)], ["999", "1,000", "1,234,567"]);
    }

    #[test]
    fn a_large_paste_becomes_a_file_while_the_message_takes_one() {
        let paste = |pasted: usize, value: usize, selected: Range<usize>, files: usize| paste_disposition(&"p".repeat(pasted), &"v".repeat(value), selected, files);
        assert_eq!([paste(10, 0, 0..0, 0), paste(PASTE_ATTACHMENT_BYTES - 1, 0, 0..0, 0)], [Paste::Inline; 2]);
        assert_eq!(paste(PASTE_ATTACHMENT_BYTES, 0, 0..0, 0), Paste::Attachment);
        assert_eq!(paste_disposition(&"ż".repeat(PASTE_ATTACHMENT_BYTES / 2), "", 0..0, 0), Paste::Attachment);
        assert_eq!(paste(11, MAX_PROMPT_CHARS - 10, 0..0, 0), Paste::Attachment);
        assert_eq!(paste(11, MAX_PROMPT_CHARS - 10, 0..1, 0), Paste::Inline);
        assert_eq!(paste(11, MAX_PROMPT_CHARS - 10, 0..0, LIMITS.files), Paste::Reject);
        assert_eq!(paste(PASTE_ATTACHMENT_BYTES, 0, 0..0, LIMITS.files), Paste::Inline);
        assert_eq!(paste(LIMITS.other as usize + 1, 0, 0..0, 0), Paste::Reject);
    }

    #[test]
    fn a_pasted_file_has_a_name_of_its_own() {
        assert_eq!(pasted_file_name([].into_iter()), "pasted-text.txt");
        assert_eq!(pasted_file_name(["Pasted-Text.txt", "pasted-text-2.txt"].into_iter()), "pasted-text-3.txt");
    }
}
