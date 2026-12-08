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
}

impl Log {
    /// Opens or creates the log at `path` with every whole record in it. A record torn by a crash, and anything after
    /// it, is cut off the file.
    pub fn open<T: DeserializeOwned>(path: &Path) -> Result<(Log, Vec<T>), String> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|error| format!("Cannot create {}: {error}", dir.display()))?;
        }
        let mut file = OpenOptions::new().read(true).append(true).create(true).open(path).map_err(|error| format!("Cannot open {}: {error}", path.display()))?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).map_err(|error| format!("Cannot read {}: {error}", path.display()))?;
        let (records, whole) = parse(&bytes);
        if whole < bytes.len() {
            file.set_len(whole as u64).map_err(|error| format!("Cannot truncate {}: {error}", path.display()))?;
        }
        file.seek(SeekFrom::End(0)).map_err(|error| format!("Cannot seek {}: {error}", path.display()))?;
        Ok((Log { file }, records))
    }

    /// Appends `records` in one write.
    pub fn append<T: Serialize>(&mut self, records: &[T]) -> Result<(), String> {
        let mut bytes = Vec::new();
        for record in records {
            let payload = serde_json::to_vec(record).map_err(|error| error.to_string())?;
            bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            bytes.extend_from_slice(&crc32fast::hash(&payload).to_le_bytes());
            bytes.extend_from_slice(&payload);
        }
        self.file.write_all(&bytes).map_err(|error| format!("Cannot append to the log: {error}"))
    }

    pub fn sync(&self) -> Result<(), String> {
        self.file.sync_data().map_err(|error| format!("Cannot sync the log: {error}"))
    }
}

/// The records that read whole, and the byte length they span.
fn parse<T: DeserializeOwned>(bytes: &[u8]) -> (Vec<T>, usize) {
    let mut records = Vec::new();
    let mut at = 0;
    while let Some(header) = bytes.get(at..at + 8) {
        let length = u32::from_le_bytes(header[..4].try_into().unwrap()) as usize;
        let crc = u32::from_le_bytes(header[4..].try_into().unwrap());
        let Some(payload) = bytes.get(at + 8..at + 8 + length) else { break };
        if crc32fast::hash(payload) != crc {
            break;
        }
        let Ok(record) = serde_json::from_slice(payload) else { break };
        records.push(record);
        at += 8 + length;
    }
    (records, at)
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
}

pub struct Store {
    pub root: PathBuf,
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
        Ok(Store { root: root.to_path_buf(), index, sessions, written })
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
