//! The repairs. Each changes a file only after a copy of it, and only while it is still the file the check saw. The
//! command line runs them with Agent closed and holds `index.log`'s lock from start to end, so an Agent started
//! meanwhile stops at its store; a rewritten file is locked before it takes the old one's name. The window runs only
//! the repairs its own running store allows, and adds sessions back through that store.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read as _, Seek as _, Write as _};
use std::path::{Path, PathBuf};

use ade_core::store::{SessionMeta, Store};

use super::frames::{self, Tail};
use super::index;
use super::inspect::{Inspection, Mode, Seen, Source};
use super::model::RepairId;
use super::report::{self, bytes, count};

pub const CHANGED: &str = "The store changed after it was checked. Check it again.";
pub const LOCKED: &str = "Another process holds index.log: Agent, or another doctor. Quit it, then try again.";
const NEEDS_CLOSED: &str = "This repair rewrites index.log, which the running Agent holds. Quit Agent and run the command shown, or run Agent doctor in a terminal.";

/// Who else may write the store while the repairs run.
pub enum Writer<'a> {
    /// The command line, with Agent closed.
    Alone,
    /// The window: its store owns the index.
    Store(&'a mut Store),
}

/// What a run says as it goes: a step as it starts, and what each step did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    Step(RepairId),
    Line(String),
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Ran {
    pub done: Vec<RepairId>,
    /// Why the run stopped before the end; the repairs before it are done.
    pub error: Option<String>,
}

pub fn title(id: RepairId) -> &'static str {
    match id {
        RepairId::Permissions => "Restricting permissions",
        RepairId::RecoverIndex => "Repairing index.log",
        RepairId::RecoverSessions => "Repairing session transcripts",
        RepairId::RestoreSessions => "Restoring sessions",
        RepairId::Reclaim => "Reclaiming index space",
        RepairId::DeleteCopies => "Deleting copies",
    }
}

