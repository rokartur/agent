//! Secrets cut out of text that goes to the log, a report, a diagnosis or an error shown outside the session.

use crate::event::SECRET;

/// `text` with each secret in it replaced by a placeholder; the rest is kept byte for byte.
///
/// A secret is a token with a known prefix, a JWT, a private key, the password of a URL, what follows `Bearer`, and
/// the value of a field, variable, header or flag whose name says it holds one. It reads no file and no environment.
pub fn redact(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut clean = String::new();
    let (mut kept, mut at) = (0, 0);
    while at < bytes.len() {
        if !word_byte(bytes[at]) {
            at += 1;
            continue;
        }
        let start = at;
        while at < bytes.len() && word_byte(bytes[at]) {
            at += 1;
        }
        if at - start < 3 {
            continue;
        }
        if let Some((from, to)) = secret(text, start, at)
            && &text[from..to] != SECRET
        {
            clean.reserve(text.len());
            clean.push_str(&text[kept..from]);
            clean.push_str(SECRET);
            kept = to;
            at = at.max(to);
        }
    }
    if kept == 0 {
        return text.to_string();
    }
    clean.push_str(&text[kept..]);
    clean
}

/// A private key with no end line hides this many lines at most.
const KEY_LINES: usize = 100;

/// Line by line `redact`, for a writer that sees a private key one line at a time.
#[derive(Default)]
pub(crate) struct Lines {
    /// How many more lines of a private key to hide.
    key: usize,
}

impl Lines {
    /// The line to write, `None` for a line inside a private key.
    pub(crate) fn line(&mut self, line: &str) -> Option<String> {
        if self.key > 0 {
            self.key = if line.contains("-----END") { 0 } else { self.key - 1 };
            return None;
        }
        if let Some(begin) = line.find(KEY_BEGIN)
            && line[begin..].contains(KEY_NAME)
            && !line[begin..].contains("-----END")
        {
            self.key = KEY_LINES;
        }
        Some(redact(line))
    }
}

const KEY_BEGIN: &str = "-----BEGIN";
const KEY_NAME: &str = "PRIVATE KEY";

/// A token starts with the prefix and has at least this many bytes in all.
const PREFIXES: &[(&str, usize)] = &[
    ("sk-", 24),
    ("sk_live_", 20),
    ("sk_test_", 20),
    ("rk_live_", 20),
    ("rk_test_", 20),
    ("whsec_", 20),
    ("ghp_", 24),
    ("gho_", 24),
    ("ghu_", 24),
    ("ghs_", 24),
    ("ghr_", 24),
    ("github_pat_", 30),
    ("glpat-", 20),
    ("xoxb-", 16),
    ("xoxp-", 16),
    ("xoxa-", 16),
    ("xoxr-", 16),
    ("xoxs-", 16),
    ("xapp-", 16),
    ("AIza", 35),
    ("npm_", 36),
    ("hf_", 30),
];

/// A name ending in one of these holds a secret.
const NAMES: &[&str] = &[
    "token",
    "secret",
    "password",
    "passwd",
    "passphrase",
    "apikey",
    "api_key",
    "api-key",
    "accesskey",
    "access_key",
    "access-key",
    "secretkey",
    "secret_key",
    "secret-key",
    "privatekey",
    "private_key",
    "private-key",
    "credential",
    "credentials",
    "signature",
];
/// A name that holds a secret only when it is the whole name.
const WHOLE_NAMES: &[&str] = &["auth", "pwd", "sig"];
/// A header whose whole line is the secret.
const HEADERS: &[&str] = &["authorization", "cookie"];
/// Values that say nothing.
const EMPTY: &[&str] = &["true", "false", "null", "none", "nil", "undefined"];

fn word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'
}

fn ends(name: &str, names: &[&str]) -> bool {
    names.iter().any(|known| name.len() >= known.len() && name[name.len() - known.len()..].eq_ignore_ascii_case(known))
}

fn field_name(name: &str) -> bool {
    ends(name, NAMES) || WHOLE_NAMES.iter().any(|known| name.eq_ignore_ascii_case(known))
}

