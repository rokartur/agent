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

#[cfg(test)]
mod tests {
    use super::*;

    fn command(name: &str, description: &str, hint: &str) -> Command {
        serde_json::from_value(serde_json::json!({ "name": name, "description": description, "hint": hint })).unwrap()
    }

    fn commands() -> Vec<Command> {
        [
            ("model", "Switch the model", ""),
            ("clear", "Start a fresh session", ""),
            ("resume", "Open a saved session", "[id]"),
            ("rename-title", "Rename this session", ""),
            ("skill:review", "Review the changes", ""),
            ("skill:release", "Cut a release", ""),
        ]
        .map(|(name, description, hint)| command(name, description, hint))
        .into()
    }

    fn labels(items: &[Item]) -> Vec<&str> {
        items.iter().map(|item| item.label.as_str()).collect()
    }

    fn named(id: &str, label: &str, more: &str) -> Named {
        Named { id: id.into(), label: label.into(), more: more.into() }
    }

    fn strings(list: &[&str]) -> Vec<String> {
        list.iter().map(|item| item.to_string()).collect()
    }

    #[test]
    fn matches_rank_from_the_whole_word_to_its_letters_in_order() {
        let scores = ["model", "models", "rename-model", "remodeling", "m-o-d-e-l"].map(|value| score_match(value, "model", 0, true).unwrap());
        assert!(scores.is_sorted_by(|a, b| a < b), "{scores:?}");
        assert_eq!(score_match("clear", "model", 0, true), None);
        assert_eq!(score_match("README.md", "readme", 0, true), Some(2));
    }

    #[test]
    fn the_slash_menu_lists_commands_and_then_skills() {
        let all = commands();
        let menu = |query: &str, at| command_menu(&all, query, at, true, &[]);
        let items = menu("", At::PromptStart);
        assert_eq!(labels(&items), ["/model", "/clear", "/resume", "/rename-title", "/skill:review", "/skill:release"]);
        assert_eq!((items[2].insert.as_str(), items[2].hint.as_str(), items[4].kind), ("/resume ", "[id]", ItemKind::Skill));
        // `/rename-title` holds the letters in order, so it follows as a loose match.
        assert_eq!(labels(&menu("rel", At::PromptStart)), ["/skill:release", "/rename-title"]);
        assert_eq!(labels(&menu("review", At::PromptStart)), ["/skill:review"]);
        assert_eq!(labels(&menu("", At::Prose)), ["/skill:review", "/skill:release"]);
        assert_eq!(labels(&menu("", At::LineStart)), ["/model", "/skill:review", "/skill:release"]);
        assert!(menu("cl", At::Prose).is_empty());
        assert_eq!(command_menu(&all, "", At::PromptStart, false, &[]).len(), 4);
        assert_eq!(command_menu(&all, "", At::PromptStart, true, &strings(&["review"])).len(), 5);
    }

    #[test]
    fn a_name_ranks_before_a_description_and_a_command_before_a_skill() {
        let set = [command("skill:re", "x", ""), command("re", "x", ""), command("clear", "re", ""), command("rename-title", "x", "")];
        assert_eq!(labels(&command_menu(&set, "re", At::PromptStart, true, &[])), ["/re", "/skill:re", "/rename-title", "/clear"]);
    }

    #[test]
    fn the_skill_menu_writes_the_command_and_the_expander_nothing() {
        let all = commands();
        let items = skill_menu(&all, "", &[], false);
        assert_eq!((labels(&items), items[0].insert.as_str()), (vec!["$review", "$release"], "/skill:review "));
        assert_eq!(labels(&skill_menu(&all, "rel", &[], false)), ["$release"]);
        assert_eq!(labels(&skill_menu(&all, "", &strings(&["review"]), false)), ["$release"]);
        let items = skill_menu(&all, "", &[], true);
        assert_eq!((labels(&items), items[0].kind, items[0].insert.as_str()), (vec![":review", ":release"], ItemKind::Expand, ""));
    }

    #[test]
    fn skills_that_differ_in_case_are_one_row() {
        let set = [command("skill:Review", "a", FX_SKILL), command("skill:review", "b", FX_SKILL)];
        assert_eq!(labels(&skill_menu(&set, "", &[], false)), ["$Review"]);
        assert_eq!(labels(&skill_menu(&set, "review", &[], false)), ["$review"]);
        assert!(command_menu(&set, "", At::PromptStart, true, &[]).is_empty());
    }

    #[test]
    fn a_file_row_is_its_name_with_the_folder_beside_it() {
        let files = MentionSources { files: strings(&["src/main.rs", "src/ui/main_menu.rs", "README.md", "docs/my notes.md"]), ..MentionSources::default() };
        let readme = &mention_menu(&files, "readme", "", 100)[0];
        assert_eq!((readme.label.as_str(), readme.description.as_str(), readme.name.as_deref(), readme.insert.as_str()), ("README.md", "", None, "@README.md "));
        let main = &mention_menu(&files, "main.rs", "", 100)[0];
        assert_eq!((main.label.as_str(), main.description.as_str(), main.name.as_deref()), ("main.rs", "src", Some("src/main.rs")));
        assert_eq!(mention_menu(&files, "my", "", 100)[0].insert, "@docs/my notes.md ");
        let folders = MentionSources { files: strings(&["main/other.rs", "src/main.rs", "src/remain.rs", "src/ui/"]), ..MentionSources::default() };
        assert_eq!(labels(&mention_menu(&folders, "main", "", 100)), ["main.rs", "remain.rs", "other.rs"]);
        assert_eq!(mention_menu(&folders, "ui", "", 100)[0].label, "ui/");
        assert_eq!(mention_menu(&folders, "", "", 2).len(), 2);
    }