/// Never replaces an earlier copy, or follows a link left where a temporary file goes: `create_sibling` in
/// `ade_core::store`, so the names are the same.
fn create_sibling(path: &Path, suffix: &str) -> io::Result<(PathBuf, File)> {
    let mut base = path.as_os_str().to_owned();
    base.push(suffix);
    let mut candidate = PathBuf::from(&base);
    let mut number = 0;
    loop {
        let mut options = OpenOptions::new();
        options.read(true).write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        match options.open(&candidate) {
            Ok(file) => return Ok((candidate, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                number += 1;
                let mut next = base.clone();
                next.push(format!(".{number}"));
                candidate = next.into();
            }
            Err(error) => return Err(error),
        }
    }
}

fn sync_dir(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    if let Some(parent) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
        File::open(parent)?.sync_all()?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

/// A whole copy of `bytes` next to `path`, synced, before anything changes it.
fn backup(path: &Path, suffix: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let copy = || -> io::Result<PathBuf> {
        let (name, mut file) = create_sibling(path, suffix)?;
        if let Err(error) = file.write_all(bytes).and_then(|_| file.sync_all()).and_then(|_| sync_dir(path)) {
            drop(file);
            let _ = fs::remove_file(&name);
            return Err(error);
        }
        Ok(name)
    };
    copy().map_err(|error| format!("Cannot back up {}: {error}. The original is unchanged. Check available space and permissions, then try again.", path.display()))
}

/// A locked file. Its lock goes when it is dropped, even while a process another thread is starting holds a copy of
/// the descriptor: closing ours alone would leave the lock to that copy until it execs, as `ade_core::store::Exclusive`
/// notes.
struct Lock(File);

impl Lock {
    fn take(file: File) -> io::Result<Lock> {
        file.try_lock().map_err(|error| io::Error::new(io::ErrorKind::WouldBlock, error.to_string()))?;
        Ok(Lock(file))
    }
}

impl std::ops::Deref for Lock {
    type Target = File;
    fn deref(&self) -> &File {
        &self.0
    }
}

impl std::ops::DerefMut for Lock {
    fn deref_mut(&mut self) -> &mut File {
        &mut self.0
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// Writes `bytes` to a new file, locks it, and gives it `path`'s name: the returned handle holds the lock.
fn replace_locked(path: &Path, bytes: &[u8]) -> Result<Lock, String> {
    let failed = |error: io::Error| format!("Cannot replace {}: {error}. The original is unchanged. Check disk space and permissions, then try again.", path.display());
    let (temporary, file) = create_sibling(path, ".tmp").map_err(failed)?;
    let written = Lock::take(file).and_then(|mut lock| {
        lock.write_all(bytes)?;
        lock.sync_all()?;
        if !fs::symlink_metadata(path)?.is_file() {
            return Err(io::Error::other("Expected a regular file. A link or special file is not replaced"));
        }
        fs::rename(&temporary, path)?;
        Ok(lock)
    });
    let lock = match written {
        Ok(lock) => lock,
        Err(error) => {
            let _ = fs::remove_file(&temporary);
            return Err(failed(error));
        }
    };
    if let Err(error) = sync_dir(path) {
        eprintln!("ade: Saved {} but could not sync its folder: {error}", path.display());
    }
    Ok(lock)
}

fn read_all(mut file: &File) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    file.rewind()?;
    file.read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// `index.log`, locked for the whole run, with the bytes the check read.
struct Held {
    path: PathBuf,
    file: Option<Lock>,
    bytes: Vec<u8>,
}

fn hold_index(inspection: &Inspection) -> Result<Held, String> {
    let path = inspection.paths.root.join("index.log");
    let file = match OpenOptions::new().read(true).write(true).open(&path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return if inspection.index.is_some() { Err(CHANGED.into()) } else { Ok(Held { path, file: None, bytes: Vec::new() }) };
        }
        Err(error) => return Err(format!("Cannot open {} for repair: {error}. Check its permissions.", path.display())),
    };
    let file = Lock::take(file).map_err(|_| LOCKED.to_string())?;
    let bytes = read_all(&file).map_err(|error| format!("Cannot read {}: {error}", path.display()))?;
    let current = ade_core::store::current_file_len(&file, &path).map_err(|error| format!("Cannot check {}: {error}", path.display()))?;
    let seen = file.metadata().map(|meta| Seen::of(&meta)).map_err(|error| error.to_string())?;
    match &inspection.index {
        Some(index) if current == Some(bytes.len() as u64) && seen.file == index.seen.file && index.seen.len == bytes.len() as u64 && index.crc == frames::crc32(&bytes) => {
            Ok(Held { path, file: Some(file), bytes })
        }
        _ => Err(CHANGED.into()),
    }
}

/// A transcript opened for repair and locked, if it is still the one the check saw.
fn hold_log(path: &Path, seen: &Seen, crc: u32) -> Result<(Lock, Vec<u8>), String> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map_err(|error| if error.kind() == io::ErrorKind::NotFound { CHANGED.into() } else { format!("Cannot open {} for repair: {error}", path.display()) })?;
    let file = Lock::take(file).map_err(|_| format!("{} is in use: close its session, then try again.", path.display()))?;
    let bytes = read_all(&file).map_err(|error| format!("Cannot read {}: {error}", path.display()))?;
    let now = file.metadata().map(|meta| Seen::of(&meta)).map_err(|error| error.to_string())?;
    let current = ade_core::store::current_file_len(&file, path).map_err(|error| format!("Cannot check {}: {error}", path.display()))?;
    if current != Some(bytes.len() as u64) || now.file != seen.file || seen.len != bytes.len() as u64 || crc != frames::crc32(&bytes) {
        return Err(CHANGED.into());
    }
    Ok((file, bytes))
}

/// Copies a damaged log to `.corrupt`, then keeps every whole record: a cut when none follows the damage, else a
/// rewrite. Returns the copy's name, and the new file's handle, which holds its lock, after a rewrite.
fn recover(path: &Path, file: &File, bytes: &[u8]) -> Result<(PathBuf, Option<Lock>), String> {
    let scan = frames::scan(bytes);
    if scan.tail != Tail::Damaged {
        return Err(CHANGED.into());
    }
    let copy = backup(path, ".corrupt", bytes)?;
    if scan.after_damage == 0 {
        file.set_len(scan.whole as u64).and_then(|_| file.sync_all()).map_err(|error| format!("Cannot cut {}: {error}. {} holds all of it.", path.display(), copy.display()))?;
        Ok((copy, None))
    } else {
        Ok((copy, Some(replace_locked(path, &scan.kept(bytes))?)))
    }
}

#[cfg(unix)]
fn restrict(mode: &Mode) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt as _;
    let failed = |error: io::Error| format!("Cannot change the permissions of {}: {error}", mode.path.display());
    let before = fs::symlink_metadata(&mode.path).map_err(failed)?;
    if Seen::of(&before).file != mode.seen.file || !(before.is_file() || before.is_dir()) {
        return Err(CHANGED.into());
    }
    // The open file must be the one just looked at, not a link put in its place: its mode changes through the handle.
    let file = File::open(&mode.path).map_err(failed)?;
    if file.metadata().map(|meta| Seen::of(&meta).file).map_err(failed)? != mode.seen.file {
        return Err(CHANGED.into());
    }
    let current = before.permissions().mode() & 0o7777;
    let wanted = current & !(mode.mode & !mode.wanted);
    if wanted != current {
        file.set_permissions(fs::Permissions::from_mode(wanted)).map_err(failed)?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn restrict(_: &Mode) -> Result<(), String> {
    Ok(())
}

/// The free space on the disk holding `dir`, from `df` or .NET's `DriveInfo`; None when it cannot be read.
pub fn free_space(dir: &Path) -> Option<u64> {
    #[cfg(unix)]
    {
        let output = ade_core::agents::attach::isolated("df").arg("-Pk").arg(dir).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().ok()?;
        let text = String::from_utf8(output.stdout).ok()?;
        // `Filesystem 1024-blocks Used Available Capacity Mounted on`: a name or mount point may hold spaces, so the
        // free blocks are the number before the capacity.
        let fields: Vec<&str> = text.lines().nth(1)?.split_whitespace().collect();
        let capacity = fields.iter().position(|field| field.len() > 1 && field.ends_with('%') && field[..field.len() - 1].bytes().all(|byte| byte.is_ascii_digit()))?;
        fields.get(capacity.checked_sub(1)?)?.parse::<u64>().ok().map(|kib| kib * 1024)
    }
    #[cfg(windows)]
    {
        let script = format!("[System.IO.DriveInfo]::new('{}').AvailableFreeSpace", dir.display().to_string().replace('\'', "''"));
        let output = ade_core::agents::attach::isolated("powershell").args(["-NoProfile", "-NonInteractive", "-Command", &script]).output().ok()?;
        String::from_utf8(output.stdout).ok()?.trim().parse().ok()
    }
}

/// The disk space the selected repairs may need at most: each copy and each rewritten file, and a tenth more, as T3's
/// `checkReclaimSpace` counts it.
pub fn needed(inspection: &Inspection, selected: &[RepairId]) -> u64 {
    let index_len = inspection.index.as_ref().map_or(0, |index| index.seen.len);
    let mut needed = 0u64;
    for id in selected {
        needed += match id {
            RepairId::Permissions | RepairId::DeleteCopies => 0,
            RepairId::RecoverIndex => inspection.index.as_ref().map_or(0, |index| index.seen.len + if index.index.scan.after_damage > 0 { index.seen.len } else { 0 }),
            RepairId::RecoverSessions => inspection.logs.iter().filter(|log| log.repairable()).map(|log| log.seen.len + if log.scan.after_damage > 0 { log.seen.len } else { 0 }).sum(),
            RepairId::RestoreSessions => index_len + inspection.orphans.iter().map(|orphan| if let Source::Copy { payload, .. } = &orphan.source { 8 + payload.len() as u64 } else { 0 }).sum::<u64>(),
            RepairId::Reclaim => 2 * index_len,
        };
    }
    needed + needed.div_ceil(10)
}

/// Runs `selected`, in the order the report lists them, and says each step as it starts and what it did.
pub fn run(inspection: &Inspection, selected: &[RepairId], mut writer: Writer, free: &dyn Fn(&Path) -> Option<u64>, say: &mut dyn FnMut(Said)) -> Ran {
    let mut ran = Ran::default();
    let mut selected = selected.to_vec();
    selected.sort();
    selected.dedup();
    let offered = report::repairs(inspection);
    if let Some(id) = selected.iter().find(|id| !offered.iter().any(|repair| repair.id == **id)) {
        ran.error = Some(format!("{} is not needed for this store now. Check it again.", report::label(*id)));
        return ran;
    }
    if matches!(writer, Writer::Store(_)) && selected.iter().any(|id| offered.iter().any(|repair| repair.id == *id && repair.needs_closed)) {
        ran.error = Some(NEEDS_CLOSED.into());
        return ran;
    }
    let root = &inspection.paths.root;
    let needed = needed(inspection, &selected);
    if needed > 0
        && let Some(available) = free(root)
        && available < needed
    {
        ran.error = Some(format!("Repairing needs {} of free disk space in {}. {} is free.", bytes(needed), root.display(), bytes(available)));
        return ran;
    }
    let mut held = match writer {
        Writer::Alone => match hold_index(inspection) {
            Ok(held) => Some(held),
            Err(error) => {
                ran.error = Some(error);
                return ran;
            }
        },
        Writer::Store(_) => None,
    };
    for id in selected {
        say(Said::Step(id));
        let result = match id {
            RepairId::Permissions => permissions(inspection),
            RepairId::RecoverIndex => recover_index(held.as_mut()),
            RepairId::RecoverSessions => recover_sessions(inspection),
            RepairId::RestoreSessions => match &mut writer {
                Writer::Alone => restore_alone(inspection, held.as_mut()),
                Writer::Store(store) => restore_through(inspection, store),
            },
            RepairId::Reclaim => reclaim(held.as_mut()),
            RepairId::DeleteCopies => delete_copies(inspection),
        };
        match result {
            Ok(lines) => {
                for line in lines {
                    say(Said::Line(line));
                }
                ran.done.push(id);
            }
            Err(error) => {
                ran.error = Some(error);
                break;
            }
        }
    }
    drop(held);
    ran
}

fn permissions(inspection: &Inspection) -> Result<Vec<String>, String> {
    let mut changed = 0;
    for mode in inspection.modes.iter().filter(|mode| !mode.foreign) {
        restrict(mode)?;
        changed += 1;
    }
    Ok(vec![format!("Restricted {}; their contents are unchanged.", count(changed, "file or folder", "files and folders"))])
}

fn recover_index(held: Option<&mut Held>) -> Result<Vec<String>, String> {
    let held = held.ok_or(NEEDS_CLOSED)?;
    let file = held.file.as_ref().ok_or(CHANGED)?;
    let (copy, replaced) = recover(&held.path, file, &held.bytes)?;
    if let Some(file) = replaced {
        held.file = Some(file);
    }
    let file = held.file.as_ref().ok_or(CHANGED)?;
    held.bytes = read_all(file).map_err(|error| format!("Cannot read {} again: {error}", held.path.display()))?;
    let records = frames::scan(&held.bytes).frames.len();
    Ok(vec![format!("Copied index.log to {} and kept its {}.", name(&copy), count(records, "whole record", "whole records"))])
}

fn name(path: &Path) -> String {
    path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

fn recover_sessions(inspection: &Inspection) -> Result<Vec<String>, String> {
    let mut lines = Vec::new();
    for log in inspection.logs.iter().filter(|log| log.repairable()) {
        let (file, bytes) = hold_log(&log.path, &log.seen, log.crc)?;
        let (copy, replaced) = recover(&log.path, &file, &bytes)?;
        let kept = frames::scan(&read_all(replaced.as_ref().unwrap_or(&file)).map_err(|error| error.to_string())?).frames.len();
        lines.push(format!("Copied sessions/{} to {} and kept its {}.", name(&log.path), name(&copy), count(kept, "whole record", "whole records")));
    }
    Ok(lines)
}

fn restorable(inspection: &Inspection) -> Vec<(&str, &[u8], &Path)> {
    inspection
        .orphans
        .iter()
        .filter_map(|orphan| match &orphan.source {
            Source::Copy { path, payload } => Some((orphan.id.as_str(), payload.as_slice(), path.as_path())),
            _ => None,
        })
        .collect()
}

fn restore_alone(inspection: &Inspection, held: Option<&mut Held>) -> Result<Vec<String>, String> {
    let held = held.ok_or(CHANGED)?;
    let current = index::read(&held.bytes);
    if current.scan.tail != Tail::Clean {
        return Err("index.log has damaged records: Repair index.log first, then restore the sessions.".into());
    }
    let (named, _) = current.named();
    let sessions: Vec<_> = restorable(inspection).into_iter().filter(|(id, _, _)| !named.contains(*id)).collect();
    let appended = frames::framed(sessions.iter().map(|(_, payload, _)| *payload));
    let mut lines = Vec::new();
    match held.file.as_mut() {
        Some(file) => {
            let copy = backup(&held.path, ".pre-repair", &held.bytes)?;
            lines.push(format!("Copied index.log to {}.", name(&copy)));
            let written = file.seek(io::SeekFrom::End(0)).and_then(|_| file.write_all(&appended)).and_then(|_| file.sync_all());
            if let Err(error) = written {
                // Leave the index as the copy has it: a torn append is cut back to the records before it.
                let _ = file.set_len(held.bytes.len() as u64);
                return Err(format!("Cannot add to {}: {error}. It is as it was; {} holds it too.", held.path.display(), copy.display()));
            }
        }
        None => {
            let (path, file) = (|| -> io::Result<(PathBuf, Lock)> {
                let mut options = OpenOptions::new();
                options.read(true).write(true).create_new(true);
                #[cfg(unix)]
                std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
                let mut file = Lock::take(options.open(&held.path)?)?;
                file.write_all(&appended)?;
                file.sync_all()?;
                sync_dir(&held.path)?;
                Ok((held.path.clone(), file))
            })()
            .map_err(|error| format!("Cannot create {}: {error}", held.path.display()))?;
            lines.push(format!("Created {}.", path.display()));
            held.file = Some(file);
        }
    }
    held.bytes.extend_from_slice(&appended);
    let mut copies: Vec<String> = sessions.iter().map(|(_, _, copy)| name(copy)).collect();
    copies.dedup();
    lines.push(format!("Restored {} from {}.", count(sessions.len(), "session", "sessions"), copies.join(", ")));
    Ok(lines)
}

/// In the window: the running store adds them, as it saves any session, after a copy of the index as it is.
fn restore_through(inspection: &Inspection, store: &mut Store) -> Result<Vec<String>, String> {
    let path = store.root.join("index.log");
    let mut lines = Vec::new();
    let current = fs::read(&path).map_err(|error| format!("Cannot read {}: {error}", path.display()))?;
    let copy = backup(&path, ".pre-repair", &current)?;
    lines.push(format!("Copied index.log to {}.", name(&copy)));
    let mut restored = 0;
    for (id, payload, _) in restorable(inspection) {
        if store.session(id).is_some() {
            continue;
        }
        let meta: SessionMeta = serde_json::from_slice(payload).map_err(|error| format!("Cannot read the saved entry of {id}: {error}"))?;
        store.save_session(meta)?;
        restored += 1;
    }
    lines.push(format!("Restored {}.", count(restored, "session", "sessions")));
    Ok(lines)
}

fn reclaim(held: Option<&mut Held>) -> Result<Vec<String>, String> {
    let held = held.ok_or(NEEDS_CLOSED)?;
    let read = index::read(&held.bytes);
    if read.scan.tail != Tail::Clean {
        return Err("index.log has damaged records: Repair index.log first, then reclaim its space.".into());
    }
    let reclaimed = read.reclaimed(&held.bytes);
    // Compare before the rename: what a store opened on the new index reads must be what it reads now.
    let again = index::read(&reclaimed);
    if again.scan.tail != Tail::Clean || again.state(&reclaimed) != read.state(&held.bytes) {
        return Err("Reclaiming would change what Agent reads from index.log, so it was not done. The store is unchanged.".into());
    }
    let copy = backup(&held.path, ".pre-repair", &held.bytes)?;
    let file = replace_locked(&held.path, &reclaimed)?;
    let (removed, _) = read.superseded();
    let before = held.bytes.len() as u64;
    held.file = Some(file);
    held.bytes = reclaimed;
    Ok(vec![format!(
        "Copied index.log to {}. Reclaimed: {} -> {}, {} superseded {} removed.",
        name(&copy),
        bytes(before),
        bytes(held.bytes.len() as u64),
        removed,
        if removed == 1 { "record" } else { "records" }
    )])
}

fn delete_copies(inspection: &Inspection) -> Result<Vec<String>, String> {
    let (mut deleted, mut freed, mut lines) = (0, 0, Vec::new());
    for copy in inspection.copies.iter().filter(|copy| !copy.keep()) {
        match fs::symlink_metadata(&copy.path) {
            Ok(meta) if Seen::of(&meta) == copy.seen && meta.is_file() => {
                fs::remove_file(&copy.path).map_err(|error| format!("Cannot delete {}: {error}", copy.path.display()))?;
                deleted += 1;
                freed += copy.seen.len;
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            _ => lines.push(format!("{} changed since the check; it was kept.", name(&copy.path))),
        }
    }
    lines.push(format!("Deleted {}, freeing {}.", count(deleted, "copy", "copies"), bytes(freed)));
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doctor::frames::framed;
    use crate::doctor::index::tests::{index, project, session};
    use crate::doctor::inspect::tests::{records, scratch, snapshot, text, write};
    use crate::doctor::inspect::{Paths, inspect};
    use crate::doctor::model::FindingKind;
    use serde_json::{Value, json};

    fn no_limit(_: &Path) -> Option<u64> {
        None
    }

    fn repair(paths: &Paths, ids: &[RepairId]) -> (Ran, Vec<String>) {
        let inspection = inspect(paths);
        let mut lines = Vec::new();
        let ran = run(&inspection, ids, Writer::Alone, &no_limit, &mut |said| {
            if let Said::Line(line) = said {
                lines.push(line);
            }
        });
        (ran, lines)
    }

    fn offered(paths: &Paths) -> Vec<RepairId> {
        report::repairs(&inspect(paths)).iter().map(|repair| repair.id).collect()
    }

    fn done(ids: &[RepairId]) -> Ran {
        Ran { done: ids.to_vec(), error: None }
    }

    /// Sessions with their titles, projects with their names, and the layout.
    type Opened = (Vec<(String, String)>, Vec<(String, String)>, Option<Value>);

    /// What a store opened on `root` lists.
    fn opened(root: &Path) -> Opened {
        let store = Store::open(root).unwrap();
        let mut sessions: Vec<_> = store.sessions().into_iter().map(|meta| (meta.id, meta.title)).collect();
        sessions.sort();
        let mut projects: Vec<_> = store.projects().into_iter().map(|project| (project.path, project.name)).collect();
        projects.sort();
        (sessions, projects, store.layout())
    }

    #[test]
    fn a_partial_tail_is_copied_then_cut_and_no_copy_is_replaced() {
        let (_dir, paths) = scratch();
        write(&paths.root.join("index.log"), &index(&[session("a", "A")]));
        let whole = records(&[text("one"), text("two")]);
        let torn = [whole.clone(), records(&[text("three")])[..10].to_vec()].concat();
        let log = paths.root.join("sessions/a.log");
        write(&log, &torn);
        write(&paths.root.join("sessions/a.log.corrupt"), b"an earlier copy");
        assert!(offered(&paths).contains(&RepairId::RecoverSessions));
        let (ran, lines) = repair(&paths, &[RepairId::RecoverSessions]);
        assert_eq!(ran, done(&[RepairId::RecoverSessions]), "{lines:?}");
        assert_eq!(lines, ["Copied sessions/a.log to a.log.corrupt.1 and kept its 2 whole records."]);
        assert_eq!(fs::read(&log).unwrap(), whole);
        assert_eq!(fs::read(paths.root.join("sessions/a.log.corrupt")).unwrap(), b"an earlier copy");
        assert_eq!(fs::read(paths.root.join("sessions/a.log.corrupt.1")).unwrap(), torn);
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&fs::metadata(paths.root.join("sessions/a.log.corrupt.1")).unwrap().permissions()) & 0o777, 0o600);
        let store = Store::open(&paths.root).unwrap();
        assert_eq!(store.open_session("a").unwrap().1.len(), 2);
        drop(store);
        assert!(!offered(&paths).contains(&RepairId::RecoverSessions));
    }

    #[test]
    fn damaged_index_keeps_the_whole_records_after_the_damage() {
        let (_dir, paths) = scratch();
        let (a, b, c, a2) = (index(&[session("a", "first")]), index(&[session("b", "B")]), index(&[session("c", "C")]), index(&[session("a", "second")]));
        let mut damaged = index(&[session("x", "X")]);
        damaged[12] ^= 0x20;
        let bytes = [a.clone(), b.clone(), damaged, c.clone(), a2.clone()].concat();
        write(&paths.root.join("index.log"), &bytes);
        let found = inspect(&paths);
        assert!(found.index.as_ref().is_some_and(|index| index.index.scan.after_damage == 2));
        let repairs = report::repairs(&found);
        let offer = repairs.iter().find(|repair| repair.id == RepairId::RecoverIndex).unwrap();
        assert!(offer.recommended && offer.needs_closed, "{offer:?}");
        let (ran, _) = repair(&paths, &[RepairId::RecoverIndex]);
        assert_eq!(ran, done(&[RepairId::RecoverIndex]));
        assert_eq!(fs::read(paths.root.join("index.log.corrupt")).unwrap(), bytes);
        assert_eq!(fs::read(paths.root.join("index.log")).unwrap(), [a, b, c, a2].concat());
        // Agent alone would have kept a's first record and b; the repair keeps c and a's last record too.
        let (sessions, _, _) = opened(&paths.root);
        assert_eq!(sessions, [("a".into(), "second".into()), ("b".into(), "B".into()), ("c".into(), "C".into())]);
    }

    #[test]
    fn an_unrecognized_log_is_never_cut() {
        let (_dir, paths) = scratch();
        write(&paths.root.join("index.log"), &index(&[session("a", "A")]));
        write(&paths.root.join("sessions/a.log"), b"AGENTv2\n{\"kind\":\"transcript\"}");
        let found = inspect(&paths);
        assert_eq!(found.logs[0].scan.tail, Tail::Unrecognized);
        assert!(report::findings(&found).iter().any(|finding| finding.kind == FindingKind::UnrecognizedLog));
        assert!(!offered(&paths).contains(&RepairId::RecoverSessions));
        let before = snapshot(&paths.root);
        let (ran, _) = repair(&paths, &[RepairId::RecoverSessions]);
        assert!(ran.error.as_deref().is_some_and(|error| error.contains("is not needed for this store now")), "{ran:?}");
        assert_eq!(snapshot(&paths.root), before);
        // The index too: Agent refuses to start on it, and the doctor offers nothing that writes it.
        write(&paths.root.join("index.log"), b"AGENTv2\n{\"kind\":\"index\"}");
        let found = inspect(&paths);
        assert!(report::findings(&found).iter().any(|finding| finding.kind == FindingKind::UnrecognizedLog && finding.path.as_deref() == Some(paths.root.join("index.log").to_str().unwrap())));
        let offered = offered(&paths);
        assert!([RepairId::RecoverIndex, RepairId::Reclaim, RepairId::RestoreSessions].iter().all(|id| !offered.contains(id)), "{offered:?}");
        assert!(Store::open(&paths.root).err().is_some_and(|error| error.contains("Unrecognized or incomplete log")));
    }

    #[test]
    fn a_log_ending_in_a_newer_event_is_not_cut() {
        let (_dir, paths) = scratch();
        write(&paths.root.join("index.log"), &index(&[session("a", "A"), session("b", "B"), session("c", "C")]));
        let newer = framed([br#"{"seq":1,"at":1,"event":{"type":"hologram"}}"#.as_slice()]);
        // a: ends in a newer event, then a torn write. b: ends in a newer event. c: damage, then whole records ending in a newer one.
        write(&paths.root.join("sessions/a.log"), &[records(&[text("one")]), newer.clone(), b"\x05\x00".to_vec()].concat());
        write(&paths.root.join("sessions/b.log"), &[records(&[text("one")]), newer.clone()].concat());
        write(&paths.root.join("sessions/c.log"), &[records(&[text("one")]), b"\xff\xff\xff".to_vec(), newer].concat());
        let found = inspect(&paths);
        let newer_last: Vec<(String, bool, bool)> = found.logs.iter().map(|log| (log.id.clone(), log.newer_last, log.kept_newer_last)).collect();
        assert_eq!(newer_last, [("a".into(), true, true), ("b".into(), true, true), ("c".into(), false, true)]);
        assert_eq!(report::findings(&found).iter().filter(|finding| finding.kind == FindingKind::NewerSession).count(), 3);
        assert!(!offered(&paths).contains(&RepairId::RecoverSessions));
        let before = snapshot(&paths.root);
        let (ran, _) = repair(&paths, &[RepairId::RecoverSessions]);
        assert!(ran.error.is_some());
        assert_eq!(snapshot(&paths.root), before);
    }

    #[test]
    #[cfg(unix)]
    fn a_failed_copy_leaves_the_log_untouched() {
        use std::os::unix::fs::PermissionsExt as _;
        if crate::doctor::inspect::current_uid() == Some(0) {
            return; // root writes into a read-only folder: nothing to refuse
        }
        let (_dir, paths) = scratch();
        write(&paths.root.join("index.log"), &index(&[session("a", "A")]));
        let torn = [records(&[text("one")]), b"\x09\x00\x00".to_vec()].concat();
        write(&paths.root.join("sessions/a.log"), &torn);
        let sessions = paths.root.join("sessions");
        fs::set_permissions(&sessions, fs::Permissions::from_mode(0o500)).unwrap();
        let (ran, _) = repair(&paths, &[RepairId::RecoverSessions]);
        fs::set_permissions(&sessions, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(ran.done.is_empty());
        assert!(ran.error.as_deref().is_some_and(|error| error.starts_with("Cannot back up") && error.contains("The original is unchanged")), "{ran:?}");
        assert_eq!(fs::read(paths.root.join("sessions/a.log")).unwrap(), torn);
        assert_eq!(fs::read_dir(&sessions).unwrap().count(), 1, "no copy and no temporary file is left");
    }

    #[test]
    fn reclaim_keeps_every_newer_record_and_never_resurrects_an_older_one() {
        let (_dir, paths) = scratch();
        let newer_b = json!({"id": "b", "updated": "later"});
        let newer_p = json!({"kind": "project", "path": "/p", "name": 7});
        let newer_kind = json!({"kind": "hologram", "id": "h"});
        let all = [session("a", "1"), session("b", "B"), newer_b.clone(), session("a", "2"), project("/p", "P"), newer_p.clone(), newer_kind.clone(), session("a", "3")];
        write(&paths.root.join("index.log"), &index(&all));
        let before = opened(&paths.root);
        assert_eq!(before.0, [("a".into(), "3".into())], "b and /p are a newer Agent's now");
        assert!(before.1.is_empty());
        let (ran, _) = repair(&paths, &[RepairId::Reclaim]);
        assert_eq!(ran, done(&[RepairId::Reclaim]));
        let reclaimed = fs::read(paths.root.join("index.log")).unwrap();
        assert_eq!(reclaimed, index(&[newer_b, newer_p, newer_kind, session("a", "3")]), "newer records first, byte for byte, as Store::compact orders them");
        assert_eq!(opened(&paths.root), before);
        assert_eq!(fs::read(paths.root.join("index.log.pre-repair")).unwrap(), index(&all));
    }

    #[test]
    fn reclaim_drops_only_superseded_records_and_store_open_sees_the_same_state() {
        let (_dir, paths) = scratch();
        let mut all: Vec<Value> = (0..10).map(|n| session("a", &format!("title {n}"))).collect();
        all.extend((0..3).map(|n| project("/p", &format!("P{n}"))));
        all.push(json!({"kind": "layout", "id": null, "dock": {"tabs": 1}}));
        all.push(json!({"kind": "layout", "id": null, "dock": {"tabs": 2}}));
        let bytes = index(&all);
        write(&paths.root.join("index.log"), &bytes);
        let before = opened(&paths.root);
        let found = inspect(&paths);
        let offer = report::repairs(&found).into_iter().find(|repair| repair.id == RepairId::Reclaim).unwrap();
        assert!(offer.recommended && offer.needs_closed, "15 records for 3 entries is over Agent's own 4x: {offer:?}");
        let (ran, lines) = repair(&paths, &[RepairId::Reclaim]);
        assert_eq!(ran, done(&[RepairId::Reclaim]));
        assert!(lines[0].ends_with("12 superseded records removed."), "{lines:?}");
        assert_eq!(opened(&paths.root), before);
        assert_eq!(fs::read(paths.root.join("index.log.pre-repair")).unwrap(), bytes);
        let after = inspect(&paths);
        assert_eq!((after.reclaimable(), after.index.as_ref().unwrap().index.entries.len()), (0, 3));
        assert!(!offered(&paths).contains(&RepairId::Reclaim));
    }

    #[test]
    fn a_repair_refuses_when_space_is_short_before_any_change() {
        let (_dir, paths) = scratch();
        write(&paths.root.join("index.log"), &index(&[session("a", "1"), session("a", "2")]));
        let before = snapshot(&paths.root);
        let inspection = inspect(&paths);
        let ran = run(&inspection, &[RepairId::Reclaim], Writer::Alone, &|_| Some(10), &mut |_| {});
        assert_eq!(ran.error.as_deref(), Some(format!("Repairing needs 1 KiB of free disk space in {}. 1 KiB is free.", paths.root.display()).as_str()));
        assert_eq!(snapshot(&paths.root), before);
        assert!(free_space(&paths.root).is_some_and(|free| free > 0), "df reads the disk's free space");
    }

    #[test]
    fn a_store_changed_after_the_check_is_not_repaired() {
        let (_dir, paths) = scratch();
        let path = paths.root.join("index.log");
        write(&path, &index(&[session("a", "1"), session("a", "2")]));
        let inspection = inspect(&paths);
        // Agent saves a session between the check and the repair.
        let saved = [fs::read(&path).unwrap(), index(&[session("b", "B")])].concat();
        fs::write(&path, &saved).unwrap();
        let ran = run(&inspection, &[RepairId::Reclaim], Writer::Alone, &no_limit, &mut |_| {});
        assert_eq!(ran, Ran { done: vec![], error: Some(CHANGED.into()) });
        assert_eq!(fs::read(&path).unwrap(), saved);
        assert!(!paths.root.join("index.log.pre-repair").exists());
    }

    #[test]
    fn a_locked_index_is_reported_and_not_repaired() {
        let (_dir, paths) = scratch();
        write(&paths.root.join("index.log"), &index(&[session("a", "1"), session("a", "2")]));
        let inspection = inspect(&paths);
        let before = snapshot(&paths.root);
        let other = File::open(paths.root.join("index.log")).unwrap();
        other.try_lock().unwrap();
        let ran = run(&inspection, &[RepairId::Reclaim], Writer::Alone, &no_limit, &mut |_| {});
        assert_eq!(ran.error.as_deref(), Some(LOCKED));
        // Windows blocks reads from the snapshot's separate handle while the lock is held.
        drop(other);
        assert_eq!(snapshot(&paths.root), before);
    }

    #[test]
    fn fix_never_deletes_copies_and_a_copy_with_missing_sessions_is_kept() {
        let (_dir, paths) = scratch();
        write(&paths.root.join("index.log"), &index(&[session("a", "A")]));
        write(&paths.root.join("index.log.pre-migration"), &index(&[session("a", "A")]));
        write(&paths.root.join("index.log.corrupt"), &index(&[session("a", "A"), session("b", "B")]));
        write(&paths.root.join("settings.json.pre-migration"), b"{}");
        write(&paths.root.join("index.log.tmp"), b"a save in progress");
        let found = inspect(&paths);
        let repairs = report::repairs(&found);
        let delete = repairs.iter().find(|repair| repair.id == RepairId::DeleteCopies).unwrap();
        assert!(!delete.recommended && !delete.needs_closed);
        assert!(report::findings(&found).iter().any(|finding| finding.kind == FindingKind::CopyKeeps && finding.message.contains("index.log.corrupt: the current index is missing records. Sessions missing: 1. Projects missing: 0.")));
        let (ran, lines) = repair(&paths, &[RepairId::DeleteCopies]);
        assert_eq!(ran, done(&[RepairId::DeleteCopies]));
        assert_eq!(lines, ["Deleted 2 copies, freeing 1 KiB."]);
        let mut left: Vec<String> = fs::read_dir(&paths.root).unwrap().flatten().map(|entry| entry.file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, ["index.log", "index.log.corrupt", "index.log.tmp"]);
    }

    #[test]
    fn an_orphan_transcript_is_restored_from_the_copy_that_names_it() {
        let (_dir, paths) = scratch();
        let current = index(&[session("a", "A")]);
        write(&paths.root.join("index.log"), &current);
        let mut private = session("c", "C");
        private["command"] = json!(["agent", "serve", "--no-session"]);
        write(&paths.root.join("index.log.corrupt"), &index(&[session("a", "A"), session("b", "B"), private, json!({"id": "d", "updated": "later"})]));
        for id in ["a", "b", "c", "d", "e"] {
            write(&paths.root.join(format!("sessions/{id}.log")), &records(&[text(id)]));
        }
        let transcripts = snapshot(&paths.root.join("sessions"));
        let found = inspect(&paths);
        let sources: Vec<(String, &str)> = found
            .orphans
            .iter()
            .map(|orphan| {
                let kind = match orphan.source {
                    Source::Copy { .. } => "copy",
                    Source::Newer(_) => "newer",
                    Source::Private(_) => "private",
                    Source::None => "none",
                };
                (orphan.id.clone(), kind)
            })
            .collect();
        assert_eq!(sources, [("b".into(), "copy"), ("c".into(), "private"), ("d".into(), "newer"), ("e".into(), "none")]);
        let restore = report::repairs(&found).into_iter().find(|repair| repair.id == RepairId::RestoreSessions).unwrap();
        assert!(!restore.recommended && !restore.needs_closed);
        let (ran, lines) = repair(&paths, &[RepairId::RestoreSessions]);
        assert_eq!(ran, done(&[RepairId::RestoreSessions]), "{lines:?}");
        assert_eq!(lines, ["Copied index.log to index.log.pre-repair.", "Restored 1 session from index.log.corrupt."]);
        assert_eq!(fs::read(paths.root.join("index.log.pre-repair")).unwrap(), current);
        assert_eq!(fs::read(paths.root.join("index.log")).unwrap(), [current, index(&[session("b", "B")])].concat(), "b's record as the copy holds it");
        assert_eq!(opened(&paths.root).0, [("a".into(), "A".into()), ("b".into(), "B".into())]);
        assert_eq!(snapshot(&paths.root.join("sessions")), transcripts, "no transcript changes");
    }

    #[test]
    fn private_sessions_are_never_restored_or_written() {
        let (dir, paths) = scratch();
        write(&paths.root.join("index.log"), &index(&[session("a", "A")]));
        let mut private = session("c", "C");
        private["command"] = json!(["agent", "serve", "--no-session"]);
        write(&paths.root.join("index.log.corrupt"), &index(&[private.clone(), session("b", "B")]));
        write(&paths.root.join("sessions/b.log"), &records(&[text("b")]));
        write(&paths.root.join("sessions/c.log"), &records(&[text("c")]));
        // Through the window's running store as well as alone: the private one stays out of the index either way.
        let mut store = Store::open(&paths.root).unwrap();
        let inspection = inspect(&paths);
        let ran = run(&inspection, &[RepairId::RestoreSessions], Writer::Store(&mut store), &no_limit, &mut |_| {});
        assert_eq!(ran, done(&[RepairId::RestoreSessions]));
        assert!(store.session("b").is_some() && store.session("c").is_none());
        drop(store);
        assert_eq!(opened(&paths.root).0.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        // An older Agent's index entry of a private server is only reported.
        write(&paths.root.join("index.log"), &index(&[session("a", "A"), private]));
        let found = inspect(&paths);
        assert_eq!(found.private, ["c"]);
        assert!(report::findings(&found).iter().any(|finding| finding.kind == FindingKind::PrivateSessions));
        assert!(!dir.path().join(".agents/sessions").exists(), "the CLI's journal folder is never created");
    }
}
