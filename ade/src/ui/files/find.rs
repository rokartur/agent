//! Finding in a preview (`file-preview-find.ts`): case aside, white space in the query is any white space, matches do
//! not overlap and stepping wraps.

use std::ops::Range;

/// What to look for.
pub struct Pattern(Vec<Vec<char>>);

fn fold(char: char) -> char {
    char.to_lowercase().next().unwrap_or(char)
}

impl Pattern {
    /// None for an empty query.
    pub fn new(query: &str) -> Option<Pattern> {
        let words: Vec<Vec<char>> = query.split_whitespace().map(|word| word.chars().map(fold).collect()).collect();
        (!words.is_empty()).then_some(Pattern(words))
    }

    fn at(&self, text: &str) -> Option<usize> {
        let mut chars = text.char_indices().peekable();
        for (index, word) in self.0.iter().enumerate() {
            if index > 0 {
                chars.next_if(|(_, char)| char.is_whitespace())?;
                while chars.next_if(|(_, char)| char.is_whitespace()).is_some() {}
            }
            for wanted in word {
                chars.next_if(|(_, char)| fold(*char) == *wanted)?;
            }
        }
        Some(chars.peek().map_or(text.len(), |(at, _)| *at))
    }

    /// The bytes of each match in `text`.
    pub fn matches<'a>(&'a self, text: &'a str) -> impl Iterator<Item = Range<usize>> + 'a {
        let first = self.0[0][0];
        let mut from = 0;
        std::iter::from_fn(move || {
            for (at, char) in text[from..].char_indices() {
                if fold(char) == first
                    && let Some(length) = self.at(&text[from + at..])
                {
                    let start = from + at;
                    from = start + length;
                    return Some(start..from);
                }
            }
            from = text.len();
            None
        })
    }
}

/// The match after `active`, or before it for `forward` false; None without any.
pub fn step(active: Option<usize>, forward: bool, count: usize) -> Option<usize> {
    if count == 0 {
        return None;
    }
    Some(match (active, forward) {
        (None, true) => 0,
        (None, false) => count - 1,
        (Some(at), true) => (at + 1) % count,
        (Some(at), false) => (at + count - 1) % count,
    })
}

/// What the find field says beside the query.
pub fn count(query: &str, count: usize, active: Option<usize>) -> String {
    match (query.trim(), count, active) {
        ("", ..) => String::new(),
        (_, 0, _) => "No results".into(),
        (_, 1, None) => "1 result".into(),
        (_, count, None) => format!("{count} results"),
        (_, count, Some(at)) => format!("{} of {count}", at + 1),
    }
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;

    #[test]
    fn matching_ignores_case_and_any_white_space_matches_any() {
        let found = |text: &str, query: &str| Pattern::new(query).map(|pattern| pattern.matches(text).collect::<Vec<_>>()).unwrap_or_default();
        assert_eq!(found("Alpha beta ALPHA", "alpha"), [0..5, 11..16]);
        assert_eq!(found("one  two\nthree", "one two"), [0..8]);
        assert_eq!(found("aaaa", "aa"), [0..2, 2..4]);
        assert!(found("x", "").is_empty());
        assert_eq!(found("a.b", "."), [1..2]);
        assert_eq!(found("Zażółć ŻÓŁĆ", "żółć"), ["Za".len().."Zażółć".len(), "Zażółć ".len().."Zażółć ŻÓŁĆ".len()]);
    }

    #[test]
    fn stepping_wraps_around_both_ends() {
        assert_eq!((step(None, true, 3), step(Some(2), true, 3), step(Some(0), false, 3), step(None, false, 3), step(Some(1), true, 0)), (Some(0), Some(0), Some(2), Some(2), None));
    }

    #[test]
    fn the_count_reads_like_a_sentence() {
        assert_eq!([count("", 0, None), count("x", 0, None), count("x", 4, Some(1)), count("x", 4, None), count("x", 1, None)], ["", "No results", "2 of 4", "4 results", "1 result"]);
    }
}