    #[test]
    fn everything_else_comes_before_the_files_each_under_its_heading() {
        let sources = MentionSources {
            files: strings(&["notes.md"]),
            side_chats: vec![named("b-side", "Why does it fail", "ade://session/b-side ")],
            sessions: vec![named("s-1", "Fix the main menu", ""), named("b-side", "Why does it fail", ""), named("s-2", "Release notes", "")],
            projects: vec![named("/work/agent", "agent", "")],
            models: vec![named("opus", "Opus", "")],
            environments: vec![(named("studio", "Studio", ""), false)],
            bots: vec![named("a", "Ana", "Reviews changes")],
        };
        let items = mention_menu(&sources, "", "s-1", 100);
        let groups: Vec<_> = items.iter().filter_map(|item| item.group).collect();
        assert_eq!(groups, ["Bots", "Side chats", "Threads", "Machines", "Models", "Projects", "Files"]);
        let inserts: Vec<_> = items.iter().map(|item| item.insert.as_str()).collect();
        assert_eq!(inserts, ["@Ana ", "ade://session/b-side ", "@thread:s-2 ", "@studio ", "@opus ", "/work/agent ", "@notes.md "]);
        assert!(items[3].disabled && items[3].description == "Offline");
        assert_eq!(labels(&mention_menu(&sources, "release", "", 100)), ["Release notes"]);
        assert_eq!(labels(&mention_menu(&sources, "review", "", 100)), ["Ana"]);
        assert!(mention_menu(&sources, "zzz", "", 100).is_empty());
    }

    #[test]
    fn a_folder_opens_to_its_own_children() {
        let files = strings(&["garden/Pears.md", "garden/trees/oak.md", "garden/trees/pine.md", "garden/.notes", ".git/", "tools/Pears.md"]);
        let rows = |query: &str| {
            let sources = MentionSources { files: mention_paths(&files, query), ..MentionSources::default() };
            mention_menu(&sources, query, "", 100)
        };
        let values = |query: &str| {
            let mut values: Vec<_> = rows(query).into_iter().map(|item| item.value).collect();
            values.sort();
            values
        };
        assert_eq!(rows("GARDEN")[0].insert, "@garden/");
        assert_eq!(values("garden/"), ["garden/.notes", "garden/Pears.md", "garden/trees/"]);
        assert_eq!(values("pea"), ["garden/Pears.md", "tools/Pears.md"]);
        assert!(rows("git").is_empty());
        assert_eq!(rows(".git")[0].insert, "@.git/");
        assert_eq!(rows("NOTES")[0].insert, "@garden/.notes ");
    }

    #[test]
    fn linked_pull_requests_come_first() {
        let pulls = |list: &[(u64, &str)]| list.iter().map(|(number, title)| (*number, title.to_string())).collect::<Vec<_>>();
        let rows = pulls(&[(8, "Menu"), (12, "Fix the menu"), (7, "Queue pause"), (120, "Docs")]);
        let items = pull_request_menu(&rows, &pulls(&[(3, "A new menu"), (12, "Old title")]), "menu");
        assert_eq!(labels(&items), ["#3", "#12", "#8"]);
        assert_eq!((items[1].description.as_str(), items[1].hint.as_str(), items[2].hint.as_str()), ("Fix the menu", "Linked", ""));
        assert_eq!(labels(&pull_request_menu(&rows, &[], "12")), ["#12", "#120"]);
        let many: Vec<_> = (1..=30).map(|number| (number, format!("PR {number}"))).collect();
        assert_eq!(pull_request_menu(&many, &[], "").len(), 12);
    }

    #[test]
    fn a_skill_expands_without_its_header() {
        assert_eq!(strip_frontmatter("---\r\nname: review\r\n---\r\n\r\n# Review\n\nDo it.\n"), "# Review\n\nDo it.");
        assert_eq!(strip_frontmatter("\n# Review\n"), "# Review");
        assert_eq!(strip_frontmatter("---\nname: review\n# Review"), "");
    }

    #[test]
    fn arguments_are_those_of_an_offered_command() {
        let offered = ["ponytail", "mcp", "effort", "workspace"].map(|name| command(name, "", ""));
        let options = |text: &str| argument_menu(text, &offered, &strings(&["low", "high"]));
        assert_eq!(labels(&options("/ponytail ")), ["/ponytail off", "/ponytail lite", "/ponytail full", "/ponytail ultra"]);
        assert_eq!(labels(&options("/effort ")), ["/effort low", "/effort high"]);
        assert_eq!(options("/mcp import p")[0].insert, "/mcp import project ");
        for text in ["/workspace add ", "/goal ", "text /effort ", "/effort high\n"] {
            assert!(options(text).is_empty(), "{text}");
        }
        let goal = [command("goal", "", GOAL_HINT)];
        assert_eq!(labels(&argument_menu("/goal ", &goal, &[])), ["/goal pause", "/goal resume", "/goal clear"]);
    }
}
