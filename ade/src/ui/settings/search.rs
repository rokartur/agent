//! The search over the settings: which rows a query finds and in what order.
//! Adapted from T3 Code, apps/web/src/components/settings/settingsSearch.ts and packages/shared/src/searchRanking.ts at
//! 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
//! Copyright (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use gpui_kit::SharedString;
use icu_normalizer::DecomposingNormalizerBorrowed;

/// One row the search can land on.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// The row's anchor, unless `target` names another one to show.
    pub id: SharedString,
    /// The English title; shown in the active language.
    pub title: SharedString,
    pub section: SharedString,
    pub target: Option<SharedString>,
    /// Words that find the row though its title does not carry them.
    pub terms: Vec<SharedString>,
    /// Sorts after every other result, whatever its rank.
    pub secondary: bool,
}

impl Row {
    pub fn anchor(&self) -> &SharedString {
        self.target.as_ref().unwrap_or(&self.id)
    }
}

/// Marks that are an accent or how a letter is shown, not the vowel signs that tell words apart.
fn accent(char: char) -> bool {
    matches!(char,
        '\u{300}'..='\u{36f}' | '\u{483}'..='\u{487}' | '\u{591}'..='\u{5af}' | '\u{610}'..='\u{61a}' | '\u{64b}'..='\u{65f}' | '\u{670}' | '\u{6d6}'..='\u{6ed}'
        | '\u{93c}' | '\u{94d}' | '\u{e47}'..='\u{e4c}' | '\u{e4e}' | '\u{1ab0}'..='\u{1aff}' | '\u{1dc0}'..='\u{1dff}' | '\u{3099}' | '\u{309a}'
        | '\u{fe00}'..='\u{fe0f}' | '\u{fe20}'..='\u{fe2f}')
}

/// Accents dropped, lower case, spaces collapsed: for matching names as typed.
pub fn normalize(value: &str) -> String {
    let plain = if value.is_ascii() {
        value.to_ascii_lowercase()
    } else {
        let apart = DecomposingNormalizerBorrowed::new_nfkd().normalize(value);
        apart.chars().filter(|char| !accent(*char)).collect::<String>().to_lowercase().replace('ς', "σ")
    };
    plain.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn title_rank(title: &str, query: &str, words: &[&str]) -> u8 {
    if title == query {
        5
    } else if title.starts_with(query) {
        4
    } else if title.contains(query) {
        3
    } else if words.iter().all(|word| title.contains(word)) {
        2
    } else {
        0
    }
}

/// The rows `query` finds. Every word of it is in the row's title, its section's name or its search words, in English or
/// in the active language; a match in the title comes first. `label` is a section's English name.
pub fn search<'a>(query: &str, rows: &'a [Row], label: impl Fn(&str) -> SharedString, translate: impl Fn(&str) -> SharedString) -> Vec<&'a Row> {
    let query = normalize(query);
    let words: Vec<&str> = query.split(' ').filter(|word| !word.is_empty()).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(&Row, u8)> = rows
        .iter()
        .filter_map(|row| {
            let (title, shown) = (normalize(&row.title), normalize(&translate(&row.title)));
            let section = label(&row.section);
            let mut fields = vec![title.clone(), normalize(&section), shown.clone(), normalize(&translate(&section))];
            for term in &row.terms {
                fields.extend([normalize(term), normalize(&translate(term))]);
            }
            if !words.iter().all(|word| fields.iter().any(|field| field.contains(word))) {
                return None;
            }
            let whole = u8::from(fields.iter().any(|field| field.contains(&query)));
            Some((row, title_rank(&title, &query, &words).max(title_rank(&shown, &query, &words)).max(whole)))
        })
        .collect();
    // Stable, so rows of one rank keep the order of the page.
    found.sort_by_key(|(row, rank)| (row.secondary, std::cmp::Reverse(*rank)));
    found.into_iter().map(|(row, _)| row).collect()
}
