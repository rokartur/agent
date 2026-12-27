//! What Settings → Keybindings lists and does, as T3 Code's KeybindingsSettings.logic.ts at 3f4e5a2: a row for every
//! rule in force and for every command with no key, grouped and searchable, with the commands each key would collide
//! with, and the edits behind Save, Reset to default, Unassign and Remove.
//! Copyright (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use std::collections::{BTreeSet, HashMap};

use gpui_kit::SharedString;
use icu_normalizer::DecomposingNormalizerBorrowed;

use super::Command;
use super::commands::{T3_ALIASES, WHEN_VARIABLES};
use super::rules::{self, Context, Edit, Input, KeyState, Rule, Stroke, When, never, overlap, t3_key, when_text};

#[derive(Clone, Debug)]
pub struct KeyRow {
    /// The command, the key and the condition, which tell a row from every other.
    pub id: SharedString,
    pub command: Command,
    pub title: SharedString,
    /// The rule the row shows; None for a command with no key at all.
    pub rule: Option<Rule>,
    /// The key in T3 Code's words, as the editor writes it; empty for none.
    pub key: String,
    /// The key as a hint shows it; empty for none.
    pub shortcut: String,
    /// The condition written out; empty for always.
    pub when: String,
    /// A rule of the user's own, or a command the file leaves without its default keys.
    pub custom: bool,
    /// A command with no key, or a default key that `when: false` turns off.
    pub unassigned: bool,
    /// The default rule Reset to default brings back, as its key and condition; None for a command with no default key.
    pub default: Option<(String, String)>,
    /// The titles of the other commands on the same key where both would run, sorted.
    pub conflicts: Vec<SharedString>,
}

/// Every row, in the commands' order and each command's rules in theirs.
pub fn rows(state: &KeyState, context: &Context) -> Vec<KeyRow> {
    let written = |rule: &Rule| (t3_key(&rule.stroke, context.mac), when_text(rule.when.as_ref()));
    let mut rows: Vec<KeyRow> = Vec::new();
    for rule in &state.rules {
        let own = context.defaults_of(&rule.command);
        // The default this rule stands for: the same key, else the same condition, else the command's first.
        let stands_for = own.iter().find(|each| each.stroke == rule.stroke).or_else(|| own.iter().find(|each| each.when == rule.when)).or(own.first());
        let (key, when) = written(rule);
        let row = KeyRow {
            id: format!("{}\0{key}\0{when}", rule.command).into(),
            command: rule.command.clone(),
            title: context.spec(&rule.command).map_or_else(|| rule.command.clone(), |spec| spec.title.clone()),
            shortcut: if never(rule.when.as_ref()) { String::new() } else { rules::label(&rule.stroke, context.mac) },
            custom: !own.iter().any(|each| each.same(rule)),
            unassigned: never(rule.when.as_ref()),
            default: stands_for.map(written),
            conflicts: Vec::new(),
            rule: Some(rule.clone()),
            key,
            when,
        };
        // The same rule twice is one row, at the place of the later one, which is the one that runs.
        rows.retain(|other| other.id != row.id);
        rows.push(row);
    }
    // A command with no rule is listed too, so a search finds it and it can take a key in place.
    for spec in context.commands.iter().filter(|spec| !state.rules.iter().any(|rule| rule.command == spec.id)) {
        let first = context.defaults_of(&spec.id).into_iter().next();
        rows.push(KeyRow {
            id: format!("{}\0\0", spec.id).into(),
            command: spec.id.clone(),
            title: spec.title.clone(),
            rule: None,
            key: String::new(),
            shortcut: String::new(),
            when: String::new(),
            custom: first.is_some() && state.custom.customized.contains(&spec.id),
            unassigned: true,
            default: first.as_ref().map(written),
            conflicts: Vec::new(),
        });
    }
    let conflicts: Vec<_> = rows.iter().map(|row| row.rule.as_ref().map(|rule| conflicts(&rows, &row.command, &rule.stroke, rule.when.as_ref(), context.mac)).unwrap_or_default()).collect();
    for (row, conflicts) in rows.iter_mut().zip(conflicts) {
        row.conflicts = conflicts;
    }
    let order: HashMap<&Command, usize> = context.commands.iter().enumerate().map(|(index, spec)| (&spec.id, index)).collect();
    rows.sort_by_key(|row| order.get(&row.command).copied().unwrap_or(0));
    rows
}

