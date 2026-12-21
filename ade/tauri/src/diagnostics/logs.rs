//! The window's log as the Diagnostics page shows it (OPS-08): the end of `ade.log`, redacted again on the way out.
//! `ade_core::log` already redacts each line before it writes it; this second pass covers a log an older build wrote
//! and costs one scan of at most a few megabytes.

use std::io::{Read as _, Seek as _};
use std::path::Path;

use ade_core::log::redact;
use serde::{Deserialize, Serialize};

pub const DEFAULT_LINES: usize = 200;
pub const MAX_LINES: usize = 2000;
/// A log longer than this is read from its end only.
const READ_AT_MOST: u64 = 4 << 20;
/// `log::redact` hides at most this many lines after the start of a private key with no end.
const KEY_LINES: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum LogLevel {
    Error,
    Warning,
    Info,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct LogLine {
    /// The local time the line was written, `2026-12-20 17:05:11`, when the line carries one.
    pub at: Option<String>,
    pub level: LogLevel,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct LogView {
    pub path: String,
    /// The folder "Open logs folder" shows.
    pub folder: String,
    pub lines: Vec<LogLine>,
    pub size_bytes: u64,
    /// The log holds more lines than these.
    pub truncated: bool,
    /// `ade.log.1` holds the lines from before the last rotation.
    pub rotated: bool,
    /// Why the log could not be read; the page still shows the rest of itself.
    pub error: Option<String>,
}

/// The last `lines` lines of the log under `root`, 200 when None and never more than 2000.
pub fn view(root: &Path, lines: Option<u32>) -> LogView {
    let path = ade_core::log::log_path(root);
    let count = lines.map_or(DEFAULT_LINES, |lines| (lines as usize).clamp(1, MAX_LINES));
    let mut view = LogView {
        path: path.display().to_string(),
        folder: root.display().to_string(),
        lines: Vec::new(),
        size_bytes: 0,
        truncated: false,
        rotated: path.with_extension("log.1").is_file(),
        error: None,
    };
    match read_end(&path) {
        Ok(None) => {}
        Ok(Some((text, size, cut))) => {
            let all = redact_lines(if cut { after_cut_key(&text) } else { &text });
            view.size_bytes = size;
            view.truncated = cut || all.len() > count;
            view.lines = all[all.len().saturating_sub(count)..].iter().map(|line| parse(line)).collect();
        }
        Err(error) => view.error = Some(format!("Cannot read {}: {error}. The log itself is unchanged.", path.display())),
    }
    view
}

/// The end of the file as text, its whole size, and whether the start was left out. None when there is no log yet.
fn read_end(path: &Path) -> std::io::Result<Option<(String, u64, bool)>> {
    let mut file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let size = file.metadata()?.len();
    let cut = size > READ_AT_MOST;
    if cut {
        file.seek(std::io::SeekFrom::Start(size - READ_AT_MOST))?;
    }
    let mut bytes = Vec::new();
    file.take(READ_AT_MOST).read_to_end(&mut bytes)?;
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    if cut {
        // The first line is the end of one.
        text = text.split_once('\n').map(|(_, rest)| rest.to_string()).unwrap_or_default();
    }
    Ok(Some((text, size, cut)))
}

/// `log::redact` line by line, as the log's own writer does it (`ade_core::log::redact::Lines`, private to that crate):
/// the line that starts a private key becomes the placeholder and at most `KEY_LINES` lines after it are left out.
/// Redacting a whole text at once would hide everything after a key that has no end line.
#[derive(Default)]
pub struct Lines {
    /// How many more lines of a private key to leave out.
    hidden: usize,
}

impl Lines {
    /// The line to show, None for a line inside a private key.
    pub fn line(&mut self, line: &str) -> Option<String> {
        if self.hidden > 0 {
            self.hidden = if line.contains("-----END") { 0 } else { self.hidden - 1 };
            return None;
        }
        if let Some(begin) = line.find("-----BEGIN")
            && line[begin..].contains("PRIVATE KEY")
            && !line[begin..].contains("-----END")
        {
            self.hidden = KEY_LINES;
        }
        Some(redact(line))
    }
}

fn redact_lines(text: &str) -> Vec<String> {
    let mut lines = Lines::default();
    text.lines().filter_map(|line| lines.line(line)).collect()
}

/// A read that starts in the middle of a private key sees its body without the line that marks it: the text after the
/// key's end, when an end comes before any start.
fn after_cut_key(text: &str) -> &str {
    let mut offset = 0;
    for line in text.split_inclusive('\n').take(KEY_LINES) {
        offset += line.len();
        if line.contains("-----BEGIN ") {
            break;
        }
        if line.contains("-----END ") {
            return &text[offset..];
        }
    }
    text
}

/// A line of the log split into its time, level and text.
pub fn parse(line: &str) -> LogLine {
    let (at, text) = match stamp(line) {
        Some(at) => (Some(at.to_string()), line[at.len()..].trim_start()),
        None => (None, line),
    };
    LogLine { at, level: level(text), text: text.to_string() }
}

/// The `YYYY-MM-DD HH:MM:SS` a line starts with, as `ade_core::log` writes it.
fn stamp(line: &str) -> Option<&str> {
    let stamp = line.get(..19)?;
    let shaped = stamp.bytes().enumerate().all(|(at, byte)| match at {
        4 | 7 => byte == b'-',
        10 => byte == b' ',
        13 | 16 => byte == b':',
        _ => byte.is_ascii_digit(),
    });
    (shaped && line[19..].chars().next().is_none_or(|next| next == ' ')).then_some(stamp)
}

/// A line's level from its words: the log is the text of every `eprintln!` and of the agents' stderr, with no field
/// that says it.
pub fn level(text: &str) -> LogLevel {
    let mut level = LogLevel::Info;
    for word in text.split(|char: char| !char.is_ascii_alphabetic()).filter(|word| !word.is_empty()) {
        match word.to_ascii_lowercase().as_str() {
            "error" | "errors" | "failed" | "failure" | "fatal" | "panic" | "panicked" | "cannot" | "crashed" => return LogLevel::Error,
            "warn" | "warning" | "warnings" | "deprecated" | "retrying" | "timeout" => level = LogLevel::Warning,
            _ => {}
        }
    }
    level
}

#[cfg(test)]
mod tests {
    use super::super::env::test_support::scratch;
    use super::*;

    fn texts(view: &LogView) -> Vec<&str> {
        view.lines.iter().map(|line| line.text.as_str()).collect()
    }

    #[test]
    fn a_missing_log_is_an_empty_view_not_an_error() {
        let root = scratch("logs-missing");
        let view = view(&root, None);
        assert_eq!((view.lines.len(), view.size_bytes, view.truncated, view.rotated, &view.error), (0, 0, false, false, &None));
        assert!(view.path.ends_with("ade.log"));
        assert_eq!(view.folder, root.display().to_string());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_view_keeps_the_last_lines_with_their_time_and_level() {
        let root = scratch("logs-tail");
        let log = ade_core::log::log_path(&root);
        std::fs::write(&log, "2026-12-20 17:05:09 ade: started\n2026-12-20 17:05:10 ade: warning: the theme file is old\n2026-12-20 17:05:11 ade: Cannot open the store\nno stamp here\n").unwrap();
        std::fs::write(log.with_extension("log.1"), "older\n").unwrap();
        let all = view(&root, None);
        assert_eq!(texts(&all), ["ade: started", "ade: warning: the theme file is old", "ade: Cannot open the store", "no stamp here"]);
        assert_eq!(all.lines.iter().map(|line| line.level).collect::<Vec<_>>(), [LogLevel::Info, LogLevel::Warning, LogLevel::Error, LogLevel::Info]);
        assert_eq!(all.lines[0].at.as_deref(), Some("2026-12-20 17:05:09"));
        assert_eq!(all.lines[3].at, None);
        assert!(all.rotated && !all.truncated);
        let last = view(&root, Some(2));
        assert_eq!(texts(&last), ["ade: Cannot open the store", "no stamp here"]);
        assert!(last.truncated);
        // Zero lines is one line, and a huge count is capped.
        assert_eq!(view(&root, Some(0)).lines.len(), 1);
        assert_eq!(view(&root, Some(u32::MAX)).lines.len(), 4);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_secret_an_older_build_logged_does_not_reach_the_page_and_redacting_again_changes_nothing() {
        let root = scratch("logs-secret");
        let log = ade_core::log::log_path(&root);
        std::fs::write(&log, "2026-12-20 17:05:09 ade: GITHUB_TOKEN=fake-value-1 was set\n2026-12-20 17:05:10 pushed with ghp_FAKEfakeFAKEfakeFAKE0123456789abcd\n2026-12-20 17:05:11 ade: done\n")
            .unwrap();
        let view = view(&root, None);
        let shown = serde_json::to_string(&view).unwrap();
        assert!(!shown.contains("fake-value-1") && !shown.contains("ghp_FAKE"), "{shown}");
        assert!(shown.contains(ade_core::event::SECRET));
        assert_eq!(texts(&view)[2], "ade: done");
        for line in &view.lines {
            assert_eq!(redact(&line.text), line.text, "a second pass changes nothing");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_private_key_cut_short_does_not_silence_the_rest_of_the_log() {
        let root = scratch("logs-key");
        let log = ade_core::log::log_path(&root);
        let mut text = String::from("before the key\n-----BEGIN PRIVATE KEY-----\nZmFrZWZha2VmYWtlZmFrZQ==\nZmFrZWZha2VmYWtlZmFrZQ==\n");
        for line in 0..150 {
            text.push_str(&format!("line {line} after the key\n"));
        }
        std::fs::write(&log, &text).unwrap();
        let view = view(&root, Some(MAX_LINES as u32));
        let shown = texts(&view);
        assert!(!shown.iter().any(|line| line.contains("ZmFrZWZha2Vm")), "the key's body is hidden");
        assert_eq!(shown[..2], ["before the key", ade_core::event::SECRET]);
        assert_eq!(shown.last().copied(), Some("line 149 after the key"), "the log goes on after the hidden lines");
        assert!(shown.contains(&"line 120 after the key"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_long_log_is_read_from_its_end_and_a_key_cut_by_the_read_stays_hidden() {
        let root = scratch("logs-long");
        let log = ade_core::log::log_path(&root);
        let body = "ZmFrZWZha2VmYWtlZmFrZWZha2VmYWtlZmFrZWZha2VmYWtlZmFrZWZha2VmYWtl\n";
        // The read starts ten bytes into the second half of the key: the line that marks its start is before the cut.
        let before = format!("-----BEGIN PRIVATE KEY-----\n{}", body.repeat(20));
        let mut kept = format!("{}-----END PRIVATE KEY-----\n", body.repeat(20));
        let wanted = READ_AT_MOST as usize + 10;
        while kept.len() < wanted - 200 {
            kept.push_str("2026-12-20 17:05:11 ade: after the key\n");
        }
        kept.push_str(&format!("{}\n", "x".repeat(wanted - kept.len() - 1)));
        assert_eq!(kept.len(), wanted);
        std::fs::write(&log, format!("{before}{kept}")).unwrap();
        let view = view(&root, Some(MAX_LINES as u32));
        assert!(view.truncated);
        assert_eq!(view.size_bytes, (before.len() + kept.len()) as u64);
        assert_eq!(view.lines.len(), MAX_LINES);
        assert!(!texts(&view).iter().any(|line| line.contains("ZmFrZWZha2Vm")), "the key's second half is hidden too");
        assert_eq!(texts(&view)[0], "ade: after the key");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_log_that_cannot_be_read_says_so_and_what_is_kept() {
        let root = scratch("logs-unreadable");
        // A folder where the log should be: opening it works, reading it does not.
        std::fs::create_dir_all(ade_core::log::log_path(&root)).unwrap();
        let view = view(&root, None);
        if let Some(error) = &view.error {
            assert!(error.contains("The log itself is unchanged"), "{error}");
        }
        assert!(view.lines.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_level_comes_from_whole_words() {
        assert_eq!(level("ade: Cannot open /tmp/x"), LogLevel::Error);
        assert_eq!(level("thread 'main' panicked at src/main.rs"), LogLevel::Error);
        assert_eq!(level("warning: unused variable, then an error"), LogLevel::Error);
        assert_eq!(level("npm WARN deprecated"), LogLevel::Warning);
        assert_eq!(level("errors=0 terror warned"), LogLevel::Error, "`errors` is a word of its own here");
        assert_eq!(level("the terror of forewarning"), LogLevel::Info);
        assert_eq!(level(""), LogLevel::Info);
    }
}
