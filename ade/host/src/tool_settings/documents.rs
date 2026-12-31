//! Settings → Skills and instructions: the Markdown files sessions load, from `~/.agents` and `~/.claude` and, once
//! it is trusted, from the project. The page names a file by its path, and only a path on this list is touched.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{files, skills};

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum AgentDocumentKind {
    Instructions,
    Skill,
    Prompt,
    Subagent,
    Memory,
}

#[derive(Clone, Debug, Serialize, specta::Type)]
pub struct AgentDocument {
    pub kind: AgentDocumentKind,
    pub name: String,
    pub description: String,
    pub path: String,
    /// From `~/.agents` or `~/.claude`, not from the project.
    pub global: bool,
    /// Not on disk yet: sessions read it once it is saved.
    pub missing: bool,
    /// Part of a plugin or of the app, whose update would write over an edit.
    pub read_only: bool,
    /// A skill in `disabled_skills`.
    pub hidden: bool,
}

#[derive(Debug, Serialize, specta::Type)]
pub struct AgentDocuments {
    pub documents: Vec<AgentDocument>,
    /// The project's files are left out until the user trusts it.
    pub untrusted: bool,
}

#[derive(Debug, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AgentDocumentChange {
    /// `expected` is the text the page read, null for a file that was missing.
    Save {
        path: String,
        expected: Option<String>,
        text: String,
    },
    Create {
        document: AgentDocumentKind,
        name: String,
        global: bool,
    },
    Delete {
        path: String,
    },
    Reveal {
        path: String,
    },
}

/// A path, whether the page offers to create it, and what the CLI does with it (`cli/src/agent/prompt.rs`).
type Place = (&'static str, bool, &'static str);

const SYSTEM: Place = (".agents/SYSTEM.md", true, "Replaces Agent's built-in system prompt.");
const APPEND: Place = (".agents/APPEND_SYSTEM.md", true, "Added after the system prompt.");
const SWARM: Place = (".agents/swarm-prompt.md", true, "Replaces the built-in rules for starting subagents.");
const GLOBAL: &[Place] = &[
    SYSTEM,
    APPEND,
    (".agents/AGENTS.md", true, "Instructions for every project."),
    (".agents/AGENTS.override.md", false, "Read in place of AGENTS.md."),
    (".claude/CLAUDE.md", true, "Instructions for every project, read by Claude Code too."),
    SWARM,
];
const PROJECT: &[Place] = &[
    ("AGENTS.md", true, "Instructions for this project."),
    ("AGENTS.override.md", false, "Read in place of AGENTS.md."),
    ("CLAUDE.md", true, "Instructions for this project, read by Claude Code too."),
    (".claude/CLAUDE.md", false, "Instructions for this project, read by Claude Code too."),
    (".claude/AGENTS.md", false, "Instructions for this project."),
    ("CLAUDE.local.md", false, "Your own instructions for this project."),
    SYSTEM,
    APPEND,
    SWARM,
];
const FOLDERS: &[(&str, AgentDocumentKind)] = &[
    (".agents/rules", AgentDocumentKind::Instructions),
    (".claude/rules", AgentDocumentKind::Instructions),
    (".agents/prompts", AgentDocumentKind::Prompt),
    (".claude/commands", AgentDocumentKind::Prompt),
    (".agents/agents", AgentDocumentKind::Subagent),
    (".claude/agents", AgentDocumentKind::Subagent),
    (".agents/memory", AgentDocumentKind::Memory),
];

pub(super) struct Scope {
    pub home: PathBuf,
    /// Set only for a trusted project.
    pub project: Option<PathBuf>,
    pub rules: skills::Rules,
}

