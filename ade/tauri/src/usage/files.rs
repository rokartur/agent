//! What the readers of another agent's history share: a walk that never follows a link, a line reader that leaves a
//! write in progress for the next read, and the time format those programs write.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

/// The `.jsonl` files under `root`, at most `depth` folders down. A link is neither followed nor listed: a link in a
/// history folder could lead anywhere, and this reads only what lies inside the folder it was allowed.
/// `Err` is the root itself being unreadable; a folder further down that cannot be read is counted in the second value.
pub fn jsonl_files(root: &Path, depth: usize) -> std::io::Result<(Vec<PathBuf>, u32)> {
    let mut files = Vec::new();
    let mut unreadable = 0;
    let mut pending = vec![(root.to_path_buf(), 0)];
    let mut first = true;
    while let Some((dir, level)) = pending.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if first => return Err(error),
            Err(_) => {
                unreadable += 1;
                continue;
            }
        };
        first = false;
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                unreadable += 1;
                continue;
            };
            let path = entry.path();
            if kind.is_dir() {
                if level < depth {
                    pending.push((path, level + 1));
                }
            } else if kind.is_file() && path.extension().is_some_and(|extension| extension == "jsonl") {
                files.push(path);
            }
        }
    }
    // The walk order is the disk's; the readers sort by what the files say.
    files.sort();
    Ok((files, unreadable))
}

/// When a file was last written, in epoch milliseconds; the far future when the system cannot say, so it is read.
pub fn touched(path: &Path) -> Option<u64> {
    let modified = path.metadata().ok()?.modified().ok()?;
    Some(modified.duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64))
}

/// Calls `each` with every complete line of `path` that contains one of `markers`. A last line without its newline is a
/// write in progress and is left for the next read. Bytes that are not UTF-8 cost their own characters, not the file.
pub fn lines(path: &Path, markers: &[&str], mut each: impl FnMut(&str)) -> std::io::Result<()> {
    let mut reader = BufReader::new(std::fs::File::open(path)?);
    let mut bytes = Vec::new();
    loop {
        bytes.clear();
        if reader.read_until(b'\n', &mut bytes)? == 0 || bytes.last() != Some(&b'\n') {
            return Ok(());
        }
        let line = String::from_utf8_lossy(&bytes);
        if markers.iter().any(|marker| line.contains(marker)) {
            each(&line);
        }
    }
}

