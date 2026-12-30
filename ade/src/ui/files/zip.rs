//! The parts of a ZIP, read into memory and never to the disk (`readPackage` of `file-package.ts`): sizes are bounded
//! by what the directory says and by what the data turns out to be, and a name that means two things is refused.

use std::collections::{BTreeMap, HashSet};
use std::io::Read as _;

use super::crypto::{Aes, SHA1, hmac, pbkdf2_sha1};

pub type Parts = BTreeMap<String, Vec<u8>>;

/// Why a document does not open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// It needs a password, or another than the one given.
    Locked {
        incorrect: bool,
    },
    Error(&'static str),
}

const MAX_PART: usize = 16 << 20;
const MAX_DOCUMENT: usize = 48 << 20;
const MAX_ENTRIES: usize = 8192;
const UNREADABLE: Refused = Refused::Error("Could not read the archive. Check the file or open it in another app.");
pub const UNSUPPORTED: Refused = Refused::Error("This file uses unsupported encryption. Open it in its original app.");
/// The parts a document's reader looks at.
const PARTS: [&str; 22] = ["xml", "rels", "opf", "html", "htm", "xhtml", "xhtm", "smil", "ncx", "txt", "png", "jpg", "jpeg", "gif", "webp", "mp3", "wav", "m4a", "ogg", "opus", "mp4", "webm"];

/// Which of its entries to read.
#[derive(Clone, Copy)]
pub enum Wanted<'a> {
    Entry(&'a str),
    /// What a document shows.
    Document,
    All,
}

struct Entry {
    name: String,
    flags: u16,
    method: u16,
    time: u16,
    crc: u32,
    packed: usize,
    size: usize,
    at: usize,
    /// Its version, strength and real method when it is locked with AES.
    aes: Option<(u16, u8, u16)>,
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(*data.get(at..)?.first_chunk()?))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*data.get(at..)?.first_chunk()?))
}

