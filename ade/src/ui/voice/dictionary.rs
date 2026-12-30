//! The words voice input should spell the user's way (`speech-dictionary.ts`): personal ones and a project's own, each
//! with what it is misheard as.
//!
//! Project priority, word boundaries and limits follow T3 Code's `speech.ts` and `customWords.ts` (Copyright (c) 2026
//! T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use gpui_kit::App;
use serde::{Deserialize, Serialize};

use crate::storage;

const MAX_TERMS: usize = 100;
const MAX_ALIASES: usize = 8;
const MAX_LENGTH: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Term {
    pub term: String,
    pub aliases: Vec<String>,
}

pub fn dictionary_key(project: Option<&str>) -> String {
    match project.filter(|project| !project.is_empty()) {
        Some(project) => format!("agent.speechProjectCustomWords.v1:{project}"),
        None => "agent.speechCustomWords.v1".into(),
    }
}

/// One spelling of a letter that can be written in two ways: `ó` as one character, not as `o` and an accent.
fn composed(text: &str) -> String {
    icu_normalizer::ComposingNormalizerBorrowed::new_nfc().normalize(text).into_owned()
}

fn clean(word: &str) -> String {
    composed(word).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The entries as they are saved, or None when one breaks a limit or stands twice.
pub fn checked(entries: Vec<Term>) -> Option<Vec<Term>> {
    if entries.len() > MAX_TERMS {
        return None;
    }
    let mut seen = BTreeSet::new();
    let mut spelling = |word: &str| {
        let word = clean(word);
        (!word.is_empty() && word.encode_utf16().count() <= MAX_LENGTH && seen.insert(word.to_lowercase())).then_some(word)
    };
    entries
        .into_iter()
        .map(|entry| {
            if entry.aliases.len() > MAX_ALIASES {
                return None;
            }
            Some(Term { term: spelling(&entry.term)?, aliases: entry.aliases.iter().map(|alias| spelling(alias)).collect::<Option<_>>()? })
        })
        .collect()
}

/// The user's words, or those of `project`; none when what is saved is damaged.
pub fn dictionary(project: Option<&str>, cx: &App) -> Vec<Term> {
    storage::load(&dictionary_key(project), cx).and_then(checked).unwrap_or_default()
}

/// Every spelling in lower case with the term it stands for, the project's before the user's.
struct Vocabulary {
    terms: Vec<String>,
    spellings: BTreeMap<String, String>,
}

fn vocabulary(personal: &[Term], project: &[Term]) -> Vocabulary {
    let mut words = Vocabulary { terms: Vec::new(), spellings: BTreeMap::new() };
    for Term { term, aliases } in project.iter().chain(personal) {
        if words.terms.len() == MAX_TERMS {
            break;
        }
        if words.spellings.contains_key(&term.to_lowercase()) {
            continue;
        }
        words.terms.push(term.clone());
        for word in std::iter::once(term).chain(aliases) {
            words.spellings.entry(word.to_lowercase()).or_insert_with(|| term.clone());
        }
    }
    words
}

/// The words a cloud provider is told to listen for: the project's name, then the dictionaries' terms, its own first.
pub fn speech_hints(project: Option<&str>, cx: &App) -> Vec<String> {
    let own = project.map(|project| dictionary(Some(project), cx)).unwrap_or_default();
    let mut terms = vocabulary(&dictionary(None, cx), &own).terms;
    let name = project.and_then(|project| project.split(['\\', '/']).rfind(|part| !part.is_empty()));
    if let Some(name) = name.filter(|name| !terms.iter().any(|term| term == name)) {
        terms.insert(0, name.into());
    }
    terms
}

/// What makes a neighbour part of the same word. Han, Hiragana and Katakana write no spaces, so there a word may begin
/// and end anywhere.
fn joins(neighbor: char) -> bool {
    use std::sync::LazyLock;
    static WORD: LazyLock<onig::Regex> = LazyLock::new(|| super::regex(r"\A[\p{L}\p{M}\p{N}\p{Pc}]\z"));
    static SPACELESS: LazyLock<onig::Regex> = LazyLock::new(|| super::regex(r"\A[\p{Han}\p{Hiragana}\p{Katakana}\x{30FC}\x{FF70}\x{3006}\x{3099}\x{309A}\x{3031}-\x{3035}]\z"));
    let text = neighbor.to_string();
    WORD.is_match(&text) && !SPACELESS.is_match(&text)
}

/// `text` with every whole word or phrase of the dictionaries in its right spelling.
pub fn correct_speech(text: &str, personal: &[Term], project: &[Term]) -> String {
    let words = vocabulary(personal, project).spellings;
    if words.is_empty() {
        return text.into();
    }
    let fold = |word: &str| word.replace('’', "'");
    let mut folded: HashMap<String, &String> = HashMap::new();
    let mut choices: Vec<(&String, &String)> = words.iter().collect();
    choices.sort_by_key(|(word, _)| std::cmp::Reverse(word.encode_utf16().count()));
    for (word, term) in choices {
        folded.entry(fold(word)).or_insert(term);
    }
    // Longest first: a phrase wins over a word it begins with.
    let mut spellings: Vec<Vec<char>> = folded.keys().map(|word| word.chars().collect()).collect();
    spellings.sort_by_key(|word| std::cmp::Reverse(word.len()));
    let text = composed(text);
    let chars: Vec<char> = text.chars().collect();
    let same = |heard: char, spelled: char| fold(&heard.to_lowercase().collect::<String>()).chars().eq([spelled]);
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while at < chars.len() {
        let free = at == 0 || !joins(chars[at - 1]);
        let found = free.then(|| {
            spellings.iter().find(|word| {
                let end = at + word.len();
                end <= chars.len() && chars[at..end].iter().zip(word.iter()).all(|(heard, spelled)| same(*heard, *spelled)) && chars.get(end).is_none_or(|next| !joins(*next))
            })
        });
        match found.flatten() {
            Some(word) => {
                out.push_str(folded[&word.iter().collect::<String>()]);
                at += word.len();
            }
            None => {
                out.push(chars[at]);
                at += 1;
            }
        }
    }
    out
}