/// The other commands on `stroke` where both would run, sorted by title: T3 Code's keybindingConflictLabels.
pub fn conflicts(rows: &[KeyRow], command: &str, stroke: &Stroke, when: Option<&When>, mac: bool) -> Vec<SharedString> {
    let collides = |other: &&KeyRow| other.command != command && other.rule.as_ref().is_some_and(|rule| rule.stroke == *stroke && overlap(when, rule.when.as_ref(), mac));
    rows.iter().filter(collides).map(|other| other.title.clone()).collect::<BTreeSet<_>>().into_iter().collect()
}

/// Those commands, as the editor says it under a row.
pub fn conflict_text(titles: &[SharedString]) -> Option<String> {
    let more = if titles.len() > 3 { ", and more" } else { "" };
    let first = &titles[..titles.len().min(3)];
    (!first.is_empty()).then(|| format!("Conflicts with {}{more}.", first.join(", ")))
}

// --- Groups and search -------------------------------------------------------------------------------------------

pub struct KeyGroup {
    pub title: &'static str,
    pub rows: Vec<KeyRow>,
}

/// T3 Code's groups by its command names, and the window's own keys apart.
const GROUPS: [(&str, &[&str]); 7] = [
    ("Navigation", &["navigation", "sidebar", "rightPanel", "commandPalette", "filePicker", "projectSearch", "editor"]),
    ("Threads", &["thread", "chat", "pullRequest"]),
    ("Composer", &["composer", "modelPicker"]),
    ("Terminal", &["terminal"]),
    ("Preview & diff", &["preview", "diff"]),
    ("Window", &["desktop"]),
    ("Other", &[]),
];

fn group_of(command: &str) -> usize {
    let name = T3_ALIASES.iter().find(|(_, id)| *id == command).map_or(command, |(name, _)| name);
    let prefix = name.split(['.', ':']).next().unwrap_or_default();
    GROUPS.iter().position(|(_, prefixes)| prefixes.contains(&prefix)).unwrap_or(GROUPS.len() - 1)
}

pub fn groups(rows: Vec<KeyRow>) -> Vec<KeyGroup> {
    let mut groups = GROUPS.map(|(title, _)| KeyGroup { title, rows: Vec::new() });
    for row in rows {
        groups[group_of(&row.command)].rows.push(row);
    }
    groups.into_iter().filter(|group| !group.rows.is_empty()).collect()
}

/// Accents and case aside, as T3 Code's search: "creer" finds "Créer".
fn fold(text: &str) -> String {
    // The combining marks a decomposed Latin, Greek or Cyrillic letter carries.
    let mark = |c: &char| matches!(c, '\u{300}'..='\u{36f}' | '\u{1ab0}'..='\u{1aff}' | '\u{1dc0}'..='\u{1dff}' | '\u{20d0}'..='\u{20ff}' | '\u{fe20}'..='\u{fe2f}');
    DecomposingNormalizerBorrowed::new_nfkd().normalize(text).chars().filter(|c| !mark(c)).collect::<String>().to_lowercase()
}

fn search_token(part: &str) -> String {
    let part = fold(part);
    let name = match part.as_str() {
        "cmd" | "command" | "⌘" | "win" | "super" => "meta",
        "control" | "⌃" => "ctrl",
        "option" | "⌥" => "alt",
        "⇧" => "shift",
        "escape" => "esc",
        _ => return part,
    };
    name.into()
}

const SYMBOLS: [char; 4] = ['⌘', '⌃', '⌥', '⇧'];

/// The keys `text` names, whether a plus, a space or nothing parts a modifier's symbol from the next.
fn tokens(text: &str) -> Vec<String> {
    let spaced: String = text.chars().flat_map(|c| if SYMBOLS.contains(&c) { vec![' ', c, ' '] } else { vec![c] }).collect();
    spaced.split(|c: char| c == '+' || c.is_whitespace()).filter(|part| !part.is_empty()).map(search_token).collect()
}