/// A plugin can abbreviate a token, separate its value from its name with
/// spaces or split it across spans. Keep the log's more precise thresholds
/// for prose. Status indicators reject even an isolated credential hint.
pub(crate) fn credential_hint(text: &str) -> bool {
    let mut previous = "";
    for word in text.split(|c: char| !c.is_ascii() || !word_byte(c as u8)).filter(|word| !word.is_empty()) {
        let name = word.trim_start_matches('-');
        if field_name(name)
            || ends(name, HEADERS)
            || name.eq_ignore_ascii_case("bearer")
            || previous.eq_ignore_ascii_case("api") && name.eq_ignore_ascii_case("key")
            || PREFIXES.iter().any(|(prefix, _)| word.starts_with(prefix))
            || word.starts_with("uf_")
            || word.starts_with("sk_")
            || word == "ya29"
            || word.starts_with("eyJ") && word.len() > 12
            || word.len() >= 32 && word.bytes().all(|c| c.is_ascii_alphanumeric()) && word.bytes().any(|c| c.is_ascii_digit()) && word.bytes().any(|c| c.is_ascii_alphabetic())
        {
            return true;
        }
        previous = name;
    }
    false
}

/// The bytes to replace for the word at `start..end`, if it is a secret or names one that follows.
fn secret(text: &str, start: usize, end: usize) -> Option<(usize, usize)> {
    let (bytes, word) = (text.as_bytes(), &text[start..end]);
    if word.starts_with(KEY_BEGIN) {
        return private_key(text, start);
    }
    if PREFIXES.iter().any(|(prefix, least)| word.len() >= *least && word.starts_with(prefix)) {
        return Some((start, end));
    }
    if word.len() == 20 && (word.starts_with("AKIA") || word.starts_with("ASIA")) && word.bytes().all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit()) {
        return Some((start, end));
    }
    if (word.starts_with("eyJ") || word == "ya29") && bytes.get(end) == Some(&b'.') {
        let to = run(bytes, end, |byte| word_byte(byte) || byte == b'.');
        let dots = bytes[end..to].iter().filter(|byte| **byte == b'.').count();
        return (to - start >= 30 && (dots >= 2 || word == "ya29")).then_some((start, to));
    }
    if text[end..].starts_with("://") {
        return userinfo(text, end + 3);
    }
    if word.eq_ignore_ascii_case("bearer") && bytes.get(end) == Some(&b' ') {
        let to = run(bytes, end + 1, |byte| word_byte(byte) || matches!(byte, b'.' | b'~' | b'+' | b'/' | b'='));
        return (to - end > 16).then_some((end + 1, to));
    }
    value(text, word, end)
}

/// The first index from `from` whose byte fails `test`.
fn run(bytes: &[u8], from: usize, test: impl Fn(u8) -> bool) -> usize {
    bytes[from..].iter().position(|byte| !test(*byte)).map_or(bytes.len(), |at| from + at)
}

fn line_end(bytes: &[u8], from: usize) -> usize {
    let end = run(bytes, from, |byte| byte != b'\n');
    if end > from && bytes[end - 1] == b'\r' { end - 1 } else { end }
}

/// From `-----BEGIN … PRIVATE KEY-----` to the end line; to the end of the text when there is none.
fn private_key(text: &str, start: usize) -> Option<(usize, usize)> {
    let line = line_end(text.as_bytes(), start);
    if !text[start..line].contains(KEY_NAME) {
        return None;
    }
    let end = text[start..].find("-----END").map_or(text.len(), |at| line_end(text.as_bytes(), start + at));
    Some((start, end))
}

/// The password of the URL whose authority starts at `from`; a long user name with no password is one too.
fn userinfo(text: &str, from: usize) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    let authority = run(bytes, from, |byte| !byte.is_ascii_whitespace() && !matches!(byte, b'/' | b'?' | b'#' | b'"' | b'\'' | b'<' | b'>' | b'\\'));
    let at = from + bytes[from..authority].iter().rposition(|byte| *byte == b'@')?;
    match bytes[from..at].iter().position(|byte| *byte == b':') {
        Some(colon) if from + colon + 1 < at => Some((from + colon + 1, at)),
        None if at - from >= 20 => Some((from, at)),
        _ => None,
    }
}

