//! Skills and skill profiles as the Agent CLI loads them (`cli/src/agent/prompt.rs::load_skills` and the profile rules
//! of `cli/src/settings.rs`): `skills` under `~/.agents` and `~/.claude`, and under each `.agents`/`.claude` from the
//! project up to its git root once the project is trusted. A project file cannot hide a skill: `disabled_skills` and
//! the profiles are global-only keys in the CLI, so the page writes them to `~/.agents/settings.json` alone.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::files;

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct SkillRow {
    pub name: String,
    pub description: String,
    pub path: String,
    /// From `~/.agents` or `~/.claude`, not from the project.
    pub global: bool,
    /// The `owner/repo` `npx skills` installed it from.
    pub source: Option<String>,
    /// False for `disable-model-invocation: true`: only `/skill:name` loads it.
    pub model_invocable: bool,
    /// The same-named skill on the other side this one wins over.
    pub shadows: Option<String>,
    /// In `disabled_skills`.
    pub disabled: bool,
    /// Whether a session loads it, profiles considered.
    pub enabled: bool,
    /// The profiles that hold it, by name or by its repo.
    pub profiles: Vec<String>,
    pub argument_hint: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct ProfileRow {
    pub name: String,
    /// Skill names and `owner/repo` sources.
    pub entries: Vec<String>,
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct SkillsView {
    pub skills: Vec<SkillRow>,
    pub profiles: Vec<ProfileRow>,
    /// The repos skills came from, for profile and whole-repo switches.
    pub repos: Vec<String>,
    /// `project` or `global`: which wins when both have a skill of one name.
    pub conflict_priority: String,
    /// `both`, `.agents` or `.claude`.
    pub context_source: String,
    /// The project's own skills are listed: it is trusted.
    pub project_loaded: bool,
}

#[derive(Clone, Debug, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SkillChange {
    ToggleSkill { name: String },
    ToggleRepo { source: String },
    CreateProfile { name: String },
    RenameProfile { from: String, to: String },
    DeleteProfile { name: String },
    ToggleProfile { name: String },
    ToggleProfileSkill { profile: String, skill: String },
    ToggleProfileRepo { profile: String, source: String },
    ConflictPriority { value: String },
}

#[derive(Clone, Debug)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub path: PathBuf,
    pub model_invocable: bool,
    pub shadows: Option<PathBuf>,
    pub source: Option<String>,
    pub argument_hint: Option<String>,
    pub global: bool,
}

/// The settings the skill rules read.
pub struct Rules {
    pub disabled_plugins: Vec<String>,
    pub disabled: Vec<String>,
    pub profiles: Vec<(String, Vec<String>)>,
    pub active: Vec<String>,
    pub conflict_priority: String,
    pub context_source: String,
}

impl Rules {
    pub fn of(settings: &Value) -> Rules {
        let level = |key: &str, levels: &[&str], default: &str| settings[key].as_str().filter(|value| levels.contains(value)).unwrap_or(default).to_string();
        Rules {
            disabled_plugins: files::strings(&settings["disabled_plugins"]),
            disabled: files::strings(&settings["disabled_skills"]),
            profiles: settings["skill_profiles"].as_object().into_iter().flatten().map(|(name, entries)| (name.clone(), files::strings(entries))).collect(),
            active: files::strings(&settings["active_profiles"]),
            conflict_priority: level("conflict_priority", &["project", "global"], "project"),
            context_source: level("context_source", &["both", ".agents", ".claude"], "both"),
        }
    }

    fn agents(&self) -> bool {
        self.context_source != ".claude"
    }

    fn claude(&self) -> bool {
        self.context_source != ".agents"
    }

    fn holds(entries: &[String], skill: &Skill) -> bool {
        entries.iter().any(|entry| *entry == skill.name || skill.source.as_ref() == Some(entry))
    }

    /// The CLI's `skill_enabled`: a skill no profile holds loads unless disabled; one a profile holds loads only while
    /// one of its profiles is active.
    pub fn enabled(&self, skill: &Skill) -> bool {
        let holders: Vec<&String> = self.profiles.iter().filter(|(_, entries)| Rules::holds(entries, skill)).map(|(name, _)| name).collect();
        if holders.is_empty() {
            return !self.disabled.contains(&skill.name);
        }
        holders.iter().any(|profile| self.active.contains(profile))
    }
}

