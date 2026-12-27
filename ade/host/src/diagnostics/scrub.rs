//! What an agent feedback report may hold of the user's words (OPS-12). An agent writes a report's text and
//! quotes the conversation in it, so the text is scrubbed before anyone sees it: secrets as the log redacts them,
//! then email addresses, URLs with credentials, values Agent knows are the user's (home, name, machine, project),
//! file paths, and long random runs. What is left is capped.
//!
//! The rules are T3 Code's `scrubFeedback`, pattern for pattern, with ade-core's `redact` run first for what those
//! rules do not know: `PASSWORD=…`, `Bearer …`, private keys.

use ade_core::event::SECRET;
use ade_core::log::redact;

/// What stands in for anything removed.
pub const REDACTED: &str = "[redacted]";
/// A report's field holds this many characters at most.
pub const TEXT_MAX_CHARS: usize = 300;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scrubbed {
    pub text: String,
    /// Text was dropped to fit, by the scan window or the cap.
    pub cut: bool,
}

/// `text` without anything shaped like a secret, an address or a path and without the `sensitive` values, at most
/// `max_chars` characters long.
pub fn scrub_text(text: &str, sensitive: &[String], max_chars: usize) -> Scrubbed {
    // Bounds the cost; the margin keeps a secret that crosses the cap whole.
    let window = max_chars.saturating_mul(4);
    let (kept, next) = match text.char_indices().nth(window) {
        Some((at, next)) => (&text[..at], Some(next)),
        None => (text, None),
    };
    let mut scrubbed = kept.to_string();
    // Every pattern below stays within one line, so only a match in the line the window cut can reach past it. No
    // pattern saw the rest of that line, so none of the line is kept.
    if next.is_some_and(|next| next != '\n') {
        scrubbed.truncate(scrubbed.rfind('\n').map_or(0, |at| at + 1));
        scrubbed.push_str(REDACTED);
    }
    let scrubbed = redact(&scrubbed).replace(SECRET, REDACTED);
    // Secrets and known values on the same text, before either can break the other's match.
    let mut spans = Vec::new();
    patterns(&scrubbed, &mut spans);
    for value in known_values(sensitive) {
        known(&scrubbed, &value, &mut spans);
    }
    let scrubbed = long_runs(&paths(&quoted_paths(&redact_all(&scrubbed, spans))));
    let count = scrubbed.chars().count();
    let text = if count > max_chars { scrubbed.chars().take(max_chars).collect() } else { scrubbed };
    Scrubbed { text, cut: next.is_some() || count > max_chars }
}

pub fn scrub(text: &str, sensitive: &[String], max_chars: usize) -> String {
    scrub_text(text, sensitive, max_chars).text
}

fn word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// Whitespace as the patterns' `\s` counts it.
fn space(char: char) -> bool {
    char.is_whitespace() || char == '\u{feff}'
}

fn token_byte(byte: u8) -> bool {
    word(byte) || byte == b'-'
}

/// The first index from `from` whose byte fails `test`.
fn run(bytes: &[u8], from: usize, test: impl Fn(u8) -> bool) -> usize {
    bytes[from..].iter().position(|byte| !test(*byte)).map_or(bytes.len(), |at| from + at)
}

/// The first index from `from` whose character fails `test`.
fn span(text: &str, from: usize, test: impl Fn(char) -> bool) -> usize {
    text[from..].char_indices().find(|(_, char)| !test(*char)).map_or(text.len(), |(at, _)| from + at)
}

/// A token starts with one of these and goes on for eight characters or more.
const TOKEN_PREFIXES: &[&str] = &[
    "sk-",
    "sk_live_",
    "pk_live_",
    "rk_live_",
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "github_pat_",
    "glpat-",
    "xoxa-",
    "xoxb-",
    "xoxp-",
    "xoxr-",
    "xoxs-",
    "xapp-",
    "npm_",
    "hf_",
    "AIza",
    "AKIA",
    "ASIA",
];

fn token_at(text: &str, at: usize) -> Option<usize> {
    TOKEN_PREFIXES.iter().find_map(|prefix| {
        let rest = at + prefix.len();
        let end = text[at..].starts_with(prefix).then(|| run(text.as_bytes(), rest, token_byte))?;
        (end - rest >= 8).then_some(end)
    })
}

