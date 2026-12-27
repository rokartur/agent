//! The check: reads Agent's store and says what is wrong with it and what each repair would do. It only reads: it
//! creates no file or folder, takes no lock and changes no byte, mode or time, so it runs while Agent runs.

use std::collections::HashSet;
use std::fs;
use std::io::{self, Read as _, Seek as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use ade_core::event::Record;
use ade_core::store::SessionMeta;
use serde_json::Value;

use super::frames::{self, Scan, Tail};
use super::index::{self, Index, Lookup, valid_session_id};

pub const GIB: u64 = 1 << 30;
/// A temporary file younger than this may be a save in progress, so it is never deleted.
const RECENT: Duration = Duration::from_secs(3600);
/// The keys Agent's M2 build wrote to `settings.json`, all six, defaults included (`M2_KEYS` in `ade_core::store`).
const M2_KEYS: [&str; 6] = ["resume_on_start", "tool_calls", "hibernate_minutes", "enter_sends", "hidden_projects", "pinned_projects"];
/// The files `ade_core::store` replaces through a `.tmp` sibling at the top of the store.
const REPLACED: [&str; 4] = ["index.log", "settings.json", "schedules.json", "ade.log"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    /// `~/.agents/app`.
    pub root: PathBuf,
    /// `~/.agents/sessions`, the Agent CLI's journals: only read.
    pub cli_sessions: PathBuf,
    /// The policy file whoever manages the computer installs (`ade_core::policy::file`).
    pub policy: PathBuf,
}

impl Paths {
    pub fn of_home(home: &Path) -> Paths {
        let agents = home.join(".agents");
        Paths { root: agents.join("app"), cli_sessions: agents.join("sessions"), policy: ade_core::policy::file() }
    }
}

/// A file as the check saw it. A repair changes a file only while it is still this one, unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seen {
    pub len: u64,
    pub modified: Option<SystemTime>,
    /// Device and i-node on Unix; elsewhere zero, and length and time alone tell a change.
    pub file: (u64, u64),
}

impl Seen {
    pub fn of(meta: &fs::Metadata) -> Seen {
        #[cfg(unix)]
        let file = {
            use std::os::unix::fs::MetadataExt as _;
            (meta.dev(), meta.ino())
        };
        #[cfg(not(unix))]
        let file = (0, 0);
        Seen { len: meta.len(), modified: meta.modified().ok(), file }
    }
}

#[derive(Clone, Debug)]
pub struct IndexFile {
    pub path: PathBuf,
    pub seen: Seen,
    pub crc: u32,
    pub bytes: Vec<u8>,
    pub index: Index,
}

#[derive(Clone, Debug)]
pub struct SessionLog {
    pub id: String,
    pub path: PathBuf,
    pub seen: Seen,
    pub crc: u32,
    pub scan: Scan,
    /// Whole records only a newer Agent reads.
    pub newer: usize,
    /// Its readable start ends in a newer Agent's record: `Store::open_session` refuses it and no repair touches it.
    pub newer_last: bool,
    /// The repair would leave it ending in a newer Agent's record.
    pub kept_newer_last: bool,
}