/// The git root above `dir`, or `dir` outside a repo (the CLI's `project_root`).
pub fn project_root(dir: &Path) -> PathBuf {
    let dir = files::canonical(dir);
    dir.ancestors().find(|ancestor| ancestor.join(".git").exists()).unwrap_or(&dir).to_path_buf()
}

/// The directory `/trust` records: the project root, or a linked worktree's main checkout (the CLI's `trust_root`).
pub fn trust_root(dir: &Path) -> PathBuf {
    let root = project_root(dir);
    main_checkout(&root).unwrap_or(root)
}

fn main_checkout(root: &Path) -> Option<PathBuf> {
    let dot_git = root.join(".git");
    let link = std::fs::read_to_string(&dot_git).ok()?;
    let admin = files::canonical(&root.join(link.trim().strip_prefix("gitdir:")?.trim()));
    // The back-link sits in the main checkout's .git, which a planted `.git` file cannot write.
    let back = std::fs::read_to_string(admin.join("gitdir")).ok()?;
    if files::canonical(&admin.join(back.trim())) != dot_git {
        return None;
    }
    let worktrees = admin.parent()?;
    let git_dir = worktrees.parent()?;
    if worktrees.file_name()? != "worktrees" || git_dir.file_name()? != ".git" {
        return None;
    }
    git_dir.parent().map(Path::to_path_buf)
}

pub fn is_trusted(trusted: &[String], dir: &Path) -> bool {
    trusted.contains(&trust_root(dir).display().to_string())
}

/// `.agents` in `dir` and its parents up to the git root, nearest first (the CLI's `project_agents_dirs`).
pub fn project_agents_dirs(dir: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for ancestor in dir.ancestors() {
        dirs.push(ancestor.join(".agents"));
        if ancestor.join(".git").exists() {
            break;
        }
    }
    dirs
}

/// What trusting the project would load, the CLI's `untrusted_files`: only files that exist.
pub fn untrusted_files(home: &Path, dir: &Path, rules: &Rules) -> Vec<String> {
    let names = ["SYSTEM.md", "APPEND_SYSTEM.md", "skills", "prompts", "swarm-prompt.md", "edit-hooks.json", "workflows", "settings.json", "settings.local.json"];
    let global = home.join(".agents");
    let mut out = Vec::new();
    for agents in project_agents_dirs(dir).into_iter().filter(|agents| *agents != global) {
        let claude = agents.with_file_name(".claude");
        let native = names.iter().filter(|name| **name != "skills" || rules.agents()).map(|name| agents.join(name));
        let extensions = ["skills", "commands"].into_iter().filter(|name| *name != "skills" || rules.claude()).map(|name| claude.join(name));
        out.extend(native.chain(extensions).filter(|path| path.exists()).map(|path| path.display().to_string()));
    }
    out
}

/// Skill directories in the order they win a name conflict, each flagged global (the CLI's `agents_dirs`).
fn skill_dirs(home: &Path, project: Option<&Path>, trusted: bool, rules: &Rules) -> Vec<(PathBuf, bool)> {
    let layouts = |dir: PathBuf, global: bool| {
        let mut out = Vec::new();
        if rules.agents() {
            out.push((dir.clone(), global));
        }
        if rules.claude() {
            out.push((dir.with_file_name(".claude"), global));
        }
        out
    };
    let agent_dir = home.join(".agents");
    let global = layouts(agent_dir.clone(), true);
    let project: Vec<(PathBuf, bool)> = match project.filter(|_| trusted) {
        Some(dir) => project_agents_dirs(dir).into_iter().filter(|dir| *dir != agent_dir).flat_map(|dir| layouts(dir, false)).collect(),
        None => Vec::new(),
    };
    if rules.conflict_priority == "global" { global.into_iter().chain(project).collect() } else { project.into_iter().chain(global).collect() }
}

/// The folders whose `skills` load, in the order they win a name conflict, each flagged global.
pub fn roots(home: &Path, project: Option<&Path>, trusted: bool, rules: &Rules) -> Vec<(PathBuf, bool)> {
    let mut roots = skill_dirs(home, project, trusted, rules);
    if rules.agents() {
        let plugins = home.join(".agents/plugins");
        let mut names: Vec<_> = std::fs::read_dir(&plugins)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().is_dir())
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|name| super::plugins::check_name(name).is_ok() && !rules.disabled_plugins.contains(name))
            .collect();
        names.sort();
        roots.extend(names.into_iter().map(|name| (plugins.join(name), true)));
        roots.push((home.join(".agents/app"), true));
    }
    roots
}

