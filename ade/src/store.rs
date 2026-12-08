//! The append-only log: `[u32 length][u32 crc32][JSON payload]` per record, little endian.
//! `sessions/<id>.log` holds one session's records; `index.log` holds last-write-wins session metadata.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::event::{Event, Record};

pub struct Log {
    file: File,
    /// Payloads with a valid checksum that this build cannot deserialize: records of a newer ADE, kept in the file.
    unknown: Vec<Vec<u8>>,
}

impl Log {
    /// Opens or creates the log at `path` with every whole record in it. A torn or corrupt record, and anything after
    /// it, is cut off the file after a copy to `<path>.corrupt`: a corrupt length field mid-file looks like a torn tail.
    pub fn open<T: DeserializeOwned>(path: &Path) -> Result<(Log, Vec<T>), String> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|error| format!("Cannot create {}: {error}", dir.display()))?;
        }
        let mut file = OpenOptions::new().read(true).append(true).create(true).open(path).map_err(|error| format!("Cannot open {}: {error}", path.display()))?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).map_err(|error| format!("Cannot read {}: {error}", path.display()))?;
        let (records, unknown, whole) = parse(&bytes);
        if whole < bytes.len() {
            let mut copy = path.as_os_str().to_owned();
            copy.push(".corrupt");
            fs::copy(path, &copy).map_err(|error| format!("Cannot copy {} aside: {error}", path.display()))?;
            file.set_len(whole as u64).map_err(|error| format!("Cannot truncate {}: {error}", path.display()))?;
        }
        file.seek(SeekFrom::End(0)).map_err(|error| format!("Cannot seek {}: {error}", path.display()))?;
        Ok((Log { file, unknown }, records))
    }

    /// Appends `records` in one write.
    pub fn append<T: Serialize>(&mut self, records: &[T]) -> Result<(), String> {
        let mut payloads = Vec::new();
        for record in records {
            payloads.push(serde_json::to_vec(record).map_err(|error| error.to_string())?);
        }
        self.append_payloads(&payloads)
    }

    fn append_payloads(&mut self, payloads: &[Vec<u8>]) -> Result<(), String> {
        let mut bytes = Vec::new();
        for payload in payloads {
            bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            bytes.extend_from_slice(&crc32fast::hash(payload).to_le_bytes());
            bytes.extend_from_slice(payload);
        }
        self.file.write_all(&bytes).map_err(|error| format!("Cannot append to the log: {error}"))
    }

    pub fn sync(&self) -> Result<(), String> {
        self.file.sync_data().map_err(|error| format!("Cannot sync the log: {error}"))
    }
}

/// The records that read whole, the whole ones this build cannot deserialize, and the byte length they span.
fn parse<T: DeserializeOwned>(bytes: &[u8]) -> (Vec<T>, Vec<Vec<u8>>, usize) {
    let mut records = Vec::new();
    let mut unknown = Vec::new();
    let mut at = 0;
    while let Some(header) = bytes.get(at..at + 8) {
        let length = u32::from_le_bytes(header[..4].try_into().unwrap()) as usize;
        let crc = u32::from_le_bytes(header[4..].try_into().unwrap());
        let Some(payload) = bytes.get(at + 8..at + 8 + length) else { break };
        if crc32fast::hash(payload) != crc {
            break;
        }
        match serde_json::from_slice(payload) {
            Ok(record) => records.push(record),
            Err(_) => unknown.push(payload.to_vec()),
        }
        at += 8 + length;
    }
    (records, unknown, at)
}

/// A session as the index knows it: enough to list it and to start its agent again.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionMeta {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub cwd: String,
    /// The command line that starts the agent, `agent acp` by default.
    #[serde(default)]
    pub command: Vec<String>,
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
    /// Drafts put aside with the stash, newest last.
    #[serde(default)]
    pub stash: Vec<String>,
    /// Place in its sidebar section after a drag; sessions without one sort by `updated`.
    #[serde(default)]
    pub order: Option<i64>,
    /// The `seq` the thread showed when it was last left, for the "new since your last visit" line.
    #[serde(default)]
    pub seen: Option<u64>,
}

/// The sidebar section a session was put in; Working is not stored, it follows the status.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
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
#[serde(rename_all = "snake_case")]
pub enum ToolCalls {
    #[default]
    All,
    Failed,
    None,
    Zen,
}

/// `settings.json` next to the index.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// Mechanic 8: reopen the sessions a quit cut off mid-turn and tell each to resume.
    #[serde(default)]
    pub resume_on_start: bool,
    #[serde(default)]
    pub tool_calls: ToolCalls,
    /// Mechanic 7: a done session that is not shown releases its agent after this long, 1 to 1440.
    #[serde(default = "default_hibernate_minutes")]
    pub hibernate_minutes: u64,
    /// Enter sends and shift-enter breaks the line; when false, `mod+enter` sends and Enter breaks the line.
    #[serde(default = "default_true")]
    pub enter_sends: bool,
    /// Project directories listed under "Hidden projects" instead of with the others.
    #[serde(default)]
    pub hidden_projects: Vec<String>,
    /// Project directories listed first.
    #[serde(default)]
    pub pinned_projects: Vec<String>,
}

fn default_true() -> bool {
    true
}