impl SessionLog {
    pub fn repairable(&self) -> bool {
        self.scan.tail == Tail::Damaged && !self.newer_last && !self.kept_newer_last
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// The newest index copy that names the session reads it from this record.
    Copy {
        path: PathBuf,
        payload: Vec<u8>,
    },
    /// That copy holds a newer Agent's record of it.
    Newer(PathBuf),
    /// It was saved from a private (`--no-session`) server: nothing about it is written again.
    Private(PathBuf),
    None,
}

#[derive(Clone, Debug)]
pub struct Orphan {
    pub id: String,
    pub path: PathBuf,
    pub source: Source,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyKind {
    Corrupt,
    PreMigration,
    PreRepair,
    Temporary,
}

#[derive(Clone, Debug)]
pub struct Copy {
    pub path: PathBuf,
    pub kind: CopyKind,
    /// The file it is a copy of.
    pub of: PathBuf,
    pub seen: Seen,
    /// For a copy of the index: sessions and projects the current index does not name.
    pub missing_sessions: usize,
    pub missing_projects: usize,
    /// For a copy of a transcript: whole records the current transcript lacks.
    pub missing_records: usize,
    /// Younger than an hour: for a temporary file, maybe a save in progress.
    pub recent: bool,
}

impl Copy {
    /// Kept for recovery: never deleted, by any repair.
    pub fn keep(&self) -> bool {
        self.missing_sessions + self.missing_projects + self.missing_records > 0 || (self.kind == CopyKind::Temporary && self.recent)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsProblem {
    /// Agent stops at start with this reason until the file is fixed.
    Rejected(String),
    /// A newer Agent's envelope: Agent stops at start, the file stays as it is.
    Newer(String),
    /// Settings of the M2 build: the next start drops their default values after a `.pre-migration` copy.
    Migrates,
}

#[derive(Clone, Debug)]
pub struct SettingsFile {
    pub path: PathBuf,
    pub problem: SettingsProblem,
}

/// Windows has no modes, so it lists none.
#[derive(Clone, Debug)]
#[cfg_attr(windows, allow(dead_code))]
pub struct Mode {
    pub path: PathBuf,
    pub dir: bool,
    pub mode: u32,
    /// The mode `Restrict permissions` sets: the same without the bits that let others in.
    pub wanted: u32,
    /// Owned by another user: reported, never changed.
    pub foreign: bool,
    pub seen: Seen,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Journals {
    pub files: usize,
    pub bytes: u64,
    /// Journals whose last line has no end: a session writing it now, or one cut short.
    pub partial: usize,
}

#[derive(Clone, Debug)]
pub struct Inspection {
    pub paths: Paths,
    pub exists: bool,
    pub index: Option<IndexFile>,
    pub logs: Vec<SessionLog>,
    pub orphans: Vec<Orphan>,
    pub copies: Vec<Copy>,
    pub settings: Vec<SettingsFile>,
    pub modes: Vec<Mode>,
    /// False on Windows, where modes are not checked.
    pub modes_checked: bool,
    /// Files the check could not read, and why.
    pub unreadable: Vec<(PathBuf, String)>,
    /// Sessions in the index saved from a private server by an older Agent.
    pub private: Vec<String>,
    pub journals: Option<Journals>,
    /// Store files and folders Agent writes that its user cannot write: Agent fails on them. Reported only, since a
    /// repair here would widen access.
    pub read_only: Vec<PathBuf>,
}

impl Inspection {
    /// The index and the transcripts: what T3 calls the database.
    pub fn store_bytes(&self) -> u64 {
        self.index.as_ref().map_or(0, |index| index.seen.len) + self.logs.iter().map(|log| log.seen.len).sum::<u64>()
    }

    pub fn copies_bytes(&self) -> u64 {
        self.copies.iter().map(|copy| copy.seen.len).sum()
    }

    pub fn reclaimable(&self) -> u64 {
        self.index.as_ref().filter(|index| index.index.scan.tail != Tail::Unrecognized).map_or(0, |index| index.index.superseded().1)
    }
}

fn read_file(path: &Path, unreadable: &mut Vec<(PathBuf, String)>) -> Option<(fs::Metadata, Vec<u8>)> {
    let read = || -> io::Result<Option<(fs::Metadata, Vec<u8>)>> {
        let meta = match fs::symlink_metadata(path) {
            Ok(meta) => meta,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        if !meta.is_file() {
            return Err(io::Error::other("it is not a regular file: a link, a folder or a special file. Agent changes no such file"));
        }
        let bytes = fs::read(path)?;
        Ok(Some((meta, bytes)))
    };
    match read() {
        Ok(found) => found,
        Err(error) => {
            unreadable.push((path.to_owned(), error.to_string()));
            None
        }
    }
}

fn entries(dir: &Path) -> Vec<(String, PathBuf, fs::Metadata)> {
    let Ok(read) = fs::read_dir(dir) else { return Vec::new() };
    let mut entries: Vec<_> = read
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let meta = fs::symlink_metadata(entry.path()).ok()?;
            Some((name, entry.path(), meta))
        })
        .collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    entries
}

/// Whether the records parse ends in what `Store::open_session` refuses: a newer record, or a sequence at its end.
fn ends_newer(seqs: &[Option<u64>]) -> bool {
    matches!(seqs.last(), Some(None)) || seqs.iter().rev().find_map(|seq| *seq) == Some(u64::MAX)
}

pub fn session_log(id: String, path: PathBuf, meta: &fs::Metadata, bytes: &[u8]) -> SessionLog {
    let scan = frames::scan(bytes);
    let seqs: Vec<Option<u64>> = (0..scan.frames.len()).map(|at| serde_json::from_slice::<Record>(scan.payload(bytes, at)).ok().map(|record| record.seq)).collect();
    SessionLog {
        id,
        path,
        seen: Seen::of(meta),
        crc: frames::crc32(bytes),
        newer_last: ends_newer(&seqs[..scan.readable()]),
        kept_newer_last: ends_newer(&seqs),
        newer: seqs.iter().filter(|seq| seq.is_none()).count(),
        scan,
    }
}

/// `<base><suffix>` or `<base><suffix>.<n>`, as `create_sibling` in `ade_core::store` names a copy.
pub fn copy_name(name: &str) -> Option<(&str, CopyKind)> {
    let numbered = name.rsplit_once('.').filter(|(_, number)| !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())).map(|(head, _)| head);
    [(".corrupt", CopyKind::Corrupt), (".pre-migration", CopyKind::PreMigration), (".pre-repair", CopyKind::PreRepair), (".tmp", CopyKind::Temporary)]
        .into_iter()
        .find_map(|(suffix, kind)| name.strip_suffix(suffix).or_else(|| numbered.and_then(|head| head.strip_suffix(suffix))).map(|base| (base, kind)))
        .filter(|(base, _)| !base.is_empty())
}

fn migrates(user: &Value) -> bool {
    let Value::Object(keys) = user else { return false };
    if keys.len() != M2_KEYS.len() || !M2_KEYS.iter().all(|key| keys.contains_key(*key)) {
        return false;
    }
    let defaults = serde_json::to_value(ade_core::store::Settings::default()).unwrap_or_default();
    keys.iter().any(|(key, value)| defaults.get(key) == Some(value))
}

/// `settings.json` as `Store::open` reads it (`device_document` and `read_device_settings`), with its words.
fn device_settings(path: &Path) -> Option<SettingsProblem> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
        Err(error) => return Some(SettingsProblem::Rejected(format!("Cannot read {}: {error}", path.display()))),
    };
    let user: Value = match serde_json::from_slice(&bytes) {
        Ok(user) => user,
        Err(error) => return Some(SettingsProblem::Rejected(format!("{}: {error}", path.display()))),
    };
    if !user.is_object() {
        return Some(SettingsProblem::Rejected(format!("Expected a settings object in {}. The file is unchanged. Check its format or restore a backup.", path.display())));
    }
    if user.get("version").is_some() || user.get("schema_version").is_some() {
        return Some(SettingsProblem::Newer(format!("Unsupported settings version in {}. Open it with a compatible Agent or restore a backup. The file is unchanged.", path.display())));
    }
    if let Err(error) = ade_core::store::resolve(&[&user]) {
        return Some(SettingsProblem::Rejected(format!("Cannot read {}: {error}", path.display())));
    }
    migrates(&user).then_some(SettingsProblem::Migrates)
}

fn settings(paths: &Paths) -> Vec<SettingsFile> {
    let mut found = Vec::new();
    let path = paths.root.join("settings.json");
    if let Some(problem) = device_settings(&path) {
        found.push(SettingsFile { path, problem });
    }
    if let Err(reason) = ade_core::wake::load(&paths.root) {
        found.push(SettingsFile { path: paths.root.join("schedules.json"), problem: SettingsProblem::Rejected(reason) });
    }
    if let Err(reason) = ade_core::policy::read(&paths.policy) {
        found.push(SettingsFile { path: paths.policy.clone(), problem: SettingsProblem::Rejected(reason) });
    }
    found
}

#[cfg(unix)]
pub(crate) fn current_uid() -> Option<u32> {
    let output = ade_core::agents::attach::isolated("id").arg("-u").stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().ok()?;
    String::from_utf8(output.stdout).ok()?.trim().parse().ok()
}

/// Files and folders whose mode lets other users in, or that another user owns, and the ones Agent writes that its
/// user cannot write. Store files are the owner's alone; a store folder must not be writable by others; the
/// diagnostics folders agreed with diagnostics are the owner's alone.
#[cfg(unix)]
fn modes(root: &Path) -> (Vec<Mode>, Vec<PathBuf>) {
    use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
    let uid = current_uid();
    let (mut modes, mut read_only) = (Vec::new(), Vec::new());
    let mut check = |path: &Path, meta: &fs::Metadata, strict: bool, written: bool| {
        if !(meta.is_file() || meta.is_dir()) {
            return;
        }
        let mode = meta.permissions().mode() & 0o7777;
        let loose = if meta.is_dir() && !strict { 0o022 } else { 0o077 };
        let foreign = uid.is_some_and(|uid| meta.uid() != uid);
        if mode & loose != 0 || foreign {
            modes.push(Mode { path: path.to_owned(), dir: meta.is_dir(), mode, wanted: mode & !loose, foreign, seen: Seen::of(meta) });
        }
        // A folder Agent adds files to needs write and search; a file it appends to or replaces needs write.
        let needed = if meta.is_dir() { 0o300 } else { 0o200 };
        if written && !foreign && mode & needed != needed {
            read_only.push(path.to_owned());
        }
    };
    let Ok(meta) = fs::symlink_metadata(root) else { return (modes, read_only) };
    check(root, &meta, false, true);
    for (name, path, meta) in entries(root) {
        if meta.is_file() {
            check(&path, &meta, false, matches!(name.as_str(), "index.log" | "settings.json" | "schedules.json"));
        } else if meta.is_dir() && matches!(name.as_str(), "sessions" | "blobs" | "editor-drafts") {
            check(&path, &meta, false, true);
            for (inner_name, inner, meta) in entries(&path) {
                // A transcript is appended to and a draft replaced; an attachment is written once.
                let written = meta.is_file() && ((name == "sessions" && inner_name.ends_with(".log")) || (name == "editor-drafts" && inner_name.ends_with(".json")));
                check(&inner, &meta, false, written);
                // `blobs/<id>/<name>`: an attachment as it was sent.
                if meta.is_dir() && name == "blobs" {
                    for (_, file, meta) in entries(&inner) {
                        check(&file, &meta, false, false);
                    }
                }
            }
        } else if meta.is_dir() && matches!(name.as_str(), "traces" | "feedback" | "triage") {
            check(&path, &meta, true, false);
            for (inner_name, inner, meta) in entries(&path) {
                match name.as_str() {
                    "traces" if inner_name.starts_with("ade.trace.ndjson") && meta.is_file() => check(&inner, &meta, true, false),
                    "feedback" if inner_name == "reports.json" && meta.is_file() => check(&inner, &meta, true, false),
                    // `triage/source/` holds repositories the triage agent clones: never touched.
                    "triage" if meta.is_dir() && inner_name != "source" => {
                        check(&inner, &meta, true, false);
                        for (file_name, file, meta) in entries(&inner) {
                            if meta.is_file() && matches!(file_name.as_str(), "context.md" | "triage-playbook.md") {
                                check(&file, &meta, true, false);
                            }
                        }
                    }
                    "triage" if meta.is_file() && inner_name == "triage-playbook.md" => check(&inner, &meta, true, false),
                    _ => {}
                }
            }
        }
    }
    (modes, read_only)
}

/// The Agent CLI's journals, read for a summary: how many, how large, and which end mid-line. Their entries are the
/// CLI's to replay; nothing there is changed, and a missing folder is not created.
fn journals(dir: &Path) -> Option<Journals> {
    let read = fs::read_dir(dir).ok()?;
    let mut journals = Journals::default();
    for entry in read.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else { continue };
        if !meta.is_file() || path.extension().is_none_or(|extension| extension != "jsonl") {
            continue;
        }
        journals.files += 1;
        journals.bytes += meta.len();
        let mut last = [0u8];
        if meta.len() > 0
            && let Ok(mut file) = fs::File::open(&path)
            && file.seek(io::SeekFrom::End(-1)).and_then(|_| file.read_exact(&mut last)).is_ok()
            && last[0] != b'\n'
        {
            journals.partial += 1;
        }
    }
    Some(journals)
}

