mod imports;
pub mod rules;
pub(crate) use imports::clean;
pub use imports::imported;

use crate::settings::ContextSource;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceStatus {
    Loaded,
    Imported,
    Pending,
    Excluded,
    Unreadable,
    Missing,
    Nested,
    Manual,
    Available,
    DepthLimit,
    SizeLimit,
    Cycle,
    Duplicate,
}

impl SourceStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Loaded => "loaded",
            Self::Imported => "imported",
            Self::Pending => "needs approval",
            Self::Excluded => "excluded",
            Self::Unreadable => "unreadable",
            Self::Missing => "missing",
            Self::Nested => "nested",
            Self::Manual => "manual read",
            Self::Available => "available",
            Self::DepthLimit => "depth limit",
            Self::SizeLimit => "size limit",
            Self::Cycle => "cycle",
            Self::Duplicate => "duplicate",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Source {
    pub path: PathBuf,
    pub parent: Option<PathBuf>,
    pub depth: usize,
    pub status: SourceStatus,
}

#[derive(Default)]
pub struct Instructions {
    pub sources: Vec<Source>,
    pub nested: Vec<Source>,
    /// Nested rows by the message they went out with, so a rewind drops the ones it removes.
    delivered: Vec<(usize, Source)>,
    pub available: Vec<(String, PathBuf)>,
    approved: HashSet<(PathBuf, PathBuf)>,
    // Calls in one model response run sequentially, but their results arrive together.
    batch_start: Option<usize>,
    pub excludes: Vec<String>,
    pub claude_excludes: Vec<String>,
    /// The `external_imports` answer for the project at cwd.
    pub external_imports: bool,
    /// Files in the system prompt, which a file loaded later does not repeat.
    launched: HashSet<PathBuf>,
    /// `~/.claude`, whose rules with `paths` load as matching files are touched.
    user_claude: Option<PathBuf>,
    /// Whether AGENTS.md loads: always for its own layout, for Claude Code's only when no CLAUDE.md is at cwd or above.
    reads_agents: bool,
}

impl Source {
    pub fn pending_import(&self) -> Option<(&Path, &Path)> {
        if self.status != SourceStatus::Pending {
            return None;
        }
        Some((self.parent.as_deref()?, &self.path))
    }

    pub fn skipped_notice(&self) -> Option<String> {
        let (parent, target) = self.pending_import()?;
        Some(format!("Skipped external import {} → {} (approval required)", parent.display(), target.display()))
    }

    pub fn entry(&self) -> Value {
        serde_json::json!({"path":self.path.to_string_lossy(),"parent":self.parent.as_ref().map(|p|p.to_string_lossy()),"depth":self.depth,"status":self.status.label()})
    }

    pub fn from_entry(v: &Value) -> Option<Self> {
        use SourceStatus::*;
        let label = v["status"].as_str()?;
        let status = [Imported, Pending, Excluded, Unreadable, Missing, Nested, Manual, DepthLimit, SizeLimit, Cycle, Duplicate].into_iter().find(|s| s.label() == label)?;
        let depth = v["depth"].as_u64()?;
        if depth > 6 {
            return None;
        }
        Some(Self { path: v["path"].as_str()?.into(), parent: v["parent"].as_str().map(PathBuf::from), depth: depth as usize, status })
    }
}

impl Instructions {
    pub fn approve(&mut self, source: &Source) -> bool {
        let Some((parent, target)) = source.pending_import() else { return false };
        if !self.sources.iter().chain(&self.nested).any(|s| s.pending_import() == Some((parent, target))) {
            return false;
        }
        self.approved.insert((parent.into(), target.into()))
    }

    #[cfg(test)]
    pub fn approval_count(&self) -> usize {
        self.approved.len()
    }

    pub fn reset_workspace(&mut self) {
        self.approved.clear();
        // A `cd` moves the session in the middle of a tool batch; the calls after it still wait for new instructions.
        let in_batch = self.batch_start.is_some();
        self.restore(Vec::new());
        if in_batch {
            self.begin_batch();
        }
    }

    pub fn restore(&mut self, rows: Vec<(usize, Source)>) {
        self.batch_start = None;
        self.nested = rows.iter().map(|(_, row)| row.clone()).collect();
        self.delivered = rows;
        self.keep_latest_sources();
    }

    /// Notes that `rows` go out with message `at`.
    pub fn deliver(&mut self, at: usize, rows: &[Source]) {
        self.delivered.extend(rows.iter().map(|row| (at, row.clone())));
    }

    /// Keeps the rows of the first `messages` messages, as a resume does.
    pub fn rewind(&mut self, messages: usize) {
        let mut rows = std::mem::take(&mut self.delivered);
        rows.retain(|(at, _)| *at < messages);
        self.restore(rows);
    }

    // A retry can replace a pending import with a successful one. Keep the entire
    // latest tree for each instruction file, including its import order.
    pub fn keep_latest_sources(&mut self) {
        let latest: HashMap<_, _> = self.nested.iter().enumerate().filter(|(_, r)| r.depth == 0).map(|(i, r)| ((r.path.clone(), r.status == SourceStatus::Manual), i)).collect();
        let mut keep = false;
        let mut index = 0;
        self.nested.retain(|row| {
            if row.depth == 0 {
                keep = latest.get(&(row.path.clone(), row.status == SourceStatus::Manual)) == Some(&index);
            }
            index += 1;
            keep
        });
    }

    pub fn invalidate_nested(&mut self, source_changed: bool, settings: &crate::settings::Settings) -> bool {
        let retry = self.nested.iter().filter_map(Source::pending_import).any(|(parent, path)| self.approved.contains(&(parent.into(), path.into())));
        let reset = retry || source_changed || self.excludes != settings.instruction_excludes || self.claude_excludes != settings.claude_md_excludes;
        if reset {
            // `delivered` stays: it follows the messages, which are still there.
            self.batch_start = None;
            self.nested.clear();
        }
        reset
    }

    pub fn begin_batch(&mut self) {
        self.batch_start = Some(self.nested.len());
    }

    pub fn finish_batch(&mut self) -> &[Source] {
        let start = self.batch_start.take().unwrap_or(self.nested.len());
        &self.nested[start..]
    }

    pub fn awaiting_delivery(&self, file: &Path) -> bool {
        let Some(start) = self.batch_start else { return false };
        let Some(parent) = file.parent() else { return false };
        let added = &self.nested[start..];
        if added.is_empty() {
            return false;
        }
        let real = super::permissions::real_path(parent);
        added.iter().filter(|s| s.status == SourceStatus::Nested).any(|s| {
            if rules::is_rule(&s.path) {
                return true;
            }
            let scope = if s.path.parent().is_some_and(|dir| dir.ends_with(".claude")) { s.path.ancestors().nth(2) } else { s.path.parent() };
            scope.is_some_and(|dir| parent.starts_with(dir) || real.as_ref().is_some_and(|p| p.starts_with(instruction_key(dir))))
        })
    }

    pub fn build(&mut self, agent_dir: &Path, cwd: &Path, settings: &crate::settings::Settings) -> String {
        self.sources.clear();
        self.launched.clear();
        self.excludes.clone_from(&settings.instruction_excludes);
        self.claude_excludes.clone_from(&settings.claude_md_excludes);
        self.external_imports = settings.imports_external(cwd);
        build_prompt(agent_dir, cwd, settings.trusts(cwd), |s| settings.skill_enabled(s), settings.prefer_global(), settings.context_source, self)
    }

    fn excluded(&self, path: &Path, root: &Path, claude: bool) -> bool {
        if self.excludes.is_empty() && (!claude || self.claude_excludes.is_empty()) {
            return false;
        }
        let normalize = |s: &str| {
            let s = s.replace('\\', "/");
            if cfg!(windows) { s.to_lowercase() } else { s }
        };
        let full = normalize(&path.to_string_lossy());
        let relative = path.strip_prefix(root).ok().map(|p| normalize(&p.to_string_lossy()));
        self.excludes.iter().chain(self.claude_excludes.iter().filter(|_| claude)).any(|pattern| {
            let pattern = normalize(pattern);
            let pattern = pattern.strip_prefix("./").unwrap_or(&pattern);
            super::edit_hooks::matches(pattern, &full) || relative.as_ref().is_some_and(|s| super::edit_hooks::matches(pattern, s))
        })
    }

    fn block(&mut self, path: &Path, root: &Path, any_file: bool, nested: bool, seen: &mut HashSet<PathBuf>) -> Option<String> {
        let claude = is_claude_file(path);
        let key = instruction_key(path);
        let excluded = path != Path::new(MANAGED) && (self.excluded(path, root, claude) || self.excluded(&key, &instruction_key(root), claude));
        // A repository can commit a rule that links to any file, so the link needs the approval an import does.
        if !excluded && !any_file && rules::linked_from_outside(path) && !key.starts_with(instruction_key(root)) && !self.approved.contains(&(path.into(), key.clone())) {
            let row = Source { path: key, parent: Some(path.into()), depth: 0, status: SourceStatus::Pending };
            if nested {
                self.nested.push(row)
            } else {
                self.sources.push(row)
            }
            return None;
        }
        let content = if excluded { None } else { read_text(path).map(|text| clean(&text)) };
        let status = match (excluded, content.is_some(), nested) {
            (true, _, _) => SourceStatus::Excluded,
            (_, false, _) => SourceStatus::Unreadable,
            (_, _, true) => SourceStatus::Nested,
            _ => SourceStatus::Loaded,
        };
        let mut rows = vec![Source { path: path.into(), parent: None, depth: 0, status }];
        let block = content.map(|content| {
            let content = imports::expand(path, content, root, any_file, self, seen, &mut rows);
            format!("<project_instructions path=\"{}\">\n{content}\n</project_instructions>", path.display())
        });
        if nested {
            self.nested.extend(rows);
        } else {
            self.sources.extend(rows);
        }
        // Keep the failed candidate in /memory, then try the next native spelling.
        if status == SourceStatus::Unreadable
            && let Some(index) = CONTEXT_FILES.iter().position(|name| path.ends_with(name))
            && let Some(next) = CONTEXT_FILES[index + 1..].iter().map(|name| path.with_file_name(name)).find(|p| p.is_file())
        {
            return self.block(&next, root, any_file, nested, seen);
        }
        block
    }
}

const DEFAULT_PREAMBLE: &str = "You are an expert coding assistant. You help users by reading files, executing commands, editing code, and writing new files.

