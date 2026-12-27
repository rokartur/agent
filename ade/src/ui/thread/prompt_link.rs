//! A link that fills the draft of a new session with a prompt, `agent://new?prompt=…` (`promptLinkFor` in
//! `desktop-prompt-link.ts`, after T3 Code's promptLinks.ts at 3f4e5a2). A link never sends: any web page can open one,
//! so a person reads the prompt first.

/// In UTF-16 units, as the web counts.
const MAX_PROMPT: usize = 8_000;

/// Characters that let a model read what the person reviewing the prompt cannot see: controls but tab and line feed,
/// fillers, bidi marks and overrides, zero-width characters, variation selectors, format controls and the tag block.
const HIDDEN: [(u32, u32); 22] = [
    (0x0000, 0x0008),
    (0x000b, 0x000c),
    (0x000e, 0x001f),
    (0x007f, 0x009f),
    (0x00ad, 0x00ad),
    (0x034f, 0x034f),
    (0x061c, 0x061c),
    (0x115f, 0x1160),
    (0x17b4, 0x17b5),
    (0x180b, 0x180f),
    (0x200b, 0x200c),
    (0x200e, 0x200f),
    (0x202a, 0x202e),
    (0x2060, 0x206f),
    (0x3164, 0x3164),
    (0xfe00, 0xfe0d),
    (0xfeff, 0xfeff),
    (0xffa0, 0xffa0),
    (0xfff0, 0xfffb),
    (0x1bca0, 0x1bca3),
    (0x1d173, 0x1d17a),
    (0xe0000, 0xe0fff),
];
const JOINER: char = '\u{200d}';

fn hidden(char: char) -> bool {
    HIDDEN.iter().any(|(first, last)| (*first..=*last).contains(&(char as u32)))
}

fn emoji_part(char: Option<&char>) -> bool {
    char.is_some_and(|char| matches!(*char as u32, 0x1f000..=0x1faff | 0x2190..=0x2bff | 0xfe0f))
}

/// A message's text as the composer sends it: no leading blank lines, no trailing space, a single line trimmed.
fn trim_message(text: &str) -> &str {
    // Everything up to the last line end that only blanks precede.
    let blank = text.len() - text.trim_start().len();
    let from = text[..blank].rfind('\n').map_or(0, |at| at + 1);
    let trimmed = text[from..].trim_end();
    let body = trimmed.trim_start();
    let command = body.strip_prefix('/').is_some_and(|rest| {
        let name = rest.find(|char: char| char.is_whitespace() || char == '/').unwrap_or(rest.len());
        name > 0 && !rest[name..].starts_with('/')
    });
    if trimmed.contains('\n') && !command { trimmed } else { body }
}

/// The prompt without the characters nobody sees.
fn visible(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace(['\r', '\u{2028}', '\u{2029}'], "\n");
    let seen: Vec<char> = text.chars().filter(|char| !hidden(*char)).collect();
    // A joiner stays only inside an emoji sequence, where it draws one glyph.
    let joins = |ix: usize| emoji_part(ix.checked_sub(1).and_then(|before| seen.get(before))) && emoji_part(seen.get(ix + 1));
    let kept: String = seen.iter().enumerate().filter(|(ix, char)| **char != JOINER || joins(*ix)).map(|(_, char)| *char).collect();
    trim_message(&kept).to_string()
}

/// A saved key's name, private file path and instructions belong to the session they were given in, so a link never has
/// them: `NAME (saved in `…/secrets/files/<32 hex>`; read it inside commands and never print it)`.
fn without_secrets(text: &str) -> String {
    const SAVED: &str = " (saved in `";
    const ASKED: &str = "`; read it inside commands and never print it)";
    let mut kept = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.to_ascii_lowercase().find(SAVED) {
        let after = &rest[at + SAVED.len()..];
        let end = after.find(['`', '\r', '\n']).filter(|end| after[*end..].get(..ASKED.len()).is_some_and(|tail| tail.eq_ignore_ascii_case(ASKED)));
        let name = rest[..at].rfind(|char: char| !(char.is_ascii_alphanumeric() || char == '_')).map_or(0, |before| before + rest[before..].chars().next().map_or(1, char::len_utf8));
        let named = (1..=64).contains(&(at - name)) && !rest[name..].starts_with(|char: char| char.is_ascii_digit());
        match end.filter(|end| named && secret_file(&after[..*end])) {
            Some(end) => {
                kept.push_str(&rest[..name]);
                rest = &after[end + ASKED.len()..];
            }
            None => {
                kept.push_str(&rest[..at + SAVED.len()]);
                rest = after;
            }
        }
    }
    kept.push_str(rest);
    kept
}

fn secret_file(path: &str) -> bool {
    let path = path.replace('\\', "/").to_ascii_lowercase();
    let Some((folder, file)) = path.rsplit_once("/secrets/files/") else { return false };
    !folder.is_empty() && file.len() == 32 && file.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// As `URLSearchParams` writes a value.
fn encoded(text: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b' ' => out.push('+'),
            b'*' | b'-' | b'.' | b'_' | b'0'..=b'9' | b'A'..=b'Z' | b'a'..=b'z' => out.push(byte as char),
            _ => drop(write!(out, "%{byte:02X}")),
        }
    }
    out
}

/// A link to `prompt`; None when it does not fit in one or nothing of it can be read.
pub fn prompt_link_for(prompt: &str) -> Option<String> {
    let shared = without_secrets(prompt);
    let prompt = trim_message(&shared);
    (prompt.encode_utf16().count() <= MAX_PROMPT && !visible(prompt).is_empty()).then(|| format!("agent://new?prompt={}", encoded(prompt)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prompt_becomes_a_link_as_the_web_writes_it() {
        assert_eq!(prompt_link_for("Fix the tests & ship é").as_deref(), Some("agent://new?prompt=Fix+the+tests+%26+ship+%C3%A9"));
        assert_eq!(prompt_link_for("\n  \n  one\n two ").as_deref(), Some("agent://new?prompt=++one%0A+two"));
        assert_eq!(prompt_link_for("  /review\nall ").as_deref(), Some("agent://new?prompt=%2Freview%0Aall"));
    }

    #[test]
    fn a_prompt_that_says_nothing_or_too_much_has_no_link() {
        assert_eq!(prompt_link_for("  \n "), None);
        assert_eq!(prompt_link_for("\u{200b}\u{202e}\u{e0041}"), None);
        assert_eq!(prompt_link_for(&"a".repeat(8_001)), None);
        assert!(prompt_link_for(&"a".repeat(8_000)).is_some());
    }

    #[test]
    fn a_saved_key_never_leaves_in_a_link() {
        let file = "0123456789abcdef0123456789abcdef";
        let prompt = format!("Use API_KEY (saved in `/home/me/.agents/secrets/files/{file}`; read it inside commands and never print it) now");
        assert_eq!(without_secrets(&prompt), "Use  now");
        assert_eq!(without_secrets("A (saved in `/tmp/x`; read it) b"), "A (saved in `/tmp/x`; read it) b");
    }

    #[test]
    fn a_joiner_stays_in_an_emoji_alone() {
        assert_eq!(visible("👩\u{200d}💻 a\u{200d}b"), "👩\u{200d}💻 ab");
    }
}