fn safe(name: &str) -> bool {
    name.len() <= 2048 && !name.contains(['\0', '\\', ':']) && name.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

fn directory(data: &[u8]) -> Option<(usize, usize)> {
    let last = data.len().checked_sub(22)?;
    let end = (last.saturating_sub(0xffff)..=last).rev().find(|at| data[*at..].starts_with(b"PK\x05\x06"))?;
    let (count, size, at) = (u16_at(data, end + 10)?, u32_at(data, end + 12)? as usize, u32_at(data, end + 16)? as usize);
    // Nothing else may stand behind the directory or the comment: two readers would see two archives.
    let comment = u16_at(data, end + 20)? as usize;
    (at + size == end && end + 22 + comment == data.len() && count != u16::MAX).then_some((at, count.into()))
}

fn entry(data: &[u8], at: usize) -> Option<(Entry, usize)> {
    if !data.get(at..)?.starts_with(b"PK\x01\x02") {
        return None;
    }
    let name = u16_at(data, at + 28)? as usize;
    let extra = u16_at(data, at + 30)? as usize;
    let comment = u16_at(data, at + 32)? as usize;
    let method = u16_at(data, at + 10)?;
    let mut fields = data.get(at + 46 + name..at + 46 + name + extra)?;
    let mut aes = None;
    while fields.len() >= 4 {
        let (id, length) = (u16_at(fields, 0)?, u16_at(fields, 2)? as usize);
        let field = fields.get(4..4 + length)?;
        if id == 0x9901 && method == 99 {
            aes = Some((u16_at(field, 0)?, *field.get(4)?, u16_at(field, 5)?));
        }
        fields = &fields[4 + length..];
    }
    let entry = Entry {
        name: String::from_utf8_lossy(data.get(at + 46..at + 46 + name)?).into_owned(),
        flags: u16_at(data, at + 8)?,
        method,
        time: u16_at(data, at + 12)?,
        crc: u32_at(data, at + 16)?,
        packed: u32_at(data, at + 20)? as usize,
        size: u32_at(data, at + 24)? as usize,
        at: u32_at(data, at + 42)? as usize,
        aes,
    };
    Some((entry, at + 46 + name + extra + comment))
}

impl Entry {
    fn encrypted(&self) -> bool {
        self.flags & 1 == 1
    }

    /// The bytes as they are packed, which must end before the next entry starts.
    fn packed<'a>(&self, data: &'a [u8], next: usize) -> Option<&'a [u8]> {
        let head = data.get(self.at..)?;
        let (name, extra) = (u16_at(head, 26)? as usize, u16_at(head, 28)? as usize);
        let same = head.starts_with(b"PK\x03\x04") && u16_at(head, 6)? & 1 == self.flags & 1 && u16_at(head, 8)? == self.method && String::from_utf8_lossy(head.get(30..30 + name)?) == self.name;
        let start = self.at + 30 + name + extra;
        let end = start.checked_add(self.packed)?;
        (same && end <= next).then(|| data.get(start..end))?
    }

    fn read(&self, data: &[u8], next: usize, password: Option<&str>) -> Result<Vec<u8>, Refused> {
        let packed = self.packed(data, next).ok_or(UNREADABLE)?;
        let (method, open, checked) = match (self.encrypted(), self.aes) {
            (false, _) => (self.method, None, true),
            (true, None) if self.method != 99 && self.flags & 0x40 == 0 => (self.method, Some(self.open_old(packed, password.unwrap_or_default())?), true),
            (true, Some((version, strength, method))) => (method, Some(open_aes(packed, strength, password.unwrap_or_default())?), version == 1),
            (true, None) => return Err(UNSUPPORTED),
        };
        let packed = open.as_deref().unwrap_or(packed);
        let mut bytes = Vec::with_capacity(self.size);
        match method {
            0 => bytes.extend_from_slice(packed),
            // One byte more than promised is enough to know that it lied.
            8 => drop(flate2::read::DeflateDecoder::new(packed).take(self.size as u64 + 1).read_to_end(&mut bytes).map_err(|_| UNREADABLE)?),
            _ => return Err(UNREADABLE),
        }
        if bytes.len() < self.size {
            return Err(Refused::Error("The document is incomplete. Check your copy."));
        }
        if bytes.len() != self.size || checked && crc32fast::hash(&bytes) != self.crc {
            return Err(UNREADABLE);
        }
        Ok(bytes)
    }

    /// The cipher of PKZIP 2.
    fn open_old(&self, packed: &[u8], password: &str) -> Result<Vec<u8>, Refused> {
        fn crc(value: u32, byte: u8) -> u32 {
            (0..8).fold(value ^ u32::from(byte), |value, _| if value & 1 == 1 { value >> 1 ^ 0xedb8_8320 } else { value >> 1 })
        }
        let mut keys = [0x1234_5678_u32, 0x2345_6789, 0x3456_7890];
        let turn = |keys: &mut [u32; 3], byte: u8| {
            keys[0] = crc(keys[0], byte);
            keys[1] = keys[1].wrapping_add(keys[0] & 0xff).wrapping_mul(134_775_813).wrapping_add(1);
            keys[2] = crc(keys[2], (keys[1] >> 24) as u8);
        };
        for byte in password.bytes() {
            turn(&mut keys, byte);
        }
        let mut open: Vec<u8> = packed
            .iter()
            .map(|byte| {
                let mask = keys[2] as u16 | 2;
                let byte = byte ^ (mask.wrapping_mul(mask ^ 1) >> 8) as u8;
                turn(&mut keys, byte);
                byte
            })
            .collect();
        let check = if self.flags & 8 == 8 { (self.time >> 8) as u8 } else { (self.crc >> 24) as u8 };
        match open.get(11) {
            Some(byte) if *byte == check => Ok(open.split_off(12)),
            Some(_) => Err(Refused::Locked { incorrect: true }),
            None => Err(UNREADABLE),
        }
    }
}

