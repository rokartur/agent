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

#[cfg(test)]
mod tests {
    use ade_host::doctor::model::{AccountLine, FindingKind};

    use super::*;

    const GIB: u64 = 1 << 30;

    fn finding(severity: Severity, message: &str) -> Finding {
        Finding { severity, kind: FindingKind::Copies, path: None, message: message.into() }
    }

    fn repair(id: RepairId, recommended: bool, needs_closed: bool) -> Repair {
        Repair { id, title: format!("{id:?}"), description: "It does its part.".into(), recommended, needs_closed }
    }

    fn report() -> Report {
        Report {
            root: "/home/me/.agents/app".into(),
            exists: true,
            store_bytes: 1_310_720,
            reclaimable_bytes: 0,
            sessions: 1,
            projects: 0,
            transcripts: 2,
            copies_bytes: 0,
            findings: Vec::new(),
            repairs: Vec::new(),
            command: "'/Applications/Agent.app/Contents/MacOS/Agent' doctor".into(),
            providers: vec!["anthropic".into(), "openrouter".into()],
        }
    }

    fn accounts(outcome: AccountsOutcome, code: Option<i32>, summary: &str) -> AccountsReport {
        AccountsReport { command: "agent doctor".into(), outcome, code, lines: Vec::new(), summary: summary.into() }
    }

    #[test]
    fn bytes_read_as_t3_codes_database_bytes_and_the_doctor_write_them() {
        let cases = [
            (0, "0 KiB"),
            (1, "1 KiB"),
            (1024 * 1023, "1023 KiB"),
            (1024 * 1024 - 1, "1.0 MiB"),
            (1024 * 1024, "1.0 MiB"),
            (1_310_720, "1.3 MiB"),
            (1_073_689_395, "1023.9 MiB"),
            (1_073_689_396, "1.00 GiB"),
            (5 * GIB + GIB / 2, "5.50 GiB"),
        ];
        for (bytes, words) in cases {
            assert_eq!(database_bytes(bytes), words);
        }
    }

    #[test]
    fn the_store_line_is_the_one_agent_doctor_prints() {
        assert_eq!(store_line(&report()), "Store: 1.3 MiB, 0 KiB reclaimable. 1 session, 0 projects, 2 transcripts.");
        let other = Report { sessions: 2, projects: 1, transcripts: 1, reclaimable_bytes: 2 * GIB, ..report() };
        assert_eq!(store_line(&other), "Store: 1.3 MiB, 2.00 GiB reclaimable. 2 sessions, 1 project, 1 transcript.");
    }

    #[test]
    fn errors_come_first_then_warnings_then_notes_each_in_the_order_found() {
        let found = [finding(Severity::Info, "a note"), finding(Severity::Warning, "first"), finding(Severity::Error, "the error"), finding(Severity::Warning, "second")];
        let sorted: Vec<&str> = sorted_findings(&found).iter().map(|finding| finding.message.as_str()).collect();
        assert_eq!(sorted, ["the error", "first", "second", "a note"]);
    }

    #[test]
    fn the_stores_badge_says_the_most_pressing_thing_about_it() {
        let with = |findings: Vec<Finding>, repairs: Vec<Repair>| store_state(&Report { findings, repairs, ..report() });
        assert_eq!(store_state(&Report { exists: false, ..report() }), ("No store yet", Tone::Neutral));
        assert_eq!(with(vec![], vec![]), ("Healthy", Tone::Success));
        assert_eq!(with(vec![finding(Severity::Info, "journals")], vec![]).0, "Healthy");
        assert_eq!(with(vec![finding(Severity::Warning, "copies")], vec![]).0, "Has warnings");
        assert_eq!(with(vec![], vec![repair(RepairId::Reclaim, true, true)]).0, "Repair recommended");
        assert_eq!(with(vec![finding(Severity::Error, "damaged")], vec![]), ("Needs repair", Tone::Danger));
    }

    #[test]
    fn the_window_runs_the_repairs_its_running_store_allows() {
        let repairs = vec![
            repair(RepairId::Permissions, true, false),
            repair(RepairId::RecoverIndex, true, true),
            repair(RepairId::RecoverSessions, true, false),
            repair(RepairId::Reclaim, false, true),
            repair(RepairId::DeleteCopies, false, false),
        ];
        let report = Report { repairs, ..report() };
        let (window, closed) = repair_groups(&report);
        let ids = |list: Vec<&Repair>| list.iter().map(|repair| repair.id).collect::<Vec<_>>();
        assert_eq!((ids(window), ids(closed)), (vec![RepairId::Permissions, RepairId::RecoverSessions, RepairId::DeleteCopies], vec![RepairId::RecoverIndex, RepairId::Reclaim]));
        assert_eq!(ids(report.repairs.iter().filter(|repair| destructive(repair)).collect()), [RepairId::DeleteCopies]);
        assert_eq!(description_lines("Rewrites index.log.\n  Agent does this itself."), ["Rewrites index.log.", "Agent does this itself."]);
    }

    #[test]
    fn a_run_reads_as_its_outcome_its_last_line_and_its_command() {
        assert_eq!((provider_of(ALL_PROVIDERS), provider_of("anthropic")), (None, Some("anthropic".into())));
        let line = |account: &str| AccountLine { state: AccountState::Ok, account: account.into(), detail: "some-model in 0.4s".into() };
        let passed = AccountsReport { lines: vec![line("anthropic/work"), line("openrouter/main")], ..accounts(AccountsOutcome::Passed, Some(0), "") };
        assert_eq!((accounts_state(&passed), accounts_detail(&passed).as_ref(), accounts_command(&passed).as_str()), (("Passed", Tone::Success), "2 accounts answered.", "agent doctor (exit 0)"));
        let failed = accounts(AccountsOutcome::Failed, Some(1), "1 of 2 accounts failed.");
        assert_eq!((accounts_state(&failed).1, accounts_detail(&failed).as_ref()), (Tone::Danger, "1 of 2 accounts failed."));
        let stopped = accounts(AccountsOutcome::TimedOut, None, "agent doctor ran for over 60 seconds and was stopped.");
        assert_eq!((accounts_state(&stopped).0, accounts_command(&stopped).as_str()), ("Timed out", "agent doctor"));
        assert_eq!(
            (accounts_state(&accounts(AccountsOutcome::NoAccount, Some(1), "")).0, accounts_state(&accounts(AccountsOutcome::Missing, None, "")).0),
            ("No saved account", "Agent CLI not found")
        );
    }
}