pub fn inspect(paths: &Paths) -> Inspection {
    let root = &paths.root;
    let mut unreadable = Vec::new();
    let exists = fs::symlink_metadata(root).is_ok_and(|meta| meta.is_dir());
    let journals = journals(&paths.cli_sessions);
    let mut inspection = Inspection {
        paths: paths.clone(),
        exists,
        index: None,
        logs: Vec::new(),
        orphans: Vec::new(),
        copies: Vec::new(),
        settings: Vec::new(),
        modes: Vec::new(),
        modes_checked: cfg!(unix),
        unreadable: Vec::new(),
        private: Vec::new(),
        journals,
        read_only: Vec::new(),
    };
    if !exists {
        return inspection;
    }
    let index_path = root.join("index.log");
    let index =
        read_file(&index_path, &mut unreadable).map(|(meta, bytes)| IndexFile { path: index_path.clone(), seen: Seen::of(&meta), crc: frames::crc32(&bytes), index: index::read(&bytes), bytes });
    let mut logs = Vec::new();
    let mut copies = Vec::new();
    let sessions_dir = root.join("sessions");
    for (dir, inner) in [(root.clone(), false), (sessions_dir.clone(), true)] {
        for (name, path, meta) in entries(&dir) {
            if inner && let Some(id) = name.strip_suffix(".log").filter(|id| valid_session_id(id)) {
                if let Some((meta, bytes)) = read_file(&path, &mut unreadable) {
                    logs.push(session_log(id.to_owned(), path, &meta, &bytes));
                }
                continue;
            }
            let Some((base, kind)) = copy_name(&name) else { continue };
            let temporary_of_store = if inner { base.ends_with(".log") } else { REPLACED.contains(&base) };
            if !meta.is_file() || (kind == CopyKind::Temporary && !temporary_of_store) {
                continue;
            }
            let recent = meta.modified().ok().and_then(|time| time.elapsed().ok()).is_none_or(|age| age < RECENT);
            copies.push(Copy { of: dir.join(base), path, kind, seen: Seen::of(&meta), missing_sessions: 0, missing_projects: 0, missing_records: 0, recent });
        }
    }
    // A copy of the index tells which sessions and projects only it still names; a copy of a transcript, its records
    // the transcript lost. The index copies, newest first, are where an orphan transcript's entry may still be.
    let current = index.as_ref().filter(|index| index.index.scan.tail != Tail::Unrecognized);
    let (named_sessions, named_projects) = current.map(|index| index.index.named()).unwrap_or_default();
    let mut index_copies: Vec<(PathBuf, SystemTime, Vec<u8>, Index)> = Vec::new();
    for copy in &mut copies {
        if copy.of == index_path {
            let Some((meta, bytes)) = read_file(&copy.path, &mut unreadable) else { continue };
            let read = index::read(&bytes);
            let (sessions, projects) = read.named();
            copy.missing_sessions = sessions.difference(&named_sessions).count();
            copy.missing_projects = projects.difference(&named_projects).count();
            index_copies.push((copy.path.clone(), meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), bytes, read));
        } else if copy.of.parent() == Some(sessions_dir.as_path()) && copy.of.extension().is_some_and(|extension| extension == "log") {
            let Some((_, bytes)) = read_file(&copy.path, &mut unreadable) else { continue };
            let scan = frames::scan(&bytes);
            let kept: HashSet<Vec<u8>> = match fs::read(&copy.of) {
                Ok(current) => {
                    let read = frames::scan(&current);
                    (0..read.frames.len()).map(|at| read.payload(&current, at).to_vec()).collect()
                }
                Err(_) => HashSet::new(),
            };
            copy.missing_records = (0..scan.frames.len()).filter(|&at| !kept.contains(scan.payload(&bytes, at))).count();
        }
    }
    index_copies.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    // Transcripts with no entry: the index names neither them nor a newer record of them. With an index this build
    // cannot read, or could not open, which ones those are is unknown, and none is listed.
    let index_missing = matches!(fs::symlink_metadata(&index_path), Err(error) if error.kind() == io::ErrorKind::NotFound);
    if current.is_some() || index_missing {
        for log in &logs {
            if named_sessions.contains(&log.id) {
                continue;
            }
            let source = index_copies
                .iter()
                .find_map(|(path, _, bytes, read)| match read.session(&log.id) {
                    Lookup::Readable(at) => {
                        let payload = &bytes[read.entries[at].range.start + 8..read.entries[at].range.end];
                        let private = serde_json::from_slice::<SessionMeta>(payload).is_ok_and(|meta| ade_core::agents::attach::private_command(&meta.command));
                        Some(if private { Source::Private(path.clone()) } else { Source::Copy { path: path.clone(), payload: payload.to_vec() } })
                    }
                    Lookup::Newer => Some(Source::Newer(path.clone())),
                    Lookup::Absent => None,
                })
                .unwrap_or(Source::None);
            inspection.orphans.push(Orphan { id: log.id.clone(), path: log.path.clone(), source });
        }
    }
    if let Some(index) = &current {
        inspection.private = index
            .index
            .sessions
            .iter()
            .filter(|(_, at)| {
                let range = &index.index.entries[*at].range;
                serde_json::from_slice::<SessionMeta>(&index.bytes[range.start + 8..range.end]).is_ok_and(|meta| ade_core::agents::attach::private_command(&meta.command))
            })
            .map(|(id, _)| id.clone())
            .collect();
    }
    inspection.settings = settings(paths);
    #[cfg(unix)]
    {
        (inspection.modes, inspection.read_only) = modes(root);
    }
    inspection.index = index;
    inspection.logs = logs;
    inspection.copies = copies;
    inspection.unreadable = unreadable;
    inspection
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::doctor::frames::framed;
    use crate::doctor::index::tests::{index, session};
    use serde_json::json;

    /// A store of its own under the system's temporary folder, removed when the test ends.
    pub fn scratch() -> (tempfile::TempDir, Paths) {
        let dir = tempfile::Builder::new().prefix("ade-doctor-").tempdir().unwrap();
        let paths = Paths { root: dir.path().join(".agents/app"), cli_sessions: dir.path().join(".agents/sessions"), policy: dir.path().join("policy.json") };
        (dir, paths)
    }

    pub fn write(path: &Path, bytes: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
        }
    }

    pub fn records(events: &[Value]) -> Vec<u8> {
        let payloads: Vec<Vec<u8>> = events.iter().enumerate().map(|(seq, event)| serde_json::to_vec(&json!({"seq": seq, "at": 1, "event": event})).unwrap()).collect();
        framed(payloads.iter().map(Vec::as_slice))
    }

    pub fn text(text: &str) -> Value {
        json!({"type": "agent_text", "text": text})
    }

    /// Every file and folder under `dir` with its bytes, mode and modification time.
    pub fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>, String)> {
        let mut all = Vec::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(path) = stack.pop() {
            let Ok(meta) = fs::symlink_metadata(&path) else { continue };
            #[cfg(unix)]
            let mode = std::os::unix::fs::PermissionsExt::mode(&meta.permissions());
            #[cfg(not(unix))]
            let mode = 0;
            let stamp = format!("{mode:o} {:?}", meta.modified().ok());
            if meta.is_dir() {
                all.push((path.clone(), Vec::new(), stamp));
                stack.extend(fs::read_dir(&path).unwrap().flatten().map(|entry| entry.path()));
            } else {
                all.push((path.clone(), fs::read(&path).unwrap_or_default(), stamp));
            }
        }
        all.sort();
        all
    }

    #[test]
    fn copies_are_named_as_ade_core_names_them() {
        assert_eq!(copy_name("index.log.corrupt"), Some(("index.log", CopyKind::Corrupt)));
        assert_eq!(copy_name("index.log.corrupt.12"), Some(("index.log", CopyKind::Corrupt)));
        assert_eq!(copy_name("settings.json.pre-migration"), Some(("settings.json", CopyKind::PreMigration)));
        assert_eq!(copy_name("index.log.pre-repair.1"), Some(("index.log", CopyKind::PreRepair)));
        assert_eq!(copy_name("index.log.tmp"), Some(("index.log", CopyKind::Temporary)));
        assert_eq!(copy_name("ade.log.1"), None);
        assert_eq!(copy_name(".corrupt"), None);
        assert_eq!(copy_name("index.log"), None);
    }

    #[test]
    fn a_rejected_settings_file_is_named_with_its_reason_and_left_alone() {
        let (_dir, paths) = scratch();
        write(&paths.root.join("index.log"), &index(&[session("a", "A")]));
        let cases: [(&[u8], &str); 4] = [
            (b"{\"enter_sends\": ", "settings.json: EOF"),
            (b"[1]", "Expected a settings object"),
            (b"{\"version\": 2, \"settings\": {}}", "Unsupported settings version"),
            (b"{\"hibernate_minutes\": \"soon\"}", "Cannot read"),
        ];
        for (bytes, reason) in cases {
            write(&paths.root.join("settings.json"), bytes);
            let before = snapshot(&paths.root);
            let found = inspect(&paths);
            assert_eq!(found.settings.len(), 1, "{reason}");
            assert_eq!(found.settings[0].path, paths.root.join("settings.json"));
            let text = match &found.settings[0].problem {
                SettingsProblem::Rejected(text) | SettingsProblem::Newer(text) => text.clone(),
                SettingsProblem::Migrates => String::new(),
            };
            assert!(text.contains(reason), "{text:?} does not say {reason:?}");
            assert_eq!(snapshot(&paths.root), before, "the check changed the store");
        }
        // M2's six keys, some at their defaults: the next start migrates them; the check does not.
        write(&paths.root.join("settings.json"), br#"{"resume_on_start": true, "tool_calls": "all", "hibernate_minutes": 15, "enter_sends": true, "hidden_projects": [], "pinned_projects": []}"#);
        let found = inspect(&paths);
        assert_eq!(found.settings.iter().map(|file| &file.problem).collect::<Vec<_>>(), [&SettingsProblem::Migrates]);
        assert!(!paths.root.join("settings.json.pre-migration").exists());
        write(&paths.root.join("schedules.json"), b"{}");
        write(&paths.policy, b"{\"max_mode\": \"anything\"}");
        let found = inspect(&paths);
        let named: Vec<&Path> = found.settings.iter().map(|file| file.path.as_path()).collect();
        assert_eq!(named, [paths.root.join("settings.json").as_path(), &paths.root.join("schedules.json"), &paths.policy]);
    }

    #[test]
    fn the_released_store_fixture_reads_clean() {
        let (_dir, paths) = scratch();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/store/0.1.123");
        for name in ["index.log", "sessions/fixture.log"] {
            write(&paths.root.join(name), &fs::read(fixture.join(name)).unwrap());
        }
        let found = inspect(&paths);
        let index = found.index.as_ref().unwrap();
        assert_eq!((index.index.scan.tail, index.index.newer(), index.index.sessions.len(), index.index.projects.len()), (Tail::Clean, 0, 1, 1));
        assert_eq!(found.logs.len(), 1);
        let log = &found.logs[0];
        assert_eq!((log.scan.tail, log.scan.frames.len(), log.newer, log.newer_last), (Tail::Clean, 22, 0, false));
        assert!(found.orphans.is_empty() && found.copies.is_empty() && found.settings.is_empty() && found.unreadable.is_empty());
        assert_eq!(found.reclaimable(), 0);
    }

    #[test]
    #[cfg(unix)]
    fn loose_permissions_are_listed_and_restricted_without_touching_contents() {
        use crate::doctor::model::RepairId;
        use crate::doctor::repair::{Ran, Said, Writer, run};
        use std::os::unix::fs::PermissionsExt as _;
        let (dir, paths) = scratch();
        write(&paths.root.join("index.log"), &index(&[session("a", "A")]));
        write(&paths.root.join("sessions/a.log"), &records(&[text("hi")]));
        write(&paths.root.join("blobs/x/shot.png"), b"png");
        write(&paths.root.join("traces/ade.trace.ndjson"), b"{}\n");
        write(&paths.root.join("triage/source/repo/README"), b"cloned");
        let mode = |path: &Path, mode: u32| fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
        mode(&paths.root, 0o755);
        mode(&paths.root.join("sessions"), 0o775);
        mode(&paths.root.join("sessions/a.log"), 0o644);
        mode(&paths.root.join("blobs/x/shot.png"), 0o644);
        mode(&paths.root.join("traces"), 0o755);
        mode(&paths.root.join("triage"), 0o755);
        mode(&paths.root.join("triage/source/repo/README"), 0o644);
        let found = inspect(&paths);
        let mut listed: Vec<(String, u32, u32)> = found.modes.iter().map(|mode| (mode.path.strip_prefix(&paths.root).unwrap().display().to_string(), mode.mode, mode.wanted)).collect();
        listed.sort();
        assert_eq!(
            listed,
            [
                ("blobs/x/shot.png".to_string(), 0o644, 0o600),
                ("sessions".to_string(), 0o775, 0o755),
                ("sessions/a.log".to_string(), 0o644, 0o600),
                ("traces".to_string(), 0o755, 0o700),
                ("triage".to_string(), 0o755, 0o700),
            ],
            "a 0755 store folder is fine, diagnostics folders are the owner's alone, the triage clones are not looked at"
        );
        assert!(found.modes.iter().all(|mode| !mode.foreign));
        let contents = || snapshot(dir.path()).into_iter().map(|(path, bytes, _)| (path, bytes)).collect::<Vec<_>>();
        let before = contents();
        let mut lines = Vec::new();
        let ran = run(&found, &[RepairId::Permissions], Writer::Alone, &|_: &Path| None, &mut |said| {
            if let Said::Line(line) = said {
                lines.push(line);
            }
        });
        assert_eq!(ran, Ran { done: vec![RepairId::Permissions], error: None });
        assert_eq!(lines, ["Restricted 5 files and folders; their contents are unchanged."]);
        assert_eq!(contents(), before, "only modes change");
        let now = |name: &str| fs::symlink_metadata(paths.root.join(name)).unwrap().permissions().mode() & 0o7777;
        let names = ["", "sessions", "sessions/a.log", "blobs/x/shot.png", "traces", "traces/ade.trace.ndjson", "triage", "triage/source/repo/README"];
        assert_eq!(names.map(now), [0o755, 0o755, 0o600, 0o600, 0o700, 0o600, 0o700, 0o644]);
        assert!(inspect(&paths).modes.is_empty());
    }

    #[test]
    #[cfg(unix)]
    fn store_files_agent_cannot_write_are_reported_and_left_alone() {
        use crate::doctor::model::FindingKind;
        use crate::doctor::report::{findings, repairs};
        use std::os::unix::fs::PermissionsExt as _;
        let (dir, paths) = scratch();
        write(&paths.root.join("index.log"), &index(&[session("a", "A")]));
        write(&paths.root.join("sessions/a.log"), &records(&[text("hi")]));
        write(&paths.root.join("settings.json"), b"{}");
        write(&paths.root.join("editor-drafts/a.json"), b"{}");
        write(&paths.root.join("blobs/x/shot.png"), b"png");
        let mode = |name: &str, mode: u32| fs::set_permissions(paths.root.join(name), fs::Permissions::from_mode(mode)).unwrap();
        for name in ["index.log", "sessions/a.log", "settings.json", "editor-drafts/a.json", "blobs/x/shot.png"] {
            mode(name, 0o400);
        }
        mode("sessions", 0o500);
        let before = snapshot(dir.path());
        let found = inspect(&paths);
        let mut named: Vec<String> = found.read_only.iter().map(|path| path.strip_prefix(&paths.root).unwrap().display().to_string()).collect();
        named.sort();
        assert_eq!(named, ["editor-drafts/a.json", "index.log", "sessions", "sessions/a.log", "settings.json"], "an attachment is written once, so a read-only one is fine");
        let said: Vec<String> = findings(&found).into_iter().filter(|finding| finding.kind == FindingKind::ReadOnly).map(|finding| finding.message).collect();
        let index_log = paths.root.join("index.log");
        assert!(said.contains(&format!("index.log is read-only, so Agent cannot save to it. Give your user access back: chmod u+w '{}'", index_log.display())), "{said:?}");
        assert!(said.contains(&format!("sessions is read-only, so Agent cannot add files to it. Give your user access back: chmod u+wx '{}'", paths.root.join("sessions").display())), "{said:?}");
        assert!(repairs(&found).is_empty(), "the doctor only takes access away");
        assert_eq!(snapshot(dir.path()), before);
        mode("sessions", 0o700);
    }
}
