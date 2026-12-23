//! The report both the command line and the window show: findings in words, and the repairs on offer. Wording and
//! byte sizes follow T3 Code's `doctor` (`apps/server/src/cli/doctor.ts`, `formatDatabaseBytes`).

use std::path::Path;

use super::frames::Tail;
use super::inspect::{GIB, Inspection, SettingsProblem, Source};
use super::model::{Finding, FindingKind, Repair, RepairId, Report, Severity};

/// Bytes as T3 Code's `formatDatabaseBytes` writes them, `toFixed` rounding included: KiB rounded up, MiB to one
/// place, GiB to two once the MiB figure reads 1024.0 or more.
pub fn bytes(bytes: u64) -> String {
    let bytes = u128::from(bytes);
    let tenths_of_mib = (bytes * 10 + (1 << 19)) >> 20;
    let kib = bytes.div_ceil(1024);
    if tenths_of_mib >= 10240 {
        let hundredths_of_gib = (bytes * 100 + (1 << 29)) >> 30;
        format!("{}.{:02} GiB", hundredths_of_gib / 100, hundredths_of_gib % 100)
    } else if kib >= 1024 {
        format!("{}.{} MiB", tenths_of_mib / 10, tenths_of_mib % 10)
    } else {
        format!("{kib} KiB")
    }
}

/// A repair's name, as the report offers it.
pub fn label(id: RepairId) -> &'static str {
    match id {
        RepairId::Permissions => "Restrict permissions",
        RepairId::RecoverIndex => "Repair index.log",
        RepairId::RecoverSessions => "Repair session transcripts",
        RepairId::RestoreSessions => "Restore sessions",
        RepairId::Reclaim => "Reclaim index space",
        RepairId::DeleteCopies => "Delete copies",
    }
}

pub fn count(n: usize, one: &str, many: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {many}") }
}

fn shown(root: &Path, path: &Path) -> String {
    match path.strip_prefix(root) {
        Ok(inner) if !inner.as_os_str().is_empty() => inner.display().to_string(),
        _ => path.display().to_string(),
    }
}

fn listed(root: &Path, paths: &[&Path]) -> String {
    let mut names: Vec<String> = paths.iter().take(5).map(|path| shown(root, path)).collect();
    if paths.len() > 5 {
        names.push(format!("and {} more", paths.len() - 5));
    }
    names.join(", ")
}

fn finding(severity: Severity, kind: FindingKind, path: Option<&Path>, message: String) -> Finding {
    Finding { severity, kind, path: path.map(|path| path.display().to_string()), message }
}