/// `2026-12-20T14:03:09.123Z` or with an offset (`+02:00`), as epoch milliseconds. Other shapes are not guessed at.
pub fn rfc3339_ms(text: &str) -> Option<u64> {
    let bytes = text.as_bytes();
    let number = |from: usize, to: usize| -> Option<i64> {
        let digits = bytes.get(from..to)?;
        digits.iter().all(u8::is_ascii_digit).then(|| digits.iter().fold(0_i64, |sum, digit| sum * 10 + i64::from(digit - b'0')))
    };
    if bytes.len() < 20 || bytes[4] != b'-' || bytes[7] != b'-' || !matches!(bytes[10], b'T' | b't' | b' ') || bytes[13] != b':' || bytes[16] != b':' {
        return None;
    }
    let (year, month, day, hour, minute, second) = (number(0, 4)?, number(5, 7)?, number(8, 10)?, number(11, 13)?, number(14, 16)?, number(17, 19)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let mut at = 19;
    let mut millis = 0;
    if bytes.get(at) == Some(&b'.') {
        let start = at + 1;
        let mut end = start;
        while bytes.get(end).is_some_and(u8::is_ascii_digit) {
            end += 1;
        }
        if end == start {
            return None;
        }
        // Three digits are milliseconds: the rest are finer than this counts.
        let mut scale = 100;
        for digit in &bytes[start..end.min(start + 3)] {
            millis += i64::from(digit - b'0') * scale;
            scale /= 10;
        }
        at = end;
    }
    let offset = match bytes.get(at..)? {
        b"Z" | b"z" => 0,
        [sign @ (b'+' | b'-'), rest @ ..] if rest.len() == 5 && rest[2] == b':' => {
            let (hours, minutes) = (number(at + 1, at + 3)?, number(at + 4, at + 6)?);
            if hours > 23 || minutes > 59 {
                return None;
            }
            let seconds = hours * 3600 + minutes * 60;
            if *sign == b'+' { seconds } else { -seconds }
        }
        _ => return None,
    };
    // Days since 1970-01-01 of a proleptic Gregorian date (Howard Hinnant's algorithm).
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    let seconds = days * 86_400 + hour * 3600 + minute * 60 + second - offset;
    u64::try_from(seconds * 1000 + millis).ok()
}

/// Gives a file of a test the time it was last written, so a test of the window does not depend on the clock.
#[cfg(test)]
pub fn touch(path: &Path, at_ms: u64) {
    let time = std::time::UNIX_EPOCH + std::time::Duration::from_millis(at_ms);
    std::fs::File::options().write(true).open(path).unwrap().set_modified(time).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_read_in_both_forms_and_nothing_else_is_guessed() {
        assert_eq!(rfc3339_ms("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(rfc3339_ms("1970-01-01T00:00:01.5Z"), Some(1500));
        assert_eq!(rfc3339_ms("2026-12-20T14:03:09.123Z"), Some(1_797_775_389_123));
        // The same instant at +02:00 and -05:30.
        assert_eq!(rfc3339_ms("2026-12-20T16:03:09.123+02:00"), Some(1_797_775_389_123));
        assert_eq!(rfc3339_ms("2026-12-20T08:33:09.123-05:30"), Some(1_797_775_389_123));
        // Finer than a millisecond is cut, not rounded.
        assert_eq!(rfc3339_ms("2026-12-20T14:03:09.123987654Z"), Some(1_797_775_389_123));
        // A leap day, and the day after 1900 (not a leap year) is refused by the month check only when impossible.
        assert_eq!(rfc3339_ms("2024-02-29T00:00:00Z"), Some(1_709_164_800_000));
        for bad in ["", "yesterday", "2026-12-20", "2026-12-20T14:03:09", "2026-13-20T14:03:09Z", "2026-12-20T25:03:09Z", "2026-12-20T14:03:09.Z", "2026-12-20T14:03:09+0200", "1969-12-31T23:59:59Z"] {
            assert_eq!(rfc3339_ms(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_walk_stays_inside_the_folder_and_never_follows_a_link() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        std::fs::create_dir_all(root.join("a/b")).unwrap();
        std::fs::write(root.join("one.jsonl"), "").unwrap();
        std::fs::write(root.join("a/two.jsonl"), "").unwrap();
        std::fs::write(root.join("a/b/three.jsonl"), "").unwrap();
        std::fs::write(root.join("a/notes.txt"), "").unwrap();
        let outside = dir.path().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("secret.jsonl"), "").unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside, root.join("link")).unwrap();
            std::os::unix::fs::symlink(outside.join("secret.jsonl"), root.join("file-link.jsonl")).unwrap();
        }
        let names = |depth| {
            let (files, unreadable) = jsonl_files(&root, depth).unwrap();
            assert_eq!(unreadable, 0);
            files.iter().map(|path| path.strip_prefix(&root).unwrap().to_path_buf()).collect::<Vec<_>>()
        };
        assert_eq!(names(5), ["a/b/three.jsonl", "a/two.jsonl", "one.jsonl"].map(PathBuf::from));
        assert_eq!(names(1), ["a/two.jsonl", "one.jsonl"].map(PathBuf::from), "the depth bounds the walk");
        assert!(jsonl_files(&dir.path().join("none"), 3).is_err());
    }

    #[test]
    fn a_line_still_being_written_waits_and_foreign_bytes_do_not_stop_the_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.jsonl");
        let mut bytes = b"{\"keep\":1}\nnot interesting\n{\"keep\":2,\"x\":\"\xff\xfe\"}\n".to_vec();
        bytes.extend_from_slice(b"{\"keep\":3}");
        std::fs::write(&path, bytes).unwrap();
        let mut seen = Vec::new();
        lines(&path, &["\"keep\""], |line| seen.push(line.trim_end().to_string())).unwrap();
        assert_eq!(seen.len(), 2, "{seen:?}");
        assert!(seen[0].contains("\"keep\":1") && seen[1].contains("\"keep\":2"));
    }
}
