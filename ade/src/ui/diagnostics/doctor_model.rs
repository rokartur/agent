//! What the Database section shows of the doctor's answers, worked out without the app: the store's size in T3 Code's
//! units and the line `Agent doctor` prints, each finding's tone, which repairs the window runs and which wait for
//! Agent to close, and what a run of the Agent CLI's `agent doctor` came to.

use ade_host::doctor::model::{AccountState, AccountsOutcome, AccountsReport, Finding, Repair, RepairId, Report, Severity};
use gpui_kit::SharedString;

use super::model::to_fixed;
use crate::ui::kit::badge::Tone;

/// Bytes as T3 Code's `formatDatabaseBytes` writes them, and as `Agent doctor` prints them: KiB rounded up, MiB to one
/// place, GiB to two once the MiB figure reads 1024.0 or more.
pub fn database_bytes(bytes: u64) -> String {
    let mebibytes = to_fixed(bytes as f64 / 1_048_576., 1);
    let kibibytes = bytes.div_ceil(1024);
    if mebibytes >= 1024. {
        format!("{:.2} GiB", to_fixed(bytes as f64 / 1_073_741_824., 2))
    } else if kibibytes >= 1024 {
        format!("{mebibytes:.1} MiB")
    } else {
        format!("{kibibytes} KiB")
    }
}

fn count(n: u32, one: &str, many: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {many}") }
}

/// The line `Agent doctor` prints about the store, word for word.
pub fn store_line(report: &Report) -> String {
    let held = [count(report.sessions, "session", "sessions"), count(report.projects, "project", "projects"), count(report.transcripts, "transcript", "transcripts")];
    format!("Store: {}, {} reclaimable. {}.", database_bytes(report.store_bytes), database_bytes(report.reclaimable_bytes), held.join(", "))
}

pub fn severity(severity: Severity) -> (&'static str, Tone) {
    match severity {
        Severity::Error => ("Error", Tone::Danger),
        Severity::Warning => ("Warning", Tone::Warning),
        Severity::Info => ("Note", Tone::Info),
    }
}

/// The findings, most pressing first, otherwise in the order the doctor found them.
pub fn sorted_findings(findings: &[Finding]) -> Vec<&Finding> {
    let mut sorted: Vec<&Finding> = findings.iter().collect();
    sorted.sort_by_key(|finding| match finding.severity {
        Severity::Error => 0,
        Severity::Warning => 1,
        Severity::Info => 2,
    });
    sorted
}

/// The store as a whole, in one badge.
pub fn store_state(report: &Report) -> (&'static str, Tone) {
    let has = |severity| report.findings.iter().any(|finding| finding.severity == severity);
    if !report.exists {
        ("No store yet", Tone::Neutral)
    } else if has(Severity::Error) {
        ("Needs repair", Tone::Danger)
    } else if report.repairs.iter().any(|repair| repair.recommended) {
        ("Repair recommended", Tone::Warning)
    } else if has(Severity::Warning) {
        ("Has warnings", Tone::Warning)
    } else {
        ("Healthy", Tone::Success)
    }
}

/// The repairs this window runs on its store, and the ones that wait for Agent to close and run from a terminal.
pub fn repair_groups(report: &Report) -> (Vec<&Repair>, Vec<&Repair>) {
    report.repairs.iter().partition(|repair| !repair.needs_closed)
}

/// A description's lines: the terminal indents each after the first, the window shows each on its own line.
pub fn description_lines(text: &str) -> Vec<&str> {
    text.split('\n').map(str::trim).collect()
}

/// A repair that deletes files asks with a red button; the others only copy, cut after a copy, or add.
pub fn destructive(repair: &Repair) -> bool {
    repair.id == RepairId::DeleteCopies
}

/// The choice of the account check for every provider; any other is the one `agent doctor --provider` takes.
pub const ALL_PROVIDERS: &str = "all";

pub fn provider_of(choice: &str) -> Option<String> {
    (choice != ALL_PROVIDERS).then(|| choice.to_string())
}

pub fn accounts_state(report: &AccountsReport) -> (&'static str, Tone) {
    match report.outcome {
        AccountsOutcome::Passed => ("Passed", Tone::Success),
        AccountsOutcome::Failed => ("Failed", Tone::Danger),
        AccountsOutcome::NoAccount => ("No saved account", Tone::Warning),
        AccountsOutcome::Missing => ("Agent CLI not found", Tone::Warning),
        AccountsOutcome::TimedOut => ("Timed out", Tone::Danger),
        AccountsOutcome::Error => ("Did not finish", Tone::Danger),
    }
}

/// What the run said in the end: its `error:` line, or how many accounts answered.
pub fn accounts_detail(report: &AccountsReport) -> SharedString {
    if !report.summary.is_empty() {
        return report.summary.clone().into();
    }
    let answered = report.lines.iter().filter(|line| line.state == AccountState::Ok).count();
    format!("{}.", count(answered as u32, "account answered", "accounts answered")).into()
}

/// The command as run, with its exit code when it ended by itself.
pub fn accounts_command(report: &AccountsReport) -> String {
    report.code.map_or_else(|| report.command.clone(), |code| format!("{} (exit {code})", report.command))
}