pub(super) fn list(scope: &Scope) -> Vec<AgentDocument> {
    let mut documents = Vec::new();
    let mut bases = vec![(scope.home.clone(), true)];
    let agents_dirs = scope.project.as_deref().map(skills::project_agents_dirs).unwrap_or_default();
    bases.extend(agents_dirs.iter().filter_map(|dir| dir.parent()).filter(|base| *base != scope.home).map(|base| (base.to_path_buf(), false)));
    for (base, global) in bases {
        // A parent of the project shows what it has; new files are offered in the project's own folder.
        let offers = global || scope.project.as_ref() == Some(&base);
        for (place, offered, about) in if global { GLOBAL } else { PROJECT } {
            let path = base.join(place);
            let missing = !path.is_file();
            if missing && !(*offered && offers) {
                continue;
            }
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            documents.push(AgentDocument { missing, ..document(AgentDocumentKind::Instructions, name, (*about).into(), &path, global) });
        }
        for (folder, kind) in FOLDERS {
            let dir = base.join(folder);
            let mut paths = Vec::new();
            markdown(&dir, &mut paths, &mut HashSet::new());
            paths.sort();
            for path in paths {
                let relative = path.strip_prefix(&dir).unwrap_or(&path);
                let name = match kind {
                    AgentDocumentKind::Instructions => Path::new("rules").join(relative),
                    AgentDocumentKind::Memory => relative.to_path_buf(),
                    _ => relative.with_extension(""),
                };
                documents.push(document(*kind, name.display().to_string(), skills::description(&path), &path, global));
            }
        }
    }
    documents.extend(skill_documents(scope));
    documents
}

/// Every skill file, also one that lost a name conflict or whose broken frontmatter keeps it from loading.
fn skill_documents(scope: &Scope) -> Vec<AgentDocument> {
    let mut documents = Vec::new();
    let mut seen = HashSet::new();
    let agents = scope.home.join(".agents");
    for (dir, global) in skills::roots(&scope.home, scope.project.as_deref(), scope.project.is_some(), &scope.rules) {
        let read_only = dir.starts_with(agents.join("plugins")) || dir == agents.join("app");
        for path in skills::skill_files(&dir) {
            if !seen.insert(files::canonical(&path)) {
                continue;
            }
            let (name, about) = match skills::parse(&path, global) {
                Some(skill) => (skill.name, skill.description),
                None if path.ends_with("SKILL.md") => {
                    let folder = path.parent().and_then(Path::file_name).unwrap_or_default();
                    (folder.to_string_lossy().into_owned(), "Does not load: it needs a description between --- lines at the top.".into())
                }
                None => continue,
            };
            let hidden = scope.rules.disabled.contains(&name);
            documents.push(AgentDocument { read_only, hidden, ..document(AgentDocumentKind::Skill, name, about, &path, global) });
        }
    }
    documents.sort_by(|a, b| a.name.cmp(&b.name));
    documents
}

fn document(kind: AgentDocumentKind, name: String, description: String, path: &Path, global: bool) -> AgentDocument {
    AgentDocument { kind, name, description, path: native(path), global, missing: false, read_only: false, hidden: false }
}

/// Windows keeps the `/` of a joined ".agents/prompts", and the page compares paths as text.
fn native(path: &Path) -> String {
    path.components().collect::<PathBuf>().display().to_string()
}

fn markdown(dir: &Path, out: &mut Vec<PathBuf>, visited: &mut HashSet<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    // A link can point back at a parent directory.
    if !visited.insert(files::canonical(dir)) {
        return;
    }
    for path in entries.filter_map(|entry| Some(entry.ok()?.path())) {
        if path.is_dir() {
            markdown(&path, out, visited);
        } else if path.extension().is_some_and(|extension| extension == "md") {
            out.push(path);
        }
    }
}

fn find(scope: &Scope, path: &str) -> Result<AgentDocument, String> {
    list(scope).into_iter().find(|document| document.path == path).ok_or_else(|| format!("{path} is not on the list any more."))
}

/// The file's text, nothing for one that is not created yet.
pub(super) fn text(scope: &Scope, path: &str) -> Result<Option<String>, String> {
    if find(scope, path)?.missing {
        return Ok(None);
    }
    let file = std::fs::File::open(path).map_err(|error| format!("Cannot open {path}: {error}"))?;
    crate::files::read_editor_text(&file, path).map(Some)
}