/// `eyJ…`, a dot, a part, a dot, a part.
fn jwt_at(text: &str, at: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut end = text[at..].starts_with("eyJ").then_some(at + 3)?;
    for part in 0..3 {
        let from = end;
        end = run(bytes, from, token_byte);
        if end == from {
            return None;
        }
        if part < 2 {
            end = (bytes.get(end) == Some(&b'.')).then_some(end + 1)?;
        }
    }
    Some(end)
}

/// `scheme://user@rest`, up to the next space: the whole address goes, not only its password.
fn credential_url_at(text: &str, at: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let scheme = run(bytes, at + 1, |byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'.' | b'-'));
    let user = text[scheme..].starts_with("://").then_some(scheme + 3)?;
    let at_sign = span(text, user, |char| !space(char) && char != '/' && char != '@');
    if at_sign == user || bytes.get(at_sign) != Some(&b'@') {
        return None;
    }
    let end = span(text, at_sign + 1, |char| !space(char));
    (end > at_sign + 1).then_some(end)
}

/// The end of the domain that starts at `from`: labels joined by dots, the last one kept up to its letters, two or
/// more of them.
fn domain_end(bytes: &[u8], from: usize) -> Option<usize> {
    let label_byte = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'-';
    let mut end = run(bytes, from, label_byte);
    if end == from {
        return None;
    }
    let mut found = None;
    while bytes.get(end) == Some(&b'.') {
        let label = end + 1;
        end = run(bytes, label, label_byte);
        if end == label {
            break;
        }
        let letters = run(bytes, label, |byte| byte.is_ascii_alphabetic());
        if letters - label >= 2 {
            found = Some(letters);
        }
    }
    found
}

/// What each pattern matches in `text`: tokens, JWTs, URLs with credentials, email addresses.
fn patterns(text: &str, spans: &mut Vec<(usize, usize)>) {
    let bytes = text.as_bytes();
    for matcher in [credential_url_at, token_at, jwt_at] {
        let mut at = 0;
        while at < bytes.len() {
            // Each starts with a letter that begins a word.
            let end = (bytes[at].is_ascii_alphabetic() && (at == 0 || !word(bytes[at - 1]))).then(|| matcher(text, at)).flatten();
            match end {
                Some(end) => {
                    spans.push((at, end));
                    at = end;
                }
                None => at += 1,
            }
        }
    }
    let local_byte = |byte: u8| byte.is_ascii_alphanumeric() || b".!#$%&'*+=?^_`{|}~-".contains(&byte);
    let mut after = 0;
    for at in (0..bytes.len()).filter(|at| bytes[*at] == b'@') {
        if at < after {
            continue;
        }
        let mut start = at;
        while start > after && local_byte(bytes[start - 1]) {
            start -= 1;
        }
        if start < at
            && let Some(end) = domain_end(bytes, at + 1)
        {
            spans.push((start, end));
            after = end;
        }
    }
}

/// The values to remove wherever they stand as whole words. One under three characters would remove ordinary words.
/// A value that holds line breaks is matched line by line, so no value matches across lines.
fn known_values(sensitive: &[String]) -> Vec<String> {
    let mut values: Vec<String> = Vec::new();
    for value in sensitive.iter().map(|value| value.trim()).filter(|value| value.chars().count() >= 3) {
        for line in value.split('\n').map(str::trim).filter(|line| !line.is_empty()) {
            if !values.iter().any(|seen| seen == line) {
                values.push(line.to_string());
            }
        }
    }
    values
}

fn known(text: &str, value: &str, spans: &mut Vec<(usize, usize)>) {
    let bytes = text.as_bytes();
    let mut from = 0;
    while let Some(found) = text[from..].find(value) {
        let (start, end) = (from + found, from + found + value.len());
        if (start > 0 && word(bytes[start - 1])) || bytes.get(end).is_some_and(|byte| word(*byte)) {
            from = start + text[start..].chars().next().map_or(1, char::len_utf8);
        } else {
            spans.push((start, end));
            from = end;
        }
    }
}

/// `text` with the union of `spans` replaced, so matches that overlap go as one.
fn redact_all(text: &str, mut spans: Vec<(usize, usize)>) -> String {
    spans.sort_by_key(|span| span.0);
    let mut clean = String::with_capacity(text.len());
    let mut at = 0;
    for (start, end) in spans {
        if start < at {
            at = at.max(end);
            continue;
        }
        clean.push_str(&text[at..start]);
        clean.push_str(REDACTED);
        at = end;
    }
    clean.push_str(&text[at..]);
    clean
}

