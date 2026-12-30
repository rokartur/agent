//! The rows of the composer's menus, after T3 Code's `useComposerMenuItems.ts` and `composerSlashCommandSearch.ts` at
//! 3f4e5a2: what each trigger lists, in which order, and what a pick writes into the draft. Copyright (c) 2026 T3 Tools
//! Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::LazyLock;

use ade_core::event::Command;
use onig::Regex;

use super::tokens::regex;
use super::triggers::TriggerKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    Command,
    Skill,
    Expand,
    File,
    Thread,
    Project,
    Model,
    Environment,
    Bot,
    PullRequest,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// Unique in one menu.
    pub id: String,
    pub kind: ItemKind,
    /// The heading the row is listed under, in a menu that has several.
    pub group: Option<&'static str>,
    pub label: String,
    pub description: String,
    pub hint: String,
    /// What a screen reader calls the row, when its label and description read in turn say it worse: a file's path.
    pub name: Option<String>,
    /// The command, skill, path, session id or number the row stands for.
    pub value: String,
    /// What replaces the typed token; empty when picking does something else.
    pub insert: String,
    pub disabled: bool,
}

impl Item {
    fn new(kind: ItemKind, id: String, label: impl Into<String>, value: impl Into<String>, insert: String) -> Item {
        Item { id, kind, group: None, label: label.into(), description: String::new(), hint: String::new(), name: None, value: value.into(), insert, disabled: false }
    }
}

/// The list's name: what a screen reader announces.
pub fn menu_label(kind: TriggerKind) -> &'static str {
    match kind {
        TriggerKind::Command => "Commands",
        TriggerKind::Skill | TriggerKind::Expand => "Skills",
        TriggerKind::Mention => "Files and folders",
        TriggerKind::PullRequest => "Pull requests",
    }
}

pub fn menu_loading(kind: TriggerKind) -> Option<&'static str> {
    match kind {
        TriggerKind::Command => None,
        TriggerKind::Skill | TriggerKind::Expand => Some("Searching workspace skills..."),
        TriggerKind::Mention => Some("Searching workspace files..."),
        TriggerKind::PullRequest => Some("Finding pull request..."),
    }
}

/// How the pull requests of the project were read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PullRequests {
    Ready,
    Unavailable,
    Failed,
}

/// Why a menu has no rows, in T3 Code's words: a key of the translations and what goes in its `{query}`.
pub fn empty_menu_text(kind: TriggerKind, query: &str, pulls: PullRequests) -> &'static str {
    match (kind, pulls) {
        (TriggerKind::Command, _) => "No matching command.",
        (TriggerKind::Skill | TriggerKind::Expand, _) => "No skills found. Try / to browse provider commands.",
        (TriggerKind::Mention, _) => "No matching files or folders.",
        (_, PullRequests::Unavailable) => "Pull requests are not available for this project.",
        (_, PullRequests::Failed) => "Pull requests could not be read for this project.",
        _ if query.is_empty() => "No pull requests found in this repository.",
        _ => "No pull request matches {query}.",
    }
}

/// How well `value` answers `query`, lower is better, None for no match: the whole value, its start, the start of a word
/// in it, anywhere in it, then its letters in order. `base` moves a weaker field (a description) behind a name.
pub fn score_match(value: &str, query: &str, base: usize, loose: bool) -> Option<usize> {
    let (text, needle) = (value.to_lowercase(), query.to_lowercase());
    if needle.is_empty() || text == needle {
        return Some(base);
    }
    if text.starts_with(&needle) {
        return Some(base + 2);
    }
    if text.match_indices(&needle).any(|(at, _)| text[..at].ends_with(['-', '_', '/', '.', ':', ' '])) {
        return Some(base + 4);
    }
    if text.contains(&needle) {
        return Some(base + 6);
    }
    if !loose {
        return None;
    }
    // The letters in order, the tighter the better.
    let mut letters = text.chars().enumerate();
    let places: Option<Vec<usize>> = needle.chars().map(|letter| letters.find(|(_, other)| *other == letter).map(|(at, _)| at)).collect();
    let places = places?;
    Some(base + 100 + (places[places.len() - 1] - places[0] + 1 - places.len()))
}

fn best(scores: impl IntoIterator<Item = Option<usize>>) -> Option<usize> {
    scores.into_iter().flatten().min()
}