/// Makes the change and returns the path of its file.
pub(super) fn change(scope: &Scope, change: AgentDocumentChange) -> Result<String, String> {
    match change {
        AgentDocumentChange::Save { path, expected, text } => {
            editable(scope, &path)?;
            // Written through a link: AGENTS.md is often one to CLAUDE.md, and a rename would replace it.
            write(&files::canonical(Path::new(&path)), expected.as_deref(), &text)?;
            Ok(path)
        }
        AgentDocumentChange::Create { document, name, global } => create(scope, document, &name, global),
        AgentDocumentChange::Delete { path } => {
            delete(&editable(scope, &path)?)?;
            Ok(path)
        }
        AgentDocumentChange::Reveal { path } => {
            find(scope, &path)?;
            crate::media::open_target(path.as_ref(), true)?;
            Ok(path)
        }
    }
}

fn editable(scope: &Scope, path: &str) -> Result<AgentDocument, String> {
    let document = find(scope, path)?;
    if document.read_only {
        return Err(format!("{path} belongs to a plugin or to the app, whose update would write over your change."));
    }
    Ok(document)
}

fn write(file: &Path, expected: Option<&str>, text: &str) -> Result<(), String> {
    let parent = file.parent().ok_or_else(|| format!("{} has no folder.", file.display()))?;
    std::fs::create_dir_all(parent).map_err(|error| format!("Cannot create {}: {error}", parent.display()))?;
    crate::files::write_editor_text(file, &file.display().to_string(), expected, text)
}

fn create(scope: &Scope, kind: AgentDocumentKind, name: &str, global: bool) -> Result<String, String> {
    let valid = !name.is_empty() && name.len() <= 64 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !valid {
        return Err("Use up to 64 letters, digits, - and _ in the name.".into());
    }
    let base = if global { &scope.home } else { scope.project.as_ref().ok_or("Trust the project first.")? };
    let claude = scope.rules.context_source == ".claude";
    let dir = base.join(if claude { ".claude" } else { ".agents" });
    let (path, text) = match kind {
        AgentDocumentKind::Skill => (dir.join("skills").join(name).join("SKILL.md"), format!("---\nname: {name}\ndescription: Describe what {name} does and when to use it\n---\n\n# {name}\n")),
        AgentDocumentKind::Prompt => (dir.join(if claude { "commands" } else { "prompts" }).join(format!("{name}.md")), format!("---\ndescription: Describe what {name} asks for\n---\n\n")),
        // The template of the CLI's `/agents new`.
        AgentDocumentKind::Subagent => (
            dir.join("agents").join(format!("{name}.md")),
            format!("---\nname: {name}\ndescription: Describe when the main agent should delegate to {name}\ntools: Read, Grep\nmodel: inherit\n---\n\nYou are the {name} subagent.\n"),
        ),
        AgentDocumentKind::Instructions | AgentDocumentKind::Memory => return Err("Only a skill, a prompt or a subagent can be added by name.".into()),
    };
    if path.exists() {
        return Err(format!("{} already exists.", path.display()));
    }
    write(&path, None, &text)?;
    Ok(path.display().to_string())
}

fn delete(document: &AgentDocument) -> Result<(), String> {
    let path = Path::new(&document.path);
    let failed = |error| format!("Cannot delete {}: {error}", path.display());
    if document.kind != AgentDocumentKind::Skill {
        return std::fs::remove_file(path).map_err(failed);
    }
    forget_source(path, &document.name)?;
    match path.parent() {
        // A SKILL.md right in `skills` stands beside every other skill.
        Some(folder) if path.ends_with("SKILL.md") && !folder.ends_with("skills") => std::fs::remove_dir_all(folder).map_err(failed),
        _ => std::fs::remove_file(path).map_err(failed),
    }
}

