//! Quick open: the files of the session's folder that answer what is typed, the best match first (`quick-open.ts`).

use crate::ui::projects::sources::{composed, score_name};

/// How many files are listed.
const MOST: usize = 200;

/// macOS stores names decomposed, while typed text is composed.
fn normalized(value: &str) -> String {
    composed(value).to_lowercase().replace('\\', "/")
}

/// The last part of a path and the folder before it.
pub fn split(path: &str) -> (&str, Option<&str>) {
    path.rsplit_once('/').map_or((path, None), |(folder, name)| (name, Some(folder)))
}

/// The files that answer `query`, spelled as the disk has them. A name counts for more than a folder on the way to it.
pub fn files<'a>(files: &'a [String], query: &str) -> Vec<&'a str> {
    let needle = normalized(query.trim());
    if needle.is_empty() {
        return files.iter().take(MOST).map(String::as_str).collect();
    }
    let score = |path: &'a String| {
        let name = score_name(&normalized(split(path).0), &needle);
        let whole = score_name(&normalized(path), &needle).map(|score| score + 1);
        Some((name.into_iter().chain(whole).min()?, path.as_str()))
    };
    let mut found: Vec<_> = files.iter().filter_map(score).collect();
    found.sort_by_key(|(score, _)| *score);
    found.into_iter().take(MOST).map(|(_, path)| path).collect()
}