pub fn skill_files(dir: &Path) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    collect(&dir.join("skills"), true, &mut paths, &mut HashSet::new());
    paths
}

/// Every skill a session could load, disabled ones too, the winner of each name first.
pub fn load(home: &Path, project: Option<&Path>, trusted: bool, rules: &Rules) -> Vec<Skill> {
    let mut found: Vec<Skill> = Vec::new();
    let mut seen = HashSet::new();
    for (dir, global) in roots(home, project, trusted, rules) {
        let sources = sources(&dir);
        for path in skill_files(&dir) {
            if !seen.insert(files::canonical(&path)) {
                continue;
            }
            let Some(mut skill) = parse(&path, global) else { continue };
            skill.source = sources.get(&skill.name).cloned();
            match found.iter_mut().find(|winner| winner.name == skill.name) {
                Some(winner) if winner.global != global => _ = winner.shadows.get_or_insert(skill.path),
                Some(_) => {}
                None => found.push(skill),
            }
        }
    }
    found
}

fn sources(agents_dir: &Path) -> HashMap<String, String> {
    let Ok(text) = std::fs::read_to_string(agents_dir.join(".skill-lock.json")) else { return HashMap::new() };
    let Ok(lock) = serde_json::from_str::<Value>(&text) else { return HashMap::new() };
    lock["skills"].as_object().into_iter().flatten().filter_map(|(name, entry)| Some((name.clone(), entry["source"].as_str()?.to_string()))).collect()
}

fn collect(dir: &Path, root: bool, out: &mut Vec<PathBuf>, visited: &mut HashSet<PathBuf>) {
    let Ok(real) = ade_core::workspace::canonicalize(dir) else { return };
    if !visited.insert(real) {
        return;
    }
    let skill = dir.join("SKILL.md");
    let in_skill = skill.is_file();
    if in_skill {
        out.push(skill);
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<PathBuf> = entries.filter_map(|entry| entry.ok()).map(|entry| entry.path()).collect();
    entries.sort();
    for path in entries {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if name.starts_with('.') || name == "node_modules" {
            continue;
        }
        if path.is_dir() && (!in_skill || path.join("SKILL.md").is_file()) {
            collect(&path, false, out, visited);
        } else if root && !in_skill && name.ends_with(".md") {
            out.push(path);
        }
    }
}

/// The CLI's `parse_skill`: a frontmatter with a description; a `SKILL.md` inside another skill is `parent:child`.
pub fn parse(path: &Path, global: bool) -> Option<Skill> {
    let text = std::fs::read_to_string(path).ok()?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let fields = frontmatter(text)?;
    let field = |key: &str| fields.iter().find(|(k, _)| k == key).map(|(_, value)| value.clone());
    let description = field("description").filter(|d| !d.trim().is_empty())?;
    let dir = path.parent()?;
    let mut name = field("name").filter(|n| !n.is_empty()).unwrap_or_else(|| dir.file_name().unwrap_or_default().to_string_lossy().into_owned());
    if path.file_name().is_some_and(|file| file == "SKILL.md")
        && let Some(parent) = dir.parent().map(|parent| parent.join("SKILL.md")).filter(|parent| parent.is_file()).and_then(|parent| parse(&parent, global))
    {
        name = format!("{}:{name}", parent.name);
    } else if let Some(root) = dir.ancestors().find(|p| p.file_name().is_some_and(|n| n == "skills")) {
        // Group folders have no SKILL.md. Keep their namespace visible in the list and at invocation time.
        let mut parts = Vec::new();
        if let Some(plugin) = root.parent().filter(|p| p.parent().is_some_and(|d| d.ends_with("plugins"))) {
            parts.push(plugin.file_name()?.to_str()?);
        }
        if let Some(scope) = dir.parent().and_then(|d| d.strip_prefix(root).ok()) {
            parts.extend(scope.iter().filter_map(|part| part.to_str()));
        }
        if !parts.is_empty() {
            name = format!("{}:{name}", parts.join(":"));
        }
    }
    let arguments: Vec<String> = field("arguments").unwrap_or_default().split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|n| !n.is_empty()).map(String::from).collect();
    let argument_hint = field("argument-hint").filter(|h| !h.is_empty()).or_else(|| (!arguments.is_empty()).then(|| arguments.iter().map(|a| format!("[{a}]")).collect::<Vec<_>>().join(" ")));
    Some(Skill { name, description, path: path.to_path_buf(), model_invocable: field("disable-model-invocation").as_deref() != Some("true"), shadows: None, source: None, argument_hint, global })
}