fn open_aes(packed: &[u8], strength: u8, password: &str) -> Result<Vec<u8>, Refused> {
    let (salt, key) = match strength {
        1 => (8, 16),
        2 => (12, 24),
        3 => (16, 32),
        _ => return Err(UNSUPPORTED),
    };
    if packed.len() < salt + 12 {
        return Err(UNREADABLE);
    }
    let keys = pbkdf2_sha1(password.as_bytes(), &packed[..salt], 1000, key * 2 + 2);
    if keys[key * 2..] != packed[salt..salt + 2] {
        return Err(Refused::Locked { incorrect: true });
    }
    let (data, seal) = packed[salt + 2..].split_at(packed.len() - salt - 12);
    if hmac(&SHA1, &keys[key..key * 2], data)[..10] != *seal {
        return Err(UNREADABLE);
    }
    let mut data = data.to_vec();
    Aes::new(&keys[..key]).ok_or(UNREADABLE)?.zip_counter(&mut data);
    Ok(data)
}

pub fn read(data: &[u8], wanted: Wanted, password: Option<&str>) -> Result<Parts, Refused> {
    if data.len() > 64 << 20 {
        return Err(Refused::Error("This archive is over 64 MiB. Open it in another app."));
    }
    let (mut at, count) = directory(data).ok_or(UNREADABLE)?;
    let (mut entries, mut names, mut starts, mut total) = (Vec::new(), HashSet::new(), Vec::new(), 0);
    let directory = at;
    for index in 0..count {
        if index >= MAX_ENTRIES {
            return Err(Refused::Error("This document contains too many entries."));
        }
        let (entry, next) = entry(data, at).ok_or(UNREADABLE)?;
        at = next;
        starts.push(entry.at);
        if entry.name.ends_with('/') {
            continue;
        }
        if !safe(&entry.name) || !names.insert(entry.name.clone()) {
            return Err(Refused::Error("This file has unsafe or ambiguous entry names."));
        }
        // That there is a license is enough to decline; it is not read.
        if !matches!(wanted, Wanted::Entry(_)) && entry.name == "META-INF/license.lcpl" {
            return Err(Refused::Error("This ebook requires a reader that supports its DRM."));
        }
        let take = match wanted {
            Wanted::Entry(name) => entry.name == name,
            Wanted::Document => PARTS.contains(&super::kind::extension(&entry.name).as_str()),
            Wanted::All => true,
        };
        if !take {
            continue;
        }
        total += entry.size;
        if entry.size > MAX_PART || total > MAX_DOCUMENT {
            return Err(Refused::Error("This document exceeds the safe preview size. Open it in another app."));
        }
        entries.push(entry);
    }
    if entries.is_empty() {
        return Err(Refused::Error("No readable document parts were found."));
    }
    if password.is_none_or(str::is_empty) && entries.iter().any(Entry::encrypted) {
        return Err(Refused::Locked { incorrect: false });
    }
    starts.sort_unstable();
    entries
        .into_iter()
        .map(|entry| {
            let next = starts.get(starts.partition_point(|start| *start <= entry.at)).copied().unwrap_or(directory);
            let bytes = entry.read(data, next, password)?;
            Ok((entry.name, bytes))
        })
        .collect()
}

#[cfg(test)]
pub mod tests {
    use base64::Engine as _;

    use super::*;

    /// A ZIP of entries that are not packed.
    pub fn stored(files: &[(&str, &[u8])]) -> Vec<u8> {
        let (mut data, mut directory) = (Vec::new(), Vec::new());
        for (name, bytes) in files {
            let at = data.len() as u32;
            let mut common = Vec::new();
            for field in [0_u16, 0, 0, 0] {
                common.extend(field.to_le_bytes());
            }
            for field in [crc32fast::hash(bytes), bytes.len() as u32, bytes.len() as u32] {
                common.extend(field.to_le_bytes());
            }
            common.extend((name.len() as u16).to_le_bytes());
            common.extend([0, 0]);
            data.extend(b"PK\x03\x04\x14\0");
            data.extend(&common);
            data.extend(name.as_bytes());
            data.extend(*bytes);
            directory.extend(b"PK\x01\x02\x14\0\x14\0");
            directory.extend(&common);
            directory.extend([0; 10]);
            directory.extend(at.to_le_bytes());
            directory.extend(name.as_bytes());
        }
        let (at, count) = (data.len() as u32, files.len() as u16);
        data.extend(&directory);
        data.extend(b"PK\x05\x06\0\0\0\0");
        data.extend(count.to_le_bytes());
        data.extend(count.to_le_bytes());
        data.extend((directory.len() as u32).to_le_bytes());
        data.extend(at.to_le_bytes());
        data.extend([0, 0]);
        data
    }