pub fn findings(inspection: &Inspection) -> Vec<Finding> {
    let root = &inspection.paths.root;
    let mut found = Vec::new();
    for file in &inspection.settings {
        let name = file.path.display();
        match &file.problem {
            SettingsProblem::Rejected(reason) | SettingsProblem::Newer(reason) => {
                let who = if file.path == inspection.paths.policy { "whoever manages this computer fixes it" } else { "this file is fixed" };
                let reason = reason.replace('\n', "\n  ");
                found.push(finding(Severity::Error, FindingKind::SettingsRejected, Some(&file.path), format!("Settings file rejected: {name}\n  Agent will not start until {who}:\n  {reason}")));
            }
            SettingsProblem::Migrates => found.push(finding(
                Severity::Info,
                FindingKind::SettingsMigrate,
                Some(&file.path),
                format!("{name} holds settings from Agent's M2 build. The next start drops the keys set to their defaults, after a copy to settings.json.pre-migration."),
            )),
        }
    }
    if let Some(index) = &inspection.index {
        let path = &index.path;
        let scan = &index.index.scan;
        match scan.tail {
            Tail::Unrecognized => found.push(finding(
                Severity::Error,
                FindingKind::UnrecognizedLog,
                Some(path),
                format!(
                    "Agent cannot read {}: a newer format, or a first write cut short. Agent will not start; the file stays as it is. Open it with a compatible Agent or restore a copy.",
                    path.display()
                ),
            )),
            Tail::Damaged if scan.after_damage == 0 => found.push(finding(
                Severity::Warning,
                FindingKind::DamagedLog,
                Some(path),
                format!(
                    "{} ends in {} that are no whole record: a write cut short. Agent cuts them off at its next start, after a copy to index.log.corrupt.",
                    path.display(),
                    bytes(scan.lost() as u64)
                ),
            )),
            Tail::Damaged => found.push(finding(
                Severity::Warning,
                FindingKind::DamagedLog,
                Some(path),
                format!(
                    "{} has {} that are no whole record, and {} after them. At its next start Agent keeps only the {} before the damage; Repair index.log keeps all {}.",
                    path.display(),
                    bytes(scan.lost() as u64),
                    count(scan.after_damage, "whole record", "whole records"),
                    count(scan.readable(), "record", "records"),
                    scan.frames.len()
                ),
            )),
            Tail::Clean => {}
        }
        if scan.tail != Tail::Unrecognized && index.index.newer() > 0 {
            let hidden = index.index.hidden.len();
            let left_out = if hidden == 0 { String::new() } else { format!("; this Agent leaves out the {} whose last record is one of them", count(hidden, "entry", "entries")) };
            found.push(finding(
                Severity::Info,
                FindingKind::NewerRecords,
                Some(path),
                format!("{} holds {} from a newer Agent. They stay as they are{left_out}.", path.display(), count(index.index.newer(), "record", "records")),
            ));
        }
    }
    for log in &inspection.logs {
        let path = log.path.display();
        let message = match log.scan.tail {
            Tail::Unrecognized => Some((
                Severity::Error,
                FindingKind::UnrecognizedLog,
                format!("Agent cannot read {path}: a newer format, or a first write cut short. The session will not open; the file stays as it is."),
            )),
            _ if log.newer_last => {
                Some((Severity::Warning, FindingKind::NewerSession, format!("{path} ends in a record from a newer Agent: the session opens only in that version. The file stays as it is.")))
            }
            Tail::Damaged if log.kept_newer_last => Some((
                Severity::Warning,
                FindingKind::NewerSession,
                format!("{path} has damaged records followed by a newer Agent's records. The file stays as it is; open the session with that version."),
            )),
            Tail::Damaged => {
                let after = if log.scan.after_damage == 0 { String::new() } else { format!(", and {} after them", count(log.scan.after_damage, "whole record", "whole records")) };
                Some((
                    Severity::Warning,
                    FindingKind::DamagedLog,
                    format!(
                        "{path} ends in {} that are no whole record{after}. Agent cuts them off when the session opens, after a copy to {}.corrupt.",
                        bytes(log.scan.lost() as u64),
                        log.path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
                    ),
                ))
            }
            Tail::Clean => None,
        };
        if let Some((severity, kind, message)) = message {
            found.push(finding(severity, kind, Some(&log.path), message));
        }
    }
    let newer: Vec<_> = inspection.logs.iter().filter(|log| log.newer > 0 && !log.newer_last && !log.kept_newer_last && log.scan.tail != Tail::Unrecognized).collect();
    if !newer.is_empty() {
        found.push(finding(
            Severity::Info,
            FindingKind::NewerRecords,
            None,
            format!(
                "{} {} from a newer Agent between their own. They stay as they are; this Agent skips them.",
                count(newer.len(), "transcript holds", "transcripts hold"),
                count(newer.iter().map(|log| log.newer).sum(), "record", "records")
            ),
        ));
    }
    for orphan in &inspection.orphans {
        let path = shown(root, &orphan.path);
        let (severity, message) = match &orphan.source {
            Source::Copy { path: copy, .. } => (Severity::Warning, format!("{path} has no entry in index.log. {} still holds it: Restore sessions adds it back.", shown(root, copy))),
            Source::Newer(copy) => (Severity::Info, format!("{path} has no entry in index.log. {} holds one from a newer Agent, which this Agent does not add back.", shown(root, copy))),
            Source::Private(copy) => (
                Severity::Info,
                format!("{path} has no entry in index.log. {} saved it from a private server (--no-session), and nothing about a private session is written again.", shown(root, copy)),
            ),
            Source::None => (Severity::Info, format!("{path} has no entry in index.log or in any copy of it. It stays where it is.")),
        };
        found.push(finding(severity, FindingKind::OrphanTranscript, Some(&orphan.path), message));
    }
    if !inspection.copies.is_empty() {
        found.push(finding(
            Severity::Info,
            FindingKind::Copies,
            None,
            format!("Copies next to the store: {} in {}, kept for recovery.", bytes(inspection.copies_bytes()), count(inspection.copies.len(), "file", "files")),
        ));
        for copy in inspection.copies.iter().filter(|copy| copy.missing_sessions + copy.missing_projects + copy.missing_records > 0) {
            let message = if copy.missing_records == 0 {
                format!(
                    "  {}: the current index is missing records. Sessions missing: {}. Projects missing: {}. Keep it for recovery.",
                    shown(root, &copy.path),
                    copy.missing_sessions,
                    copy.missing_projects
                )
            } else {
                format!("  {}: {} missing from {}. Keep it for recovery.", shown(root, &copy.path), count(copy.missing_records, "whole record is", "whole records are"), shown(root, &copy.of))
            };
            found.push(finding(Severity::Info, FindingKind::CopyKeeps, Some(&copy.path), message));
        }
    }
    let loose: Vec<_> = inspection.modes.iter().filter(|mode| !mode.foreign).collect();
    if !loose.is_empty() {
        let files: Vec<&Path> = loose.iter().filter(|mode| !mode.dir).map(|mode| mode.path.as_path()).collect();
        let dirs: Vec<&Path> = loose.iter().filter(|mode| mode.dir).map(|mode| mode.path.as_path()).collect();
        let mut parts = Vec::new();
        if !files.is_empty() {
            parts.push(format!("{} other users of this computer can read ({})", count(files.len(), "file", "files"), listed(root, &files)));
        }
        if !dirs.is_empty() {
            parts.push(format!("{} others can open or write to ({})", count(dirs.len(), "folder", "folders"), listed(root, &dirs)));
        }
        found.push(finding(Severity::Warning, FindingKind::Permissions, None, format!("The store has {}.", parts.join(", and "))));
    }
    let foreign: Vec<&Path> = inspection.modes.iter().filter(|mode| mode.foreign).map(|mode| mode.path.as_path()).collect();
    if !foreign.is_empty() {
        found.push(finding(
            Severity::Warning,
            FindingKind::Owner,
            None,
            format!(
                "{} another user owns, so Agent cannot change: {}. Ask an administrator to give them back to you.",
                count(foreign.len(), "file or folder", "files or folders"),
                listed(root, &foreign)
            ),
        ));
    }
    for path in &inspection.read_only {
        let (what, bits) = if path.is_dir() { ("add files to", "u+wx") } else { ("save to", "u+w") };
        found.push(finding(
            Severity::Error,
            FindingKind::ReadOnly,
            Some(path),
            format!("{} is read-only, so Agent cannot {what} it. Give your user access back: chmod {bits} '{}'", shown(root, path), path.display()),
        ));
    }
    if !inspection.modes_checked && inspection.exists {
        found.push(finding(Severity::Info, FindingKind::NotChecked, None, "File permissions are not checked on this system.".into()));
    }
    for (path, error) in &inspection.unreadable {
        found.push(finding(Severity::Error, FindingKind::Unreadable, Some(path), format!("Cannot read {}: {error}. Check its permissions.", path.display())));
    }
    if !inspection.private.is_empty() {
        found.push(finding(
            Severity::Info,
            FindingKind::PrivateSessions,
            None,
            format!(
                "The index holds {} an older Agent saved from a private server (--no-session). They stay as they are, and nothing more is written about a private session.",
                count(inspection.private.len(), "session", "sessions")
            ),
        ));
    }
    if let Some(journals) = inspection.journals.as_ref().filter(|journals| journals.files > 0) {
        let partial = if journals.partial == 0 { String::new() } else { format!(" {} end mid-line: a session writing now, or one cut short.", count(journals.partial, "journal", "journals")) };
        found.push(finding(
            Severity::Info,
            FindingKind::CliJournals,
            Some(&inspection.paths.cli_sessions),
            format!(
                "Agent CLI keeps {} ({}) in {}. The doctor only reads them.{partial}",
                count(journals.files, "conversation", "conversations"),
                bytes(journals.bytes),
                inspection.paths.cli_sessions.display()
            ),
        ));
    }
    found
}

