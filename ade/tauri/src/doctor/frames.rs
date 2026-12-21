//! A read-only reader of `ade-core`'s logs: `[u32 length][u32 CRC-32][JSON payload]` per record, little endian
//! (`ade/core/src/store.rs`). It never repairs: it says what `Log::open` would keep, what it would cut, and which whole
//! records still follow a damaged one, so a repair can keep them.

use std::ops::Range;

/// CRC-32 (IEEE, the one `crc32fast` computes), so the doctor needs no dependency of its own.
const TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut index = 0;
    while index < 256 {
        let mut crc = index as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 1 != 0 { 0xEDB8_8320 ^ (crc >> 1) } else { crc >> 1 };
            bit += 1;
        }
        table[index] = crc;
        index += 1;
    }
    table
};

pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc = TABLE[((crc ^ u32::from(byte)) & 0xff) as usize] ^ (crc >> 8);
    }
    !crc
}

/// A frame's payload and whether its checksum verifies, read exactly as `ade-core`'s `frame` reads it.
fn frame(bytes: &[u8]) -> Option<(&[u8], bool)> {
    let length = u32::from_le_bytes(bytes.get(..4)?.try_into().ok()?) as usize;
    let crc = u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?);
    let payload = bytes.get(8..)?.get(..length)?;
    Some((payload, crc32(payload) == crc))
}

/// Frames `payloads`, as `ade-core` writes them.
pub fn framed<'a>(payloads: impl IntoIterator<Item = &'a [u8]>) -> Vec<u8> {
    let mut bytes = Vec::new();
    for payload in payloads {
        bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&crc32(payload).to_le_bytes());
        bytes.extend_from_slice(payload);
    }
    bytes
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tail {
    /// Every byte belongs to a whole record.
    Clean,
    /// Bytes after the last whole record from the start: a torn write, or a damaged record with or without whole ones
    /// after it. `Log::open` copies such a file to `.corrupt` and cuts it after its readable start.
    Damaged,
    /// No whole record at the start and no sign of a damaged first one: a newer format or a torn first write, which
    /// `Log::open` refuses to change.
    Unrecognized,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scan {
    /// Every whole record as a byte range of the file, header included, in file order: the readable start first, then
    /// the records found again after a damaged one.
    pub frames: Vec<Range<usize>>,
    /// The bytes `ade-core` reads: the whole records from the start.
    pub whole: usize,
    /// How many of `frames` come after the first damaged byte.
    pub after_damage: usize,
    pub len: usize,
    pub tail: Tail,
}

impl Scan {
    pub fn payload<'a>(&self, bytes: &'a [u8], at: usize) -> &'a [u8] {
        &bytes[self.frames[at].start + 8..self.frames[at].end]
    }

    /// The records `ade-core` reads, before any damage.
    pub fn readable(&self) -> usize {
        self.frames.len() - self.after_damage
    }

    /// The bytes a repair keeps: every whole record, in order. The rest is in the copy the repair makes first.
    pub fn kept(&self, bytes: &[u8]) -> Vec<u8> {
        let mut kept = Vec::with_capacity(self.frames.iter().map(ExactSizeIterator::len).sum());
        for range in &self.frames {
            kept.extend_from_slice(&bytes[range.clone()]);
        }
        kept
    }

    /// Bytes that are in no whole record: what a repair leaves to the copy alone.
    pub fn lost(&self) -> usize {
        self.len - self.frames.iter().map(ExactSizeIterator::len).sum::<usize>()
    }
}

/// Reads `bytes` as `ade-core` does, then looks past a damaged record for whole ones. A record found again must verify
/// its checksum and hold a JSON object, so text and the inside of other records are not taken for one.
pub fn scan(bytes: &[u8]) -> Scan {
    let mut frames = Vec::new();
    let mut at = 0;
    while let Some((payload, true)) = frame(&bytes[at..]) {
        frames.push(at..at + 8 + payload.len());
        at += 8 + payload.len();
    }
    let whole = at;
    let tail = if whole == bytes.len() {
        Tail::Clean
    } else if whole == 0 && !frame(bytes).and_then(|(first, _)| frame(&bytes[8 + first.len()..])).is_some_and(|(_, valid)| valid) {
        // `Log::open`'s own test: only a valid record right after an unreadable first one shows it is damage.
        Tail::Unrecognized
    } else {
        Tail::Damaged
    };
    let mut after_damage = 0;
    if tail == Tail::Damaged {
        let mut from = whole + 1;
        while from + 8 <= bytes.len() {
            match (from..=bytes.len() - 8).find(|&start| object_frame(&bytes[start..]).is_some()) {
                Some(start) => {
                    let mut at = start;
                    while let Some(length) = object_frame(&bytes[at..]) {
                        frames.push(at..at + 8 + length);
                        after_damage += 1;
                        at += 8 + length;
                    }
                    from = at + 1;
                }
                None => break,
            }
        }
    }
    Scan { frames, whole, after_damage, len: bytes.len(), tail }
}

