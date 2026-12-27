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

#[cfg(test)]
mod tests {
    use super::super::tokens::prompt_parts;
    use super::*;

    fn map(pairs: &[(&str, &str)]) -> Option<BTreeMap<String, String>> {
        Some(pairs.iter().map(|(key, value)| (key.to_string(), value.to_string())).collect())
    }

    fn set(names: &[&str]) -> Option<HashSet<String>> {
        Some(names.iter().map(|name| name.to_string()).collect())
    }

    fn file(value: &str, known: &Known) -> Option<(ChipKind, String, Option<String>)> {
        chip_of(MentionKind::File, &format!("@{value}"), value, known).map(|chip| (chip.kind, chip.label, chip.title))
    }

    #[test]
    fn a_file_chip_shows_the_files_name_and_a_word_is_no_file() {
        let none = Known::default();
        assert_eq!(file("src/ui/main.rs", &none), Some((ChipKind::File, "main.rs".into(), Some("src/ui/main.rs".into()))));
        assert_eq!(file("README.md", &none), Some((ChipKind::File, "README.md".into(), None)));
        assert_eq!(file("src/ui/", &none).unwrap().1, "ui");
        assert_eq!(file("attachment:a%20b.png", &none), Some((ChipKind::File, "a b.png".into(), None)));
        assert_eq!(file("alice", &none), None);
        assert_eq!(file("Makefile", &Known { files: set(&["Makefile"]), ..none }), Some((ChipKind::File, "Makefile".into(), None)));
    }

    #[test]
    fn models_machines_and_projects_go_by_their_labels() {
        let known = Known { models: map(&[("claude-opus-5-5", "Opus 5.5")]), environments: map(&[("studio", "Mac Studio")]), projects: map(&[("/work/app", "")]), ..Known::default() };
        assert_eq!(file("claude-opus-5-5", &known), Some((ChipKind::Model, "Opus 5.5".into(), None)));
        assert_eq!(file("studio", &known), Some((ChipKind::Environment, "Mac Studio".into(), None)));
        assert_eq!(file("/work/app", &known), Some((ChipKind::Project, "app".into(), Some("/work/app".into()))));
    }

    #[test]
    fn a_session_shows_its_title_and_one_that_is_gone_is_unavailable() {
        let known = Known { sessions: map(&[("s-1", "Fix the parser"), ("s-2", "")]), ..Known::default() };
        let session = |id: &str, known: &Known| chip_of(MentionKind::Thread, "", id, known).map(|chip| (chip.label, chip.unavailable)).unwrap();
        assert_eq!(session("s-1", &known), ("Fix the parser".into(), false));
        assert_eq!(session("s-2", &known), ("Untitled session".into(), false));
        assert_eq!(session("gone", &known), ("Session".into(), true));
        assert_eq!(session("s-9", &Known::default()), ("Session".into(), false));
    }

    #[test]
    fn a_dollar_is_a_skill_only_when_the_session_has_it() {
        let known = Known { skills: set(&["review"]), ..Known::default() };
        let skill = |text: &str, value: &str, known: &Known| chip_of(MentionKind::Skill, text, value, known).map(|chip| chip.label);
        assert_eq!(skill("$review", "review", &known).as_deref(), Some("review"));
        assert_eq!(skill("$HOME", "HOME", &known), None);
        assert_eq!(skill("/skill:release", "release", &known).as_deref(), Some("release"));
        assert_eq!(skill("$HOME", "HOME", &Known::default()).as_deref(), Some("HOME"));
    }

    #[test]
    fn each_mention_is_listed_once() {
        let chips = |text: &str, known: &Known| chips_of(&prompt_parts(text, None), known).into_iter().map(|chip| chip.label).collect::<Vec<_>>();
        assert_eq!(chips("see @src/a.ts and #12, then @src/a.ts again with /skill:review and @thread:s-1", &Known::default()), ["a.ts", "#12", "review", "Session"]);
        assert!(chips("ask @alice about `@src/a.ts` and $PATH", &Known { skills: set(&[]), ..Known::default() }).is_empty());
    }

    #[test]
    fn a_removed_chip_takes_all_its_mentions() {
        let none = Known::default();
        assert_eq!(without_chip("Read @src/a.rs and @src/a.rs again", ChipKind::File, "src/a.rs", &none), "Read and again");
        assert_eq!(without_chip("see @thread:abc now", ChipKind::Thread, "abc", &none), "see now");
        assert_eq!(without_chip("fix #12", ChipKind::PullRequest, "12", &none), "fix");
        assert_eq!(without_chip("See `@src/a.rs` and @src/a.rs", ChipKind::File, "src/a.rs", &none), "See `@src/a.rs` and");
        assert_eq!(without_chip("ask @alice about @notes.md", ChipKind::File, "alice", &none), "ask @alice about @notes.md");
        let known = Known { models: map(&[("opus", "Opus")]), ..Known::default() };
        assert_eq!(without_chip("use @opus here", ChipKind::Model, "opus", &known), "use here");
        assert_eq!(without_chip("use @opus here", ChipKind::Model, "opus", &none), "use @opus here");
    }
}