pub fn repairs(inspection: &Inspection) -> Vec<Repair> {
    let mut offered = Vec::new();
    let offer = |id, description: String, recommended, needs_closed| Repair { id, title: label(id).into(), description, recommended, needs_closed };
    let loose: Vec<_> = inspection.modes.iter().filter(|mode| !mode.foreign).collect();
    if !loose.is_empty() {
        let files = loose.iter().filter(|mode| !mode.dir).count();
        let dirs = loose.len() - files;
        let what = match (files, dirs) {
            (0, dirs) => format!("Keeps other users out of {}.", count(dirs, "folder", "folders")),
            (files, 0) => format!("Lets only you read {}.", count(files, "file", "files")),
            (files, dirs) => format!("Lets only you read {} and keeps other users out of {}.", count(files, "file", "files"), count(dirs, "folder", "folders")),
        };
        offered.push(offer(RepairId::Permissions, format!("{what} Their contents are not changed."), true, false));
    }
    let index = inspection.index.as_ref().filter(|index| index.index.scan.tail != Tail::Unrecognized);
    if let Some(index) = index.filter(|index| index.index.scan.tail == Tail::Damaged) {
        let scan = &index.index.scan;
        let description = if scan.after_damage == 0 {
            format!("Copies index.log to index.log.corrupt, then cuts off the {} after its last whole record.", bytes(scan.lost() as u64))
        } else {
            format!(
                "Copies index.log to index.log.corrupt, then keeps its {}, {} after the damaged part. The {} in no whole record stay only in the copy.",
                count(scan.frames.len(), "whole record", "whole records"),
                scan.after_damage,
                bytes(scan.lost() as u64)
            )
        };
        offered.push(offer(RepairId::RecoverIndex, description, true, true));
    }
    let damaged: Vec<_> = inspection.logs.iter().filter(|log| log.repairable()).collect();
    if !damaged.is_empty() {
        let lost: u64 = damaged.iter().map(|log| log.scan.lost() as u64).sum();
        offered.push(offer(
            RepairId::RecoverSessions,
            format!(
                "Copies {} to <transcript>.corrupt, then keeps every whole record. The {} in no whole record stay only in the copies.",
                count(damaged.len(), "transcript", "transcripts"),
                bytes(lost)
            ),
            true,
            false,
        ));
    }
    let restorable: Vec<_> = inspection.orphans.iter().filter(|orphan| matches!(orphan.source, Source::Copy { .. })).collect();
    if !restorable.is_empty() && (index.is_some() || inspection.index.is_none()) {
        offered.push(offer(
            RepairId::RestoreSessions,
            format!(
                "Adds {} back to the index as a copy of the index last saved them; their transcripts are still there. Copies index.log to index.log.pre-repair first.\n  A session deleted just before Agent stopped can come back too.",
                count(restorable.len(), "session", "sessions")
            ),
            false,
            false,
        ));
    }
    if let Some(index) = index {
        let (superseded, freed) = index.index.superseded();
        if superseded > 0 {
            let after = index.seen.len.saturating_sub(freed + index.index.scan.lost() as u64);
            offered.push(offer(
                RepairId::Reclaim,
                format!(
                    "Rewrites index.log without {} newer ones replaced: {} -> {}. Copies it to index.log.pre-repair first.\n  Agent does this itself once the index holds over 4 times as many records as it lists.",
                    count(superseded, "record", "records"),
                    bytes(index.seen.len),
                    bytes(after)
                ),
                reclaim_recommended(index.index.readable(), index.index.live(), freed),
                true,
            ));
        }
    }
    let deletable: Vec<_> = inspection.copies.iter().filter(|copy| !copy.keep()).collect();
    if !deletable.is_empty() {
        let freed: u64 = deletable.iter().map(|copy| copy.seen.len).sum();
        let names: Vec<&Path> = deletable.iter().map(|copy| copy.path.as_path()).collect();
        offered.push(offer(
            RepairId::DeleteCopies,
            format!(
                "Frees {} in {}: {}.\n  Warning: after this, you can no longer go back to the store as it was before a repair, a cut or a migration.",
                bytes(freed),
                count(deletable.len(), "file", "files"),
                listed(&inspection.paths.root, &names)
            ),
            false,
            false,
        ));
    }
    offered
}

