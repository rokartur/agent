//! The output a terminal keeps for a device that comes back: its last bytes, each counted from the first one the
//! program wrote. A device says how many it has seen and is sent what came after. One that is behind what is kept,
//! or names a count the terminal never reached, starts over from what is kept.

use std::collections::VecDeque;

/// How far into the kept output the end of a cut line is looked for.
const LINE_SCAN: usize = 4096;

pub struct Kept {
    bytes: VecDeque<u8>,
    limit: usize,
    /// Bytes the program has written, kept or not. A clear counts as one, so no count from before it is one after.
    end: u64,
    /// Output fell off the front, so what is kept may start inside a line.
    cut: bool,
}

/// What a read of the kept output gives.
#[derive(Debug, PartialEq, Eq)]
pub enum Read {
    /// The bytes after the count asked for: none when nothing is new.
    Bytes(Vec<u8>),
    /// The count is not one of the kept output: before its start, or never reached.
    Lost,
}

impl Kept {
    pub fn new(limit: usize) -> Kept {
        Kept { bytes: VecDeque::new(), limit, end: 0, cut: false }
    }

    /// The count of the first kept byte.
    pub fn start(&self) -> u64 {
        self.end - self.bytes.len() as u64
    }

    /// The count after the last byte.
    pub fn end(&self) -> u64 {
        self.end
    }

    pub fn push(&mut self, bytes: &[u8]) {
        self.end += bytes.len() as u64;
        // Of one write larger than everything kept, only its end stays.
        let kept = &bytes[bytes.len().saturating_sub(self.limit)..];
        self.bytes.extend(kept);
        let over = self.bytes.len().saturating_sub(self.limit);
        if over > 0 || kept.len() < bytes.len() {
            self.bytes.drain(..over);
            self.cut = true;
        }
    }

    /// Forgets what is kept. Every count a device holds is lost with it.
    pub fn clear(&mut self) {
        self.bytes.clear();
        self.end += 1;
        self.cut = false;
    }

    /// Where a device that has seen `seen` bytes goes on, and whether its screen starts over. One that starts over
    /// begins after the line the front was cut in: the rest of that line would be read as garbage.
    pub fn enter(&self, seen: Option<u64>) -> (u64, bool) {
        if let Some(seen) = seen.filter(|seen| (self.start()..=self.end).contains(seen)) {
            return (seen, false);
        }
        let skip = if self.cut { self.bytes.iter().take(LINE_SCAN).position(|byte| *byte == b'\n').map_or(0, |at| at + 1) } else { 0 };
        (self.start() + skip as u64, true)
    }

    /// At most `most` bytes after the count `from`.
    pub fn read(&self, from: u64, most: usize) -> Read {
        if !(self.start()..=self.end).contains(&from) {
            return Read::Lost;
        }
        Read::Bytes(self.bytes.iter().skip((from - self.start()) as usize).take(most).copied().collect())
    }
}
