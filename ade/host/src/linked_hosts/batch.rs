//! "Link several…": one computer per line, as T3 Code's `t3 environment link --batch` reads them: its address and a
//! pairing code made on it, a blank line or a `#` comment between. The report names each computer by its origin and
//! never repeats a code.

use serde::Serialize;

use super::address;

/// How many links are made at once.
pub const CONCURRENCY: usize = 4;
/// The most lines one paste may hold.
pub const MAX_ENTRIES: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The line it came from, from 1.
    pub line: usize,
    pub origin: String,
    pub code: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    Linked,
    /// Already linked, left as it is.
    Kept,
    Unreachable,
    /// The code was wrong, used or expired.
    CodeRefused,
    /// Another computer answered there.
    WrongEnvironment,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct Report {
    pub line: u32,
    /// The address, as an origin; the line's own text when it did not read as one.
    pub origin: String,
    pub outcome: Outcome,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct BatchReport {
    pub reports: Vec<Report>,
    /// "N of M linked."
    pub summary: String,
}

/// The entries of a paste, and a report for each line that does not read.
pub fn parse(text: &str) -> (Vec<Entry>, Vec<Report>) {
    let (mut entries, mut problems) = (Vec::new(), Vec::new());
    for (at, line) in text.lines().enumerate() {
        let line_number = at + 1;
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut words = line.split_whitespace();
        let (Some(url), Some(code), None) = (words.next(), words.next(), words.next()) else {
            problems.push(Report {
                line: line_number as u32,
                origin: String::new(),
                outcome: Outcome::Failed,
                message: format!("Line {line_number}: put an address and a pairing code, separated by a space."),
            });
            continue;
        };
        match address::normalize(url) {
            Ok(origin) if super::secret::code_digest(code).is_some() => entries.push(Entry { line: line_number, origin, code: code.to_string() }),
            Ok(origin) => problems.push(Report {
                line: line_number as u32,
                origin,
                outcome: Outcome::CodeRefused,
                message: format!("Line {line_number}: that is not a pairing code. A code reads like ABCD-EFGH-JKMN."),
            }),
            Err(reason) => problems.push(Report { line: line_number as u32, origin: String::new(), outcome: Outcome::Failed, message: format!("Line {line_number}: {reason}") }),
        }
        if entries.len() + problems.len() > MAX_ENTRIES {
            problems.push(Report {
                line: line_number as u32,
                origin: String::new(),
                outcome: Outcome::Failed,
                message: format!("Link at most {MAX_ENTRIES} computers at once. The lines after {line_number} were not read."),
            });
            break;
        }
    }
    (entries, problems)
}

pub fn summary(reports: &[Report]) -> String {
    let linked = reports.iter().filter(|report| report.outcome == Outcome::Linked).count();
    format!("{linked} of {} linked.", reports.len())
}