/// `--fix` rewrites the index only when Agent's own threshold did not, or for a gibibyte, as T3 Code's doctor does.
fn reclaim_recommended(readable: usize, live: usize, freed: u64) -> bool {
    readable > 4 * live || freed >= GIB
}

pub fn report(inspection: &Inspection, command: &str) -> Report {
    let index = inspection.index.as_ref().filter(|index| index.index.scan.tail != Tail::Unrecognized);
    Report {
        root: inspection.paths.root.display().to_string(),
        exists: inspection.exists,
        store_bytes: inspection.store_bytes(),
        reclaimable_bytes: inspection.reclaimable(),
        sessions: index.map_or(0, |index| index.index.sessions.len()) as u32,
        projects: index.map_or(0, |index| index.index.projects.len()) as u32,
        transcripts: inspection.logs.len() as u32,
        copies_bytes: inspection.copies_bytes(),
        findings: findings(inspection),
        repairs: repairs(inspection),
        command: command.into(),
        providers: super::accounts::PROVIDERS.iter().map(|provider| provider.to_string()).collect(),
    }
}

/// The report as the command line prints it before the repairs: T3's order, settings first.
pub fn text(report: &Report) -> String {
    let mut out = String::new();
    let (settings, rest): (Vec<&Finding>, Vec<&Finding>) = report.findings.iter().partition(|finding| matches!(finding.kind, FindingKind::SettingsRejected | FindingKind::SettingsMigrate));
    for finding in settings {
        out.push_str(&finding.message);
        out.push('\n');
    }
    out.push_str(&format!(
        "Store: {}, {} reclaimable. {}, {}, {}.\n",
        bytes(report.store_bytes),
        bytes(report.reclaimable_bytes),
        count(report.sessions as usize, "session", "sessions"),
        count(report.projects as usize, "project", "projects"),
        count(report.transcripts as usize, "transcript", "transcripts")
    ));
    for finding in rest {
        out.push_str(&finding.message);
        out.push('\n');
    }
    out
}