    fn bytes(text: &str) -> Vec<u8> {
        base64::engine::general_purpose::STANDARD.decode(text).unwrap()
    }

    /// Made with Info-ZIP and libarchive, both with the password `Synthetic-test`.
    const OLD: &str = "UEsDBAoACQAAAIpUm133Ek9nHgAAABIAAAAJAAAAZW50cnkudHh07S2bbH9fR8B2vzHPzXxXYpqV4x7AlwV/+04hPUI9UEsHCPcST2ceAAAAEgAAAFBLAQIeAwoACQAAAIpUm133Ek9nHgAAABIAAAAJAAAAAAAAAAEAAACkgQAAAABlbnRyeS50eHRQSwUGAAAAAAEAAQA3AAAAVQAAAAAA";
    const AES: &str = "UEsDBBQACQBjAIlUm10AAAAAAAAAAAAAAAAJACsAZW50cnkudHh0dXgLAAEE9QEAAAQUAAAAAZkHAAIAQUUDCABVVA0ABxPcMGsT3DBrE9wwaziTVhxzWS6yLW9UbDJbAYg2/srAzm3k/96TkwAbHCywswzA+LQ1oMpMteMoEg2MXVBLBwgAAAAAMAAAABIAAABQSwECFAMUAAkAYwCJVJtdAAAAADAAAAASAAAACQAjAAAAAAAAAAAApIEAAAAAZW50cnkudHh0dXgLAAEE9QEAAAQUAAAAAZkHAAIAQUUDCABVVAUAARPcMGtQSwUGAAAAAAEAAQBaAAAAkgAAAAAA";
    const PACKED: &str = "UEsDBBQAAAAIAIlUm1320lM4CwAAAB0AAAAHAAAAYS9iLnR4dMtIzcnJV8jATgIAUEsBAhQDFAAAAAgAiVSbXfbSUzgLAAAAHQAAAAcAAAAAAAAAAAAAAIABAAAAAGEvYi50eHRQSwUGAAAAAAEAAQA1AAAAMAAAAAAA";

    #[test]
    fn a_locked_entry_opens_with_its_password_only() {
        for data in [OLD, AES].map(bytes) {
            let open = |password| read(&data, Wanted::Entry("entry.txt"), password);
            assert_eq!(open(None), Err(Refused::Locked { incorrect: false }));
            assert_eq!(open(Some("Incorrect-test")), Err(Refused::Locked { incorrect: true }));
            assert_eq!(open(Some("Synthetic-test")).unwrap()["entry.txt"], b"Only this document");
        }
        assert_eq!(read(&bytes(PACKED), Wanted::Entry("a/b.txt"), None).unwrap()["a/b.txt"], b"hello hello hello hello hello");
    }

    #[test]
    fn unsafe_names_missing_and_changed_parts_are_refused() {
        for name in ["../entry.txt", "/entry.txt", "folder/../entry.txt", "a\\b", "c:x"] {
            assert!(matches!(read(&stored(&[(name, b"sample")]), Wanted::Entry(name), None), Err(Refused::Error(_))), "{name}");
        }
        let mut data = stored(&[("notes.txt", b"sample")]);
        assert!(read(&data, Wanted::Entry("missing.txt"), None).is_err());
        assert!(read(&stored(&[("a", b"1"), ("a", b"2")]), Wanted::All, None).is_err());
        assert!(read(&stored(&[("notes.txt", &vec![0; MAX_PART + 1])]), Wanted::Document, None).is_err());
        // Another text than its checksum was made of, another name in front of it, and something behind the end.
        data[39] ^= 1;
        assert_eq!(read(&data, Wanted::All, None), Err(UNREADABLE));
        data[39] ^= 1;
        assert!(read(&data, Wanted::All, None).is_ok());
        data[30] ^= 1;
        assert_eq!(read(&data, Wanted::All, None), Err(UNREADABLE));
        data[30] ^= 1;
        data.push(0);
        assert_eq!(read(&data, Wanted::All, None), Err(UNREADABLE));
    }
}