fn default_hibernate_minutes() -> u64 {
    30
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { resume_on_start: false, tool_calls: ToolCalls::All, hibernate_minutes: default_hibernate_minutes(), enter_sends: true, hidden_projects: Vec::new(), pinned_projects: Vec::new() }
    }
}

impl Settings {
    pub fn hibernate_after(&self) -> std::time::Duration {
        std::time::Duration::from_secs(self.hibernate_minutes.clamp(1, 1440) * 60)
    }
}

pub struct Store {
    pub root: PathBuf,
    pub settings: Settings,
    index: Log,
    sessions: Vec<SessionMeta>,
    written: usize,
}

impl Store {
    /// `root` is `~/.agents/app` in use, a temporary directory in tests.
    pub fn open(root: &Path) -> Result<Store, String> {
        let (index, records) = Log::open::<SessionMeta>(&root.join("index.log"))?;
        let written = records.len();
        let mut sessions: Vec<SessionMeta> = Vec::new();
        for record in records {
            match sessions.iter_mut().find(|session| session.id == record.id) {
                Some(session) => *session = record,
                None => sessions.push(record),
            }
        }
        let path = root.join("settings.json");
        let settings = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| format!("Cannot read {}: {error}", path.display()))?,
            Err(_) => Settings::default(),
        };
        Ok(Store { root: root.to_path_buf(), settings, index, sessions, written })
    }

    pub fn save_settings(&mut self, settings: Settings) -> Result<(), String> {
        let path = self.root.join("settings.json");
        let json = serde_json::to_vec_pretty(&settings).expect("Settings serialize");
        self.settings = settings;
        fs::write(&path, json).map_err(|error| format!("Cannot write {}: {error}", path.display()))
    }

    pub fn session(&self, id: &str) -> Option<SessionMeta> {
        self.sessions.iter().find(|session| session.id == id).cloned()
    }

    /// Drops the session from the index and unlinks its log.
    pub fn delete_session(&mut self, id: &str) -> Result<(), String> {
        self.sessions.retain(|session| session.id != id);
        self.compact()?;
        let path = self.root.join("sessions").join(format!("{id}.log"));
        match fs::remove_file(&path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(format!("Cannot delete {}: {error}", path.display())),
            _ => Ok(()),
        }
    }

    /// Newest first.
    pub fn sessions(&self) -> Vec<SessionMeta> {
        let mut sessions = self.sessions.clone();
        sessions.sort_by_key(|session| std::cmp::Reverse(session.updated));
        sessions
    }

    pub fn save_session(&mut self, meta: SessionMeta) -> Result<(), String> {
        self.index.append(std::slice::from_ref(&meta))?;
        self.written += 1;
        match self.sessions.iter_mut().find(|session| session.id == meta.id) {
            Some(session) => *session = meta,
            None => self.sessions.push(meta),
        }
        if self.written > 4 * self.sessions.len() {
            self.compact()?;
        }
        Ok(())
    }

    /// Rewrites the index with one record per session: a temporary file, then a rename.
    fn compact(&mut self) -> Result<(), String> {
        let path = self.root.join("index.log");
        let temporary = self.root.join("index.log.tmp");
        let _ = fs::remove_file(&temporary);
        let (mut log, _) = Log::open::<SessionMeta>(&temporary)?;
        log.append_payloads(&self.index.unknown)?;
        log.append(&self.sessions)?;
        log.sync()?;
        fs::rename(&temporary, &path).map_err(|error| format!("Cannot replace {}: {error}", path.display()))?;
        self.index = Log::open::<SessionMeta>(&path)?.0;
        self.written = self.sessions.len();
        Ok(())
    }

    /// The session's log and its records. A turn a crash left open gets its `aborted` end here (mechanic 6).
    pub fn open_session(&self, id: &str) -> Result<(Log, Vec<Record>), String> {
        let (mut log, mut records) = Log::open::<Record>(&self.root.join("sessions").join(format!("{id}.log")))?;
        let open_turn = records.iter().rev().find_map(|record| match record.event {
            Event::TurnStart => Some(true),
            Event::TurnEnd { .. } => Some(false),
            _ => None,
        });
        if open_turn == Some(true) {
            let seq = records.last().map_or(0, |record| record.seq + 1);
            let aborted = Record { seq, at: now_ms(), event: Event::TurnEnd { stop_reason: "aborted".into(), tokens: None } };
            log.append(std::slice::from_ref(&aborted))?;
            records.push(aborted);
        }
        Ok((log, records))
    }

    pub fn blobs(&self) -> PathBuf {
        self.root.join("blobs")
    }
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("the clock is after 1970").as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ade-store-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn text(seq: u64, text: &str) -> Record {
        Record { seq, at: 0, event: Event::AgentText { text: text.into() } }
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

    #[test]
    fn a_turn_left_open_by_a_crash_ends_as_aborted() {
        let dir = temp_dir("aborted");
        let store = Store::open(&dir).unwrap();
        let (mut log, _) = store.open_session("s").unwrap();
        log.append(&[Record { seq: 0, at: 0, event: Event::TurnStart }, text(1, "half")]).unwrap();
        drop(log);
        let (_, records) = store.open_session("s").unwrap();
        assert_eq!(records.last().unwrap().event, Event::TurnEnd { stop_reason: "aborted".into(), tokens: None });
        assert_eq!(records.last().unwrap().seq, 2);
        let (_, again) = store.open_session("s").unwrap();
        assert_eq!(again.len(), 3);
    }
}