/// Whether what follows an opening `quote` is an absolute path: `/a/`, `~/` or `~\`, `file://`, a drive, `\\`, or a
/// removed value followed by a separator.
fn quoted_path_start(rest: &str, quote: char) -> bool {
    let bytes = rest.as_bytes();
    match bytes.first() {
        Some(b'/') => rest[1..].find([quote, '\n', '/']).is_some_and(|at| bytes[1 + at] == b'/'),
        Some(b'~') => matches!(bytes.get(1), Some(b'\\' | b'/')),
        Some(b'\\') => bytes.get(1) == Some(&b'\\'),
        Some(b'[') => rest.strip_prefix(REDACTED).is_some_and(|after| after.starts_with(['\\', '/'])),
        Some(first) if first.is_ascii_alphabetic() => rest.starts_with("file://") || (bytes.get(1) == Some(&b':') && matches!(bytes.get(2), Some(b'\\' | b'/'))),
        _ => false,
    }
}

/// A path inside quotes goes up to the quote that opened it, spaces included; the quotes stay.
fn quoted_paths(text: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    let (mut kept, mut from) = (0, 0);
    while let Some(found) = text[from..].find(['"', '\'', '`']) {
        let open = from + found;
        let quote = char::from(text.as_bytes()[open]);
        let rest = &text[open + 1..];
        match rest.find([quote, '\n']).filter(|close| rest.as_bytes()[*close] != b'\n') {
            Some(close) if quoted_path_start(rest, quote) => {
                clean.push_str(&text[kept..=open]);
                clean.push_str(REDACTED);
                clean.push(quote);
                kept = open + close + 2;
                from = kept;
            }
            _ => from = open + 1,
        }
    }
    clean.push_str(&text[kept..]);
    clean
}

/// Whether an unquoted path starts at `at`: `/a/b`, `~/` or `~\`, `file://`, a drive, `\\host\`, or a removed value
/// followed by a separator. A URL, `3/10`, `and/or` and a one-segment `/compact` do not start one. The first segment
/// holds no space, or `/mcp /compact` would read as a path.
fn path_start(text: &str, at: usize) -> bool {
    let bytes = text.as_bytes();
    let before = at.checked_sub(1).map(|before| bytes[before]);
    let rest = &text[at..];
    match bytes[at] {
        b'[' => rest.strip_prefix(REDACTED).is_some_and(|after| after.starts_with("://") || after.starts_with(['\\', '/'])),
        b'/' => {
            if before.is_some_and(|byte| word(byte) || matches!(byte, b'.' | b':' | b'/' | b'~' | b'-')) {
                return false;
            }
            let segment = span(text, at + 1, |char| !space(char) && !"/\\\"'`<>(){},;:|".contains(char));
            segment > at + 1 && bytes.get(segment) == Some(&b'/') && text[segment + 1..].chars().next().is_some_and(|char| !space(char))
        }
        b'~' => !before.is_some_and(|byte| word(byte) || matches!(byte, b'~' | b'-')) && matches!(bytes.get(at + 1), Some(b'\\' | b'/')),
        b'\\' => {
            if before.is_some_and(|byte| word(byte) || byte == b'\\') || bytes.get(at + 1) != Some(&b'\\') {
                return false;
            }
            let host = span(text, at + 2, |char| !space(char) && char != '\\' && char != '/');
            host > at + 2 && bytes.get(host) == Some(&b'\\')
        }
        byte if byte.is_ascii_alphabetic() => !before.is_some_and(word) && (rest.starts_with("file://") || (bytes.get(at + 1) == Some(&b':') && matches!(bytes.get(at + 2), Some(b'\\' | b'/')))),
        _ => false,
    }
}

/// Where a path ends is unknowable (names hold spaces and `. `), so the rest of its line goes too.
fn paths(text: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    let mut at = 0;
    while at < text.len() {
        let line_end = text[at..].find('\n').map_or(text.len(), |end| at + end);
        match text[at..line_end].char_indices().map(|(offset, _)| at + offset).find(|start| path_start(text, *start)) {
            Some(start) => {
                clean.push_str(&text[at..start]);
                clean.push_str(REDACTED);
            }
            None => clean.push_str(&text[at..line_end]),
        }
        if line_end < text.len() {
            clean.push('\n');
        }
        at = line_end + 1;
    }
    clean
}