/// The payload length of a whole record holding a JSON object at the start of `bytes`.
fn object_frame(bytes: &[u8]) -> Option<usize> {
    let length = u32::from_le_bytes(bytes.get(..4)?.try_into().ok()?) as usize;
    // Inside JSON text every 4 bytes read as at least 0x20202020, so this rejects nearly every offset at once.
    if length < 2 || length > bytes.len().saturating_sub(8) {
        return None;
    }
    let (payload, valid) = frame(bytes)?;
    (valid && payload.first() == Some(&b'{') && serde_json::from_slice::<serde_json::Value>(payload).is_ok_and(|value| value.is_object())).then_some(length)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(text: &str) -> Vec<u8> {
        framed([format!(r#"{{"seq":0,"at":0,"event":{{"type":"agent_text","text":"{text}"}}}}"#).as_bytes()])
    }

    #[test]
    fn the_checksum_is_the_ieee_crc32_ade_core_writes() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
        // The released fixture was written by crc32fast: every one of its records verifies here.
        let fixture = include_bytes!("../../../tests/fixtures/store/0.1.123/sessions/fixture.log");
        let read = scan(fixture);
        assert_eq!((read.tail, read.frames.len(), read.whole), (Tail::Clean, 22, fixture.len()));
    }

    #[test]
    fn a_torn_write_is_damage_after_the_readable_start() {
        let mut bytes = [record("a"), record("b")].concat();
        let whole = bytes.len();
        bytes.extend_from_slice(&record("c")[..11]);
        let read = scan(&bytes);
        assert_eq!((read.tail, read.whole, read.readable(), read.after_damage, read.lost()), (Tail::Damaged, whole, 2, 0, 11));
        assert_eq!(read.kept(&bytes), bytes[..whole]);
    }

    #[test]
    fn whole_records_after_a_damaged_one_are_found_again() {
        let (a, b, c) = (record("a"), record("b"), record("c"));
        let mut damaged = b.clone();
        damaged[12] ^= 0x01;
        let bytes = [a.clone(), damaged, c.clone()].concat();
        let read = scan(&bytes);
        assert_eq!((read.tail, read.whole, read.readable(), read.after_damage), (Tail::Damaged, a.len(), 1, 1));
        assert_eq!(read.kept(&bytes), [a, c].concat());
        assert_eq!(read.lost(), b.len());
    }

    #[test]
    fn a_file_without_a_whole_first_record_is_unrecognized_unless_the_second_one_verifies() {
        assert_eq!(scan(b"AGENTv2\n{\"kind\":\"index\"}").tail, Tail::Unrecognized);
        assert_eq!(scan(&record("a")[..9]).tail, Tail::Unrecognized, "a torn first write is not repaired in place");
        let mut first = record("a");
        first[10] ^= 0x01;
        let bytes = [first.clone(), record("b")].concat();
        let read = scan(&bytes);
        assert_eq!((read.tail, read.whole, read.after_damage), (Tail::Damaged, 0, 1));
        assert_eq!(read.kept(&bytes), record("b"));
    }

    #[test]
    fn checksummed_bytes_that_are_no_json_object_are_not_taken_for_a_record() {
        let mut bytes = record("a");
        let whole = bytes.len();
        bytes.extend_from_slice(&[0xff; 3]);
        bytes.extend_from_slice(&framed([b"not json".as_slice()]));
        bytes.extend_from_slice(&framed([b"[1,2]".as_slice()]));
        let read = scan(&bytes);
        assert_eq!((read.tail, read.whole, read.after_damage), (Tail::Damaged, whole, 0));
    }
}
