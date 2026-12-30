//! What a mention in a prompt stands for, once the window knows the session's files, skills, sessions, models and
//! machines: the chip it becomes, or nothing when it is only a word that starts with `@` or `$`.

use std::collections::{BTreeMap, HashSet};

use percent_encoding::percent_decode_str;

use super::tokens::{MentionKind, Part, Projects, mention_ranges, remove_mention};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChipKind {
    Project,
    File,
    Thread,
    PullRequest,
    Skill,
    Model,
    Environment,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Chip {
    pub kind: ChipKind,
    /// What the chip shows.
    pub label: String,
    /// The path, session id, pull request number, skill, model or machine it names.
    pub value: String,
    /// The whole of a shortened label, for a tooltip.
    pub title: Option<String>,
    /// A session the window cannot find: the chip opens nothing.
    pub unavailable: bool,
}

/// What the window knows. A list left out is not checked: every `$name` is then a skill, every session has no title.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Known {
    pub projects: Option<Projects>,
    pub files: Option<HashSet<String>>,
    /// The names of the session's skills, without `skill:`.
    pub skills: Option<HashSet<String>>,
    /// Session id to title.
    pub sessions: Option<BTreeMap<String, String>>,
    /// Model id to label.
    pub models: Option<BTreeMap<String, String>>,
    /// Machine id to label.
    pub environments: Option<BTreeMap<String, String>>,
}

pub fn base_name(path: &str) -> &str {
    let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
    if name.is_empty() { path } else { name }
}

fn named<'a>(list: &'a Option<BTreeMap<String, String>>, value: &str) -> Option<&'a String> {
    list.as_ref()?.get(value)
}

/// `text` is the mention as it is written, `value` what it names.
pub fn chip_of(kind: MentionKind, text: &str, value: &str, known: &Known) -> Option<Chip> {
    let chip = |kind, label: &str| Some(Chip { kind, label: label.into(), value: value.into(), title: None, unavailable: false });
    let or = |label: &String, other: &str| if label.is_empty() { other.to_string() } else { label.clone() };
    match kind {
        MentionKind::Thread => match named(&known.sessions, value) {
            Some(title) => chip(ChipKind::Thread, &or(title, "Untitled session")),
            None => chip(ChipKind::Thread, "Session").map(|chip| Chip { unavailable: known.sessions.is_some(), ..chip }),
        },
        MentionKind::PullRequest => chip(ChipKind::PullRequest, &format!("#{value}")),
        // `/skill:name` is the command itself; `$name` may as well be a shell variable.
        MentionKind::Skill if text.starts_with('$') && known.skills.as_ref().is_some_and(|skills| !skills.contains(value)) => None,
        MentionKind::Skill => chip(ChipKind::Skill, value),
        MentionKind::File => {
            if let Some(name) = value.strip_prefix("attachment:") {
                let label = percent_decode_str(name).decode_utf8().ok().filter(|label| !label.is_empty())?;
                return chip(ChipKind::File, &label);
            }
            if let Some(folder) = named(&known.projects, value) {
                return chip(ChipKind::Project, &or(folder, base_name(value))).map(|chip| Chip { title: Some(value.into()), ..chip });
            }
            if let Some(model) = named(&known.models, value) {
                return chip(ChipKind::Model, &or(model, value));
            }
            if let Some(machine) = named(&known.environments, value) {
                return chip(ChipKind::Environment, &or(machine, value));
            }
            // A path has a folder or an extension; `@alice` is a name, unless the session lists such a file.
            if !value.contains(['/', '.']) && !known.files.as_ref().is_some_and(|files| files.contains(value)) {
                return None;
            }
            let label = base_name(value);
            chip(ChipKind::File, label).map(|chip| Chip { title: (label != value).then(|| value.into()), ..chip })
        }
    }
}

/// The chips of a prompt's parts, each mention once, in the order they are written.
pub fn chips_of(parts: &[Part], known: &Known) -> Vec<Chip> {
    let mut chips: Vec<Chip> = Vec::new();
    for part in parts {
        let Part::Mention { kind, text, value } = part else { continue };
        if let Some(chip) = chip_of(*kind, text, value, known)
            && !chips.iter().any(|seen| seen.kind == chip.kind && seen.value == chip.value)
        {
            chips.push(chip);
        }
    }
    chips
}

/// The prompt without every mention that stands for a chip, each with one of the spaces that set it apart.
pub fn without_chip(text: &str, kind: ChipKind, value: &str, known: &Known) -> String {
    let mut next = text.to_string();
    // From the end, so the places of the mentions before stay true.
    for mention in mention_ranges(text, known.projects.as_ref()).into_iter().rev() {
        if chip_of(mention.kind, &text[mention.range.clone()], &mention.value, known).is_some_and(|chip| chip.kind == kind && chip.value == value) {
            next = remove_mention(&next, mention.range);
        }
    }
    next
}