/// The `description` in the frontmatter of a prompt, a subagent or a note; empty without one.
pub fn description(path: &Path) -> String {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let fields = frontmatter(text.strip_prefix('\u{feff}').unwrap_or(&text)).unwrap_or_default();
    fields.into_iter().find(|(key, _)| key == "description").map(|(_, value)| value).unwrap_or_default()
}

fn frontmatter(text: &str) -> Option<Vec<(String, String)>> {
    let (first, body) = text.split_once('\n')?;
    if first.trim_end() != "---" {
        return None;
    }
    let mut fields: Vec<(String, String)> = Vec::new();
    for line in body.lines() {
        let line = line.trim_end_matches('\r');
        if line.trim_end() == "---" {
            return Some(fields);
        }
        if line.starts_with([' ', '\t']) || line.is_empty() {
            if let Some((_, value)) = fields.last_mut() {
                if !value.is_empty() {
                    value.push(' ');
                }
                value.push_str(line.trim());
            }
            continue;
        }
        let Some((key, value)) = line.split_once(':') else { continue };
        let value = value.trim();
        let value = if value.starts_with(['>', '|']) { "" } else { value };
        let value = match value.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
            Some(quoted) => quoted.replace("\\\"", "\"").replace("\\\\", "\\"),
            None => value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')).map_or(value.to_string(), |quoted| quoted.replace("''", "'")),
        };
        fields.push((key.trim().to_string(), value));
    }
    None
}

pub fn view(skills: &[Skill], rules: &Rules, project_loaded: bool) -> SkillsView {
    let mut repos: Vec<String> = skills.iter().filter_map(|skill| skill.source.clone()).collect();
    repos.sort();
    repos.dedup();
    SkillsView {
        skills: skills
            .iter()
            .map(|skill| SkillRow {
                name: skill.name.clone(),
                description: skill.description.split_whitespace().collect::<Vec<_>>().join(" "),
                path: skill.path.display().to_string(),
                global: skill.global,
                source: skill.source.clone(),
                model_invocable: skill.model_invocable,
                shadows: skill.shadows.as_ref().map(|path| path.display().to_string()),
                disabled: rules.disabled.contains(&skill.name),
                enabled: rules.enabled(skill),
                profiles: rules.profiles.iter().filter(|(_, entries)| Rules::holds(entries, skill)).map(|(name, _)| name.clone()).collect(),
                argument_hint: skill.argument_hint.clone(),
            })
            .collect(),
        profiles: rules.profiles.iter().map(|(name, entries)| ProfileRow { name: name.clone(), entries: entries.clone(), active: rules.active.contains(name) }).collect(),
        repos,
        conflict_priority: rules.conflict_priority.clone(),
        context_source: rules.context_source.clone(),
        project_loaded,
    }
}

/// A profile name `/profile:<name>` can type: letters, digits, `-` and `_`.
fn check_profile(name: &str) -> Result<(), String> {
    let valid = !name.is_empty() && name.len() <= 40 && name.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_');
    if valid { Ok(()) } else { Err(format!("\"{name}\" is not a profile name: use letters, digits, - and _, as /profile:<name> takes it.")) }
}

fn list_mut<'a>(settings: &'a mut Map<String, Value>, key: &str) -> &'a mut Vec<Value> {
    let value = settings.entry(key).or_insert_with(|| Value::Array(Vec::new()));
    if !value.is_array() {
        *value = Value::Array(Vec::new());
    }
    value.as_array_mut().expect("made an array")
}

fn profiles_mut(settings: &mut Map<String, Value>) -> &mut Map<String, Value> {
    let value = settings.entry("skill_profiles").or_insert_with(|| Value::Object(Map::new()));
    if !value.is_object() {
        *value = Value::Object(Map::new());
    }
    value.as_object_mut().expect("made an object")
}

fn entries_mut<'a>(settings: &'a mut Map<String, Value>, profile: &str) -> &'a mut Vec<Value> {
    let entries = profiles_mut(settings).entry(profile).or_insert_with(|| Value::Array(Vec::new()));
    if !entries.is_array() {
        *entries = Value::Array(Vec::new());
    }
    entries.as_array_mut().expect("made an array")
}

fn has(list: &[Value], text: &str) -> bool {
    list.iter().any(|item| item.as_str() == Some(text))
}