/// `npx skills update` installs again what its lock file still lists.
fn forget_source(path: &Path, name: &str) -> Result<(), String> {
    let Some(root) = path.ancestors().find(|dir| dir.ends_with("skills")).and_then(Path::parent) else { return Ok(()) };
    let lock = root.join(".skill-lock.json");
    if files::read(&lock)?["skills"].get(name).is_none() {
        return Ok(());
    }
    files::update(&lock, files::Kind::Project, |lock| {
        if let Some(skills) = lock.get_mut("skills").and_then(serde_json::Value::as_object_mut) {
            skills.remove(name);
        }
        Ok(())
    })
}

/// The scope of the page, and whether its project was left out as untrusted.
fn scope(project: Option<&str>) -> Result<(Scope, bool), String> {
    let home = super::home()?;
    let project = super::project_dir(project)?;
    let settings = files::read(&super::settings_path(&home))?;
    let untrusted = project.as_deref().is_some_and(|dir| !super::trusted(&home, dir));
    Ok((Scope { home, project: project.filter(|_| !untrusted), rules: skills::Rules::of(&settings) }, untrusted))
}

#[tauri::command]
pub async fn agent_documents(project: Option<String>) -> Result<AgentDocuments, String> {
    super::blocking("Reading the files", move || {
        let (scope, untrusted) = scope(project.as_deref())?;
        Ok(AgentDocuments { documents: list(&scope), untrusted })
    })
    .await
}

#[tauri::command]
pub async fn agent_document_text(project: Option<String>, path: String) -> Result<Option<String>, String> {
    super::blocking("Reading the file", move || text(&scope(project.as_deref())?.0, &path)).await
}

