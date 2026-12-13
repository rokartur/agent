//! The log file every `eprintln!` of the window lands in, and the prompt that points an agent at it.

use std::path::Path;

pub use ade_core::log::{capture, log_path};

/// The prompt of a triage session: the agent reads the end of the log and explains what went wrong.
pub fn triage_prompt(log: &Path) -> String {
    format!(
        "ADE, the Agent desktop app ({} on {} {}), has a problem. Its log is {}; the lines before a restart are in {}.1. Read the end of the log, find the errors and what led to them, and tell me the likely cause and how to fix or work around it. Do not change any file.",
        crate::update::CURRENT,
        std::env::consts::OS,
        std::env::consts::ARCH,
        log.display(),
        log.display(),
    )
}

/// The last `count` lines of the log, empty when there is none.
pub fn tail(log: &Path, count: usize) -> String {
    let text = std::fs::read_to_string(log).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(count)..].join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_triage_prompt_names_the_log_and_the_tail_keeps_the_last_lines() {
        let dir = std::env::temp_dir().join(format!("ade-m15-diagnostics-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = log_path(&dir);
        assert!(triage_prompt(&log).contains(&log.display().to_string()));
        assert_eq!(tail(&log, 2), "");
        std::fs::write(&log, "one\ntwo\nthree\n").unwrap();
        assert_eq!(tail(&log, 2), "two\nthree");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