/// Applies `change` to the settings object, with the CLI's rules for profiles and repos. `skills` is what the page
/// listed, so repo entries can be swapped for names.
pub fn apply(settings: &mut Map<String, Value>, change: &SkillChange, skills: &[Skill]) -> Result<(), String> {
    match change {
        SkillChange::ToggleSkill { name } => {
            let disabled = list_mut(settings, "disabled_skills");
            if has(disabled, name) {
                disabled.retain(|item| item.as_str() != Some(name));
            } else {
                disabled.push(Value::from(name.as_str()));
            }
        }
        SkillChange::ToggleRepo { source } => {
            let names: Vec<&String> = skills.iter().filter(|skill| skill.source.as_deref() == Some(source)).map(|skill| &skill.name).collect();
            if names.is_empty() {
                return Err(format!("No skill came from {source}. Reload the page."));
            }
            let disabled = list_mut(settings, "disabled_skills");
            let all_disabled = names.iter().all(|name| has(disabled, name));
            disabled.retain(|item| !names.iter().any(|name| item.as_str() == Some(name.as_str())));
            if !all_disabled {
                disabled.extend(names.into_iter().map(|name| Value::from(name.as_str())));
            }
        }
        SkillChange::CreateProfile { name } => {
            check_profile(name)?;
            if profiles_mut(settings).contains_key(name) {
                return Err(format!("A profile named {name} already exists."));
            }
            profiles_mut(settings).insert(name.clone(), Value::Array(Vec::new()));
        }
        SkillChange::RenameProfile { from, to } => {
            check_profile(to)?;
            if from == to {
                return Ok(());
            }
            let profiles = profiles_mut(settings);
            if profiles.contains_key(to) {
                return Err(format!("A profile named {to} already exists."));
            }
            let Some(entries) = profiles.get(from).cloned() else { return Err(format!("No profile is named {from}. Reload the page.")) };
            // Rebuilt so the profile keeps its place in the file.
            *profiles = std::mem::take(profiles).into_iter().map(|(key, value)| if key == *from { (to.clone(), entries.clone()) } else { (key, value) }).collect();
            for active in list_mut(settings, "active_profiles").iter_mut() {
                if active.as_str() == Some(from) {
                    *active = Value::from(to.as_str());
                }
            }
        }
        SkillChange::DeleteProfile { name } => {
            profiles_mut(settings).remove(name);
            list_mut(settings, "active_profiles").retain(|item| item.as_str() != Some(name));
        }
        SkillChange::ToggleProfile { name } => {
            if !profiles_mut(settings).contains_key(name) {
                return Err(format!("No profile is named {name}. Reload the page."));
            }
            let active = list_mut(settings, "active_profiles");
            if has(active, name) {
                active.retain(|item| item.as_str() != Some(name));
            } else {
                active.push(Value::from(name.as_str()));
            }
        }
        SkillChange::ToggleProfileSkill { profile, skill } => {
            let found = skills.iter().find(|candidate| candidate.name == *skill).ok_or_else(|| format!("No skill is named {skill}. Reload the page."))?;
            let entries = entries_mut(settings, profile);
            // Taking out a skill its repo brought in swaps the repo entry for the names of the repo's other skills.
            if let Some(source) = found.source.as_ref().filter(|source| has(entries, source)) {
                entries.retain(|entry| entry.as_str() != Some(source) && entry.as_str() != Some(skill));
                for other in skills.iter().filter(|other| other.source.as_ref() == Some(source) && other.name != *skill) {
                    if !has(entries, &other.name) {
                        entries.push(Value::from(other.name.as_str()));
                    }
                }
            } else if has(entries, skill) {
                entries.retain(|entry| entry.as_str() != Some(skill));
            } else {
                entries.push(Value::from(skill.as_str()));
            }
        }
        SkillChange::ToggleProfileRepo { profile, source } => {
            let entries = entries_mut(settings, profile);
            if has(entries, source) {
                entries.retain(|entry| entry.as_str() != Some(source));
            } else {
                // Adding a repo drops the names of its skills, which the repo entry now covers.
                entries.retain(|entry| !skills.iter().any(|skill| entry.as_str() == Some(skill.name.as_str()) && skill.source.as_deref() == Some(source)));
                entries.push(Value::from(source.as_str()));
            }
        }
        SkillChange::ConflictPriority { value } => {
            if value != "project" && value != "global" {
                return Err("Choose project or global.".into());
            }
            settings.insert("conflict_priority".into(), Value::from(value.as_str()));
        }
    }
    Ok(())
}