/// The rows with a score, the best first; those of one score stay in their order.
fn ranked<T>(rows: impl IntoIterator<Item = (Option<usize>, usize, T)>) -> Vec<T> {
    let mut rows: Vec<(usize, usize, T)> = rows.into_iter().filter_map(|(score, order, item)| Some((score?, order, item))).collect();
    rows.sort_by_key(|(score, order, _)| (*score, *order));
    rows.into_iter().map(|(.., item)| item).collect()
}

const FX_SKILL: &str = "fx-skill";

/// Where the slash is typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At {
    PromptStart,
    LineStart,
    Prose,
}

/// The `/` menu: the session's commands, then its skills. Away from the start of the prompt a command of the agent would
/// not run, so skills are offered there and `/model` at the start of each line.
pub fn command_menu(commands: &[Command], query: &str, at: At, show_skills: bool, hidden_skills: &[String]) -> Vec<Item> {
    ranked(commands.iter().filter_map(|command| {
        let skill = command.name.strip_prefix("skill:");
        match skill {
            _ if command.hint == FX_SKILL => return None,
            Some(skill) if !show_skills || hidden_skills.iter().any(|hidden| hidden == skill) => return None,
            None if at == At::Prose || (at == At::LineStart && command.name != "model") => return None,
            _ => {}
        }
        let kind = if skill.is_some() { ItemKind::Skill } else { ItemKind::Command };
        let label = format!("/{}", command.name);
        let item = Item::new(kind, format!("command:{}", command.name), &label, skill.unwrap_or(&command.name), format!("{label} "));
        let item = Item { description: command.description.clone(), hint: command.hint.clone(), ..item };
        let name = best([score_match(&command.name, query, 0, false), skill.and_then(|skill| score_match(skill, query, 0, false))]);
        let loose = if name.is_none() { score_match(&command.name, query, 0, true) } else { None };
        let score = best([name, score_match(&command.description, query, 20, false), loose]);
        Some((if query.is_empty() { Some(0) } else { score }, usize::from(skill.is_some()), item))
    }))
}