/// The value that follows the name `word`, which ends at `end`: after `=` or `:`, or after a space for a `--flag`.
fn value(text: &str, word: &str, end: usize) -> Option<(usize, usize)> {
    let name = word.trim_start_matches('-');
    let header = ends(name, HEADERS);
    if !header && !field_name(name) {
        return None;
    }
    let bytes = text.as_bytes();
    let blank = |from| run(bytes, from, |byte| byte == b' ' || byte == b'\t');
    // The name's own closing quote, escaped when the text is JSON inside a JSON string.
    let quoted = run(bytes, end, |byte| matches!(byte, b'\\' | b'"' | b'\''));
    let mut at = blank(quoted);
    match bytes.get(at) {
        Some(b'=') if !matches!(bytes.get(at + 1), Some(b'=' | b'>')) => at = blank(at + 1),
        Some(b':') if bytes.get(at + 1) != Some(&b':') => at = blank(at + 1),
        Some(next) if word.starts_with("--") && quoted == end && at > end && *next != b'-' => {}
        _ => return None,
    }
    if text[at..].starts_with("Some(") {
        at += 5;
    }
    let escaped = run(bytes, at, |byte| byte == b'\\');
    let (from, to) = match bytes.get(escaped) {
        Some(quote @ (b'"' | b'\'' | b'`')) => {
            let from = escaped + 1;
            let line = line_end(bytes, from);
            let mut to = from;
            while to < line && bytes[to] != *quote {
                // An escaped quote is inside the value, unless the opening quote was escaped the same way.
                to += if bytes[to] == b'\\' && escaped == at && to + 1 < line { 2 } else { 1 };
            }
            // The closing quote's own backslashes are not the value.
            while escaped > at && to < line && to > from && bytes[to - 1] == b'\\' {
                to -= 1;
            }
            (from, to)
        }
        _ if header => (at, line_end(bytes, at)),
        _ => (at, run(bytes, at, |byte| !byte.is_ascii_whitespace() && !matches!(byte, b'&' | b'"' | b'\''))),
    };
    let found = &text[from..to];
    (!found.is_empty() && !EMPTY.iter().any(|empty| found.eq_ignore_ascii_case(empty))).then_some((from, to))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Every secret below is made up for the test.
    const SECRETS: &[&str] = &[
        "sk-ant-api03-FAKEfakeFAKEfake0123456789",
        "sk-proj-FAKEfakeFAKEfake0123456789",
        "ghp_FAKEfakeFAKEfakeFAKE0123456789abcd",
        "github_pat_11FAKE0123456789_fakeFAKEfake",
        "xoxb-1234567890-FAKEfakeFAKE",
        "AKIAFAKEFAKEFAKE1234",
        "AIzaFAKEfakeFAKEfake0123456789_-abcdefg",
        "npm_FAKEfakeFAKEfakeFAKEfake0123456789",
        "eyJhbGciOiJGQUtFIn0.eyJzdWIiOiJmYWtlIn0.FAKEsignatureFAKE",
    ];

    #[track_caller]
    fn cut(text: &str, secret: &str) {
        let clean = redact(text);
        assert!(!clean.contains(secret), "{secret} is still in: {clean}");
        assert!(clean.contains(SECRET), "no placeholder in: {clean}");
    }

    #[test]
    fn a_token_with_a_known_prefix_is_cut_wherever_it_stands() {
        let gitlab = format!("glpat-{}", "x".repeat(20));
        for secret in SECRETS.iter().copied().chain([gitlab.as_str()]) {
            cut(&format!("request failed with {secret}, retrying"), secret);
            cut(&format!("({secret})"), secret);
            cut(secret, secret);
            assert_eq!(redact(&format!("zażółć {secret} gęślą")), format!("zażółć {SECRET} gęślą"));
        }
    }

    #[test]
    fn the_value_of_a_secret_key_is_cut_and_its_name_is_kept() {
        for (text, clean) in [
            ("GITHUB_TOKEN=fake-value-1", "GITHUB_TOKEN=[secret]"),
            ("export ANTHROPIC_API_KEY='fake value 2' next", "export ANTHROPIC_API_KEY='[secret]' next"),
            ("AWS_SECRET_ACCESS_KEY = fake/value+3", "AWS_SECRET_ACCESS_KEY = [secret]"),
            ("password: fakeword", "password: [secret]"),
            (r#"{"clientSecret":"fake \" quoted","model":"x"}"#, r#"{"clientSecret":"[secret]","model":"x"}"#),
            (r#"body={\"access_token\":\"fake-4\",\"n\":1}"#, r#"body={\"access_token\":\"[secret]\",\"n\":1}"#),
            ("Config { api_key: Some(\"fake-5\"), retries: 3 }", "Config { api_key: Some(\"[secret]\"), retries: 3 }"),
            ("GET /hook?api-key=fake6&page=2 HTTP/1.1", "GET /hook?api-key=[secret]&page=2 HTTP/1.1"),
            ("agent login --token fake-7 --json", "agent login --token [secret] --json"),
            ("agent login --password=fake-8", "agent login --password=[secret]"),
            ("Authorization: Bearer fake-9\nnext", "Authorization: [secret]\nnext"),
            ("Set-Cookie: sid=fake10; Path=/", "Set-Cookie: [secret]"),
            (r#"{"authorization":"Basic ZmFrZTpmYWtl","x":1}"#, r#"{"authorization":"[secret]","x":1}"#),
            ("passphrase=fake11\r\nok", "passphrase=[secret]\r\nok"),
        ] {
            assert_eq!(redact(text), clean);
        }
    }

    #[test]
    fn a_bearer_token_and_a_password_in_a_url_are_cut() {
        assert_eq!(redact("sent Bearer FAKEfakeFAKEfake0123 to host"), "sent Bearer [secret] to host");
        assert_eq!(redact("clone https://bot:fake-pass@example.test/r.git failed"), "clone https://bot:[secret]@example.test/r.git failed");
        assert_eq!(redact("DATABASE_URL=postgres://app:f@ke@db.test:5432/x"), "DATABASE_URL=postgres://app:[secret]@db.test:5432/x");
        assert_eq!(redact("redis://:fakepass@cache.test"), "redis://:[secret]@cache.test");
        assert_eq!(redact("https://FAKEfakeFAKEfakeFAKEfake@example.test/x"), "https://[secret]@example.test/x");
    }

    #[test]
    fn a_private_key_is_cut_whole() {
        let key = "-----BEGIN OPENSSH PRIVATE KEY-----\nZmFrZWZha2VmYWtl\nZmFrZQ==\n-----END OPENSSH PRIVATE KEY-----";
        assert_eq!(redact(&format!("read key:\n{key}\ndone")), "read key:\n[secret]\ndone");
        assert_eq!(redact("-----BEGIN PRIVATE KEY-----\nZmFrZWZha2U"), SECRET);

        let mut lines = Lines::default();
        let written: Vec<String> = format!("before\n{key}\nafter GITHUB_TOKEN=fake").lines().filter_map(|line| lines.line(line)).collect();
        assert_eq!(written, ["before", SECRET, "after GITHUB_TOKEN=[secret]"]);
    }

    #[test]
    fn a_private_key_without_an_end_does_not_silence_the_log() {
        let mut lines = Lines::default();
        assert_eq!(lines.line("-----BEGIN RSA PRIVATE KEY-----").as_deref(), Some(SECRET));
        let hidden = (0..500).filter(|_| lines.line("ZmFrZQ==").is_none()).count();
        assert_eq!(hidden, KEY_LINES);
        assert_eq!(lines.line("back").as_deref(), Some("back"));
    }

    #[test]
    fn what_is_not_a_secret_stays_as_it_was() {
        for text in [
            "",
            "plain line, nothing to hide",
            "commit 5361bbe1c6206dff8a40dfb072293c2b1284e9b1 on main",
            "session 5f84a1c9-dd97-40b1-815b-0509cc55073e opened /tmp/ade-t3-privacy-home/.agents/sessions",
            "usage: input_tokens=1200 output_tokens: 87 max_tokens=4096 token_count: 3",
            "task-runner sk-1 risk-free disk-usage ghp_ short",
            "has_password=true token=null secret: none password=[secret]",
            "if token == expected && secret != other { token => next }",
            "use lexer::token::Kind; the token. The password is gone",
            "GET https://example.test:8443/a/b?page=2&sort=name#top",
            "ssh://git@example.test/repo.git and mailto:someone@example.test",
            "Bearer authentication is required; Basic troubleshooting",
            "-----BEGIN CERTIFICATE-----",
            "Cannot open /tmp/ade-t3-privacy-x/ade.log: No such file or directory (os error 2)",
            "zażółć gęślą jaźń — „cudzysłów” 🙂",
        ] {
            assert_eq!(redact(text), text);
        }
    }

    #[test]
    fn redacting_twice_changes_nothing_more() {
        let gitlab = format!("glpat-{}", "x".repeat(20));
        for secret in SECRETS.iter().copied().chain([gitlab.as_str()]) {
            let once = redact(&format!("token={secret} and {secret} https://u:{secret}@h.test"));
            assert_eq!(redact(&once), once);
        }
    }

    #[test]
    fn a_megabyte_of_log_is_redacted_fast() {
        let line = "2026-12-20 10:00:00 [attach] seq=120 input_tokens=1200 path=/tmp/ade-t3-privacy-home/x.rs GITHUB_TOKEN=fake-value-1\n";
        let text = line.repeat((1 << 20) / line.len());
        let start = std::time::Instant::now();
        let clean = redact(&text);
        let took = start.elapsed();
        assert!(!clean.contains("fake-value-1"));
        eprintln!("redact: {} bytes in {took:?}", text.len());
        assert!(took < std::time::Duration::from_millis(if cfg!(debug_assertions) { 2000 } else { 50 }), "{took:?}");
    }
}
