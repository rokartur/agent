//! A session's log as someone who follows it reads it: again and again, while it grows.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use crate::event::{self, Event, Record};

/// What was read of a log so far. A read parses only what was added since the one before, and the whole log when that
/// does not fit any more.
#[derive(Default)]
pub struct Tail {
    /// The log's records as `event::retire` leaves them, but for the first `dropped`.
    pub records: Vec<Record>,
    pub dropped: usize,
    /// Where the last frame that was read begins, and its length and checksum.
    last: Option<(u64, [u8; 8])>,
}

impl Tail {
    /// Reads on in the log at `path`, with the errors of `try_read_records`. After one, the next read starts anew.
    pub fn read(&mut self, path: &Path) -> Result<(), String> {
        let mut tail = std::mem::take(self);
        super::wait_for_writer()?;
        let from = tail.last.map_or(0, |(at, _)| at);
        let bytes = match read_from(path, from) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(super::unreadable(path, &error)),
        };
        let mut at = match (tail.last, super::frame(&bytes)) {
            (None, _) => 0,
            (Some((_, header)), Some((payload, true))) if bytes[..8] == header => 8 + payload.len(),
            // Cut, repaired or replaced since.
            _ => return self.read(path),
        };
        let first = tail.last.is_none();
        let mut added = Vec::new();
        while let Some((payload, true)) = super::frame(&bytes[at..]) {
            // A record of a newer Agent does not read here.
            added.extend(serde_json::from_slice::<Record>(payload).ok());
            tail.last = Some((from + at as u64, bytes[at..at + 8].try_into().expect("a frame begins with 8 bytes")));
            at += 8 + payload.len();
        }
        if first && added.is_empty() && !bytes.is_empty() {
            return Err(super::unsupported_history(path));
        }
        // It retires records that were read before, maybe dropped ones.
        if !first && added.iter().any(|record| matches!(record.event, Event::Rewind { .. })) {
            return self.read(path);
        }
        tail.records.extend(event::retire(added));
        *self = tail;
        Ok(())
    }

    /// Drops the first `count` of `records`.
    pub fn drop_first(&mut self, count: usize) {
        if count > 0 {
            self.records.drain(..count);
            self.records.shrink_to_fit();
            self.dropped += count;
        }
    }
}

fn read_from(path: &Path, at: u64) -> io::Result<Vec<u8>> {
    let mut file = File::open(path)?;
    if at > 0 {
        file.seek(SeekFrom::Start(at))?;
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{framed, payloads, try_read_records};

    fn text(seq: u64, text: &str) -> Record {
        Record { seq, at: 100 + seq, event: Event::AgentText { text: text.into() } }
    }

    fn rewind(seq: u64, from: u64) -> Record {
        Record { seq, at: 100 + seq, event: Event::Rewind { from } }
    }

    fn bytes(records: &[Record]) -> Vec<u8> {
        framed(&payloads(records).unwrap())
    }

    /// The tail after one more read says what a read of the whole log does.
    #[track_caller]
    fn agrees(tail: &mut Tail, path: &Path) {
        tail.read(path).unwrap();
        let whole = event::retire(try_read_records(path).unwrap());
        assert_eq!(tail.records, whole[tail.dropped..]);
    }

    #[test]
    fn a_followed_log_reads_as_the_whole_one_whatever_happens_to_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.log");
        let mut tail = Tail::default();
        agrees(&mut tail, &path);
        let mut log = bytes(&[text(0, "a"), text(1, "b"), text(2, "c")]);
        let write = |log: &[u8], tail: &mut Tail| {
            std::fs::write(&path, log).unwrap();
            agrees(tail, &path);
        };
        write(&log, &mut tail);
        write(&log, &mut tail);
        tail.drop_first(2);
        // A frame half written, then whole with one more.
        let next = bytes(&[text(3, "d"), text(4, "e")]);
        write(&[&log[..], &next[..11]].concat(), &mut tail);
        assert_eq!((tail.dropped, tail.records.len()), (2, 1));
        log.extend(next);
        write(&log, &mut tail);
        assert_eq!((tail.dropped, tail.records.len()), (2, 3));
        // A record this build does not know, then a rewind past what was dropped.
        log.extend(framed([&br#"{"seq":5,"at":1,"event":{"type":"from_the_future"}}"#.to_vec()]));
        write(&log, &mut tail);
        log.extend(bytes(&[rewind(6, 1), text(7, "f")]));
        write(&log, &mut tail);
        assert_eq!(tail.records.iter().map(|record| record.seq).collect::<Vec<_>>(), [0, 6, 7]);
        // The write of the last batch failed and was taken back, and another one, longer, took its place.
        let kept = log.len();
        log.extend(bytes(&[text(8, "lost")]));
        write(&log, &mut tail);
        log.truncate(kept);
        log.extend(bytes(&[text(8, "written after the disk had space again"), text(9, "g")]));
        write(&log, &mut tail);
        // Cut, replaced by another log, emptied and deleted.
        write(&log[..kept], &mut tail);
        write(&bytes(&[text(0, "another log"), text(1, "h")]), &mut tail);
        write(&[], &mut tail);
        write(&log, &mut tail);
        std::fs::remove_file(&path).unwrap();
        agrees(&mut tail, &path);
        assert!(tail.records.is_empty());
        // Refused as the whole read refuses it, and read again once it is mended.
        std::fs::write(&path, "not a log of Agent").unwrap();
        assert_eq!(tail.read(&path).unwrap_err(), try_read_records(&path).unwrap_err());
        std::fs::write(&path, &log).unwrap();
        agrees(&mut tail, &path);
    }

    #[test]
    fn a_followed_log_is_not_read_from_its_start_again() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.log");
        let mut log = bytes(&[text(0, "a"), text(1, "b")]);
        std::fs::write(&path, &log).unwrap();
        let mut tail = Tail::default();
        tail.read(&path).unwrap();
        // A read of the whole log would stop at the damage.
        log[8] ^= 1;
        log.extend(bytes(&[text(2, "c")]));
        std::fs::write(&path, &log).unwrap();
        tail.read(&path).unwrap();
        assert_eq!(tail.records.len(), 3);
    }
}
