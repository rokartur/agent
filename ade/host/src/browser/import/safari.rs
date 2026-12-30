//! Safari's cookies: `Cookies.binarycookies`, pages of records with a header Apple does not document. macOS keeps the file
//! from every app the user has not given Full Disk Access.

use std::io;
use std::path::Path;

use super::{BrowserImportFailure, Jar, Row, SameSite};

/// 2001-01-01, where Apple's clock starts, to 1970-01-01.
const APPLE_EPOCH_SECONDS: i64 = 978_307_200;
/// The part of a record of one size, before its strings.
const RECORD_HEADER: usize = 56;

/// Whether the system refused for want of Full Disk Access. That is EPERM; what the file's own permissions refuse is
/// EACCES, which the setting does not change.
pub(super) fn is_denied(error: &io::Error) -> bool {
    cfg!(target_os = "macos") && error.raw_os_error() == Some(1)
}

pub(super) fn read(store: &Path, now: i64) -> Result<Jar, BrowserImportFailure> {
    let bytes = std::fs::read(store).map_err(|error| {
        if is_denied(&error) {
            return BrowserImportFailure::NeedsFullDiskAccess;
        }
        eprintln!("ade: Safari's cookies could not be read: {error}");
        BrowserImportFailure::ReadFailed
    })?;
    parse(&bytes, now).ok_or_else(|| {
        eprintln!("ade: Safari's cookies are not in a form Agent knows");
        BrowserImportFailure::ReadFailed
    })
}

fn u32_be(bytes: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_be_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?) as usize)
}

fn u32_le(bytes: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?) as usize)
}

/// None for a file that is not whole: some of its cookies would be read as others.
fn parse(file: &[u8], now: i64) -> Option<Jar> {
    if !file.starts_with(b"cook") {
        return None;
    }
    let pages = u32_be(file, 4)?;
    let mut start = pages.checked_mul(4)?.checked_add(8)?;
    let mut jar = Jar::default();
    for page in 0..pages {
        let end = start.checked_add(u32_be(file, 8 + page * 4)?)?;
        read_page(file.get(start..end)?, &mut jar, now)?;
        start = end;
    }
    // What follows the pages: a checksum, then a property list with its length before it.
    let rest = file.get(start..)?;
    (matches!(rest.len(), 0 | 8) || u32_be(rest, 8).is_some_and(|length| length.checked_add(12) == Some(rest.len()))).then_some(jar)
}

fn read_page(page: &[u8], jar: &mut Jar, now: i64) -> Option<()> {
    let count = u32_le(page, 4)?;
    let table_end = count.checked_mul(4)?.checked_add(8)?;
    let mut records = Vec::new();
    for index in 0..count {
        let start = u32_le(page, 8 + index * 4)?;
        let end = start.checked_add(u32_le(page, start)?)?;
        if start < table_end || end < start + RECORD_HEADER || end > page.len() {
            return None;
        }
        records.push((start, end));
    }
    let mut sorted = records.clone();
    sorted.sort_unstable();
    if sorted.windows(2).any(|pair| pair[1].0 < pair[0].1) {
        return None;
    }
    records.into_iter().try_for_each(|(start, end)| read_record(&page[start..end], jar, now))
}

fn read_record(record: &[u8], jar: &mut Jar, now: i64) -> Option<()> {
    /// Where the last of the strings ends.
    fn text<'a>(record: &'a [u8], at: usize, ends: &mut usize) -> Option<&'a [u8]> {
        let start = u32_le(record, at)?;
        let string = record.get(start..).filter(|_| start >= RECORD_HEADER)?;
        let string = &string[..string.iter().position(|byte| *byte == 0)?];
        *ends = (*ends).max(start + string.len());
        Some(string)
    }
    let mut ends = 0;
    let [host, name, path, value] = [16, 20, 24, 28].map(|at| text(record, at, &mut ends));
    let (host, name, path, value) = (host?, name?, path?, value?);
    if host.is_empty() || name.is_empty() {
        return Some(());
    }
    let host = String::from_utf8_lossy(host).into_owned();
    // A cookie that counts only under another site says so in a property list after its strings.
    const PARTITION: &[u8] = b"StoragePartition";
    let partitioned = record[ends..].windows(PARTITION.len()).any(|window| window == PARTITION);
    let (Ok(name), Ok(path), Ok(value)) = (str::from_utf8(name), str::from_utf8(path), str::from_utf8(value)) else {
        jar.skip(&host);
        return Some(());
    };
    if partitioned {
        jar.skip(&host);
        return Some(());
    }
    let flags = u32_le(record, 8)?;
    let expires = f64::from_le_bytes(record.get(40..48)?.try_into().ok()?);
    let row = Row {
        host,
        name: name.into(),
        path: if path.is_empty() { "/".into() } else { path.into() },
        secure: flags & 1 != 0,
        http_only: flags & 4 != 0,
        // Only Strict is told apart from the rest: Safari writes a cookie that said None like one that said nothing.
        same_site: if flags >> 3 & 3 == 3 { SameSite::Strict } else { SameSite::Lax },
        expires: (expires > 0.).then_some(expires as i64 + APPLE_EPOCH_SECONDS),
    };
    jar.take(row, value.into(), now);
    Some(())
}