/// The `$` menu, and the `:` one with `expand`: the session's skills by their own names.
pub fn skill_menu(commands: &[Command], query: &str, hidden_skills: &[String], expand: bool) -> Vec<Item> {
    let ordered = ranked(commands.iter().filter_map(|command| {
        let skill = command.name.strip_prefix("skill:")?;
        let fx = command.hint == FX_SKILL;
        if hidden_skills.iter().any(|hidden| hidden == skill) || (fx && expand) {
            return None;
        }
        let (kind, sign, insert) = match (expand, fx) {
            (true, _) => (ItemKind::Expand, ":", String::new()),
            (_, true) => (ItemKind::Skill, "$", format!("${skill} ")),
            _ => (ItemKind::Skill, "$", format!("/{} ", command.name)),
        };
        let item = Item::new(kind, format!("skill:{skill}"), format!("{sign}{skill}"), skill, insert);
        let hint = if expand || fx { String::new() } else { command.hint.clone() };
        let score = best([score_match(skill, query, 0, true), score_match(&command.description, query, 20, false)]);
        Some((if query.is_empty() { Some(0) } else { score }, 0, Item { description: command.description.clone(), hint, ..item }))
    }));
    // Two skills an fx agent knows by names that differ only in case are one row: the one typed exactly, else the first.
    let exact = ordered.iter().find(|item| item.value == query && item.insert.starts_with('$')).map(|item| (item.id.clone(), item.value.to_lowercase()));
    let mut seen = BTreeSet::new();
    let shown = |item: &Item| {
        let folded = item.value.to_lowercase();
        match &exact {
            _ if !item.insert.starts_with('$') => true,
            Some((id, name)) if *name == folded => item.id == *id,
            _ => seen.insert(folded),
        }
    };
    ordered.into_iter().filter(shown).collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Named {
    pub id: String,
    pub label: String,
    /// A project's folder of a session, a bot's role, the link a side chat's pick writes.
    pub more: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MentionSources {
    pub files: Vec<String>,
    /// The session's own side chats; `more` is the link a pick writes.
    pub side_chats: Vec<Named>,
    /// `more` is the project.
    pub sessions: Vec<Named>,
    /// Path and name.
    pub projects: Vec<Named>,
    pub models: Vec<Named>,
    /// The machines, and whether each is online.
    pub environments: Vec<(Named, bool)>,
    /// The bots a message can be for; `more` is the role. Only its first word names one.
    pub bots: Vec<Named>,
}

/// The files and folders for a mention. The index has leaf paths only: it gives the immediate children of the folder under
/// the caret, and never the folder that was just inserted again.
pub fn mention_paths(files: &[String], query: &str) -> Vec<String> {
    let (parent, prefix) = query.split_at(query.rfind('/').map_or(0, |slash| slash + 1));
    let (parent, prefix) = (parent.to_lowercase(), prefix.to_lowercase());
    let (mut folders, mut seen, mut leaves) = (Vec::new(), HashSet::new(), Vec::new());
    for path in files {
        if path.get(..parent.len()).is_none_or(|start| start.to_lowercase() != parent) {
            continue;
        }
        let rest = &path[parent.len()..];
        if rest.is_empty() || (rest.starts_with(".git/") && !prefix.starts_with('.')) {
            continue;
        }
        let Some(cut) = rest.find('/').filter(|cut| *cut + 1 < rest.len()) else {
            leaves.push(path.clone());
            continue;
        };
        let name = rest[..cut].to_lowercase();
        let folder = &path[..parent.len() + cut + 1];
        if (name.starts_with(&prefix) || name.strip_prefix('.').is_some_and(|name| name.starts_with(&prefix))) && seen.insert(folder) {
            folders.push(folder.to_string());
        }
        if parent.is_empty() && !prefix.is_empty() {
            leaves.push(path.clone());
        }
    }
    folders.append(&mut leaves);
    folders
}

/// The `@` menu: bots, the session's side chats, sessions, machines, models and projects, then the session's files, each
/// under its heading. A file row shows the file's name and keeps the folder for the description, as T3 Code's rows do.
pub fn mention_menu(sources: &MentionSources, query: &str, current: &str, limit: usize) -> Vec<Item> {
    let row = |kind, prefix: &str, group, named: &Named, insert| Item { group: Some(group), ..Item::new(kind, format!("{prefix}:{}", named.id), &named.label, &named.id, insert) };
    let score = |label: &str, other: &str, base| best([score_match(label, query, 0, false), score_match(other, query, base, false)]);
    let mut rows = ranked(sources.bots.iter().map(|bot| {
        let item = row(ItemKind::Bot, "bot", "Bots", bot, format!("@{} ", bot.label));
        (score(&bot.label, &bot.more, 20), 0, Item { description: bot.more.clone(), ..item })
    }));
    rows.extend(ranked(sources.side_chats.iter().map(|side| (score(&side.label, &side.id, 10), 0, row(ItemKind::Thread, "side-chat", "Side chats", side, side.more.clone())))));
    // A side chat is listed once, as a side chat, even when the list of sessions has it too.
    let others = sources.sessions.iter().filter(|session| session.id != current && !sources.side_chats.iter().any(|side| side.id == session.id));
    rows.extend(ranked(others.map(|session| {
        let mut item = row(ItemKind::Thread, "thread", "Threads", session, format!("@thread:{} ", session.id));
        if item.label.is_empty() {
            item.label = "Untitled session".into();
        }
        (score(&session.label, &session.id, 10), 0, Item { description: session.more.clone(), ..item })
    })));
    rows.extend(ranked(sources.environments.iter().map(|(machine, online)| {
        let item = row(ItemKind::Environment, "environment", "Machines", machine, format!("@{} ", machine.id));
        (score(&machine.label, &machine.id, 0), 0, Item { description: if *online { "" } else { "Offline" }.into(), disabled: !online, ..item })
    })));
    rows.extend(ranked(sources.models.iter().map(|model| {
        let item = row(ItemKind::Model, "model", "Models", model, format!("@{} ", model.id));
        (score(&model.label, &model.id, 0), 0, Item { description: if model.label == model.id { String::new() } else { model.id.clone() }, ..item })
    })));
    rows.extend(ranked(sources.projects.iter().map(|project| {
        // A project is named by its full path, which the agent can open.
        let item = row(ItemKind::Project, "project", "Projects", project, format!("{} ", project.id));
        (score(&project.label, &project.id, 10), 0, Item { description: project.id.clone(), ..item })
    })));
    let mut files = ranked(sources.files.iter().map(|path| {
        let trimmed = path.trim_end_matches('/');
        let (folder, name) = trimmed.rfind('/').map_or(("", path.as_str()), |cut| (&path[..cut], &path[cut + 1..]));
        let insert = if path.ends_with('/') { format!("@{path}") } else { format!("@{path} ") };
        let item = Item { group: Some("Files"), description: folder.into(), name: (!folder.is_empty()).then(|| path.clone()), ..Item::new(ItemKind::File, format!("file:{path}"), name, path, insert) };
        (best([score_match(name, query, 0, false), score_match(path, query, 10, true)]), 0, item)
    }));
    files.truncate(limit);
    rows.append(&mut files);
    rows
}

/// The `#` menu. A link may be older than the host's recent page; the fresh title wins when both have it.
pub fn pull_request_menu(rows: &[(u64, String)], linked: &[(u64, String)], query: &str) -> Vec<Item> {
    const LIMIT: usize = 12;
    let mut order: Vec<u64> = Vec::new();
    let mut titles: BTreeMap<u64, &str> = BTreeMap::new();
    for (number, title) in linked.iter().chain(rows) {
        if titles.insert(*number, title).is_none() {
            order.push(*number);
        }
    }
    let mut items = ranked(order.into_iter().enumerate().map(|(place, number)| {
        let (value, title) = (number.to_string(), titles[&number]);
        let score = if query.is_empty() { Some(0) } else { best([score_match(&value, query, 0, false), score_match(title, query, 10, false)]) };
        let hint = if linked.iter().any(|(link, _)| *link == number) { "Linked" } else { "" };
        let item = Item::new(ItemKind::PullRequest, format!("pr:{number}"), format!("#{number}"), &value, format!("#{number} "));
        (score, place, Item { description: title.into(), hint: hint.into(), ..item })
    }));
    items.sort_by_key(|item| item.hint.is_empty());
    items.truncate(LIMIT);
    items
}

static HEADER_START: LazyLock<Regex> = LazyLock::new(|| regex(r"\A---[ \t]*\n"));
static HEADER_END: LazyLock<Regex> = LazyLock::new(|| regex(r"\n---[ \t]*(?:\n|\z)"));

/// A skill's instructions without its YAML header; empty for a header that never closes (a file cut short).
pub fn strip_frontmatter(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    if HEADER_START.find(&text).is_none() {
        return text.trim().into();
    }
    HEADER_END.find(&text[3..]).map_or(String::new(), |(_, end)| text[3 + end..].trim().into())
}

const GOAL_HINT: &str = "objective | pause | resume | clear";
static ARGUMENT: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\A/([a-z\-]+) ([a-z \-]*)\z"));

/// The values an offered command takes, as they are typed after it. Keep the fixed ones in sync with `matching_args` in
/// cli/src/tui/complete.rs. The effort levels are the current model's.
pub fn argument_menu(text: &str, commands: &[Command], efforts: &[String]) -> Vec<Item> {
    let Some(typed) = ARGUMENT.captures(text) else { return Vec::new() };
    let (name, prefix) = (typed.at(1).unwrap_or_default(), typed.at(2).unwrap_or_default().to_lowercase());
    let Some(command) = commands.iter().find(|command| command.name == name) else { return Vec::new() };
    let efforts: Vec<&str> = efforts.iter().map(String::as_str).collect();
    let choices: &[&str] = match name {
        "ponytail" => &["off", "lite", "full", "ultra"],
        "caveman" => &["off", "full", "ultra", "wenyan"],
        "voice" => &["settings"],
        "mcp" => &["import global", "import project"],
        "permissions" => &["ask", "accept edits", "auto", "full access"],
        "goal" if command.hint == GOAL_HINT => &["pause", "resume", "clear"],
        "goal" => &["pause", "resume", "stop", "done"],
        "plan" => &["export", "implement", "exit"],
        "eval-builder" => &["reviewer"],
        "context-window" => &["auto"],
        "workspace" => &["add", "remove", "list"],
        "effort" | "thinking" => &efforts,
        _ => &[],
    };
    let row = |value: &&str| Item::new(ItemKind::Command, format!("argument:{name} {value}"), format!("/{name} {value}"), *value, format!("/{name} {value} "));
    choices.iter().filter(|value| value.starts_with(&prefix)).map(row).collect()
}