/// Long identifiers such as tool names have few digits; keys, hashes and ids have many.
fn looks_random(run: &str) -> bool {
    if run.bytes().filter(u8::is_ascii_digit).count() < 2 || !run.bytes().any(|byte| byte.is_ascii_alphabetic()) {
        return false;
    }
    let mut counts = [0u32; 256];
    for byte in run.bytes() {
        counts[usize::from(byte)] += 1;
    }
    let total = run.len() as f64;
    let bits: f64 = counts.iter().filter(|count| **count > 0).map(|count| f64::from(*count) / total).map(|share| -share * share.log2()).sum();
    bits >= 3.5
}

/// Runs last: a run of 32 characters or more goes when it looks random, and whole when it already holds a removal,
/// whatever is left of it.
fn long_runs(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut clean = String::with_capacity(text.len());
    let (mut kept, mut at) = (0, 0);
    while at < bytes.len() {
        let start = at;
        loop {
            if bytes.get(at).is_some_and(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'+' | b'=' | b'-')) {
                at += 1;
            } else if text[at..].starts_with(REDACTED) {
                at += REDACTED.len();
            } else {
                break;
            }
        }
        if at == start {
            at += text[at..].chars().next().map_or(1, char::len_utf8);
            continue;
        }
        let run = &text[start..at];
        if run.len() >= 32 && (run.contains(REDACTED) || looks_random(run)) {
            clean.push_str(&text[kept..start]);
            clean.push_str(REDACTED);
            kept = at;
        }
    }
    clean.push_str(&text[kept..]);
    clean
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean(text: &str, sensitive: &[&str]) -> String {
        scrub(text, &sensitive.iter().map(|value| value.to_string()).collect::<Vec<_>>(), TEXT_MAX_CHARS)
    }

    /// T3 Code's own cases, each under the name it has there. Every secret, name and path is made up.
    const CASES: &[(&str, &str, &[&str], &str)] = &[
        (
            "known values, longest first",
            "Reading /home/alice/acme as alice on alice-laptop",
            &["/home/alice", "/home/alice/acme", "alice", "alice-laptop"],
            "Reading [redacted] as [redacted] on [redacted]",
        ),
        ("known values only as whole words", "agent_feedback failed for t3 and Bob, not bobcat", &["t3", "Bob", "x"], "agent_feedback failed for t3 and [redacted], not bobcat"),
        ("URLs with credentials before emails inside them", "clone https://user:hunter2@git.acme.dev/app.git, mail ops@acme.dev", &[], "clone [redacted] mail [redacted]"),
        ("key prefixes and JWTs", "sk-ant-api03-abcdefghijkl ghp_abcdefghijklmnop eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjMifQ.c2ln", &[], "[redacted] [redacted] [redacted]"),
        (
            "long random runs, not long identifiers or paths",
            "aB3dE5fG7hI9jK1lM3nO5pQ7rS9tU1vW t3_environment_preferences_update apps/server/src/persistence/Migrations/088",
            &[],
            "[redacted] t3_environment_preferences_update apps/server/src/persistence/Migrations/088",
        ),
        ("whole absolute paths", "/home/x/acme\n/tmp/a/b.ts\n~/acme/app\nfile:///srv/acme/x.ts\nC:\\Users\\x\\acme\\a.ts", &[], "[redacted]\n[redacted]\n[redacted]\n[redacted]\n[redacted]"),
        ("the tail of a known path", "Opened /home/alice/Develop/acme\nThen /Users/al/My Project/src/a.ts", &["/home/alice", "/Users/al/My Project"], "Opened [redacted]\nThen [redacted]"),
        (
            "nothing that only looks like a path",
            "See https://github.com/org/repo for agent thread send and agent_thread_read: 3/10 and/or a / b /mcp /compact /secret.env",
            &[],
            "See https://github.com/org/repo for agent thread send and agent_thread_read: 3/10 and/or a / b /mcp /compact /secret.env",
        ),
        (
            "quoted paths with spaces",
            "Read \"/home/alice/My Project/secret.txt\", 'C:\\Users\\My Name\\a.ts' and `~/My Notes` for '/compact'",
            &[],
            "Read \"[redacted]\", '[redacted]' and `[redacted]` for '/compact'",
        ),
        (
            "only the lines that hold a path",
            "Saw /home/a/b today\nand/or https://github.com/org/repo stays\nthen ~/x/y. Done",
            &[],
            "Saw [redacted]\nand/or https://github.com/org/repo stays\nthen [redacted]",
        ),
        (
            "secrets before the known values inside them",
            "Mail alice@privatecompany.com with sk-proj-abcdefghij1234567890 from git@github.com:acme/app.git",
            &["alice", "proj", "git@github.com:acme/app.git"],
            "Mail [redacted] with [redacted] from [redacted]",
        ),
        ("a random run with a known value inside it", "Key AbCd1234EfGh5678-proj-QrSt9012UvWx3456 leaked", &["proj"], "Key [redacted] leaked"),
        ("UNC paths", "Opened \\\\fileserver\\finance\\payroll.xlsx\nand \"\\\\fs\\My Share\\a.txt\" then", &[], "Opened [redacted]\nand \"[redacted]\" then"),
        ("Windows home paths", "Opened ~\\acme\\secret.txt\nRead \"~\\My Notes\\a.txt\" for ~ and a~b\\c", &[], "Opened [redacted]\nRead \"[redacted]\" for ~ and a~b\\c"),
    ];

    #[test]
    fn the_scrubber_removes_what_t3_codes_removes() {
        for (name, text, sensitive, expected) in CASES {
            assert_eq!(clean(text, sensitive), *expected, "{name}");
        }
    }

    #[test]
    fn scrubbing_what_is_already_scrubbed_changes_nothing() {
        for (name, text, sensitive, _) in CASES {
            let once = clean(text, sensitive);
            assert_eq!(clean(&once, sensitive), once, "{name}");
            assert_eq!(clean(&once, &[]), once, "{name}, with nothing known");
        }
    }

    #[test]
    fn the_text_is_scrubbed_before_it_is_capped_at_300_characters() {
        assert_eq!(clean(&format!("{}ops@acme.dev", "a ".repeat(140)), &[]), format!("{}[redacted]", "a ".repeat(140)));
        assert_eq!(clean(&"😀".repeat(400), &[]).chars().count(), 300);
        assert_eq!(clean(&"a@".repeat(20_000), &[]), "[redacted]");
        let long = scrub_text(&"word ".repeat(100), &[], TEXT_MAX_CHARS);
        assert_eq!((long.text.chars().count(), long.cut), (300, true));
        let short = scrub_text("a short line", &[], TEXT_MAX_CHARS);
        assert_eq!((short.text.as_str(), short.cut), ("a short line", false));
        assert_eq!(scrub_text("anything", &[], 0), Scrubbed { text: String::new(), cut: true });
        assert_eq!(scrub_text("", &[], 0), Scrubbed { text: String::new(), cut: false });
    }

    #[test]
    fn a_token_the_scan_window_cuts_goes_whatever_it_holds_past_the_window() {
        let url = format!("https://alice:{}@example.com", "a".repeat(5_000));
        assert_eq!(scrub(&format!("see {url} now"), &[], 1_000), "[redacted]");
        assert_eq!(scrub(&format!("kept\nsee {url} now"), &[], 1_000), "kept\n[redacted]");
        let lines = scrub_text(&format!("{}tail", "b\n".repeat(2_000)), &[], 1_000);
        assert_eq!((lines.text, lines.cut), ("b\n".repeat(500), true));
        // The window ends exactly at a line's end: nothing was cut inside a line, so no line goes.
        let whole = scrub_text(&format!("{}\nrest", "c".repeat(40)), &[], 10);
        assert_eq!((whole.text.as_str(), whole.cut), ("cccccccccc", true));
    }

    #[test]
    fn what_the_log_redacts_is_removed_here_too() {
        for (text, expected) in [
            ("ran with DB_PASSWORD=hunter2hunter2 and failed", "ran with DB_PASSWORD=[redacted] and failed"),
            ("sent Authorization: Bearer FAKEfakeFAKEfake0123\nthen retried", "sent Authorization: [redacted]\nthen retried"),
            ("agent login --token fake-token-value --json", "agent login --token [redacted] --json"),
            ("key:\n-----BEGIN OPENSSH PRIVATE KEY-----\nZmFrZWZha2VmYWtl\n-----END OPENSSH PRIVATE KEY-----\ndone", "key:\n[redacted]\ndone"),
            ("unfinished -----BEGIN PRIVATE KEY-----\nZmFrZWZha2U\nmore", "unfinished [redacted]"),
            ("a literal [secret] reads as removed", "a literal [redacted] reads as removed"),
        ] {
            assert_eq!(clean(text, &[]), expected);
        }
    }

    #[test]
    fn a_known_value_goes_line_by_line_and_never_inside_a_word() {
        assert_eq!(clean("Acme Corp\nBilling team", &["Acme Corp\n  Billing team \n\nok"]), "[redacted]\n[redacted]", "each line of a value, however short the value's other lines");
        assert_eq!(clean("ok then, token ok", &["Acme Corp\nok"]), "[redacted] then, token [redacted]");
        assert_eq!(clean("macbook-pro and my_macbook and macbook2", &["macbook"]), "[redacted]-pro and my_macbook and macbook2");
        assert_eq!(clean("zażółć-projekt, zażółć", &["zażółć"]), "[redacted]-projekt, [redacted]");
        assert_eq!(clean("ab ab ab", &["ab", "  ", ""]), "ab ab ab", "a value under three characters would remove ordinary words");
        assert_eq!(clean("aaaa", &["aa a", "aaa"]), "aaaa", "a value matches whole or not at all");
    }

    #[test]
    fn what_only_resembles_a_pattern_stays() {
        for text in [
            "",
            "plain words, nothing to remove",
            "task-sk-1 sk-short ghp_ eyJ.only.two eyJa.b",
            "mailto: someone at example dot com, a@b, a@b.c, @handle, x@.com",
            "https://example.test/a/b?c=d and ssh://example.test:22/x",
            "ratio 3/10, and/or, a / b, /mcp, /compact, either/or/neither",
            "C: drive, C:x, file:/x, \\\\ alone, ~ alone, ~user/x, a~/b",
            "\"quoted words\" and 'more' and `code` and '/one'",
            "commit 5361bbe1 and agent_environment_preferences_update_1",
            "zażółć gęślą jaźń — „cudzysłów” 🙂",
        ] {
            assert_eq!(clean(text, &[]), text);
        }
    }

    #[test]
    fn each_pattern_matches_what_its_expression_does() {
        // An address ends at its last label that begins with two letters, up to those letters.
        assert_eq!(clean("write a@b.co1 or a@b.com1.x, a@b.co-uk!", &[]), "write [redacted]1 or [redacted]1.x, [redacted]-uk!");
        assert_eq!(clean("first.last+tag@sub.example.org.", &[]), "[redacted].");
        assert_eq!(clean("a@b.com@c.org", &[]), "[redacted]@c.org");
        // A URL with a user goes whole, whatever its scheme.
        assert_eq!(clean("db postgres://app@db.internal:5432/x up, svn+ssh://me@host/r down", &[]), "db [redacted] up, [redacted] down");
        assert_eq!(clean("(xoxb-12345678) AKIAFAKEFAKE1234 npm_12345678.", &[]), "([redacted]) [redacted] [redacted].");
        // A drive, a file URL and a home path each take the rest of their line, not the line before or after.
        assert_eq!(clean("a\nsee D:/work/x y z\nb", &[]), "a\nsee [redacted]\nb");
        assert_eq!(clean("open file:///etc/hosts now", &[]), "open [redacted]");
        assert_eq!(clean("(~/notes) and more", &[]), "([redacted]");
        assert_eq!(clean("in '/var/log/app dir/x.log' and \"C:/a b/c\"", &[]), "in '[redacted]' and \"[redacted]\"");
        // A quote that never closes on its line is no quoted path: the unquoted rule takes the line.
        assert_eq!(clean("in '/var/log/app dir\nnext", &[]), "in '[redacted]\nnext");
        // 31 characters stay, 32 that look random go, 32 of a plain word stay.
        assert_eq!(clean("aB3dE5fG7hI9jK1lM3nO5pQ7rS9tU1v", &[]), "aB3dE5fG7hI9jK1lM3nO5pQ7rS9tU1v");
        assert_eq!(clean("aB3dE5fG7hI9jK1lM3nO5pQ7rS9tU1vW=", &[]), "[redacted]");
        assert_eq!(clean(&"a".repeat(64), &[]), "a".repeat(64));
        assert_eq!(clean("0123456789012345678901234567890123456789", &[]), "0123456789012345678901234567890123456789", "digits alone are a number");
        assert_eq!(clean("commit 5361bbe1c6206dff8a40dfb072293c2b1284e9b1 broke it", &[]), "commit [redacted] broke it", "a full hash is an id");
    }
}
