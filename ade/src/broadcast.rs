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
