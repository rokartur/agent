//! Quick open: the files of the session's folder that answer what is typed, the best match first (`quick-open.ts`).

use icu_normalizer::ComposingNormalizerBorrowed;

/// How many files are listed.
const MOST: usize = 200;

/// macOS stores names decomposed, while typed text is composed.
fn normalized(value: &str) -> String {
    ComposingNormalizerBorrowed::new_nfc().normalize(value).to_lowercase().replace('\\', "/")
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

fn count(text: &str) -> usize {
    text.chars().count()
}

/// The cost of `query` as a subsequence of `value`: earlier, tighter and shorter is better.
fn score_subsequence(value: &str, query: &str) -> Option<usize> {
    let mut wanted = query.chars().peekable();
    let (mut first, mut last, mut gaps) = (None, 0, 0);
    for (index, char) in value.chars().enumerate() {
        if wanted.next_if_eq(&char).is_none() {
            continue;
        }
        match first {
            None => first = Some(index),
            Some(_) => gaps += index - last - 1,
        }
        last = index;
        if wanted.peek().is_none() {
            let (first, query) = (first.unwrap_or(index), count(query));
            return Some(first * 2 + gaps * 3 + (last - first + 1 - query) + (count(value) - query).min(64));
        }
    }
    None
}

/// Tiers that never overlap: exact, prefix, word boundary, substring, then fuzzy. Lower is better.
fn score_name(value: &str, query: &str) -> Option<usize> {
    if value.is_empty() || query.is_empty() {
        return None;
    }
    let penalty = count(value).saturating_sub(count(query)).min(64);
    if value == query {
        return Some(0);
    }
    if value.starts_with(query) {
        return Some(1000 + penalty);
    }
    let Some(at) = value.find(query) else { return Some(4000 + score_subsequence(value, query)?) };
    let boundary = [" ", "-", "_", "."].iter().filter_map(|marker| value.find(&format!("{marker}{query}")).map(|at| at + 1)).min();
    Some(match boundary {
        Some(at) => 2000 + count(&value[..at]) * 2 + penalty,
        None => 3000 + count(&value[..at]) * 2 + penalty,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_ranks_names_accepts_path_fragments_and_keeps_the_disks_spelling() {
        let all = ["src/FooBar.ts", "app/fb.ts", "src/cafe\u{301}.ts", "other/README.md"].map(String::from);
        assert_eq!(files(&all, "fb"), ["app/fb.ts", "src/FooBar.ts"]);
        assert_eq!(files(&all, "SRC\\fbr"), ["src/FooBar.ts"]);
        assert_eq!(files(&all, "café"), [all[2].as_str()]);
        assert_eq!(files(&all, ""), all);
        assert!(files(&all, "not-here").is_empty());
    }
}
