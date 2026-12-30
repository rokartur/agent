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