#[tauri::command]
pub async fn agent_document_change(project: Option<String>, change: AgentDocumentChange) -> Result<String, String> {
    super::blocking("Changing the file", move || self::change(&scope(project.as_deref())?.0, change)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn setup() -> (tempfile::TempDir, Scope) {
        let temp = tempfile::tempdir().unwrap();
        let root = files::canonical(temp.path());
        let (home, project) = (root.join("home"), root.join("home/work/repo"));
        std::fs::create_dir_all(home.join(".agents")).unwrap();
        std::fs::create_dir_all(project.join(".git")).unwrap();
        (temp, Scope { home, project: Some(project), rules: skills::Rules::of(&serde_json::json!({"disabled_skills": ["off"]})) })
    }

    fn skill(name: &str) -> String {
        format!("---\nname: {name}\ndescription: Does {name}\n---\n")
    }

    fn save(scope: &Scope, path: &Path, expected: Option<&str>, text: &str) -> Result<String, String> {
        change(scope, AgentDocumentChange::Save { path: native(path), expected: expected.map(String::from), text: text.into() })
    }

    fn remove(scope: &Scope, path: &Path) -> Result<String, String> {
        change(scope, AgentDocumentChange::Delete { path: native(path) })
    }

    #[test]
    fn the_list_has_every_kind_and_the_project_only_while_it_is_trusted() {
        let (_temp, mut scope) = setup();
        let (agents, project) = (scope.home.join(".agents"), scope.project.clone().unwrap());
        put(&agents.join("SYSTEM.md"), "system");
        put(&agents.join("prompts/review.md"), "---\ndescription: Reviews\n---\n");
        put(&agents.join("agents/scout.md"), "scout");
        put(&agents.join("memory/MEMORY.md"), "memory");
        put(&agents.join("skills/off/SKILL.md"), &skill("off"));
        put(&agents.join("skills/broken/SKILL.md"), "no frontmatter");
        put(&agents.join("plugins/tools/skills/packed/SKILL.md"), &skill("packed"));
        put(&project.join("AGENTS.md"), "project");
        put(&project.join(".agents/skills/off/SKILL.md"), &skill("off"));

        let documents = list(&scope);
        let find = |name: &str, global: bool| documents.iter().find(|row| row.name == name && row.global == global).unwrap();
        assert!(!find("SYSTEM.md", true).missing);
        assert!(find("APPEND_SYSTEM.md", true).missing);
        assert_eq!((find("review", true).kind, find("review", true).description.as_str()), (AgentDocumentKind::Prompt, "Reviews"));
        assert_eq!(find("scout", true).kind, AgentDocumentKind::Subagent);
        assert_eq!(find("MEMORY.md", true).kind, AgentDocumentKind::Memory);
        assert!(find("off", true).hidden, "the skill the project's one wins over is listed too");
        assert!(find("off", false).hidden);
        assert!(find("broken", true).description.starts_with("Does not load"));
        assert!(find("tools:packed", true).read_only);
        assert!(!find("AGENTS.md", false).missing);

        scope.project = None;
        assert!(list(&scope).iter().all(|row| row.global));
        assert!(text(&scope, &project.join("AGENTS.md").display().to_string()).is_err());
    }

    #[test]
    fn a_save_keeps_a_newer_file_and_reaches_only_the_list() {
        let (_temp, scope) = setup();
        let agents = scope.home.join(".agents");
        let system = agents.join("SYSTEM.md");
        assert_eq!(text(&scope, &system.display().to_string()).unwrap(), None);
        save(&scope, &system, None, "one").unwrap();
        assert!(save(&scope, &system, None, "two").is_err(), "the file was created meanwhile");
        assert!(save(&scope, &system, Some("zero"), "two").is_err(), "the file changed meanwhile");
        assert_eq!(text(&scope, &system.display().to_string()).unwrap().as_deref(), Some("one"));

        let settings = agents.join("settings.json");
        put(&settings, "{}");
        assert!(save(&scope, &settings, Some("{}"), "x").is_err());
        assert!(save(&scope, &agents.join("skills/../settings.json"), Some("{}"), "x").is_err());
        let packed = agents.join("plugins/tools/skills/packed/SKILL.md");
        put(&packed, &skill("packed"));
        assert!(save(&scope, &packed, Some(&skill("packed")), "x").is_err());
        assert!(remove(&scope, &packed).is_err());
        assert!(packed.is_file());
    }

    #[cfg(unix)]
    #[test]
    fn a_save_writes_through_a_link() {
        let (_temp, scope) = setup();
        let project = scope.project.clone().unwrap();
        put(&project.join("CLAUDE.md"), "one");
        std::os::unix::fs::symlink("CLAUDE.md", project.join("AGENTS.md")).unwrap();
        save(&scope, &project.join("AGENTS.md"), Some("one"), "two").unwrap();
        assert!(project.join("AGENTS.md").is_symlink());
        assert_eq!(std::fs::read_to_string(project.join("CLAUDE.md")).unwrap(), "two");
    }

    #[test]
    fn what_is_created_is_listed_and_deleting_a_skill_leaves_the_others() {
        let (_temp, scope) = setup();
        let agents = scope.home.join(".agents");
        let create = |document, name: &str, global| change(&scope, AgentDocumentChange::Create { document, name: name.into(), global });
        for (kind, global) in [(AgentDocumentKind::Skill, true), (AgentDocumentKind::Prompt, false), (AgentDocumentKind::Subagent, true)] {
            let path = create(kind, "fresh", global).unwrap();
            assert!(list(&scope).iter().any(|row| row.path == path && row.name == "fresh" && row.kind == kind && row.global == global));
            assert!(create(kind, "fresh", global).is_err());
        }
        assert!(create(AgentDocumentKind::Skill, "../out", true).is_err());

        let fresh = agents.join("skills/fresh/SKILL.md");
        put(&agents.join("skills/fresh/scripts/run.sh"), "run");
        put(&agents.join("skills/kept/SKILL.md"), &skill("kept"));
        let lock = agents.join(".skill-lock.json");
        put(&lock, r#"{"version": 3, "skills": {"fresh": {"source": "a/b"}, "kept": {"source": "a/b"}}}"#);
        remove(&scope, &fresh).unwrap();
        assert!(!agents.join("skills/fresh").exists());
        assert_eq!(files::read(&lock).unwrap(), serde_json::json!({"version": 3, "skills": {"kept": {"source": "a/b"}}}));

        let top = agents.join("skills/SKILL.md");
        put(&top, &skill("top"));
        remove(&scope, &top).unwrap();
        assert!(agents.join("skills/kept/SKILL.md").is_file());
    }
}