pub fn offer_text(repair: &Repair) -> String {
    format!("\n{}{}\n  {}{}", repair.title, if repair.recommended { " (recommended)" } else { "" }, repair.description, if repair.needs_closed { "\n  Needs Agent closed." } else { "" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reclaim_is_recommended_from_a_gibibyte_or_past_four_records_for_each_listed_one() {
        assert!(!reclaim_recommended(2, 1, GIB - 1));
        assert!(reclaim_recommended(2, 1, GIB));
        assert!(!reclaim_recommended(12, 3, 0));
        assert!(reclaim_recommended(13, 3, 0));
    }

    #[test]
    fn bytes_read_as_t3_formats_them() {
        assert_eq!(bytes(0), "0 KiB");
        assert_eq!(bytes(1), "1 KiB");
        assert_eq!(bytes(1024 * 1023), "1023 KiB");
        assert_eq!(bytes(1024 * 1024 - 1), "1.0 MiB", "1024 KiB rounded up is already MiB");
        assert_eq!(bytes(1024 * 1024), "1.0 MiB");
        // toFixed rounds an exact half up: 1.25 MiB is 1.3, where Rust's own formatting would write 1.2.
        assert_eq!(bytes(1_310_720), "1.3 MiB");
        assert_eq!(bytes(1_073_689_395), "1023.9 MiB");
        assert_eq!(bytes(1_073_689_396), "1.00 GiB", "1023.95 MiB reads 1024.0, so T3 switches to GiB");
        assert_eq!(bytes(5 * GIB + GIB / 2), "5.50 GiB");
        assert_eq!(count(1, "file", "files"), "1 file");
        assert_eq!(count(0, "file", "files"), "0 files");
    }
}