<rules>
- Edit a file by anchor or by Edit with `file_path`, not by rewriting it or with sed -i
- Batch independent steps into one call: one Bash command for several shell steps, Read `paths` for several files, Edit `edits` for several changes to one file
- Be concise in your responses
- Show file paths clearly when working with files
</rules>";
/// The shape `tui::ui_block` draws.
pub const UI_BLOCKS: &str = r#"<ui_blocks>
The terminal draws a ```ui fenced block in your reply as components instead of code. Use one where a drawing reads faster than prose: a series to compare, key numbers, progress. It holds one JSON node, or an array of nodes stacked:
- {"col": [nodes]} stacks nodes; {"row": [nodes]} puts them side by side in equal columns
- {"text": "Markdown"}
- {"stat": "42,914", "label": "Downloads", "delta": "+18%"}, the delta red when it starts with a minus
- {"progress": 0.72, "label": "Migrated"}, a fraction from 0 to 1
- {"spark": [3, 5, 2, 8], "label": "p50"}, a one-line trend
- {"chart": [["Day", "Person", "Agent"], ["Nov 3", 90, 147], ["Nov 4", 1541, 1263]], "form": "columns"}: the first row names the label column and each series, series stack; "form" is "columns" (default, for a sequence such as days), "bars" (for categories with long names, or negative values), "line" (for a trend over many points) or "heatmap" (a grid of rows by series, brighter is larger)
- {"timeline": [["Build", 0, 42], ["Test", 42, 130]]}: each row a label, a start and an end on one shared axis
Every node takes an optional "title", drawn bold above it.
</ui_blocks>"#;
pub(crate) const CONTEXT_FILES: [&str; 3] = ["AGENTS.override.md", "AGENTS.md", "AGENTS.MD"];

/// The CLAUDE.md an organization deploys. It loads first and no exclude skips it.
const MANAGED: &str = if cfg!(windows) {
    r"C:\Program Files\ClaudeCode\CLAUDE.md"
} else if cfg!(target_os = "macos") {
    "/Library/Application Support/ClaudeCode/CLAUDE.md"
} else {
    "/etc/claude-code/CLAUDE.md"
};

/// Preamble, addendum, project context, skills, cwd. ponytail and caveman come from `modes`.
/// The project's `.agents/` SYSTEM.md wins over the agent dir's (`~/.agents`); skills follow `prefer_global`.
/// An untrusted project gives only its instruction files.
#[cfg(test)]
fn system_prompt(agent_dir: &Path, cwd: &Path, trusted: bool, skill_enabled: impl Fn(&Skill) -> bool, prefer_global: bool, source: ContextSource) -> String {
    build_prompt(agent_dir, cwd, trusted, skill_enabled, prefer_global, source, &mut Instructions::default())
}

fn build_prompt(agent_dir: &Path, cwd: &Path, trusted: bool, skill_enabled: impl Fn(&Skill) -> bool, prefer_global: bool, source: ContextSource, trace: &mut Instructions) -> String {
    let shell = crate::process::Shell::active();
    let mut sections = vec![override_file(agent_dir, cwd, trusted, "SYSTEM.md").unwrap_or_else(|| shell.named(DEFAULT_PREAMBLE))];
    if let Some(addendum) = override_file(agent_dir, cwd, trusted, "APPEND_SYSTEM.md") {
        sections.push(tag("addendum", &addendum));
    }
    sections.push(format!("Operating system: {}. {} tool: {}", std::env::consts::OS, shell.tool(), shell.instructions()));
    if source != ContextSource::Both {
        let instructions = if source.claude() { "CLAUDE.md" } else { "AGENTS.md" };
        sections.push(format!("Use the {} layout when creating or editing skills and {instructions} instructions. Store skills in its skills/ directory.", source.label()));
    }
    let context = project_context(agent_dir, cwd, source, trace);
    if !context.is_empty() {
        sections.push(tag("project_context", &context));
    }
    // The host injects ponytail and caveman natively, so their skills would only duplicate the rules.
    let skills: Vec<Skill> =
        load_skills(agent_dir, cwd, trusted, skill_enabled, prefer_global, source).into_iter().filter(|s| s.model_invocable && s.name != "ponytail" && s.name != "caveman").collect();
    trace.available = skills.iter().map(|skill| (skill.name.clone(), skill.path.clone())).collect();
    if !skills.is_empty() {
        sections.push(tag("skills", &format_skills(skills)));
    }
    sections.retain(|s| !s.is_empty());
    sections.join("\n\n")
}

/// Sent after the cached system prompt, so moving to another directory or adding one keeps that cache.
pub fn cwd_section(cwd: &Path, extra_dirs: &[PathBuf], user_device: Option<&str>) -> String {
    let mut content = cwd.display().to_string();
    if !extra_dirs.is_empty() {
        let dirs: Vec<String> = extra_dirs.iter().map(|dir| dir.display().to_string()).collect();
        content.push_str(&format!("\nAdditional directories: {}", dirs.join(", ")));
    }
    let Some(device) = user_device else { return tag("cwd", &content) };
    let computer = format!("The user's terminal is on another computer, {device}. Your tools run on this one, so its screen, apps and files are not the ones in front of the user.");
    format!("{}\n{}", tag("cwd", &content), tag("computer", &computer))
}

/// Rex exports the session and pane a program runs in; its SessionStart hook gives Claude Code and Codex this note.
pub fn rex_section(env: impl Fn(&str) -> Option<String>) -> String {
    let (Some(session), Some(block)) = (env("REX_SESSION"), env("REX_BLOCK")) else { return String::new() };
    let content = format!(
        "You run in a Rex terminal. REX_SESSION={session} is your session and REX_BLOCK={block} your pane, both set in your shell; the user may be viewing another one. Drive Rex with the `rex` CLI, where a tab is a window and a pane is a block. The rex skill has the guide; without it, run `rex skill show`."
    );
    format!("\n{}", tag("terminal", &content))
}

fn tag(name: &str, content: &str) -> String {
    format!("<{name}>\n{content}\n</{name}>")
}

pub fn read_text(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    Some(text.strip_prefix('\u{feff}').map(String::from).unwrap_or(text))
}

/// `.agents` in cwd and its parents up to the git root, nearest first; none for an untrusted project.
pub fn project_agents_dirs(cwd: &Path, trusted: bool) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if !trusted {
        return dirs;
    }
    for dir in cwd.ancestors() {
        dirs.push(dir.join(".agents"));
        if dir.join(".git").exists() {
            break;
        }
    }
    dirs
}

/// The git root above `cwd`, or `cwd` outside a repo.
pub fn project_root(cwd: &Path) -> PathBuf {
    let cwd = crate::process::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());
    cwd.ancestors().find(|dir| dir.join(".git").exists()).unwrap_or(&cwd).to_path_buf()
}

/// The directory /trust records: `project_root`, or for a linked worktree its main checkout, so worktrees share its trust.
/// A pull request's worktree has only its own: its files are not the project's yet.
pub fn trust_root(cwd: &Path) -> PathBuf {
    let root = project_root(cwd);
    if holds_pull_request(&root) {
        return root;
    }
    main_checkout(&root).unwrap_or(root)
}

/// The desktop app marks the worktree it makes for a pull request with this folder in the worktree's Git data, where no
/// commit can write.
pub fn holds_pull_request(root: &Path) -> bool {
    pull_request_mark(root).is_some_and(|mark| mark.is_dir())
}

/// The empty folder that is the mark of the pull request's worktree `cwd` is in: a program started there takes nothing
/// from the pull request's files.
pub fn outside_pull_request(cwd: &Path) -> Option<PathBuf> {
    pull_request_mark(&project_root(cwd)).filter(|mark| mark.is_dir())
}

/// Marks the linked worktree at `root` as the desktop app does.
pub fn mark_pull_request(root: &Path) -> Result<(), String> {
    let mark = pull_request_mark(root).ok_or("Git made no linked worktree.")?;
    std::fs::create_dir(&mark).map_err(|e| format!("Cannot create {}: {e}", mark.display()))
}

fn pull_request_mark(root: &Path) -> Option<PathBuf> {
    let link = std::fs::read_to_string(root.join(".git")).ok()?;
    Some(root.join(link.trim().strip_prefix("gitdir:")?.trim()).join("agent-pull-request"))
}

/// The main checkout of the linked worktree at `root`, read from the `gitdir:` line of its `.git` file.
fn main_checkout(root: &Path) -> Option<PathBuf> {
    let dot_git = root.join(".git");
    let link = std::fs::read_to_string(&dot_git).ok()?;
    let admin = crate::process::canonicalize(root.join(link.trim().strip_prefix("gitdir:")?.trim())).ok()?;
    // The back-link sits in the main checkout's .git, which a planted `.git` file cannot write, so it cannot borrow trust.
    let back = std::fs::read_to_string(admin.join("gitdir")).ok()?;
    if crate::process::canonicalize(admin.join(back.trim())).ok()? != dot_git {
        return None;
    }
    let worktrees = admin.parent()?;
    let git_dir = worktrees.parent()?;
    if worktrees.file_name()? != "worktrees" || git_dir.file_name()? != ".git" {
        return None;
    }
    git_dir.parent().map(Path::to_path_buf)
}

pub fn is_trusted(trusted_projects: &[String], dir: &Path) -> bool {
    trusted_projects.contains(&trust_root(dir).display().to_string())
}

fn claude_dir(agent_dir: &Path) -> PathBuf {
    agent_dir.with_file_name(".claude")
}

/// What an untrusted project would add, listed in the trust question.
pub fn untrusted_files(agent_dir: &Path, cwd: &Path, source: ContextSource) -> Vec<PathBuf> {
    let names = ["SYSTEM.md", "APPEND_SYSTEM.md", "skills", "prompts", "swarm-prompt.md", "edit-hooks.json", "workflows", "settings.json", "settings.local.json"];
    let dirs = project_agents_dirs(cwd, true).into_iter().filter(|dir| dir != agent_dir);
    dirs.flat_map(|dir| {
        let claude = claude_dir(&dir);
        let native = names.into_iter().filter(move |name| *name != "skills" || source.agents()).map(move |name| dir.join(name));
        let extensions = ["skills", "commands"].into_iter().filter(move |name| *name != "skills" || source.claude()).map(move |name| claude.join(name));
        native.chain(extensions)
    })
    .filter(|path| path.exists())
    .collect()
}

fn override_file(agent_dir: &Path, cwd: &Path, trusted: bool, name: &str) -> Option<String> {
    project_agents_dirs(cwd, trusted).iter().chain([&agent_dir.to_path_buf()]).find_map(|dir| read_text(&dir.join(name)))
}

fn context_file(dir: &Path) -> Option<PathBuf> {
    CONTEXT_FILES.iter().map(|name| dir.join(name)).find(|path| path.is_file())
}

/// The instruction files of `dir` in the order Claude Code reads them, so the last one is the most specific.
fn context_files(dir: &Path, source: ContextSource, cwd: &Path, agents: bool) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let claude = source.claude() && (dir == cwd || dir.parent().is_some());
    if claude {
        files.extend([dir.join("CLAUDE.md"), dir.join(".claude/CLAUDE.md")]);
        files.extend(rules::unscoped(&dir.join(".claude/rules")));
        files.push(dir.join("CLAUDE.local.md"));
    }
    if agents {
        files.extend(context_file(dir));
        if claude {
            files.push(dir.join(".claude/AGENTS.md"));
        }
    }
    files.retain(|path| path.is_file());
    files
}

/// Whether `dir` has a project CLAUDE.md, which Claude Code reads in place of AGENTS.md. The one in `~/.claude` does not count.
fn has_claude_md(dir: &Path, user_claude: Option<&Path>) -> bool {
    let nested = dir.join(".claude");
    dir.join("CLAUDE.md").is_file() || dir.join("CLAUDE.local.md").is_file() || (user_claude != Some(&nested) && nested.join("CLAUDE.md").is_file())
}

fn is_claude_file(path: &Path) -> bool {
    path.ends_with("CLAUDE.md") || path.ends_with("CLAUDE.local.md") || rules::is_rule(path)
}

/// The directories from the filesystem root to `cwd`, each flagged when `cwd` is in a worktree inside its main checkout and
/// `dir` belongs to that checkout: the worktree has its own copy of the checked-in instructions.
fn project_dirs(cwd: &Path) -> Vec<(&Path, bool)> {
    let root = project_root(cwd);
    let main = main_checkout(&root).filter(|main| root.starts_with(main));
    let mut dirs: Vec<_> = cwd
        .ancestors()
        .map(|dir| {
            let key = instruction_key(dir);
            (dir, main.as_ref().is_some_and(|main| key.starts_with(main) && !key.starts_with(&root)))
        })
        .collect();
    dirs.reverse();
    dirs
}

/// Instruction files on the way to `file`: below `cwd`, or from an extra dir down, skipping those in `loaded`.
/// The agents.md convention: the file closest to the code being touched applies to it.
/// Rules with `paths` join them, from `~/.claude`, these directories and those above `cwd`.
#[cfg(test)]
fn nested_context(cwd: &Path, extra_dirs: &[PathBuf], file: &Path, loaded: &mut HashSet<PathBuf>, source: ContextSource) -> String {
    nested_with_sources(cwd, extra_dirs, file, loaded, source, &mut Instructions::default())
}

pub fn nested_with_sources(cwd: &Path, extra_dirs: &[PathBuf], file: &Path, loaded: &mut HashSet<PathBuf>, source: ContextSource, trace: &mut Instructions) -> String {
    let Some(parent) = file.parent() else { return String::new() };
    let below_cwd = parent.strip_prefix(cwd).ok().filter(|relative| relative.components().all(|component| matches!(component, Component::Normal(_))));
    let mut dirs = Vec::new();
    let mut dir = cwd.to_path_buf();
    if let Some(relative) = below_cwd {
        for name in relative.components() {
            dir.push(name);
            dirs.push(dir.clone());
        }
    } else {
        // Extra dirs are canonical, so `../api/x.rs` and symlinks must resolve before they match.
        let Some(parent) = super::permissions::real_path(parent) else { return String::new() };
        // The context for cwd is in the system prompt, an extra dir's is not.
        if let Some(extra) = extra_dirs.iter().find(|extra| parent.starts_with(extra)) {
            dirs.extend(parent.ancestors().take_while(|ancestor| ancestor.starts_with(extra)).map(Path::to_path_buf));
            dirs.reverse();
        }
    }
    let user_claude = trace.user_claude.clone();
    let user_rules = user_claude.as_deref().map(|dir| dir.join("rules"));
    let mut files = Vec::new();
    if source.claude() {
        files.extend(user_rules.iter().flat_map(|rules| rules::matching(rules, cwd, file)));
    }
    for dir in &dirs {
        let agents = source.agents() || (trace.reads_agents && !has_claude_md(dir, user_claude.as_deref()));
        files.extend(context_files(dir, source, cwd, agents));
        if source.claude() {
            files.extend(rules::matching(&dir.join(".claude/rules"), dir, file));
        }
    }
    if source.claude() {
        for (dir, in_main_checkout) in project_dirs(cwd) {
            let rules = dir.join(".claude/rules");
            if !in_main_checkout && user_rules.as_ref() != Some(&rules) {
                files.extend(rules::matching(&rules, dir, file));
            }
        }
    }
    let mut blocks = Vec::new();
    for path in files {
        let key = instruction_key(&path);
        if trace.launched.contains(&key) || !loaded.insert(key) {
            continue;
        }
        if let Some(home) = user_claude.as_deref().filter(|dir| path.starts_with(dir.join("rules"))).and_then(Path::parent) {
            blocks.extend(trace.block(&path, home, true, true, loaded));
            continue;
        }
        // The approval covers the project at cwd, not an extra dir.
        let extra = extra_dirs.iter().find(|dir| path.starts_with(dir)).cloned();
        let any_file = trace.external_imports && extra.is_none();
        blocks.extend(trace.block(&path, &extra.unwrap_or_else(|| project_root(cwd)), any_file, true, loaded));
    }
    blocks.join("\n\n")
}

// AGENTS.md and CLAUDE.md often point to the same file.
fn instruction_key(path: &Path) -> PathBuf {
    crate::process::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn is_global(agent_dir: &Path, path: &Path) -> bool {
    let claude = claude_dir(agent_dir);
    path == Path::new(MANAGED) || path.parent() == Some(agent_dir) || path.parent() == Some(&claude) || path.starts_with(claude.join("rules"))
}

/// Files outside the project that its instruction files import or its rules link to, listed in the start-up question.
/// The user wrote the global files, so their imports need no approval.
pub fn external_imports(agent_dir: &Path, cwd: &Path, settings: &crate::settings::Settings) -> Vec<PathBuf> {
    let mut trace = Instructions { excludes: settings.instruction_excludes.clone(), claude_excludes: settings.claude_md_excludes.clone(), external_imports: true, ..Instructions::default() };
    project_context(agent_dir, cwd, settings.context_source, &mut trace);
    let root = project_root(cwd);
    let mut files = Vec::new();
    let mut global = false;
    for row in trace.sources {
        if row.depth == 0 {
            global = is_global(agent_dir, &row.path);
            let real = instruction_key(&row.path);
            if !global && row.status == SourceStatus::Loaded && rules::linked_from_outside(&row.path) && !real.starts_with(&root) && !files.contains(&real) {
                files.push(real);
            }
        } else if !global && row.status == SourceStatus::Imported && !row.path.starts_with(&root) && !files.contains(&row.path) {
            files.push(row.path);
        }
    }
    files
}

fn project_context(agent_dir: &Path, cwd: &Path, source: ContextSource, trace: &mut Instructions) -> String {
    let user = claude_dir(agent_dir);
    let dirs = project_dirs(cwd);
    let agents = source.agents() || !dirs.iter().any(|(dir, _)| has_claude_md(dir, Some(&user)));
    let mut files = Vec::new();
    if source.claude() {
        files.extend([PathBuf::from(MANAGED), user.join("CLAUDE.md")]);
        files.extend(rules::unscoped(&user.join("rules")));
    }
    if source.agents() {
        files.extend(context_file(agent_dir));
    }
    for (dir, in_main_checkout) in dirs {
        if !in_main_checkout {
            files.extend(context_files(dir, source, cwd, agents));
        } else if source.claude() {
            // Git does not check this one out into the worktree.
            files.push(dir.join("CLAUDE.local.md"));
        }
    }
    files.retain(|path| path.is_file());
    trace.reads_agents = agents;
    trace.user_claude = Some(user);
    let mut seen = HashSet::new();
    let mut parts = Vec::new();
    let root = project_root(cwd);
    for path in files {
        if !seen.insert(instruction_key(&path)) {
            continue;
        }
        let global = is_global(agent_dir, &path);
        let scope = if global { agent_dir.parent().unwrap_or(agent_dir) } else { &root };
        parts.extend(trace.block(&path, scope, global || trace.external_imports, false, &mut seen));
    }
    trace.launched = seen;
    if parts.is_empty() {
        return String::new();
    }
    format!("Project-specific instructions and guidelines:\n\n{}", parts.join("\n\n"))
}

pub struct Skill {
    pub name: String,
    pub description: String,
    pub path: PathBuf,
    /// False for `disable-model-invocation: true`: listed for `/skill:name`, left out of the system prompt.
    pub model_invocable: bool,
    /// The same-named skill on the other side (project or global) this one won over.
    pub shadows: Option<PathBuf>,
    /// The `owner/repo` that `npx skills` installed it from, read from `.skill-lock.json`.
    pub source: Option<String>,
    /// Named parameters from `arguments:`, filled in order from the args as `$name` in the body.
    pub arguments: Vec<String>,
    /// `argument-hint:`, or the `arguments` names in brackets.
    pub argument_hint: Option<String>,
}

impl Skill {
    /// A `SKILL.md` nested in another skill's directory is named `parent:child` and listed under its parent.
    pub fn is_sub_skill(&self) -> bool {
        self.path.parent().and_then(Path::parent).is_some_and(|parent| parent.join("SKILL.md").is_file())
    }
}

/// Skill and prompt directories in the order they win a name conflict, each flagged global: the preferred side first, project ones nearest first.
fn agents_dirs(agent_dir: &Path, cwd: &Path, trusted: bool, prefer_global: bool, source: ContextSource) -> Vec<(PathBuf, bool)> {
    let layouts = |dir: PathBuf, global| {
        let claude = source.claude().then(|| (claude_dir(&dir), global));
        source.agents().then_some((dir, global)).into_iter().chain(claude)
    };
    let global = layouts(agent_dir.to_path_buf(), true);
    let project = project_agents_dirs(cwd, trusted).into_iter().filter(|dir| dir != agent_dir).flat_map(|dir| layouts(dir, false));
    if prefer_global { global.chain(project).collect() } else { project.chain(global).collect() }
}

/// Global and trusted project skills from .agents and .claude.
/// A skill `enabled` turns down leaves its name to the same-named skill on the other side.
pub fn load_skills(agent_dir: &Path, cwd: &Path, trusted: bool, enabled: impl Fn(&Skill) -> bool, prefer_global: bool, source: ContextSource) -> Vec<Skill> {
    let mut found: Vec<(Skill, bool)> = Vec::new();
    let mut seen = HashSet::new();
    let mut roots = agents_dirs(agent_dir, cwd, trusted, prefer_global, source);
    if source.agents() {
        let plugins = agent_dir.join("plugins");
        roots.extend(crate::plugins::installed(&plugins).into_iter().map(|name| (plugins.join(name), true)));
    }
    for (dir, global) in roots {
        let mut files = Vec::new();
        collect_skill_files(&dir.join("skills"), true, &mut files, &mut HashSet::new());
        let sources = skill_sources(&dir);
        for path in files {
            if !seen.insert(crate::process::canonicalize(&path).unwrap_or_else(|_| path.clone())) {
                continue;
            }
            let Some(mut skill) = parse_skill(&path) else { continue };
            skill.source = sources.get(&skill.name).cloned();
            if !enabled(&skill) {
                continue;
            }
            match found.iter_mut().find(|(winner, _)| winner.name == skill.name) {
                Some((winner, winner_global)) if *winner_global != global => _ = winner.shadows.get_or_insert(skill.path),
                Some(_) => {}
                None => found.push((skill, global)),
            }
        }
    }
    found.into_iter().map(|(skill, _)| skill).collect()
}

/// Skill name to `owner/repo` from the `.skill-lock.json` that `npx skills` writes into an `.agents` dir.
fn skill_sources(agents_dir: &Path) -> HashMap<String, String> {
    let Some(text) = read_text(&agents_dir.join(".skill-lock.json")) else { return HashMap::new() };
    let Ok(lock) = serde_json::from_str::<Value>(&text) else { return HashMap::new() };
    let Some(skills) = lock["skills"].as_object() else { return HashMap::new() };
    skills.iter().filter_map(|(name, entry)| Some((name.clone(), entry["source"].as_str()?.to_string()))).collect()
}

fn collect_skill_files(dir: &Path, root: bool, out: &mut Vec<PathBuf>, visited: &mut HashSet<PathBuf>) {
    let Ok(real) = crate::process::canonicalize(dir) else { return };
    if !visited.insert(real) {
        return;
    }
    let skill = dir.join("SKILL.md");
    let in_skill = skill.is_file();
    if in_skill {
        out.push(skill);
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<PathBuf> = entries.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        let name = path.file_name().unwrap().to_string_lossy();
        if name.starts_with('.') || name == "node_modules" {
            continue;
        }
        // Inside a skill only sub-skill folders count, so its references and scripts stay unscanned.
        if path.is_dir() && (!in_skill || path.join("SKILL.md").is_file()) {
            collect_skill_files(&path, false, out, visited);
        } else if root && !in_skill && name.ends_with(".md") {
            out.push(path);
        }
    }
}

pub fn parse_skill(path: &Path) -> Option<Skill> {
    let text = read_text(path)?;
    let fields = frontmatter(&text)?;
    let field = |key: &str| field(&fields, key).map(String::from);
    let model_invocable = field("disable-model-invocation").as_deref() != Some("true");
    let description = field("description").filter(|d| !d.trim().is_empty())?;
    let dir = path.parent()?;
    let dir_name = dir.file_name()?.to_string_lossy().into_owned();
    let mut name = field("name").filter(|n| !n.is_empty()).unwrap_or(dir_name);
    if path.file_name().is_some_and(|f| f == "SKILL.md")
        && let Some(parent) = dir.parent().map(|parent| parent.join("SKILL.md")).filter(|parent| parent.is_file()).and_then(|parent| parse_skill(&parent))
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
    Some(Skill { name, description, path: path.to_path_buf(), model_invocable, shadows: None, source: None, arguments, argument_hint })
}

/// pi's `/skill:name args` expansion: the skill body wrapped in a `<skill>` block, then the args.
pub fn expand_skill(text: &str, skills: &[Skill]) -> Result<String, String> {
    let Some(rest) = text.strip_prefix("/skill:") else { return Ok(text.to_string()) };
    // Whitespace, not just a space: an editor's prompt puts attached files after a blank line.
    let (name, args) = rest.split_once(char::is_whitespace).map_or((rest, ""), |(name, args)| (name, args.trim()));
    let Some(skill) = skills.iter().find(|s| s.name == name) else { return Ok(text.to_string()) };
    let content = read_text(&skill.path).ok_or(format!("Cannot read {}", skill.path.display()))?;
    let body = without_frontmatter(&content);
    let base = skill.path.parent().unwrap_or(&skill.path).display().to_string();
    let (body, received) = fill_skill_arguments(body, &skill.arguments, args);
    let body = body.replace("${CLAUDE_SKILL_DIR}", &base);
    let block = format!("<skill name=\"{}\" location=\"{}\">\nReferences are relative to {base}.\n\n{body}{}\n</skill>", skill.name, skill.path.display(), sub_skills_note(skill, skills));
    Ok(if args.is_empty() || received { block } else { format!("{block}\n\nARGUMENTS: {args}") })
}

/// The model-invocable direct children of `skill`, as a list after its body.
fn sub_skills_note(skill: &Skill, skills: &[Skill]) -> String {
    let lines: Vec<String> = sub_skills(skill, skills).map(|s| format!("- {}: {}", skill_label(s), s.description.split_whitespace().collect::<Vec<_>>().join(" "))).collect();
    if lines.is_empty() { String::new() } else { format!("\n\nSub-skills, loaded by name like any skill:\n{}", lines.join("\n")) }
}

fn sub_skills<'a>(skill: &Skill, skills: &'a [Skill]) -> impl Iterator<Item = &'a Skill> {
    let prefix = format!("{}:", skill.name);
    skills.iter().filter(move |s| s.model_invocable && s.name.strip_prefix(&prefix).is_some_and(|rest| !rest.contains(':')))
}

/// Claude Code's skill placeholders: `$ARGUMENTS` as typed, `$ARGUMENTS[N]` and `$N` 0-based, `$name` from `arguments`.
/// `\$` keeps a placeholder literal, `\\$` does not. Returns whether a placeholder received the args; when none did, they follow the block.
fn fill_skill_arguments(content: &str, names: &[String], typed: &str) -> (String, bool) {
    let args = split_args(typed);
    let (mut out, mut rest, mut received) = (String::new(), content, false);
    while let Some(at) = rest.find('$') {
        let escaped = rest[..at].ends_with('\\') && !rest[..at].ends_with("\\\\");
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        let Some((consumed, value)) = skill_placeholder(rest, names, &args, typed) else {
            out.push('$');
            continue;
        };
        if escaped {
            out.pop();
            out.push('$');
            continue;
        }
        match value {
            Some(value) => {
                out.push_str(&value);
                rest = &rest[consumed..];
                received = true;
            }
            None => out.push('$'),
        }
    }
    out.push_str(rest);
    (out, received)
}

/// The placeholder at the start of `after` (the text past a `$`): its length and its value.
/// An index past the args has no value and stays literal; a declared name past them is empty.
fn skill_placeholder(after: &str, names: &[String], args: &[String], typed: &str) -> Option<(usize, Option<String>)> {
    let digits = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
    // An overflowing index is past every argument.
    let indexed = |text: &str| args.get(text.parse::<usize>().unwrap_or(usize::MAX)).cloned();
    if let Some(index) = after.strip_prefix("ARGUMENTS[") {
        let n = digits(index);
        if n > 0 && index[n..].starts_with(']') {
            return Some(("ARGUMENTS[]".len() + n, indexed(&index[..n])));
        }
    }
    if after.starts_with("ARGUMENTS") {
        return Some(("ARGUMENTS".len(), Some(typed.to_string())));
    }
    let n = digits(after);
    if n > 0 {
        return Some((n, indexed(&after[..n])));
    }
    let len = after.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(after.len());
    let position = names.iter().position(|name| *name == after[..len])?;
    Some((len, Some(args.get(position).cloned().unwrap_or_default())))
}

/// `name` or `name <argument hint>`, as the listings show a skill.
fn skill_label(skill: &Skill) -> String {
    match &skill.argument_hint {
        Some(hint) => format!("{} {hint}", skill.name),
        None => skill.name.clone(),
    }
}

/// A prompt template, run as `/prompt:name args`.
pub struct Template {
    pub name: String,
    pub description: String,
    pub argument_hint: Option<String>,
    pub path: PathBuf,
    /// The same-named template on the other side (project or global) this one won over.
    pub shadows: Option<PathBuf>,
}

/// Markdown templates from .agents/prompts and .claude/commands, sorted by name.
pub fn load_templates(agent_dir: &Path, cwd: &Path, trusted: bool, prefer_global: bool) -> Vec<Template> {
    let mut found: Vec<(Template, bool)> = Vec::new();
    for (dir, global) in agents_dirs(agent_dir, cwd, trusted, prefer_global, ContextSource::Both) {
        let folder = if dir.ends_with(".claude") { "commands" } else { "prompts" };
        let Ok(entries) = std::fs::read_dir(dir.join(folder)) else { continue };
        let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|ext| ext == "md")).collect();
        paths.sort();
        for path in paths {
            let Some(name) = path.file_stem().and_then(|stem| stem.to_str()).map(str::to_string) else { continue };
            match found.iter_mut().find(|(winner, _)| winner.name == name) {
                Some((winner, winner_global)) if *winner_global != global => _ = winner.shadows.get_or_insert(path),
                Some(_) => {}
                None => {
                    let fields = read_text(&path).and_then(|text| frontmatter(&text)).unwrap_or_default();
                    let description = field(&fields, "description").unwrap_or_default().to_string();
                    let argument_hint = field(&fields, "argument-hint").filter(|h| !h.is_empty()).map(String::from);
                    found.push((Template { name, description, argument_hint, path, shadows: None }, global));
                }
            }
        }
    }
    let mut templates: Vec<Template> = found.into_iter().map(|(template, _)| template).collect();
    templates.sort_by(|a, b| a.name.cmp(&b.name));
    templates
}

/// The template body with its placeholders filled from `args`, split like a shell line.
pub fn expand_template(template: &Template, args: &str) -> Result<String, String> {
    let content = read_text(&template.path).ok_or(format!("Cannot read {}", template.path.display()))?;
    Ok(substitute_args(without_frontmatter(&content), &split_args(args)))
}

/// A built-in prompt: the name of the template that overrides it, and its text.
type Builtin = (&'static str, &'static str);
pub const PLAN: Builtin = ("plan", include_str!("plan-prompt.md"));
pub const CODE_REVIEW: Builtin = ("code-review", include_str!("code-review-prompt.md"));
pub const INIT: Builtin = ("init", include_str!("init-prompt.md"));
const EVAL_BUILDER: Builtin = ("eval-builder", include_str!("eval-builder-prompt.md"));
const EVAL_REVIEWER: Builtin = ("eval-reviewer", include_str!("eval-reviewer-prompt.md"));

/// `/plan`, `/code-review` and `/eval-builder`: a loaded template named like the prompt overrides the built-in one.
pub fn expand_builtin(templates: &[Template], (name, builtin): Builtin, args: &str) -> Result<String, String> {
    match templates.iter().find(|t| t.name == name) {
        Some(template) => expand_template(template, args),
        // One argument, not a shell line: a built-in takes prose, and splitting would eat its quotes and apostrophes.
        None => Ok(substitute_args(builtin, &[args.to_string()])),
    }
}

/// `/eval-builder reviewer`, or `classifier` as Claude Code names it, tests the auto-mode reviewer. Anything else tests
/// `/code-review`, whose prompt goes along so the eval runs the review this user has, an overriding template included.
pub fn expand_eval_builder(templates: &[Template], args: &str) -> Result<String, String> {
    let (word, rest) = args.split_once(' ').unwrap_or((args, ""));
    if matches!(word, "reviewer" | "classifier") {
        return expand_builtin(templates, EVAL_REVIEWER, rest);
    }
    let eval = expand_builtin(templates, EVAL_BUILDER, args)?;
    let review = expand_builtin(templates, CODE_REVIEW, "<range>")?;
    Ok(format!("{eval}\n<code_review_prompt>\n{}\n</code_review_prompt>", review.trim_end()))
}

/// Splits on whitespace; `"..."` and `'...'` keep their spaces and lose the quotes, like pi.
fn split_args(text: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quote = None;
    for c in text.chars() {
        match quote {
            Some(open) if c == open => quote = None,
            Some(_) => current.push(c),
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c.is_whitespace() => {
                if !current.is_empty() {
                    args.push(std::mem::take(&mut current));
                }
            }
            None => current.push(c),
        }
    }
    if !current.is_empty() {
        args.push(current);
    }
    args
}

/// pi's placeholders: `$1`, `$@` and `$ARGUMENTS`, `${1:-default}`, `${@:-default}`, `${@:2}` and `${@:2:3}`.
/// Values are not substituted again, and a `$` that starts no placeholder stays as is.
fn substitute_args(content: &str, args: &[String]) -> String {
    let all = args.join(" ");
    let mut out = String::new();
    let mut rest = content;
    while let Some(at) = rest.find('$') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        match placeholder(rest, args, &all) {
            Some((value, consumed)) => {
                out.push_str(&value);
                rest = &rest[consumed..];
            }
            None => out.push('$'),
        }
    }
    out.push_str(rest);
    out
}

/// The value of the placeholder at the start of `after` (the text past a `$`) and how many bytes it spans.
fn placeholder(after: &str, args: &[String], all: &str) -> Option<(String, usize)> {
    let is_number = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    // Callers check `is_number` first, so only an overflowing index lands here, and it is past every argument.
    let number = |text: &str| text.parse::<usize>().unwrap_or(usize::MAX);
    let positional = |n: usize| n.checked_sub(1).and_then(|i| args.get(i)).cloned().unwrap_or_default();
    if let Some(braced) = after.strip_prefix('{') {
        let (inner, _) = braced.split_once('}')?;
        let consumed = inner.len() + 2;
        if let Some((target, default)) = inner.split_once(":-") {
            let value = match target {
                "@" | "ARGUMENTS" => all.to_string(),
                n if is_number(n) => positional(number(n)),
                _ => return None,
            };
            return Some((if value.is_empty() { default.to_string() } else { value }, consumed));
        }
        let slice = inner.strip_prefix("@:")?;
        let (start, length) = slice.split_once(':').map_or((slice, None), |(start, length)| (start, Some(length)));
        if !is_number(start) || length.is_some_and(|l| !is_number(l)) {
            return None;
        }
        let picked = args.iter().skip(number(start).saturating_sub(1)).take(length.map_or(usize::MAX, number));
        return Some((picked.map(String::as_str).collect::<Vec<_>>().join(" "), consumed));
    }
    if after.starts_with("ARGUMENTS") {
        return Some((all.to_string(), "ARGUMENTS".len()));
    }
    if after.starts_with('@') {
        return Some((all.to_string(), 1));
    }
    let digits = after.bytes().take_while(u8::is_ascii_digit).count();
    (digits > 0).then(|| (positional(number(&after[..digits])), digits))
}

pub fn without_frontmatter(content: &str) -> &str {
    content.strip_prefix("---").and_then(|rest| rest.split_once("\n---")).map_or(content, |(_, body)| body).trim()
}

fn field<'a>(fields: &'a [(String, String)], key: &str) -> Option<&'a str> {
    fields.iter().find(|(k, _)| k == key).map(|(_, value)| value.as_str())
}

/// Top-level `key: value` pairs of a YAML frontmatter; enough YAML for skill files.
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

/// pi-cache-optimizer's compressed skill list: one header per skills root, one line per skill.
/// Sub-skills get no line of their own; their parent's line names them, so a model that Reads the parent still finds them.
fn format_skills(skills: Vec<Skill>) -> String {
    let mut by_root: BTreeMap<PathBuf, Vec<(String, String)>> = BTreeMap::new();
    let mut explicit: Vec<(PathBuf, String, String)> = Vec::new();
    for skill in skills.iter().filter(|skill| !skill.is_sub_skill()) {
        let mut description = skill.description.split_whitespace().collect::<Vec<_>>().join(" ");
        let subs: Vec<&str> = sub_skills(skill, &skills).map(|sub| sub.name.as_str()).collect();
        if !subs.is_empty() {
            description.push_str(&format!(" (sub-skills: {})", subs.join(", ")));
        }
        let dir = skill.path.parent().expect("a skill file sits in a directory");
        let conventional = skill.path.file_name().is_some_and(|f| f == "SKILL.md") && dir.file_name().is_some_and(|d| *d == *skill.name);
        if !conventional {
            explicit.push((skill.path.clone(), skill_label(skill), description));
            continue;
        }
        let root = dir.parent().expect("a skill directory sits in a skills root").to_path_buf();
        by_root.entry(root).or_default().push((skill_label(skill), description));
    }
    let mut lines = vec![
        "The following skills provide specialized instructions for specific tasks.".to_string(),
        "Load a skill when the task matches its description: call the Skill tool (when it is not in your tool list, find it with tool search first) or Read its SKILL.md.".to_string(),
        "When a skill file references a relative path, resolve it against the skill directory (parent of SKILL.md / dirname of the path) and use that absolute path in tool commands.".to_string(),
    ];
    for (root, mut entries) in by_root {
        let root = root.display();
        lines.extend([String::new(), format!("## Skills in {root}/"), format!("Each skill file is at {root}/<name>/SKILL.md"), String::new()]);
        entries.sort();
        for (name, description) in entries {
            lines.push(format!("- {name}: {description}"));
        }
    }
    if !explicit.is_empty() {
        lines.extend([String::new(), "## Skills with explicit file paths".to_string(), String::new()]);
        explicit.sort();
        for (path, name, description) in explicit {
            lines.push(format!("- {name} (file: {}): {description}", path.display()));
        }
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frontmatter_reads_plain_quoted_and_folded_values() {
        let text = "--- \nname: \"say \\\"hi\\\"\"\ndescription: >\n  first line\n  second line\nlicense: MIT\n---\nbody";
        let fields = frontmatter(text).unwrap();
        assert_eq!(fields[0], ("name".into(), "say \"hi\"".into()));
        assert_eq!(fields[1], ("description".into(), "first line second line".into()));
        assert_eq!(fields[2], ("license".into(), "MIT".into()));
    }

    #[test]
    fn skills_listing_tells_how_to_reach_the_deferred_skill_tool() {
        let listing = format_skills(Vec::new());
        assert!(listing.contains("find it with tool search first") && listing.contains("Read its SKILL.md"), "{listing}");
    }

    #[test]
    fn project_prompt_overrides_and_addenda_follow_trust_and_instruction_priority() {
        let root = std::env::temp_dir().join(format!("agent-prompt-priority-{}", std::process::id()));
        let home = root.join("home/.agents");
        let project = root.join("project");
        for dir in [home.clone(), project.join(".git"), project.join(".agents")] {
            std::fs::create_dir_all(dir).unwrap();
        }
        for (dir, label) in [(&home, "global"), (&project.join(".agents"), "project")] {
            std::fs::write(dir.join("SYSTEM.md"), format!("{label} preamble")).unwrap();
            std::fs::write(dir.join("APPEND_SYSTEM.md"), format!("{label} appendix")).unwrap();
        }
        std::fs::write(project.join("AGENTS.MD"), "fallback rules").unwrap();
        std::fs::write(project.join("AGENTS.override.md"), "override rules").unwrap();
        let build = |trusted| system_prompt(&home, &project, trusted, |_| true, false, ContextSource::Both);
        let before = build(false);
        let after = build(true);
        assert!(before.starts_with("global preamble") && before.contains("global appendix") && !before.contains("project appendix"));
        assert!(after.starts_with("project preamble") && after.contains("project appendix") && !after.contains("global appendix"));
        for text in [before, after] {
            assert!(text.contains("override rules") && !text.contains("fallback rules"));
        }
        std::fs::remove_file(project.join("AGENTS.override.md")).unwrap();
        assert!(build(true).contains("fallback rules"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn system_prompt_is_the_same_in_every_directory_so_it_stays_cached() {
        let root = std::env::temp_dir().join(format!("agent-stable-{}", std::process::id()));
        std::fs::create_dir_all(root.join("a")).unwrap();
        std::fs::create_dir_all(root.join("b")).unwrap();
        assert_eq!(system_prompt(&root, &root.join("a"), true, |_| true, false, ContextSource::Both), system_prompt(&root, &root.join("b"), true, |_| true, false, ContextSource::Both));
        assert_eq!(cwd_section(&root.join("a"), &[], None), format!("<cwd>\n{}\n</cwd>", root.join("a").display()));
        let extra = [root.join("b"), root.join("c")];
        assert_eq!(cwd_section(&root.join("a"), &extra, None), format!("<cwd>\n{}\nAdditional directories: {}, {}\n</cwd>", root.join("a").display(), extra[0].display(), extra[1].display()));
        let remote = cwd_section(&root.join("a"), &[], Some("laptop"));
        assert!(remote.starts_with(&format!("<cwd>\n{}\n</cwd>\n<computer>\n", root.join("a").display())) && remote.contains("another computer, laptop."));
    }

    #[test]
    fn rex_terminal_names_its_session_and_pane() {
        let rex = |name: &str| match name {
            "REX_SESSION" => Some("session:1".to_string()),
            "REX_BLOCK" => Some("block:2".to_string()),
            _ => None,
        };
        let section = rex_section(rex);
        assert!(section.starts_with("\n<terminal>\n") && section.contains("REX_SESSION=session:1") && section.contains("REX_BLOCK=block:2"), "{section}");
        assert_eq!(rex_section(|_| None), "");
    }

    #[test]
    fn claude_imports_expand_in_place_relative_to_each_file() {
        let home = std::env::temp_dir().join(format!("agent-claude-imports-{}", std::process::id()));
        let repo = home.join("repo");
        let skill = repo.join(".claude/skills/planowanie-wypraw");
        std::fs::create_dir_all(&skill).unwrap();
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::write(repo.join("CLAUDE.md"), "start\n@.claude/skills/planowanie-wypraw/SKILL.md\n@profil_riderow.txt\nend").unwrap();
        let body = "x".repeat(54 * 1024);
        std::fs::write(skill.join("SKILL.md"), format!("{body}\n@KONTROLA.md")).unwrap();
        std::fs::write(skill.join("KONTROLA.md"), "check\n@../../../CLAUDE.md").unwrap();
        std::fs::write(repo.join("profil_riderow.txt"), "profile").unwrap();
        let system = system_prompt(&home.join(".agents"), &repo, false, |_| true, false, ContextSource::Both);
        assert!(system.contains(&format!("start\n{body}\ncheck\n\nprofile\nend")));
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn nested_imports_skip_code_missing_files_and_paths_outside_project() {
        let home = std::env::temp_dir().join(format!("agent-nested-imports-{}", std::process::id()));
        let repo = home.join("repo");
        std::fs::create_dir_all(repo.join("sub")).unwrap();
        std::fs::write(home.join("private"), "private data").unwrap();
        std::fs::write(repo.join("rules.md"), "rules").unwrap();
        let literal = "@missing @../../private user@example.org `@../rules.md`\n```\n@../rules.md\n```";
        std::fs::write(repo.join("sub/CLAUDE.md"), format!("{literal}\nSee @../rules.md.")).unwrap();
        let context = nested_context(&repo, &[], &repo.join("sub/file.rs"), &mut HashSet::new(), ContextSource::Both);
        assert!(context.contains(&format!("{}\nSee rules.", literal.replace("@../../private", ""))), "{context}");
        let approved_in = |cwd: &Path, extra_dirs: &[PathBuf], dir: &Path| {
            let mut trace = Instructions { external_imports: true, ..Instructions::default() };
            nested_with_sources(cwd, extra_dirs, &dir.join("file.rs"), &mut HashSet::new(), ContextSource::Both, &mut trace)
        };
        let approved = approved_in(&repo, &[], &repo.join("sub"));
        assert!(approved.contains("@missing private data user@example.org"), "{approved}");
        let extra = crate::process::canonicalize(repo.join("sub")).unwrap();
        let attached = approved_in(&home.join("other"), std::slice::from_ref(&extra), &extra);
        assert!(attached.contains("user@example.org") && !attached.contains("private data"), "{attached}");
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_saved_answer_imports_files_outside_the_project() {
        let home = crate::process::canonicalize(std::env::temp_dir()).unwrap().join(format!("agent-parent-imports-{}", std::process::id()));
        let project = home.join("JJ/Projekty AI/3D");
        let cwd = project.join("tablet");
        let skill = project.join(".claude/skills/projekt-3d/SKILL.md");
        for dir in [&cwd, &home.join(".claude"), &home.join("dotfiles"), &skill.parent().unwrap().to_path_buf()] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let absolute = home.join("dotfiles/absolute.md");
        std::fs::write(home.join(".claude/CLAUDE.md"), "@../dotfiles/personal.md").unwrap();
        std::fs::write(home.join("dotfiles/personal.md"), "personal marker").unwrap();
        std::fs::write(&absolute, "absolute marker").unwrap();
        std::fs::write(home.join("JJ/CLAUDE.md"), format!("@Projekty\\ AI/spaced.md\n@{}", absolute.display())).unwrap();
        std::fs::write(home.join("JJ/Projekty AI/spaced.md"), "spaced marker").unwrap();
        std::fs::write(project.join("CLAUDE.md"), "@.claude/skills/projekt-3d/SKILL.md").unwrap();
        std::fs::write(&skill, "skill marker\n@other.md").unwrap();
        std::fs::write(skill.with_file_name("other.md"), "other marker").unwrap();
        let agent_dir = home.join(".agents");
        let mut settings = crate::settings::load(&home).unwrap();
        settings.context_source = ContextSource::Both;
        let files = external_imports(&agent_dir, &cwd, &settings);
        let unanswered = Instructions::default().build(&agent_dir, &cwd, &settings);
        settings.external_imports.insert(trust_root(&cwd).display().to_string(), true);
        let approved = Instructions::default().build(&agent_dir, &cwd, &settings);
        std::fs::remove_dir_all(&home).unwrap();
        assert!(unanswered.contains("personal marker"), "{unanswered}");
        for marker in ["skill marker", "other marker", "spaced marker", "absolute marker"] {
            assert!(!unanswered.contains(marker) && approved.matches(marker).count() == 1, "{marker}: {approved}");
        }
        assert_eq!(files, [home.join("JJ/Projekty AI/spaced.md"), absolute, skill.clone(), skill.with_file_name("other.md")]);
    }

    #[test]
    fn claude_instructions_load_alongside_native_rules_and_once_per_subdirectory() {
        let root = std::env::temp_dir().join(format!("agent-claude-context-{}", std::process::id()));
        let repo = root.join("repo");
        std::fs::create_dir_all(root.join(".claude")).unwrap();
        std::fs::create_dir_all(repo.join(".claude")).unwrap();
        std::fs::create_dir_all(repo.join("sub")).unwrap();
        std::fs::write(root.join(".claude/CLAUDE.md"), "personal rules").unwrap();
        std::fs::write(repo.join("AGENTS.md"), "native rules").unwrap();
        std::fs::write(repo.join("CLAUDE.md"), "repo rules").unwrap();
        std::fs::write(repo.join(".claude/CLAUDE.md"), "folder rules").unwrap();
        std::fs::write(repo.join("sub/CLAUDE.md"), "nested rules").unwrap();
        let system = system_prompt(&root.join(".agents"), &repo, false, |_| true, false, ContextSource::Both);
        for rule in ["personal rules", "native rules", "repo rules", "folder rules"] {
            assert_eq!(system.matches(rule).count(), 1);
        }
        for source in [ContextSource::Claude, ContextSource::Agents] {
            let selected = system_prompt(&root.join(".agents"), &repo, false, |_| true, false, source);
            assert_eq!(selected.contains("native rules"), source.agents());
            for rule in ["personal rules", "repo rules", "folder rules"] {
                assert_eq!(selected.contains(rule), source.claude());
            }
            assert_eq!(nested_context(&repo, &[], &repo.join("sub/file.rs"), &mut HashSet::new(), source).contains("nested rules"), source.claude());
        }
        let mut loaded = HashSet::new();
        let file = repo.join("sub/file.rs");
        assert!(nested_context(&repo, &[], &file, &mut loaded, ContextSource::Both).contains("nested rules"));
        assert!(nested_context(&repo, &[], &file, &mut loaded, ContextSource::Both).is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn claude_extensions_respect_project_trust_and_name_precedence() {
        let root = std::env::temp_dir().join(format!("agent-claude-extensions-{}", std::process::id()));
        let home = root.join(".agents");
        let repo = root.join("repo");
        for dir in [root.join(".claude/skills/check"), repo.join(".git"), repo.join(".claude/skills/check"), repo.join(".claude/commands"), repo.join(".agents/skills/check")] {
            std::fs::create_dir_all(dir).unwrap();
        }
        for dir in [root.join(".claude"), repo.join(".claude"), repo.join(".agents")] {
            std::fs::write(dir.join("skills/check/SKILL.md"), "---\ndescription: Check\n---\n").unwrap();
        }
        std::fs::write(repo.join(".claude/commands/review.md"), "Review $ARGUMENTS").unwrap();
        let skills = |trusted, prefer_global| load_skills(&home, &repo, trusted, |_| true, prefer_global, ContextSource::Both);
        assert!(skills(false, false)[0].path.starts_with(root.join(".claude")));
        assert!(skills(true, true)[0].path.starts_with(root.join(".claude")));
        assert!(skills(true, false)[0].path.starts_with(repo.join(".agents")));
        for source in [ContextSource::Claude, ContextSource::Agents] {
            let selected = load_skills(&home, &repo, true, |_| true, false, source);
            assert_eq!(selected.len(), 1);
            assert!(selected[0].path.starts_with(repo.join(source.label())));
        }
        std::fs::remove_dir_all(repo.join(".agents")).unwrap();
        assert!(skills(true, false)[0].path.starts_with(repo.join(".claude")));
        assert_eq!(untrusted_files(&home, &repo, ContextSource::Both), [repo.join(".claude/skills"), repo.join(".claude/commands")]);
        assert!(load_templates(&home, &repo, false, false).is_empty());
        let templates = load_templates(&home, &repo, true, false);
        assert_eq!(expand_template(&templates[0], "src").unwrap(), "Review src");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn nested_agents_md_is_attached_once_and_only_below_cwd() {
        let cwd = std::env::temp_dir().join(format!("agent-nested-{}", std::process::id()));
        std::fs::create_dir_all(cwd.join("sub/deep")).unwrap();
        std::fs::write(cwd.join("AGENTS.md"), "root").unwrap();
        std::fs::write(cwd.join("sub/AGENTS.md"), "sub rules").unwrap();
        let mut loaded = HashSet::new();
        let file = cwd.join("sub/deep/x.rs");
        let first = nested_context(&cwd, &[], &file, &mut loaded, ContextSource::Both);
        let second = nested_context(&cwd, &[], &file, &mut loaded, ContextSource::Both);
        std::fs::remove_dir_all(&cwd).unwrap();
        assert_eq!(first, format!("<project_instructions path=\"{}\">\nsub rules\n</project_instructions>", cwd.join("sub").join("AGENTS.md").display()));
        assert_eq!(second, "");
        assert_eq!(nested_context(&cwd, &[], &cwd.join("x.rs"), &mut loaded, ContextSource::Both), "");
    }

    #[test]
    fn extra_dir_agents_md_is_attached_from_the_extra_dir_down() {
        let root = crate::process::canonicalize(std::env::temp_dir()).unwrap().join(format!("agent-nested-extra-{}", std::process::id()));
        let extra = root.join("api");
        std::fs::create_dir_all(extra.join("sub")).unwrap();
        std::fs::create_dir_all(root.join("repo")).unwrap();
        std::fs::write(extra.join("AGENTS.md"), "api rules").unwrap();
        std::fs::write(extra.join("sub/AGENTS.md"), "sub rules").unwrap();
        let file = extra.join("sub/x.rs");
        let outside = nested_context(&root.join("repo"), &[], &file, &mut HashSet::new(), ContextSource::Both);
        let attached = nested_context(&root.join("repo"), std::slice::from_ref(&extra), &file, &mut HashSet::new(), ContextSource::Both);
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(outside, "");
        let block = |path: PathBuf, text: &str| format!("<project_instructions path=\"{}\">\n{text}\n</project_instructions>", path.display());
        assert_eq!(attached, format!("{}\n\n{}", block(extra.join("AGENTS.md"), "api rules"), block(extra.join("sub").join("AGENTS.md"), "sub rules")));
    }

    #[test]
    fn project_template_replaces_a_global_one_and_takes_the_arguments() {
        let root = std::env::temp_dir().join(format!("agent-templates-{}", std::process::id()));
        std::fs::create_dir_all(root.join("home/prompts")).unwrap();
        std::fs::create_dir_all(root.join("repo/.agents/prompts")).unwrap();
        std::fs::write(root.join("home/prompts/review.md"), "global").unwrap();
        std::fs::write(root.join("home/prompts/commit.md"), "---\ndescription: Commit\nargument-hint: \"[base ref]\"\n---\nCommit. Context: $ARGUMENTS").unwrap();
        std::fs::write(root.join("repo/.agents/prompts/review.md"), "Review $ARGUMENTS").unwrap();
        let templates = load_templates(&root.join("home"), &root.join("repo"), true, false);
        let expanded: Vec<(String, String, Option<String>, String)> =
            templates.iter().map(|t| (t.name.clone(), t.description.clone(), t.argument_hint.clone(), expand_template(t, "HEAD~2").unwrap())).collect();
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(expanded, [("commit".into(), "Commit".into(), Some("[base ref]".into()), "Commit. Context: HEAD~2".into()), ("review".into(), String::new(), None, "Review HEAD~2".into())]);
    }

    #[test]
    fn plan_uses_the_plan_template_when_one_is_loaded() {
        let root = std::env::temp_dir().join(format!("agent-plan-template-{}", std::process::id()));
        std::fs::create_dir_all(root.join("home/prompts")).unwrap();
        let builtin = expand_builtin(&load_templates(&root.join("home"), &root, true, false), PLAN, "add login");
        std::fs::write(root.join("home/prompts/plan.md"), "My plan for $ARGUMENTS").unwrap();
        let custom = expand_builtin(&load_templates(&root.join("home"), &root, true, false), PLAN, "add login");
        std::fs::remove_dir_all(&root).unwrap();
        assert!(builtin.unwrap().contains("Task: add login"));
        assert_eq!(custom.unwrap(), "My plan for add login");
    }

    #[test]
    fn eval_builder_carries_the_review_it_tests_and_reviewer_picks_the_other_eval() {
        let root = std::env::temp_dir().join(format!("agent-eval-builder-{}", std::process::id()));
        std::fs::create_dir_all(root.join("home/prompts")).unwrap();
        let templates = || load_templates(&root.join("home"), &root, true, false);
        let review = expand_builtin(&templates(), CODE_REVIEW, "main").unwrap();
        let eval = expand_eval_builder(&templates(), "don't count the \"flaky\" #412").unwrap();
        let reviewer = expand_eval_builder(&templates(), "reviewer").unwrap();
        assert_eq!(expand_eval_builder(&templates(), "classifier").unwrap(), reviewer);
        std::fs::write(root.join("home/prompts/code-review.md"), "Our review of $ARGUMENTS").unwrap();
        let custom = expand_eval_builder(&templates(), "").unwrap();
        std::fs::remove_dir_all(&root).unwrap();
        assert!(review.contains("Target: main") && review.contains("REVIEW.md"));
        assert!(eval.contains("My note: don't count the \"flaky\" #412\n") && eval.contains("<code_review_prompt>\nReview a change") && eval.contains("Target: <range>"));
        assert!(reviewer.contains("agent eval-reviewer") && !reviewer.contains("<code_review_prompt>"));
        assert!(custom.ends_with("<code_review_prompt>\nOur review of <range>\n</code_review_prompt>"));
    }

    #[test]
    fn project_agents_dir_is_found_from_a_subdirectory_up_to_the_git_root() {
        let root = std::env::temp_dir().join(format!("agent-project-dir-{}", std::process::id()));
        std::fs::create_dir_all(root.join(".agents")).unwrap();
        std::fs::create_dir_all(root.join("home")).unwrap();
        std::fs::create_dir_all(root.join("repo/.git")).unwrap();
        std::fs::create_dir_all(root.join("repo/.agents/prompts")).unwrap();
        std::fs::create_dir_all(root.join("repo/src")).unwrap();
        std::fs::write(root.join(".agents/APPEND_SYSTEM.md"), "outside the repo").unwrap();
        std::fs::write(root.join("repo/.agents/SYSTEM.md"), "repo system").unwrap();
        std::fs::write(root.join("repo/.agents/prompts/review.md"), "Review").unwrap();
        let cwd = root.join("repo/src");
        let templates: Vec<String> = load_templates(&root.join("home"), &cwd, true, false).into_iter().map(|t| t.name).collect();
        let system = system_prompt(&root.join("home"), &cwd, true, |_| true, false, ContextSource::Both);
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(templates, ["review"]);
        assert!(system.starts_with("repo system") && !system.contains("outside the repo"), "{system}");
    }

    #[test]
    fn same_named_skills_and_prompts_follow_the_priority_and_name_what_they_shadow() {
        let root = std::env::temp_dir().join(format!("agent-conflicts-{}", std::process::id()));
        let (home, repo) = (root.join("home"), root.join("repo"));
        for dir in [home.join("skills/tdd"), home.join("prompts"), repo.join(".git"), repo.join(".agents/skills/tdd"), repo.join(".agents/prompts")] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let (global_skill, project_skill) = (home.join("skills/tdd/SKILL.md"), repo.join(".agents/skills/tdd/SKILL.md"));
        let (global_prompt, project_prompt) = (home.join("prompts/review.md"), repo.join(".agents/prompts/review.md"));
        for path in [&global_skill, &project_skill, &global_prompt, &project_prompt] {
            std::fs::write(path, "---\ndescription: x\n---\n").unwrap();
        }
        let resolved = |prefer_global| {
            let skills = load_skills(&home, &repo, true, |_| true, prefer_global, ContextSource::Both);
            let templates = load_templates(&home, &repo, true, prefer_global);
            let skill = skills.into_iter().map(|s| (s.path, s.shadows)).collect::<Vec<_>>();
            let template = templates.into_iter().map(|t| (t.path, t.shadows)).collect::<Vec<_>>();
            (skill, template)
        };
        let (project_first, global_first) = (resolved(false), resolved(true));
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(project_first, (vec![(project_skill.clone(), Some(global_skill.clone()))], vec![(project_prompt.clone(), Some(global_prompt.clone()))]));
        assert_eq!(global_first, (vec![(global_skill, Some(project_skill))], vec![(global_prompt, Some(project_prompt))]));
    }

    #[test]
    fn a_skill_fills_its_named_arguments_and_leaves_shell_dollars_alone() {
        let root = std::env::temp_dir().join(format!("agent-skill-arguments-{}", std::process::id()));
        for (name, text) in [
            (
                "deploy",
                "---\ndescription: d\narguments: [env, ref]\n---\nDeploy $ref to $env. First $0, second $ARGUMENTS[1], none $2, $tag. Price \\$1.00, kept \\\\$0. Dir ${CLAUDE_SKILL_DIR}. All: $ARGUMENTS",
            ),
            ("review", "---\ndescription: r\nargument-hint: \"[base]\"\n---\nReview."),
            ("summarize", "---\ndescription: s\n---\nSummarize $0"),
        ] {
            std::fs::create_dir_all(root.join("skills").join(name)).unwrap();
            std::fs::write(root.join("skills").join(name).join("SKILL.md"), text).unwrap();
        }
        let skills = load_skills(&root, &root, true, |_| true, false, ContextSource::Both);
        let body = |text: &str| expand_skill(text, &skills).unwrap().split_once("\n\n").unwrap().1.to_string();
        let (deploy, review, summarize) = (body("/skill:deploy prod \"v1 rc\""), body("/skill:review main"), body("/skill:summarize \"$ARGUMENTS from yesterday\""));
        let hints: Vec<Option<String>> = skills.iter().map(|s| s.argument_hint.clone()).collect();
        std::fs::remove_dir_all(&root).unwrap();
        let dir = root.join("skills").join("deploy");
        assert_eq!(deploy, format!("Deploy v1 rc to prod. First prod, second v1 rc, none $2, $tag. Price $1.00, kept \\\\prod. Dir {}. All: prod \"v1 rc\"\n</skill>", dir.display()));
        assert_eq!(review, "Review.\n</skill>\n\nARGUMENTS: main");
        assert_eq!(summarize, "Summarize $ARGUMENTS from yesterday\n</skill>");
        assert_eq!(hints, [Some("[env] [ref]".to_string()), Some("[base]".to_string()), None]);
    }

    #[test]
    fn a_skill_folder_inside_a_skill_is_a_sub_skill_named_by_its_parent() {
        let root = std::env::temp_dir().join(format!("agent-sub-skills-{}", std::process::id()));
        for (dir, name) in [("review", "review"), ("review/react", "react"), ("review/react/hooks", "hooks"), ("review/references/notes", "notes")] {
            std::fs::create_dir_all(root.join("skills").join(dir)).unwrap();
            std::fs::write(root.join("skills").join(dir).join("SKILL.md"), format!("---\ndescription: {name} things\n---\n{name} body")).unwrap();
        }
        let skills = load_skills(&root, &root, true, |_| true, false, ContextSource::Both);
        let names: Vec<&str> = skills.iter().map(|s| s.name.as_str()).collect();
        let review = expand_skill("/skill:review", &skills).unwrap();
        let react = expand_skill("/skill:review:react", &skills).unwrap();
        let system = system_prompt(&root, &root, true, |_| true, false, ContextSource::Both);
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(names, ["review", "review:react", "review:react:hooks"]);
        assert!(review.contains("Sub-skills, loaded by name like any skill:\n- review:react: react things\n</skill>"), "{review}");
        assert!(react.contains("react body") && react.contains("- review:react:hooks: hooks things"), "{react}");
        assert!(system.contains("- review: review things (sub-skills: review:react)\n") && !system.contains("hooks"), "{system}");
    }

    #[test]
    fn a_skill_installed_by_npx_skills_carries_its_source_repo() {
        let root = std::env::temp_dir().join(format!("agent-skill-source-{}", std::process::id()));
        let home = root.join("home");
        for name in ["tdd", "local"] {
            std::fs::create_dir_all(home.join("skills").join(name)).unwrap();
            std::fs::write(home.join("skills").join(name).join("SKILL.md"), "---\ndescription: x\n---\n").unwrap();
        }
        std::fs::write(home.join(".skill-lock.json"), r#"{"version":3,"skills":{"tdd":{"source":"mattpocock/skills"}}}"#).unwrap();
        let sources: Vec<(String, Option<String>)> = load_skills(&home, &root, true, |_| true, false, ContextSource::Both).into_iter().map(|s| (s.name, s.source)).collect();
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(sources, [("local".to_string(), None), ("tdd".to_string(), Some("mattpocock/skills".to_string()))]);
    }

    #[test]
    fn an_untrusted_project_keeps_its_agents_md_and_loses_its_agents_dir() {
        let root = std::env::temp_dir().join(format!("agent-untrusted-{}", std::process::id()));
        let (home, repo) = (root.join("home"), root.join("repo"));
        for dir in [home.join("skills/global"), repo.join(".git"), repo.join(".agents/skills/project"), repo.join(".agents/prompts")] {
            std::fs::create_dir_all(dir).unwrap();
        }
        for path in [home.join("skills/global/SKILL.md"), repo.join(".agents/skills/project/SKILL.md")] {
            std::fs::write(path, "---\ndescription: x\n---\n").unwrap();
        }
        std::fs::write(repo.join(".agents/prompts/review.md"), "Review").unwrap();
        std::fs::write(repo.join(".agents/SYSTEM.md"), "repo system").unwrap();
        std::fs::write(repo.join("AGENTS.md"), "repo rules").unwrap();
        let skills: Vec<String> = load_skills(&home, &repo, false, |_| true, false, ContextSource::Both).into_iter().map(|s| s.name).collect();
        let templates = load_templates(&home, &repo, false, false);
        let system = system_prompt(&home, &repo, false, |_| true, false, ContextSource::Both);
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(skills, ["global"]);
        assert!(templates.is_empty());
        assert!(!system.contains("repo system") && system.contains("repo rules"), "{system}");
    }

    #[test]
    fn template_placeholders_follow_pi() {
        let args = split_args(r#"src "two words" 'x y' last"#);
        assert_eq!(args, ["src", "two words", "x y", "last"]);
        let cases = [
            ("$1 and $2", "src and two words"),
            ("$@ | $ARGUMENTS", "src two words x y last | src two words x y last"),
            ("${2:-none} ${9:-none} ${@:-none}", "two words none src two words x y last"),
            ("${@:3} / ${@:2:2} / ${@:0:1}", "x y last / two words x y / src"),
            ("$9|$0|$ alone|${1}|$x", "||$ alone|${1}|$x"),
        ];
        for (template, expected) in cases {
            assert_eq!(substitute_args(template, &args), expected, "{template}");
        }
        assert_eq!(substitute_args("${@:-default}", &[]), "default");
        assert_eq!(substitute_args("$1", &["$2".into(), "no".into()]), "$2");
    }

    #[test]
    fn conflicting_skills_and_instructions_follow_priority_and_context_source() {
        let root = std::env::temp_dir().join(format!("agent-conflict-boundaries-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (home, repo) = (root.join("home/.agents"), root.join("repo"));
        let claude_home = root.join("home/.claude");
        for dir in [home.join("skills/deploy"), repo.join(".git"), repo.join(".agents/skills/deploy"), claude_home.clone()] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::write(home.join("skills/deploy/SKILL.md"), "---\ndescription: global deploy\n---\n").unwrap();
        std::fs::write(repo.join(".agents/skills/deploy/SKILL.md"), "---\ndescription: project deploy\n---\n").unwrap();

        // Project priority vs global priority for conflicting skill names.
        let project_wins = load_skills(&home, &repo, true, |_| true, false, ContextSource::Both);
        assert_eq!(project_wins[0].description, "project deploy");
        assert!(project_wins[0].shadows.is_some());
        let global_wins = load_skills(&home, &repo, true, |_| true, true, ContextSource::Both);
        assert_eq!(global_wins[0].description, "global deploy");
        assert!(global_wins[0].shadows.is_some());

        // Instruction precedence: AGENTS.override.md beats AGENTS.md in the same dir; context_source gates CLAUDE.md.
        std::fs::write(repo.join("AGENTS.md"), "base-agents").unwrap();
        std::fs::write(repo.join("AGENTS.override.md"), "override-agents").unwrap();
        std::fs::write(repo.join("CLAUDE.md"), "claude-project").unwrap();
        let both = project_context(&home, &repo, ContextSource::Both, &mut Instructions::default());
        assert!(both.contains("override-agents") && !both.contains("base-agents") && both.contains("claude-project"), "{both}");
        let agents_only = project_context(&home, &repo, ContextSource::Agents, &mut Instructions::default());
        assert!(agents_only.contains("override-agents") && !agents_only.contains("claude-project"), "{agents_only}");
        let claude_only = project_context(&home, &repo, ContextSource::Claude, &mut Instructions::default());
        assert!(claude_only.contains("claude-project") && !claude_only.contains("override-agents"), "{claude_only}");

        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
fn write_marker(path: PathBuf, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// The marker lines of `text` in order.
#[cfg(test)]
fn markers(text: &str) -> Vec<&str> {
    text.lines().filter(|line| line.starts_with("M-")).collect()
}

#[test]
fn claude_files_load_in_the_order_of_claude_code_2_1_357() {
    let home = crate::process::canonicalize(std::env::temp_dir()).unwrap().join(format!("agent-hierarchy-{}", std::process::id()));
    let (repo, app) = (home.join("repo"), home.join("repo/app"));
    write_marker(home.join(".claude/CLAUDE.md"), "M-user");
    write_marker(home.join(".claude/rules/a.md"), "M-user-rule");
    write_marker(home.join(".claude/rules/py.md"), "---\npaths: sub/*.py\n---\nM-user-py");
    std::fs::create_dir_all(repo.join(".git")).unwrap();
    for (name, dir) in [("repo", &repo), ("app", &app), ("sub", &app.join("sub"))] {
        write_marker(dir.join("CLAUDE.md"), &format!("M-{name}\n@AGENTS.md\n@../CLAUDE.local.md"));
        write_marker(dir.join("AGENTS.md"), &format!("M-{name}-agents"));
        write_marker(dir.join(".claude/CLAUDE.md"), &format!("M-{name}-dot"));
        write_marker(dir.join(".claude/rules/z.md"), &format!("M-{name}-rule"));
        write_marker(dir.join(".claude/rules/deep/py.md"), &format!("---\npaths:\n  - \"**/*.py\"\n---\nM-{name}-py"));
        write_marker(dir.join("CLAUDE.local.md"), &format!("M-{name}-local"));
    }
    let mut settings = crate::settings::load(&home).unwrap();
    let mut trace = Instructions::default();
    let launch = ["M-user", "M-user-rule", "M-repo", "M-repo-agents", "M-repo-dot", "M-repo-rule", "M-repo-local", "M-app", "M-app-agents", "M-app-dot", "M-app-rule", "M-app-local"];
    for source in [ContextSource::Claude, ContextSource::Both] {
        settings.context_source = source;
        assert_eq!(markers(&trace.build(&home.join(".agents"), &app, &settings)), launch);
    }
    let mut loaded = HashSet::new();
    let mut touch = |file: &str| nested_with_sources(&app, &[], &app.join(file), &mut loaded, ContextSource::Claude, &mut trace);
    assert_eq!(touch("x.rs"), "");
    assert_eq!(markers(&touch("sub/new.py")), ["M-user-py", "M-sub", "M-sub-agents", "M-sub-dot", "M-sub-rule", "M-sub-local", "M-sub-py", "M-repo-py", "M-app-py"]);
    assert_eq!(touch("sub/other.py"), "");
    settings.claude_md_excludes = vec!["**/.claude/rules/**".into(), "**/CLAUDE.local.md".into()];
    let excluded = trace.build(&home.join(".agents"), &app, &settings);
    std::fs::remove_dir_all(home).unwrap();
    assert!(!excluded.contains("-rule") && !excluded.contains("-local") && excluded.contains("M-app-dot"), "{excluded}");
}

#[test]
fn the_claude_layout_reads_agents_md_only_without_a_project_claude_md() {
    let home = crate::process::canonicalize(std::env::temp_dir()).unwrap().join(format!("agent-agents-fallback-{}", std::process::id()));
    let repo = home.join("repo");
    write_marker(home.join(".claude/CLAUDE.md"), "M-user");
    write_marker(repo.join("AGENTS.md"), "M-agents");
    write_marker(repo.join(".claude/AGENTS.md"), "M-dot-agents");
    write_marker(repo.join("one/AGENTS.md"), "M-one-agents");
    write_marker(repo.join("two/AGENTS.md"), "M-two-agents");
    write_marker(repo.join("two/CLAUDE.md"), "M-two");
    let mut settings = crate::settings::load(&home).unwrap();
    settings.context_source = ContextSource::Claude;
    let mut trace = Instructions::default();
    assert_eq!(markers(&trace.build(&home.join(".agents"), &repo, &settings)), ["M-user", "M-agents", "M-dot-agents"]);
    let mut loaded = HashSet::new();
    let mut touch = |trace: &mut Instructions, dir: &str| nested_with_sources(&repo, &[], &repo.join(dir).join("x.rs"), &mut loaded, ContextSource::Claude, trace);
    assert_eq!(markers(&touch(&mut trace, "one")), ["M-one-agents"]);
    assert_eq!(markers(&touch(&mut trace, "two")), ["M-two"]);
    write_marker(repo.join("CLAUDE.local.md"), "M-local");
    let with_local = trace.build(&home.join(".agents"), &repo, &settings);
    std::fs::remove_dir_all(home).unwrap();
    assert_eq!(markers(&with_local), ["M-user", "M-local"]);
}

#[test]
fn a_worktree_inside_its_main_checkout_takes_only_the_local_file_from_it() {
    let home = crate::process::canonicalize(std::env::temp_dir()).unwrap().join(format!("agent-worktree-context-{}", std::process::id()));
    let (repo, worktree) = (home.join("repo"), home.join("repo/.agents/worktrees/w"));
    for (name, dir) in [("main", &repo), ("tree", &worktree)] {
        write_marker(dir.join("CLAUDE.md"), &format!("M-{name}"));
        write_marker(dir.join("AGENTS.md"), &format!("M-{name}-agents"));
        write_marker(dir.join(".claude/rules/py.md"), &format!("---\npaths: x.py\n---\nM-{name}-py"));
    }
    write_marker(repo.join("CLAUDE.local.md"), "M-main-local");
    write_marker(repo.join(".git/worktrees/w/gitdir"), &worktree.join(".git").display().to_string());
    write_marker(worktree.join(".git"), &format!("gitdir: {}", repo.join(".git/worktrees/w").display()));
    let settings = crate::settings::load(&home).unwrap();
    let mut trace = Instructions::default();
    let system = trace.build(&home.join(".agents"), &worktree, &settings);
    let touched = nested_with_sources(&worktree, &[], &worktree.join("x.py"), &mut HashSet::new(), ContextSource::Both, &mut trace);
    std::fs::remove_dir_all(home).unwrap();
    assert_eq!(markers(&system), ["M-main-local", "M-tree", "M-tree-agents"]);
    assert_eq!(markers(&touched), ["M-tree-py"]);
}

#[cfg(unix)]
#[test]
fn a_project_rule_linked_from_outside_needs_the_import_approval() {
    let home = crate::process::canonicalize(std::env::temp_dir()).unwrap().join(format!("agent-linked-rule-{}", std::process::id()));
    let repo = home.join("repo");
    let target = home.join("shared/secret.md");
    write_marker(target.clone(), "M-linked");
    write_marker(repo.join(".claude/rules/own.md"), "M-own");
    std::os::unix::fs::symlink(home.join("shared"), repo.join(".claude/rules/shared")).unwrap();
    let mut settings = crate::settings::load(&home).unwrap();
    let agent_dir = home.join(".agents");
    let mut trace = Instructions::default();
    let unanswered = trace.build(&agent_dir, &repo, &settings);
    let asked = external_imports(&agent_dir, &repo, &settings);
    let pending = trace.sources.iter().find(|row| row.status == SourceStatus::Pending).unwrap().clone();
    assert!(trace.approve(&pending));
    let approved_once = trace.build(&agent_dir, &repo, &settings);
    settings.external_imports.insert(trust_root(&repo).display().to_string(), true);
    let approved = Instructions::default().build(&agent_dir, &repo, &settings);
    std::fs::remove_dir_all(home).unwrap();
    assert_eq!(markers(&unanswered), ["M-own"]);
    assert_eq!(asked, [target]);
    assert_eq!(markers(&approved_once), ["M-own", "M-linked"]);
    assert_eq!(markers(&approved), ["M-own", "M-linked"]);
}

#[test]
fn parent_imports_follow_the_project_boundary_and_exact_approval() {
    use std::fs;
    let home = std::env::temp_dir().join(format!("agent-parent-{}", std::process::id()));
    let jj = home.join("JJ");
    let project = jj.join("Projekty AI/3D");
    let cwd = project.join("tablet");
    let skill = project.join(".claude/skills/projekt-3d/SKILL.md");
    for dir in [cwd.as_path(), &home.join(".claude"), skill.parent().unwrap()] {
        fs::create_dir_all(dir).unwrap();
    }
    fs::write(home.join(".claude/CLAUDE.md"), "global-marker").unwrap();
    fs::write(jj.join("CLAUDE.md"), "jj-marker").unwrap();
    fs::write(project.join("CLAUDE.md"), "3d-marker\n@.claude/skills/projekt-3d/SKILL.md").unwrap();
    fs::write(&skill, "skill-marker\n@other.md").unwrap();
    fs::write(skill.with_file_name("other.md"), "second-marker").unwrap();
    let agent_dir = home.join(".agents");
    let mut trace = Instructions::default();
    let mut settings = crate::settings::load(&home).unwrap();
    let system = trace.build(&agent_dir, &cwd, &settings);
    assert!(system.contains("global-marker") && system.contains("jj-marker") && system.contains("3d-marker"));
    assert!(!system.contains("skill-marker") && !system.contains("@.claude"));
    let pending = trace.sources.iter().find(|r| r.status == SourceStatus::Pending).unwrap();
    trace.approved.insert((pending.parent.clone().unwrap(), pending.path.clone()));
    let approved = trace.build(&agent_dir, &cwd, &settings);
    assert_eq!(approved.matches("skill-marker").count(), 1);
    assert!(!approved.contains("second-marker"));
    trace.approved.clear();
    assert!(trace.build(&agent_dir, &project, &settings).contains("second-marker"));
    fs::create_dir(cwd.join(".git")).unwrap();
    assert!(!trace.build(&agent_dir, &cwd, &settings).contains("skill-marker"));
    fs::rename(cwd.join(".git"), project.join(".git")).unwrap();
    assert!(trace.build(&agent_dir, &cwd, &settings).contains("second-marker"));
    settings.claude_md_excludes = vec![r".claude\skills\**\SKILL.md".into()];
    assert!(!trace.build(&agent_dir, &cwd, &settings).contains("skill-marker"));
    assert!(trace.sources.iter().any(|r| r.status == SourceStatus::Excluded));
    fs::write(project.join("AGENTS.md"), "native-marker").unwrap();
    settings.context_source = ContextSource::Agents;
    let native = trace.build(&agent_dir, &cwd, &settings);
    assert!(native.contains("native-marker") && !native.contains("jj-marker"));
    settings.context_source = ContextSource::Both;
    settings.claude_md_excludes = vec!["AGENTS.md".into()];
    assert!(trace.build(&agent_dir, &cwd, &settings).contains("native-marker"));
    settings.instruction_excludes = vec![skill.to_string_lossy().to_string()];
    let filtered = trace.build(&agent_dir, &cwd, &settings);
    assert!(!filtered.contains("skill-marker") && filtered.contains("3d-marker"));
    assert!(trace.sources.iter().any(|r| r.status == SourceStatus::Excluded && r.path.ends_with("projekt-3d/SKILL.md")));
    settings.instruction_excludes = vec!["AGENTS.md".into()];
    assert!(!trace.build(&agent_dir, &cwd, &settings).contains("native-marker"));
    fs::remove_dir_all(home).unwrap();
}