/// A row's key in every spelling a search may use: T3 Code's words, the hint's, and mod as the platform key.
fn key_parts(row: &KeyRow, mac: bool) -> Vec<String> {
    let mut parts: Vec<String> = row.key.split('+').filter(|part| !part.is_empty()).map(search_token).chain(tokens(&row.shortcut)).collect();
    if row.key.split('+').any(|part| part == "mod") {
        parts.push(if mac { "meta" } else { "ctrl" }.into());
    }
    if row.rule.as_ref().is_some_and(|rule| rule.stroke.key == "+") {
        parts.push("+".into());
    }
    parts
}

/// Whether the search names the plus key itself: a leading +, a doubled one (cmd++) or a trailing one after a symbol (⌘+).
fn names_plus(text: &str) -> bool {
    let tight: String = text.split_whitespace().collect();
    text.starts_with('+') || tight.contains("++") || SYMBOLS.iter().any(|symbol| tight.ends_with(&format!("{symbol}+")))
}

/// The rows a search keeps: by command, title, key in any spelling, condition, or Custom.
pub fn filter(rows: Vec<KeyRow>, query: &str, mac: bool) -> Vec<KeyRow> {
    let text = fold(query.trim());
    if text.is_empty() {
        return rows;
    }
    let mut wanted = tokens(&text);
    if names_plus(&text) {
        wanted.push("+".into());
    }
    let matches = |field: &str| fold(field).contains(&text);
    let keeps = |row: &KeyRow| {
        if text == "+" {
            return row.rule.as_ref().is_some_and(|rule| rule.stroke.key == "+");
        }
        let fields = [row.command.as_ref(), row.title.as_ref(), &row.key, &row.shortcut, &row.when];
        if fields.into_iter().any(matches) || row.custom && matches("Custom") {
            return true;
        }
        let parts = key_parts(row, mac);
        row.rule.is_some() && !wanted.is_empty() && wanted.iter().all(|token| parts.contains(token))
    };
    rows.into_iter().filter(keeps).collect()
}

/// The names in `when` no context knows, which are always false: T3 Code's "Unknown condition".
pub fn unknown_conditions(when: Option<&When>) -> Vec<&str> {
    when.into_iter().flat_map(When::names).filter(|name| !WHEN_VARIABLES.contains(name)).collect()
}

pub fn unknown_text(names: &[&str]) -> Option<String> {
    match names {
        [] => None,
        [name] => Some(format!("Unknown condition: {name}")),
        names => Some(format!("Unknown conditions: {}", names.join(", "))),
    }
}

// --- Edits -------------------------------------------------------------------------------------------------------

impl KeyRow {
    /// Saves the row's new key and condition in place of its rule.
    pub fn save(&self, state: &KeyState, context: &Context, input: &Input) -> Edit {
        rules::upsert(state, context, input, self.rule.as_ref())
    }

    /// The row's default again: the command's own entry leaves the file when this is its only rule, else the default rule
    /// takes this one's place, as T3 Code's resetKeybinding.
    pub fn reset(&self, state: &KeyState, context: &Context) -> Edit {
        let custom = state.custom.rules.iter().filter(|rule| rule.command == self.command).count();
        match (&self.rule, &self.default) {
            (Some(rule), Some((key, when))) if custom > 1 => rules::upsert(state, context, &Input { command: self.command.clone(), key: key.clone(), when: when.clone() }, Some(rule)),
            _ => rules::reset(state, &self.command),
        }
    }

    /// Leaves the command without the row's key.
    pub fn unassign(&self, state: &KeyState, context: &Context) -> Edit {
        let rule = self.rule.as_ref().ok_or_else(|| format!("{} has no key to unassign.", self.title))?;
        rules::unassign(state, context, rule)
    }

    /// Takes the row's rule out of the file.
    pub fn remove(&self, state: &KeyState, context: &Context) -> Edit {
        let rule = self.rule.as_ref().ok_or_else(|| format!("{} has no key to remove.", self.title))?;
        rules::remove(state, context, rule)
    }

    // Which of Reset to default, Unassign and Remove the row's menu offers, as T3 Code's KeybindingRowMenu.

    pub fn can_reset(&self) -> bool {
        self.custom && self.default.is_some()
    }

    pub fn can_unassign(&self) -> bool {
        !self.custom && !self.unassigned
    }

    /// Reset to default is the way back for a default key: removing it would drop the default for good.
    pub fn can_remove(&self) -> bool {
        self.custom && !self.unassigned
    }
}

#[cfg(test)]
#[path = "settings_model_tests.rs"]
mod tests;
