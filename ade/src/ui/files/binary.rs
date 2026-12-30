//! A binary file as bytes, and the entries of an archive as folders (`file-preview-binary.ts`). Nothing is unpacked and
//! no link is followed.

use std::collections::HashMap;

/// Row `row` of a dump of `data`, which starts at `base` in the file: the place, sixteen bytes in two groups of eight,
/// and their printable text.
pub fn hex_row(data: &[u8], row: usize, base: u64) -> String {
    let start = row * 16;
    let bytes = &data[start.min(data.len())..(start + 16).min(data.len())];
    let mut cells = String::new();
    for at in 0..16 {
        match bytes.get(at) {
            Some(byte) => cells.push_str(&format!("{byte:02x}")),
            None => cells.push_str("  "),
        }
        cells.push_str(if at == 7 { "  " } else { " " });
    }
    let text: String = bytes.iter().map(|byte| if (0x20..0x7f).contains(byte) { *byte as char } else { '.' }).collect();
    format!("{:08x}  {cells} |{text}|", base + start as u64)
}

/// When an entry of an archive changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modified {
    /// The clock on the wall of whoever packed it: year, month, day.
    Wall(i16, i8, i8),
    /// Seconds since 1970.
    At(i64),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    /// Its path as the archive writes it, the key it is opened by.
    pub name: String,
    pub size: u64,
    pub folder: bool,
    pub encrypted: bool,
    pub link: Option<String>,
    pub modified: Option<Modified>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub label: String,
    pub entry: Entry,
}

/// What lies directly in `folder`, folders first.
pub fn folder(entries: &[Entry], folder: &str) -> Vec<Row> {
    let prefix = if folder.is_empty() { String::new() } else { format!("{folder}/") };
    let (mut rows, mut places): (Vec<Row>, HashMap<String, usize>) = Default::default();
    for entry in entries {
        let path = entry.name.split('/').filter(|part| !matches!(*part, "" | ".")).collect::<Vec<_>>().join("/");
        let Some(rest) = path.strip_prefix(&prefix).filter(|rest| !rest.is_empty()) else { continue };
        let slash = rest.find('/');
        let label = &rest[..slash.unwrap_or(rest.len())];
        let inner = entry.folder || slash.is_some();
        let key = if inner { format!("folder:{label}") } else { format!("file:{}", entry.name) };
        let at = *places.entry(key).or_insert_with(|| {
            let entry = if inner { Entry { name: format!("{prefix}{label}"), folder: true, ..Entry::default() } } else { entry.clone() };
            rows.push(Row { label: label.into(), entry });
            rows.len() - 1
        });
        if inner {
            rows[at].entry.size += entry.size;
            if slash.is_none() {
                rows[at].entry.modified = entry.modified;
            }
        }
    }
    rows.sort_by(|a, b| b.entry.folder.cmp(&a.entry.folder).then_with(|| super::explorer::natural(&a.label, &b.label)));
    rows
}

/// A size in the bar of a viewer, a started kilobyte counted whole.
pub fn preview_size(bytes: u64) -> String {
    match bytes.div_ceil(1024) {
        0 => "0 bytes".into(),
        kilo @ ..1024 => format!("{kilo} KB"),
        _ => format!("{:.1} MB", bytes as f64 / (1 << 20) as f64),
    }
}

pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let (mut value, mut unit) = (bytes as f64 / 1024., 0);
    while value >= 1024. && unit < 2 {
        value /= 1024.;
        unit += 1;
    }
    let unit = ["KB", "MB", "GB"][unit];
    if value < 10. { format!("{value:.1} {unit}") } else { format!("{value:.0} {unit}") }
}

/// `n` with commas between the thousands.
pub fn count(n: u64) -> String {
    let digits = n.to_string();
    let mut text = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

fn u16_at(data: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?).into())
}

fn u32_at(data: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?) as usize)
}

fn wall(value: usize) -> Option<Modified> {
    let (year, month, day) = (1980 + (value >> 25) as i16, (value >> 21 & 15) as i8, (value >> 16 & 31) as i8);
    let (hours, minutes, seconds) = (value >> 11 & 31, value >> 5 & 63, (value & 31) * 2);
    (jiff::civil::Date::new(year, month, day).is_ok() && hours < 24 && minutes < 60 && seconds < 60).then_some(Modified::Wall(year, month, day))
}

/// The entries of the ZIP that ends with `data`, by its directory at the end; None when it is none.
pub fn zip_entries(data: &[u8]) -> Option<Vec<Entry>> {
    let last = data.len().checked_sub(22)?;
    let end = (last.saturating_sub(0xffff)..=last).rev().find(|at| data[*at..].starts_with(b"PK\x05\x06"))?;
    let (count, size) = (u16_at(data, end + 10)?, u32_at(data, end + 12)?);
    // The directory's place is counted from the archive's start; of a tail it lies just before the end record.
    let mut at = u32_at(data, end + 16)?;
    if at + size > end {
        at = end.checked_sub(size)?;
    }
    let mut entries: Vec<Entry> = Vec::new();
    for _ in 0..count {
        if at + 46 > data.len() || !data[at..].starts_with(b"PK\x01\x02") {
            return (!entries.is_empty()).then_some(entries);
        }
        let (name, more) = (u16_at(data, at + 28)?, u16_at(data, at + 30)? + u16_at(data, at + 32)?);
        if at + 46 + name + more > end {
            return None;
        }
        let text = String::from_utf8_lossy(&data[at + 46..at + 46 + name]).into_owned();
        entries.push(Entry {
            size: u32_at(data, at + 24)? as u64,
            folder: text.ends_with('/'),
            encrypted: u16_at(data, at + 8)? & 1 == 1,
            link: None,
            modified: wall(u32_at(data, at + 12)?),
            name: text,
        });
        at += 46 + name + more;
    }
    Some(entries)
}
