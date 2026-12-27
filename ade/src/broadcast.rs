//! Broadcast mode: while it is on, emails, IP addresses, API keys and amounts of money on screen are painted over, so
//! the window can be shared or recorded. Only the paint changes: the text itself, what is sent and what is copied stay
//! as they are. Detection is by pattern, so some details may still be visible.
//! The patterns are adapted from T3 Code, apps/web/src/hooks/useBroadcastMode.ts at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
//! Copyright (c) 2026 T3 Tools Inc. MIT license in web/public/licenses/t3-code-MIT.txt.

use std::ops::Range;
use std::sync::LazyLock;

use gpui_kit::{App, rgb};
use regex::Regex;

static SENSITIVE: LazyLock<Regex> = LazyLock::new(|| {
    let patterns = [
        r"[\w.+%-]{1,64}@[\w.-]+\.[a-z]{2,}",
        r"\b(?:\d{1,3}\.){3}\d{1,3}\b",
        r"(?:[\da-f]{0,4}:){3,7}[\da-f]{0,4}|[\da-f]{0,4}::[\da-f]{1,4}\b",
        r"\b(?:sk[-_]|gh[pousr]_|github_pat_|glpat-|xox[baprs]-|AIza|AKIA|npm_|hf_)[\w-]{8,}",
        // A JSON Web Token: base64 of `{"`, with nothing around it to say what it is.
        r"\beyJ[\w-]{8,}[\w.-]*",
        r#"\b(?:bearer\s+|[\w-]{0,64}(?:api[_-]?key|token|password|secret)\b["']?\s*[:=]\s*["']?)[\w.+/%=~-]{6,}"#,
        r"(?:US\$|[$€£])\s?\d[\d,.\x{a0}\x{202f}]*|\b\d[\d,.\x{a0}\x{202f}]{0,32}\s?(?:US\$|\$US\b|[$€£]|USD\b)",
    ];
    // JavaScript's classes, which the patterns were written for, know ASCII alone.
    let pattern = patterns.join("|").replace(r"\w", "A-Za-z0-9_").replace(r"\b", r"(?-u:\b)");
    Regex::new(&format!("(?i){pattern}")).expect("the patterns of Broadcast mode")
});

/// The spans of `text` Broadcast mode hides, in order.
pub fn find(text: &str) -> Vec<Range<usize>> {
    SENSITIVE.find_iter(text).map(|found| found.range()).collect()
}

pub fn set(on: bool, cx: &mut App) {
    cx.cover_text(on.then(|| (find as fn(&str) -> _, rgb(0x808080).into())));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<&str> {
        find(text).into_iter().map(|span| &text[span]).collect()
    }

    #[test]
    fn emails_and_addresses() {
        assert_eq!(found("Write to demo@example.org or first.last+tag@mail.example.co.uk today"), ["demo@example.org", "first.last+tag@mail.example.co.uk"]);
        assert_eq!(found("listening on 192.0.2.1 and 10.0.0.254"), ["192.0.2.1", "10.0.0.254"]);
        assert_eq!(found("peer 2001:db8:85a3::8a2e:370:7334 answered"), ["2001:db8:85a3::8a2e:370:7334"]);
        assert_eq!(found("loopback ::1"), ["::1"]);
    }

    #[test]
    fn keys_by_their_vendor_prefix() {
        for key in [
            "sk-ant-api03-fakeSecret",
            "sk_live_0123456789abcdef",
            "ghp_0123456789abcdefABCDEF",
            "github_pat_11ABCDEFG0123456789",
            "glpat-0123456789abcdef",
            "xoxb-0123456789-abcdef",
            "AIzaSyA0123456789abcdef",
            "AKIA0123456789ABCDEF",
            "npm_0123456789abcdef",
            "hf_0123456789abcdef",
        ] {
            assert_eq!(found(&format!("key {key} here")), [key]);
        }
    }

    #[test]
    fn tokens_and_assigned_secrets_with_the_name_that_gives_them_away() {
        assert_eq!(found("Authorization: Bearer abc.def-ghi_123"), ["Bearer abc.def-ghi_123"]);
        assert_eq!(found(r#"API_KEY="s3cr3t-value""#), [r#"API_KEY="s3cr3t-value"#]);
        assert_eq!(found("db_password = hunter2hunter2"), ["db_password = hunter2hunter2"]);
        assert_eq!(found("token: 0123456789"), ["token: 0123456789"]);
        let token = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJhZGEifQ.c2lnbmF0dXJl-_x";
        assert_eq!(found(&format!("session {token} ended")), [token]);
    }

    #[test]
    fn amounts_of_money() {
        assert_eq!(found("spent $12.50 of 40 USD"), ["$12.50", "40 USD"]);
        assert_eq!(found("costs €1,299.00"), ["€1,299.00"]);
    }

    #[test]
    fn ordinary_text_versions_and_short_words_stay_readable() {
        for text in ["Agent 0.1.149 on macOS 27.3", "ran 12 tests in 3.4s", "the token budget is large", "see docs/settings.md#language", "sk-short", "12:30 today"] {
            assert!(found(text).is_empty(), "{text}");
        }
    }
}
