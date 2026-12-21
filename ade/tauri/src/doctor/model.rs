//! What the doctor shows the window: the store's report, the repairs it offers, what a repair did, and the Agent CLI's
//! accounts check. `ade/web/src/doctor-bindings.ts` is generated from these types.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum Severity {
    Info,
    Warning,
    /// Agent will not start, or a session will not open, until it is fixed.
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum FindingKind {
    /// `settings.json`, `schedules.json` or the policy file stops Agent's start.
    SettingsRejected,
    /// `settings.json` of the M2 build: migrated at the next start, after a copy.
    SettingsMigrate,
    /// A log ends in bytes Agent cannot read.
    DamagedLog,
    /// A log with no whole record at its start: a newer format or a first write cut short. Never changed.
    UnrecognizedLog,
    /// Records only a newer Agent reads. Kept as they are.
    NewerRecords,
    /// A transcript ending in a newer Agent's record: the session opens only in that version.
    NewerSession,
    /// Transcripts with no entry in the index.
    OrphanTranscript,
    /// Recovery copies next to the store.
    Copies,
    /// A copy holds records the current store lacks.
    CopyKeeps,
    Permissions,
    /// Owned by another user: Agent cannot change it.
    Owner,
    /// A store file or folder Agent writes that its user cannot write: Agent fails on it.
    ReadOnly,
    Unreadable,
    /// The index holds sessions an older Agent saved from a private (`--no-session`) server.
    PrivateSessions,
    /// The Agent CLI's own journals, read only.
    CliJournals,
    /// Agent runs: repairs that need it closed wait.
    InUse,
    /// Permissions are not checked on this system.
    NotChecked,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct Finding {
    pub severity: Severity,
    pub kind: FindingKind,
    /// The file or folder it is about, when it is about one.
    pub path: Option<String>,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum RepairId {
    /// Takes other users' access off store files; contents unchanged.
    Permissions,
    /// Copies `index.log` to `.corrupt` and keeps its whole records.
    RecoverIndex,
    /// The same for session transcripts.
    RecoverSessions,
    /// Adds back the index entry of transcripts that lost it, from an index copy.
    RestoreSessions,
    /// Rewrites `index.log` without the records newer ones replaced.
    Reclaim,
    /// Deletes copies that hold nothing the store lacks.
    DeleteCopies,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct Repair {
    pub id: RepairId,
    pub title: String,
    pub description: String,
    /// `--fix` runs these, and the window preselects them.
    pub recommended: bool,
    /// Runs only while Agent is closed: from `Report::command`, not from the window.
    pub needs_closed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct Report {
    /// `~/.agents/app`.
    pub root: String,
    pub exists: bool,
    /// The index and the transcripts.
    pub store_bytes: u64,
    /// What `Reclaim index space` frees.
    pub reclaimable_bytes: u64,
    pub sessions: u32,
    pub projects: u32,
    pub transcripts: u32,
    pub copies_bytes: u64,
    pub findings: Vec<Finding>,
    pub repairs: Vec<Repair>,
    /// The command that runs the repairs Agent must be closed for, to copy into a terminal.
    pub command: String,
    /// The providers `agent doctor --provider` takes.
    pub providers: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct RepairOutcome {
    /// The repairs that ran to the end.
    pub done: Vec<RepairId>,
    /// What each step did, as the command line prints it.
    pub lines: Vec<String>,
    /// Why the run stopped before the end; the repairs in `done` stay done.
    pub error: Option<String>,
    /// The store checked again after the repairs.
    pub report: Report,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum AccountState {
    Ok,
    Failed,
}

/// One line `agent doctor` printed for an account: `OK   anthropic/work claude-… in 1.2s` or `FAIL openrouter/x …`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct AccountLine {
    pub state: AccountState,
    /// `provider/account`.
    pub account: String,
    /// The rest of the line: the model and time, or the error.
    pub detail: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum AccountsOutcome {
    /// Every account answered.
    Passed,
    /// At least one account failed.
    Failed,
    /// No account is saved: `/login` in the Agent CLI adds one.
    NoAccount,
    /// No `agent` on PATH.
    Missing,
    /// It ran past the time limit and was stopped.
    TimedOut,
    /// It could not run, or ended without a result it explains.
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct AccountsReport {
    /// The command as a terminal would run it.
    pub command: String,
    pub outcome: AccountsOutcome,
    /// Its exit code; none when it did not start or was stopped.
    pub code: Option<i32>,
    pub lines: Vec<AccountLine>,
    /// Its `error:` line, or what went wrong running it.
    pub summary: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    const BINDINGS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../web/src/doctor-bindings.ts");

    /// The web's types for this module follow the Rust ones: `UPDATE_BINDINGS=1 cargo test -p ade-tauri` rewrites them.
    #[test]
    fn doctor_bindings_match_the_rust_types() {
        let types = specta_util::Remapper::new().dangerous_bigints_as_number().remap_types(specta::Types::default().register::<Report>().register::<RepairOutcome>().register::<AccountsReport>());
        let header = "// `UPDATE_BINDINGS=1 cargo test -p ade-tauri` regenerates this file from the Rust types of `ade/tauri/src/doctor/model.rs`.";
        let bindings = specta_typescript::Typescript::default().header(header).export(&types, specta_serde::PhasesFormat).unwrap();
        if std::env::var_os("UPDATE_BINDINGS").is_some() {
            std::fs::write(BINDINGS, &bindings).unwrap();
        }
        // The web's formatter rewrites the file: layout and separators are not compared.
        let plain = |text: &str| text.chars().filter(|c| !c.is_whitespace() && !matches!(c, ',' | ';' | '|' | '*' | '/')).collect::<String>();
        assert!(
            plain(&std::fs::read_to_string(BINDINGS).unwrap_or_default()) == plain(&bindings),
            "ade/web/src/doctor-bindings.ts is stale: run UPDATE_BINDINGS=1 cargo test -p ade-tauri, then oxfmt on it"
        );
    }
}
