//! What a new session may choose and what creating it would do, read without writing anything: the repository, the
//! refs to start from, the branch name, the mode (the checkout itself, a new worktree, one that exists) and a dry run
//! of the copy, the links, the submodules and the scripts. Every type here crosses the IPC as it is.

use serde_json::Value;

use super::*;

/// Where a new session works, as the page names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// The folder itself.
    Local,
    /// A new worktree and branch.
    New,
    /// A worktree that exists.
    Existing,
}

/// The mode the page picked, with what it needs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum Pick {
    Local,
    New {
        /// The ref the branch starts from; empty is the options' default.
        start_from: String,
        /// The branch prefix; `None` is the project's.
        prefix: Option<String>,
        /// The repositories of a project folder that holds several; empty when the folder is one repository.
        repositories: Vec<String>,
    },
    Existing {
        path: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum RefKind {
    Local,
    Remote,
    Tag,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RefChoice {
    pub name: String,
    pub kind: RefKind,
    /// The branch the checkout has out.
    pub current: bool,
}

/// A worktree of the repository, for the "existing worktree" mode and the inventory.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ExistingWorktree {
    pub path: String,
    /// Empty on a detached HEAD.
    pub branch: String,
    /// Agent made it: only these are ever merged or removed.
    pub made_by_agent: bool,
    /// Files with uncommitted changes.
    pub dirty: u32,
    /// A turn of a running session works in it.
    pub in_use: bool,
    /// Git still lists it, but its folder is gone.
    pub prunable: bool,
    /// When its folder last changed, in milliseconds; 0 when unknown.
    pub modified: u64,
}

/// A repository inside a project folder that is not one itself.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RepoChoice {
    pub path: String,
    pub name: String,
    pub branch: String,
    /// No commit yet: it cannot start a worktree.
    pub unborn: bool,
    /// Picked by default: every repository when there are at most 8, none when there are more.
    pub selected: bool,
}

/// The most repositories picked without the user's hand.
const AUTO_SELECT: usize = 8;
/// The most worktrees `options` lists, so a repository with hundreds of them stays quick.
const EXISTING_SHOWN: usize = 30;
/// The most repositories discovery lists.
const REPOS_SHOWN: usize = 128;

/// Everything the new-session controls show for a project folder.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Options {
    /// The main checkout; empty when the folder is not inside a repository.
    pub repo: String,
    pub repo_name: String,
    /// Why the worktree modes are off, said to the user; `None` when they are on.
    pub blocked: Option<String>,
    /// HEAD points at a commit, not a branch.
    pub detached: bool,
    pub refs: Vec<RefChoice>,
    /// The ref a new worktree starts from unless the user picks another.
    pub start_from: String,
    pub branch_prefix: String,
    pub default_mode: Mode,
    /// The modes the page offers, in the order `mod+shift+x` cycles them.
    pub modes: Vec<Mode>,
    pub existing: Vec<ExistingWorktree>,
    /// The repositories of a folder that holds several; empty when the folder is one repository.
    pub repositories: Vec<RepoChoice>,
}

impl Options {
    fn closed(reason: String) -> Options {
        Options {
            repo: String::new(),
            repo_name: String::new(),
            blocked: Some(reason),
            detached: false,
            refs: Vec::new(),
            start_from: String::new(),
            branch_prefix: WorktreeDefaults::default().branch_prefix,
            default_mode: Mode::Local,
            modes: vec![Mode::Local],
            existing: Vec::new(),
            repositories: Vec::new(),
        }
    }
}

/// The choices for `project`: never an error, so the page always has something to show. A folder that cannot start a
/// worktree says why and offers the local mode alone.
pub fn options(root: &Path, project: &Path, layers: &Layers, busy: &[PathBuf]) -> Options {
    if !project.is_dir() {
        return Options { modes: Vec::new(), ..Options::closed(format!("{} does not exist.", project.display())) };
    }
    let repo = match repo_of(project) {
        Ok(repo) if attached_folders(project, layers).is_empty() => repo,
        _ => {
            let mut repositories = match project_repos(project, layers) {
                Ok(repos) => repos,
                Err(error) => return Options::closed(error),
            };
            if let Some(paths) = layers.over(project).ok().and_then(|settings| settings.worktree.repositories) {
                for repo in &mut repositories {
                    repo.selected = !repo.unborn && paths.iter().any(|entry| project.join(entry) == Path::new(&repo.path));
                }
            }
            if repositories.is_empty() {
                return Options::closed(format!("{} is not inside a Git repository, so the session works in the folder itself.", project.display()));
            }
            let mut found = Options::closed(String::new());
            found.blocked = None;
            found.modes = vec![Mode::Local, Mode::New];
            found.repo_name = project.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            found.default_mode = default_mode(project, layers);
            found.refs = union_of_branches(&repositories);
            found.repositories = repositories;
            return found;
        }
    };
    let mut found = Options::closed(String::new());
    found.repo = repo.to_string_lossy().into_owned();
    found.repo_name = repo.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    if git(&repo, &["rev-parse", "--verify", "--quiet", "HEAD"]).is_err() {
        found.blocked = Some(format!("{} has no commits yet. Make a first commit to start a worktree.", repo.display()));
        return found;
    }
    let project_file = match ProjectFile::read(&repo, layers) {
        Ok(file) => file,
        Err(error) => {
            found.blocked = Some(error);
            return found;
        }
    };
    found.branch_prefix = project_file.worktree.branch_prefix.clone();
    let current = git(&repo, &["branch", "--show-current"]).unwrap_or_default();
    found.detached = current.is_empty();
    found.refs = refs(&repo, &current).unwrap_or_default();
    found.start_from = preferred_base(&repo, default_start(&repo, project_file.worktree.start_from.as_deref(), &current), layers);
    found.default_mode = default_mode(&repo, layers);
    found.existing = list_existing(root, &repo, busy);
    found.blocked = None;
    found.modes = vec![Mode::Local, Mode::New];
    if found.existing.iter().any(|worktree| !worktree.prunable) {
        found.modes.push(Mode::Existing);
    }
    found
}

pub fn default_mode(project: &Path, layers: &Layers) -> Mode {
    let t3 = read_json::<Value>(&project.join("t3.json")).ok().flatten().unwrap_or_default();
    match [&layers.policy, &layers.project, &layers.user, &t3, &layers.defaults].iter().find_map(|value| value["defaultThreadEnvMode"].as_str()) {
        Some("worktree") => Mode::New,
        _ => Mode::Local,
    }
}

fn refs(repo: &Path, current: &str) -> Result<Vec<RefChoice>, String> {
    let listed = git(repo, &["for-each-ref", "--sort=-committerdate", "--format=%(refname)", "refs/heads", "refs/remotes", "refs/tags"])?;
    let mut choices = Vec::new();
    for name in listed.lines().filter(|name| !name.ends_with("/HEAD")) {
        let (kind, short) = if let Some(short) = name.strip_prefix("refs/heads/") {
            (RefKind::Local, short)
        } else if let Some(short) = name.strip_prefix("refs/remotes/") {
            (RefKind::Remote, short)
        } else if let Some(short) = name.strip_prefix("refs/tags/") {
            (RefKind::Tag, short)
        } else {
            continue;
        };
        choices.push(RefChoice { name: short.to_string(), kind, current: kind == RefKind::Local && short == current });
    }
    Ok(choices)
}

/// Keep a configured start point visible even before the first fetch. A plan with
/// an unresolved ref reports the problem instead of branching from a different commit.
fn default_start(repo: &Path, configured: Option<&str>, current: &str) -> String {
    if let Some(configured) = configured.filter(|name| !name.trim().is_empty()) {
        return configured.to_string();
    }
    if !current.is_empty() {
        return current.to_string();
    }
    git(repo, &["rev-parse", "--short", "HEAD"]).unwrap_or_default()
}

/// Whether the project's own default branch has every commit of `start`, so none of a pull request that nobody merged.
/// The default branch is what a new worktree starts from by default, or the one `origin` names, here or there. Of
/// another branch that is fetched first nobody knows yet what comes, so the answer is no.
pub fn on_default_branch(repo: &Path, start: &str, layers: &Layers) -> Result<bool, String> {
    let start = check_start_ref(repo, &preferred_base(repo, layout::base_ref(repo, start)?, layers))?;
    let file = ProjectFile::read(repo, layers)?;
    let current = git(repo, &["branch", "--show-current"]).unwrap_or_default();
    let mut own = vec![preferred_base(repo, default_start(repo, file.worktree.start_from.as_deref(), &current), layers)];
    let named = git(repo, &["symbolic-ref", "--quiet", "--short", "refs/remotes/origin/HEAD"]).unwrap_or_default();
    let names = named.strip_prefix("origin/").map_or_else(|| vec!["main", "master"], |name| vec![name]);
    own.extend(names.iter().flat_map(|name| [name.to_string(), format!("origin/{name}")]));
    let holds = |branch: &String| git(repo, &["merge-base", "--is-ancestor", "--end-of-options", &start.commit, branch]).is_ok();
    Ok(own.contains(&start.name) || start.remote.is_none() && own.iter().any(holds))
}

/// Keep tags, SHAs and explicitly remote refs intact. A tracked upstream can
/// point at a differently named branch, including one on another remote.
pub(super) fn preferred_base(repo: &Path, base: String, layers: &Layers) -> String {
    if ![&layers.policy, &layers.project, &layers.user, &layers.defaults].iter().find_map(|value| value["newWorktreesStartFromOrigin"].as_bool()).unwrap_or_default() {
        return base;
    }
    let local = format!("refs/heads/{base}");
    if git(repo, &["show-ref", "--verify", "--quiet", &local]).is_err() {
        return base;
    }
    let upstream = git(repo, &["for-each-ref", "--format=%(upstream)", &local]).unwrap_or_default();
    for candidate in [upstream, format!("refs/remotes/origin/{base}")] {
        if let Some(remote) = candidate.strip_prefix("refs/remotes/")
            && git(repo, &["show-ref", "--verify", "--quiet", &candidate]).is_ok()
            && check_start_ref(repo, remote).is_ok_and(|found| found.remote.is_some())
        {
            return remote.to_string();
        }
    }
    base
}

fn union_of_branches(repositories: &[RepoChoice]) -> Vec<RefChoice> {
    let mut names: Vec<String> = Vec::new();
    for choice in repositories.iter().filter(|choice| !choice.unborn) {
        for found in refs(Path::new(&choice.path), "").unwrap_or_default().into_iter().filter(|found| found.kind == RefKind::Local) {
            if !names.contains(&found.name) {
                names.push(found.name);
            }
        }
    }
    names.into_iter().map(|name| RefChoice { name, kind: RefKind::Local, current: false }).collect()
}

/// One worktree git lists.
pub struct Listed {
    pub path: PathBuf,
    pub branch: String,
    pub prunable: bool,
}

/// The linked worktrees of `repo` as git lists them, the main checkout left out.
pub fn list_worktrees(repo: &Path) -> Result<Vec<Listed>, String> {
    let output = git(repo, &["worktree", "list", "--porcelain", "-z"])?;
    let mut listed = Vec::new();
    let mut current: Option<Listed> = None;
    for field in output.split('\0') {
        if let Some(path) = field.strip_prefix("worktree ") {
            listed.extend(current.take());
            current = Some(Listed { path: git_path(path), branch: String::new(), prunable: false });
        } else if let Some(entry) = current.as_mut() {
            if let Some(branch) = field.strip_prefix("branch refs/heads/") {
                entry.branch = branch.to_string();
            } else if field == "prunable" || field.starts_with("prunable ") {
                entry.prunable = true;
            }
        }
    }
    listed.extend(current);
    listed.retain(|entry| !same_dir(&entry.path, repo) && entry.path != repo);
    Ok(listed)
}

fn list_existing(root: &Path, repo: &Path, busy: &[PathBuf]) -> Vec<ExistingWorktree> {
    let canonical = |path: &Path| crate::workspace::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mut worktrees: Vec<ExistingWorktree> = list_worktrees(repo)
        .unwrap_or_default()
        .into_iter()
        .take(EXISTING_SHOWN)
        .map(|entry| {
            let modified =
                std::fs::metadata(&entry.path).and_then(|meta| meta.modified()).ok().and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |since| since.as_millis() as u64);
            let (made_by_agent, dirty) = if entry.prunable || !entry.path.is_dir() {
                (false, 0)
            } else {
                (Worktree::of(&entry.path).is_ok_and(|worktree| worktree.made_by_ade()), uncommitted(&entry.path).map_or(0, |files| files.len() as u32))
            };
            let in_use = busy.iter().any(|dir| canonical(dir).starts_with(canonical(&entry.path)));
            ExistingWorktree { path: entry.path.to_string_lossy().into_owned(), branch: entry.branch, made_by_agent, dirty, in_use, prunable: entry.prunable || !entry.path.exists(), modified }
        })
        .collect();
    let _ = root;
    // The most recently touched first: the one the user left a moment ago is the one `mod+shift+l` reuses.
    worktrees.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.path.cmp(&b.path)));
    worktrees
}

/// The existing worktree at `path`, only when git lists it for `repo`: the page never names a folder to work in.
pub fn existing(root: &Path, repo: &Path, path: &Path, busy: &[PathBuf]) -> Result<ExistingWorktree, String> {
    let listed = list_existing(root, repo, busy);
    let found = listed.into_iter().find(|worktree| same_dir(Path::new(&worktree.path), path) || Path::new(&worktree.path) == path);
    match found {
        None => Err(format!("{} is not a worktree of {}.", path.display(), repo.display())),
        Some(worktree) if worktree.prunable => Err(format!("{} no longer exists. Remove the stale entry first (prune), then pick another worktree.", worktree.path)),
        Some(worktree) => Ok(worktree),
    }
}

/// What is wrong with `name` as a branch, said in a sentence; `None` when git's own rules accept it too is decided by
/// `preview_branch`.
pub fn branch_rule(name: &str) -> Option<String> {
    let bad = |what: &str| Some(format!("The branch name {name:?} {what}."));
    if name.is_empty() {
        return Some("The branch name is empty.".into());
    }
    if name.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return bad("cannot contain spaces or control characters");
    }
    if let Some(c) = name.chars().find(|c| "~^:?*[\\".contains(*c)) {
        return bad(&format!("cannot contain {c:?}"));
    }
    if name.contains("..") {
        return bad("cannot contain \"..\"");
    }
    if name.contains("@{") || name == "@" {
        return bad("cannot be \"@\" or contain \"@{\"");
    }
    if name.starts_with('-') {
        return bad("cannot start with \"-\"");
    }
    if name.starts_with('/') || name.ends_with('/') || name.contains("//") {
        return bad("cannot start or end with \"/\" or contain \"//\"");
    }
    if name.ends_with('.') || name.ends_with(".lock") || name.split('/').any(|part| part.ends_with(".lock")) {
        return bad("cannot end with \".\" or \".lock\"");
    }
    if name.split('/').any(|part| part.starts_with('.')) {
        return bad("cannot have a part that starts with \".\"");
    }
    None
}

/// A branch name checked before anything is created.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct BranchPreview {
    /// The full name: prefix and name.
    pub name: String,
    pub error: Option<String>,
    /// A branch of that name exists already.
    pub taken: bool,
    /// The first free name close to it, when `taken`.
    pub suggestion: Option<String>,
}

/// The branch `prefix` and `name` make: the rules above, then git's own, then whether it is free.
pub fn preview_branch(repo: &Path, prefix: &str, name: &str) -> BranchPreview {
    let full = format!("{prefix}{name}");
    let mut preview = BranchPreview { name: full.clone(), error: None, taken: false, suggestion: None };
    if let Some(rule) = branch_rule(&full) {
        preview.error = Some(rule);
        return preview;
    }
    if git(repo, &["check-ref-format", "--branch", &full]).is_err() {
        preview.error = Some(format!("Git does not accept {full:?} as a branch name."));
        return preview;
    }
    let taken = |branch: &str| git(repo, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{branch}")]).is_ok();
    if taken(&full) {
        preview.taken = true;
        preview.suggestion = (2..100).map(|n| format!("{full}-{n}")).find(|candidate| !taken(candidate));
        preview.error = Some(format!("The branch {full} already exists; Agent does not share a branch between sessions."));
    }
    preview
}

/// A start point that resolves to a commit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct StartRef {
    pub name: String,
    pub commit: String,
    /// The remote it is fetched from first; `None` for a branch, tag or commit of this repository.
    pub remote: Option<String>,
}

pub fn check_start_ref(repo: &Path, reference: &str) -> Result<StartRef, String> {
    if reference.is_empty() || reference.starts_with('-') {
        return Err(format!("{reference:?} is not a branch, tag or commit to start from."));
    }
    let commit = git(repo, &["rev-parse", "--verify", "--quiet", "--end-of-options", &format!("{reference}^{{commit}}")])
        .map_err(|_| format!("{reference} is not a branch, tag or commit of {}.", repo.display()))?;
    let remote = remote_branch(repo, reference)?.map(|(remote, _)| remote.to_string());
    Ok(StartRef { name: reference.to_string(), commit, remote })
}

/// A script that would run, and whether it may.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ScriptPlan {
    /// The exact text the user approves.
    pub script: String,
    /// `agent.json`, `t3.json` or `Agent settings`.
    pub file: String,
    /// The git object hash of the text: what an approval is keyed on.
    pub hash: String,
    pub approved: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SharedPlan {
    pub name: String,
    /// The main checkout has it: nothing is linked otherwise.
    pub present: bool,
}

/// What creating a session would do. Nothing was changed to make it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Plan {
    pub mode: Mode,
    pub repo: String,
    /// The new branch; empty outside the new-worktree mode.
    pub branch: String,
    /// Where the session works.
    pub path: String,
    pub start_from: String,
    pub base_commit: String,
    pub setup: Option<ScriptPlan>,
    pub cleanup: Option<ScriptPlan>,
    /// Files `.worktreeinclude` copies, the first 50.
    pub copies: Vec<String>,
    pub copies_total: u32,
    pub shared: Vec<SharedPlan>,
    /// `none`, `init` or `recursive`.
    pub submodules: String,
    pub submodule_paths: Vec<String>,
    pub sparse: Vec<String>,
    /// The agent waits for the setup script before it starts.
    pub wait_for_setup: bool,
    /// What stops the creation: a taken branch, a bad ref, an existing folder. Empty when it can go ahead.
    pub problems: Vec<String>,
    /// What the user should know, none of it blocking.
    pub warnings: Vec<String>,
}

const COPIES_SHOWN: usize = 50;

/// A dry run of `pick` for `project`. `id` names the session: its branch after the prefix and its folder.
pub fn plan(root: &Path, project: &Path, layers: &Layers, pick: &Pick, id: &str, busy: &[PathBuf]) -> Result<Plan, String> {
    let repo = repo_of(project);
    let mut plan = Plan {
        mode: Mode::Local,
        repo: repo.as_ref().map(|path| path.to_string_lossy().into_owned()).unwrap_or_default(),
        branch: String::new(),
        path: project.to_string_lossy().into_owned(),
        start_from: String::new(),
        base_commit: String::new(),
        setup: None,
        cleanup: None,
        copies: Vec::new(),
        copies_total: 0,
        shared: Vec::new(),
        submodules: "none".into(),
        submodule_paths: Vec::new(),
        sparse: Vec::new(),
        wait_for_setup: true,
        problems: Vec::new(),
        warnings: Vec::new(),
    };
    if matches!(pick,Pick::New { repositories,.. } if !repositories.is_empty()) && !attached_folders(project, layers).is_empty() {
        plan.repo.clear();
        return layout_plan(root, project, layers, pick, id, plan);
    }
    let Ok(repo) = repo else {
        return layout_plan(root, project, layers, pick, id, plan);
    };
    match pick {
        Pick::Local => {
            plan.branch = git(project, &["branch", "--show-current"]).unwrap_or_default();
            Ok(plan)
        }
        Pick::Existing { path } => {
            plan.mode = Mode::Existing;
            match existing(root, &repo, Path::new(path), busy) {
                Ok(found) => {
                    plan.path = found.path;
                    plan.branch = found.branch;
                    if found.in_use {
                        plan.warnings.push("A running session works in this worktree; both would change the same files.".into());
                    }
                    if found.dirty > 0 {
                        plan.warnings.push(format!("It has {} file(s) with uncommitted changes.", found.dirty));
                    }
                }
                Err(error) => plan.problems.push(error),
            }
            Ok(plan)
        }
        Pick::New { start_from, prefix, .. } => {
            plan.mode = Mode::New;
            let file = ProjectFile::read(&repo, layers)?;
            let prefix = prefix.clone().unwrap_or_else(|| file.worktree.branch_prefix.clone());
            let start =
                if start_from.is_empty() { default_start(&repo, file.worktree.start_from.as_deref(), &git(&repo, &["branch", "--show-current"]).unwrap_or_default()) } else { start_from.clone() };
            let start = preferred_base(&repo, start, layers);
            plan.start_from = start.clone();
            match check_start_ref(&repo, &start) {
                Ok(found) => {
                    plan.base_commit = found.commit;
                    if let Some(remote) = found.remote {
                        plan.warnings.push(format!("{remote} is fetched first; offline, the local copy of {start} is used."));
                    }
                }
                Err(error) => plan.problems.push(error),
            }
            let branch = preview_branch(&repo, &prefix, id);
            plan.branch = branch.name;
            plan.problems.extend(branch.error);
            let path = worktree_path(root, &repo, id);
            if path.symlink_metadata().is_ok() {
                plan.problems.push(format!("{} already exists; Agent does not share a worktree between sessions.", path.display()));
            }
            plan.path = path.to_string_lossy().into_owned();
            let script = |text: &str, file: &str| -> Result<Option<ScriptPlan>, String> {
                if text.is_empty() {
                    return Ok(None);
                }
                Ok(Some(ScriptPlan { script: text.to_string(), file: file.to_string(), hash: script_hash(text)?, approved: approved(root, &repo, text)? }))
            };
            plan.setup = script(&file.scripts.setup, file.setup_file)?;
            plan.cleanup = script(&file.scripts.cleanup, file.cleanup_file)?;
            if plan.setup.as_ref().is_some_and(|setup| !setup.approved) {
                plan.warnings.push("The setup script is not approved: it runs only after you approve this exact text.".into());
            }
            plan.wait_for_setup = !file.setup_in_background;
            let included = included_files(&repo)?;
            plan.copies_total = included.len() as u32;
            plan.copies = included.into_iter().take(COPIES_SHOWN).collect();
            for name in &file.worktree.shared {
                let present = repo.join(name).exists();
                if !present {
                    plan.warnings.push(format!("{name} does not exist in the main checkout; nothing is linked."));
                }
                plan.shared.push(SharedPlan { name: name.clone(), present });
            }
            plan.submodules = match file.worktree.submodules {
                Submodules::None => "none",
                Submodules::Init => "init",
                Submodules::Recursive => "recursive",
            }
            .into();
            plan.submodule_paths = submodule_paths(&repo);
            plan.sparse = file.worktree.sparse.clone();
            if !plan.sparse.is_empty() && file.worktree.submodules != Submodules::None {
                plan.warnings.push("Sparse checkout and submodules are both on: submodules under excluded directories stay empty.".into());
            }
            Ok(plan)
        }
    }
}

/// A preview must agree with the creator, including which repository supplies
/// a missing base. Check every selection before adding any branch or worktree.
fn layout_plan(root: &Path, project: &Path, layers: &Layers, pick: &Pick, id: &str, mut summary: Plan) -> Result<Plan, String> {
    let Pick::New { start_from, prefix, repositories } = pick else {
        if matches!(pick, Pick::Local) && project.is_dir() {
            return Ok(summary);
        }
        return Err("Select a repository to use an existing worktree.".into());
    };
    summary.mode = Mode::New;
    summary.start_from = start_from.clone();
    let folder = layout::layout_path(root, project, id);
    if folder.symlink_metadata().is_ok() {
        summary.problems.push(format!("{} already exists. Choose a new session.", folder.display()));
    }
    summary.path = folder.to_string_lossy().into_owned();
    let known = project_repos(project, layers)?;
    let selection: Vec<_> = repositories.iter().map(PathBuf::from).collect();
    let selected = match layout::selected_repositories(&known, &selection, project) {
        Ok(selected) => selected,
        Err(error) => {
            summary.problems.push(error);
            return Ok(summary);
        }
    };
    let mut matches = start_from.is_empty();
    let mut branches = Vec::new();
    for dir in selected {
        let rel = layout_relative(project, &dir)?;
        let rel = rel.display();
        let base = layout::base_ref(&dir, start_from)?;
        matches |= base == *start_from;
        let base = preferred_base(&dir, base, layers);
        let repo = repo_of(&dir)?;
        let file = ProjectFile::read(&repo, layers)?;
        let prefix = prefix.as_deref().unwrap_or(&file.worktree.branch_prefix);
        let branch = preview_branch(&repo, prefix, id);
        if let Some(error) = branch.error {
            summary.problems.push(format!("{rel}: {error}"));
        }
        branches.push(format!("{rel}: {} (from {base})", branch.name));
        if !file.scripts.setup.is_empty() {
            let action = if !dir.starts_with(project) {
                "Setup in attached folders is skipped"
            } else if approved(root, &repo, &file.scripts.setup)? {
                "Previously approved setup will run"
            } else {
                "Unapproved setup will be skipped"
            };
            summary.warnings.push(format!("{rel}: {action}. Review the script in project settings."));
        }
    }
    if !matches {
        summary.problems.push(format!("No selected repository has the ref {start_from}. Choose a base from the list."));
    }
    summary.branch = branches.join(", ");
    Ok(summary)
}

/// The paths `.gitmodules` names.
fn submodule_paths(repo: &Path) -> Vec<String> {
    if !repo.join(".gitmodules").is_file() {
        return Vec::new();
    }
    git(repo, &["config", "-f", ".gitmodules", "--get-regexp", r"^submodule\..*\.path$"])
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.split_once(' ').map(|(_, path)| path.to_string()))
        .collect()
}

/// Only locally attached, canonical directories can extend the project.
/// A repository file or a swapped symlink cannot add a folder.
pub(super) fn attached_folders(project: &Path, layers: &Layers) -> Vec<PathBuf> {
    let root = crate::workspace::canonicalize(project).unwrap_or_else(|_| project.to_path_buf());
    layers.project["attachedFolders"]
        .as_array()
        .into_iter()
        .flatten()
        .take(REPOS_SHOWN)
        .filter_map(Value::as_str)
        .map(PathBuf::from)
        .filter(|path| {
            path.is_absolute()
                && path.parent().is_some()
                && !root.starts_with(path)
                && path.is_dir()
                && crate::workspace::canonicalize(path).is_ok_and(|real| real == *path)
                && !path.join(".git").is_file()
        })
        .collect()
}

/// External folders always use one safe path segment inside the new layout.
pub fn layout_relative(project: &Path, dir: &Path) -> Result<PathBuf, String> {
    if let Ok(rel) = dir.strip_prefix(project)
        && !rel.as_os_str().is_empty()
        && rel.components().all(|c| matches!(c, std::path::Component::Normal(_)))
    {
        return Ok(rel.to_path_buf());
    }
    let name = dir.file_name().ok_or("Choose a named folder.")?;
    if name == ".git" {
        return Err("Reserved directory name.".into());
    }
    Ok(PathBuf::from(name))
}

pub fn project_repos(project: &Path, layers: &Layers) -> Result<Vec<RepoChoice>, String> {
    let mut repos = discover_repos(project)?;
    let mut relative: Vec<_> = repos.iter().map(|repo| layout_relative(project, Path::new(&repo.path))).collect::<Result<_, _>>()?;
    for path in attached_folders(project, layers) {
        if repos.iter().any(|repo| same_dir(Path::new(&repo.path), &path)) {
            continue;
        }
        let rel = layout_relative(project, &path)?;
        if relative.iter().any(|other| other.starts_with(&rel) || rel.starts_with(other)) || (!path.starts_with(project) && project.join(&rel).symlink_metadata().is_ok()) {
            return Err(format!("{} conflicts with another project folder. Detach it or choose a distinct directory.", path.display()));
        }
        relative.push(rel);
        if path.join(".git").symlink_metadata().is_ok_and(|info| info.is_dir()) {
            repos.extend(discover_repos(&path)?);
        }
    }
    let select = repos.len() <= AUTO_SELECT;
    for choice in &mut repos {
        choice.selected = select && !choice.unborn;
    }
    Ok(repos)
}

/// The repositories inside `folder`, one level down and one deeper inside folders that are not repositories. A
/// linked worktree, a submodule, a hidden folder, `node_modules` and the paths `ignoreRepositories` of `t3.json`
/// names are left out. A folder that is a repository is its own only entry.
pub fn discover_repos(folder: &Path) -> Result<Vec<RepoChoice>, String> {
    let entry = |path: &Path| -> Option<RepoChoice> {
        let unborn = git(path, &["rev-parse", "--verify", "--quiet", "HEAD"]).is_err();
        Some(RepoChoice {
            path: path.to_string_lossy().into_owned(),
            name: path.file_name()?.to_string_lossy().into_owned(),
            branch: git(path, &["branch", "--show-current"]).unwrap_or_default(),
            unborn,
            selected: false,
        })
    };
    if folder.join(".git").is_dir() {
        return Ok(entry(folder).into_iter().collect());
    }
    let ignored: Vec<PathBuf> = read_json::<Value>(&folder.join("t3.json"))?
        .map(|t3| t3["ignoreRepositories"].as_array().into_iter().flatten().filter_map(|path| path.as_str().map(|path| folder.join(path))).collect())
        .unwrap_or_default();
    let children = |dir: &Path| -> Vec<PathBuf> {
        let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|child| child.file_type().is_ok_and(|kind| kind.is_dir()))
            .filter(|child| !child.file_name().to_string_lossy().starts_with('.') && child.file_name() != "node_modules")
            .map(|child| child.path())
            .filter(|path| !ignored.iter().any(|skip| skip == path))
            .collect();
        paths.sort();
        paths
    };
    let mut found = Vec::new();
    for child in children(folder) {
        if child.join(".git").is_dir() {
            found.extend(entry(&child));
        } else if !child.join(".git").exists() {
            for grandchild in children(&child) {
                if grandchild.join(".git").is_dir() {
                    found.extend(entry(&grandchild));
                }
            }
        }
        if found.len() >= REPOS_SHOWN {
            break;
        }
    }
    found.truncate(REPOS_SHOWN);
    let select = found.len() <= AUTO_SELECT;
    for choice in &mut found {
        choice.selected = select && !choice.unborn;
    }
    Ok(found)
}

/// One project action: a script the actions menu, the palette and a `script.<id>.run` shortcut run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Action {
    /// A slug of the name, at most 24 characters, unique among the actions.
    pub id: String,
    pub name: String,
    pub command: String,
    /// `play`, `test`, `lint`, `configure`, `build` or `debug`.
    pub icon: String,
    pub run_on_worktree_create: bool,
    /// For a create script: the agent waits for it. Off is T3 Code's default.
    pub wait_for_setup: bool,
    pub run_on_settle: bool,
    pub stop_on_settle: bool,
    pub preview_url: Option<String>,
    pub auto_open_preview: bool,
    /// `t3.json` or `agent.json`.
    pub source: String,
}

/// T3 Code's limit.
pub(super) const ACTIONS_MAX: usize = 50;
const ID_MAX: usize = 24;

fn slug(name: &str) -> String {
    let mut slug = String::new();
    for c in name.trim().chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_matches('-');
    let mut slug: String = slug.chars().take(ID_MAX).collect();
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() { "script".into() } else { slug }
}

/// The actions of `t3.json`'s `scripts` then `agent.json`'s `commands`; a name already taken keeps the first.
pub fn actions_of(t3: &Value, commands: &[QuickCommand]) -> (Vec<Action>, Vec<String>) {
    let mut actions: Vec<Action> = Vec::new();
    let mut warnings = Vec::new();
    let mut capped = false;
    let mut add = |action: Action, warnings: &mut Vec<String>| {
        if action.command.trim().is_empty() {
            warnings.push(format!("The action {:?} has no command and is left out.", action.name));
            return;
        }
        if actions.len() >= ACTIONS_MAX {
            if !capped {
                warnings.push(format!("Only the first {ACTIONS_MAX} actions are used."));
                capped = true;
            }
            return;
        }
        let mut action = action;
        let base = if action.id.is_empty() { slug(&action.name) } else { action.id.clone() };
        let mut id = base.clone();
        let mut n = 2;
        while actions.iter().any(|known| known.id == id) {
            let suffix = format!("-{n}");
            id = format!("{}{suffix}", base.chars().take(ID_MAX - suffix.len()).collect::<String>());
            n += 1;
        }
        action.id = id;
        actions.push(action);
    };
    for script in t3["scripts"].as_array().into_iter().flatten() {
        let name = script["name"].as_str().unwrap_or("script").to_string();
        let on_create = script["runOnWorktreeCreate"] == true;
        add(
            Action {
                id: script["id"].as_str().filter(|id| id.len() <= 128 && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))).unwrap_or_default().into(),
                name,
                command: script["command"].as_str().unwrap_or_default().to_string(),
                icon: script["icon"].as_str().filter(|icon| ["play", "test", "lint", "configure", "build", "debug"].contains(icon)).unwrap_or("play").to_string(),
                run_on_worktree_create: on_create,
                // T3 Code's default is not to wait; only `"async": false` does.
                wait_for_setup: on_create && script["async"] == false,
                run_on_settle: script["runOnSettle"] == true,
                stop_on_settle: script["stopOnSettle"] == true,
                preview_url: script["previewUrl"].as_str().map(String::from),
                auto_open_preview: script["autoOpenPreview"] == true,
                source: "t3.json".into(),
            },
            &mut warnings,
        );
    }
    for command in commands {
        add(
            Action {
                id: String::new(),
                name: command.name.clone(),
                command: command.command.clone(),
                icon: "play".into(),
                run_on_worktree_create: false,
                wait_for_setup: false,
                run_on_settle: false,
                stop_on_settle: false,
                preview_url: None,
                auto_open_preview: false,
                source: "agent.json".into(),
            },
            &mut warnings,
        );
    }
    (actions, warnings)
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use super::*;

    fn project(repo: &Path, json: Value) {
        std::fs::write(repo.join("agent.json"), json.to_string()).unwrap();
    }

    fn opts(repo: &Path, busy: &[PathBuf]) -> Options {
        options(&app_root(repo), repo, &Layers::default(), busy)
    }

    // WT-01
    #[test]
    fn options_list_the_refs_with_the_current_branch_and_default_to_it() {
        let repo = repo("wt-options");
        git(&repo, &["branch", "feature"]).unwrap();
        git(&repo, &["tag", "v1"]).unwrap();
        let found = opts(&repo, &[]);
        assert_eq!((found.blocked.as_deref(), found.detached, found.start_from.as_str(), found.branch_prefix.as_str()), (None, false, "main", "ade/"));
        assert_eq!(found.modes, [Mode::Local, Mode::New]);
        assert_eq!(found.default_mode, Mode::Local);
        let kinds = |kind| found.refs.iter().filter(|choice| choice.kind == kind).map(|choice| choice.name.as_str()).collect::<Vec<_>>();
        assert!(kinds(RefKind::Local).contains(&"main") && kinds(RefKind::Local).contains(&"feature") && kinds(RefKind::Tag) == ["v1"]);
        assert_eq!(found.refs.iter().filter(|choice| choice.current).map(|choice| choice.name.as_str()).collect::<Vec<_>>(), ["main"]);
        assert_eq!(found.repo, repo.to_string_lossy());
    }

    #[test]
    fn a_configured_start_from_is_kept_until_the_first_fetch_and_never_silently_replaced() {
        let repo = repo("wt-options-start");
        git(&repo, &["branch", "develop"]).unwrap();
        project(&repo, serde_json::json!({"worktree": {"startFrom": "develop"}}));
        assert_eq!(opts(&repo, &[]).start_from, "develop");
        project(&repo, serde_json::json!({"worktree": {"startFrom": "gone"}}));
        assert_eq!(opts(&repo, &[]).start_from, "gone");
        let pick = Pick::New { start_from: String::new(), prefix: None, repositories: Vec::new() };
        let plan = plan(&app_root(&repo), &repo, &Layers::default(), &pick, "pending", &[]).unwrap();
        assert_eq!(plan.start_from, "gone");
        assert!(plan.problems.iter().any(|message| message.contains("gone")));
    }

    #[test]
    fn a_detached_head_starts_from_its_commit() {
        let repo = repo("wt-options-detached");
        let head = git(&repo, &["rev-parse", "HEAD"]).unwrap();
        git(&repo, &["checkout", "--quiet", "--detach"]).unwrap();
        let found = opts(&repo, &[]);
        assert!(found.detached && head.starts_with(&found.start_from) && !found.start_from.is_empty(), "{found:?}");
        assert!(found.refs.iter().all(|choice| !choice.current));
    }

    #[test]
    fn a_repository_without_commits_and_a_folder_outside_git_offer_the_local_mode_only() {
        let dir = std::env::temp_dir().join(format!("ade-wt-options-empty-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "--quiet", "--initial-branch=main"]).unwrap();
        let unborn = options(&dir.join("app"), &dir, &Layers::default(), &[]);
        assert_eq!(unborn.modes, [Mode::Local]);
        assert!(unborn.blocked.as_deref().is_some_and(|reason| reason.contains("no commits")), "{unborn:?}");
        let plain = std::env::temp_dir().join(format!("ade-wt-options-plain-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&plain);
        std::fs::create_dir_all(&plain).unwrap();
        let outside = options(&plain.join("app"), &plain, &Layers::default(), &[]);
        assert_eq!(outside.modes, [Mode::Local]);
        assert!(outside.blocked.as_deref().is_some_and(|reason| reason.contains("not inside a Git repository")), "{outside:?}");
        let missing = options(&plain.join("app"), &plain.join("nope"), &Layers::default(), &[]);
        assert!(missing.modes.is_empty() && missing.blocked.is_some());
    }

    #[test]
    fn a_subfolder_of_a_repository_names_the_repository_root() {
        let repo = repo("wt-options-sub");
        std::fs::create_dir_all(repo.join("packages/app")).unwrap();
        let found = options(&app_root(&repo), &repo.join("packages/app"), &Layers::default(), &[]);
        assert_eq!(found.repo, repo.to_string_lossy());
        assert_eq!(found.repo_name, "repo");
    }

    #[test]
    fn a_broken_agent_json_blocks_the_worktree_modes_and_says_why() {
        let repo = repo("wt-options-broken");
        std::fs::write(repo.join("agent.json"), "{").unwrap();
        let found = opts(&repo, &[]);
        assert_eq!(found.modes, [Mode::Local]);
        assert!(found.blocked.as_deref().is_some_and(|reason| reason.contains("agent.json")), "{found:?}");
    }

    #[test]
    fn t3_json_names_the_default_mode() {
        let repo = repo("wt-options-t3-mode");
        std::fs::write(repo.join("t3.json"), r#"{"defaultThreadEnvMode": "worktree"}"#).unwrap();
        assert_eq!(opts(&repo, &[]).default_mode, Mode::New);
        let mut layers = Layers { user: serde_json::json!({"defaultThreadEnvMode":"local"}), ..Layers::default() };
        assert_eq!(default_mode(&repo, &layers), Mode::Local);
        layers.project = serde_json::json!({"defaultThreadEnvMode":"worktree"});
        assert_eq!(default_mode(&repo, &layers), Mode::New);
        layers.policy = serde_json::json!({"defaultThreadEnvMode":"local"});
        assert_eq!(default_mode(&repo, &layers), Mode::Local);
    }

    // WT-05
    #[test]
    fn existing_worktrees_are_listed_newest_first_and_the_existing_mode_appears_with_them() {
        let repo = repo("wt-existing");
        assert_eq!(opts(&repo, &[]).modes, [Mode::Local, Mode::New]);
        let worktree = new_worktree(&repo, "s1");
        std::fs::write(worktree.path.join("dirty.txt"), "x").unwrap();
        let found = opts(&repo, &[]);
        assert_eq!(found.modes, [Mode::Local, Mode::New, Mode::Existing]);
        let listed = &found.existing[0];
        assert_eq!((listed.branch.as_str(), listed.made_by_agent, listed.dirty, listed.in_use, listed.prunable), ("ade/s1", true, 1, false, false));
        let busy = opts(&repo, std::slice::from_ref(&worktree.path.join("sub")));
        assert!(busy.existing[0].in_use);
    }

    #[test]
    fn an_existing_worktree_must_be_one_git_lists_for_the_repository() {
        let repo = repo("wt-existing-refused");
        let worktree = new_worktree(&repo, "s1");
        let root = app_root(&repo);
        assert!(existing(&root, &repo, &worktree.path, &[]).is_ok());
        let stranger = repo.parent().unwrap().join("stranger");
        std::fs::create_dir_all(&stranger).unwrap();
        let error = existing(&root, &repo, &stranger, &[]).unwrap_err();
        assert!(error.contains("is not a worktree of"), "{error}");
        // The folder goes away behind git's back: listed, but prunable, and refused with what to do.
        std::fs::remove_dir_all(&worktree.path).unwrap();
        let error = existing(&root, &repo, &worktree.path, &[]).unwrap_err();
        assert!(error.contains("no longer exists") && error.contains("prune"), "{error}");
        assert!(opts(&repo, &[]).existing[0].prunable);
    }

    // WT-02
    #[test]
    fn branch_names_are_checked_by_rule_before_git_sees_them() {
        for (name, fragment) in [
            ("", "empty"),
            ("a b", "spaces"),
            ("a..b", "\"..\""),
            ("a~b", "'~'"),
            ("a:b", "':'"),
            ("-a", "start with"),
            ("/a", "\"/\""),
            ("a//b", "\"/\""),
            ("a.lock", ".lock"),
            ("a/b.lock/c", ".lock"),
            ("a.", ".lock"),
            ("a/.b", "starts with"),
            ("a@{b", "@"),
        ] {
            let rule = branch_rule(name).unwrap_or_else(|| panic!("{name:?} passed"));
            assert!(rule.contains(fragment), "{name:?}: {rule}");
        }
        for name in ["ade/s1", "feat/x-y", "a_b", "v1.2.3", "ünï"] {
            assert_eq!(branch_rule(name), None, "{name}");
        }
    }

    #[test]
    fn a_taken_branch_gets_a_free_suggestion_and_a_bad_prefix_an_error() {
        let repo = repo("wt-branch");
        new_worktree(&repo, "s1");
        let taken = preview_branch(&repo, "ade/", "s1");
        assert!(taken.taken && taken.error.as_deref().is_some_and(|error| error.contains("ade/s1 already exists")), "{taken:?}");
        assert_eq!(taken.suggestion.as_deref(), Some("ade/s1-2"));
        let free = preview_branch(&repo, "ade/", "s2");
        assert_eq!((free.name.as_str(), free.error, free.taken, free.suggestion), ("ade/s2", None, false, None));
        let bad = preview_branch(&repo, "my prefix/", "s2");
        assert!(bad.error.as_deref().is_some_and(|error| error.contains("spaces")), "{bad:?}");
        assert_eq!(preview_branch(&repo, "", "plain").error, None);
        // Git's own rules catch what the list does not: a component ending in ".lock" is a rule, "@" alone too.
        assert!(preview_branch(&repo, "ade/", "x.lock").error.is_some());
    }

    // WT-03
    #[test]
    fn a_start_ref_must_be_a_commit_and_never_an_option() {
        let repo = repo("wt-start-ref");
        git(&repo, &["tag", "v1"]).unwrap();
        let head = git(&repo, &["rev-parse", "HEAD"]).unwrap();
        assert_eq!(check_start_ref(&repo, "main").unwrap(), StartRef { name: "main".into(), commit: head.clone(), remote: None });
        assert_eq!(check_start_ref(&repo, "v1").unwrap().commit, head);
        assert_eq!(check_start_ref(&repo, &head[..8]).unwrap().commit, head);
        assert!(check_start_ref(&repo, "--output=/tmp/x").unwrap_err().contains("not a branch, tag or commit"));
        assert!(check_start_ref(&repo, "nope").unwrap_err().contains("nope is not a branch, tag or commit of"));
        assert!(check_start_ref(&repo, "").is_err());
        let remote = repo.parent().unwrap().join("remote.git");
        git(&repo, &["init", "--quiet", "--bare", &remote.to_string_lossy()]).unwrap();
        git(&repo, &["remote", "add", "origin", &remote.to_string_lossy()]).unwrap();
        git(&repo, &["push", "--quiet", "origin", "main"]).unwrap();
        git(&repo, &["fetch", "--quiet", "origin"]).unwrap();
        assert_eq!(check_start_ref(&repo, "origin/main").unwrap().remote.as_deref(), Some("origin"));
    }

    #[test]
    fn new_worktrees_prefer_tracked_remote_then_origin_then_local_when_enabled() {
        let repo = repo("wt-origin");
        let remote = repo.parent().unwrap().join("remote.git");
        git(&repo, &["init", "--quiet", "--bare", &remote.to_string_lossy()]).unwrap();
        git(&repo, &["remote", "add", "origin", &remote.to_string_lossy()]).unwrap();
        let layers = Layers { user: serde_json::json!({"newWorktreesStartFromOrigin":true}), ..Layers::default() };
        let default = || options(&app_root(&repo), &repo, &layers, &[]).start_from;
        assert_eq!(default(), "main");
        git(&repo, &["push", "--quiet", "origin", "main", "main:other"]).unwrap();
        assert_eq!(default(), "origin/main");
        assert_eq!(opts(&repo, &[]).start_from, "main");
        git(&repo, &["branch", "--set-upstream-to=origin/other", "main"]).unwrap();
        assert_eq!(default(), "origin/other");
        let head = git(&repo, &["rev-parse", "HEAD"]).unwrap();
        assert_eq!(preferred_base(&repo, head.clone(), &layers), head);
        let pick = Pick::New { start_from: "main".into(), prefix: None, repositories: Vec::new() };
        assert_eq!(plan(&app_root(&repo), &repo, &layers, &pick, "s1", &[]).unwrap().start_from, "origin/other");
    }

    // WT-04
    #[test]
    fn a_plan_names_the_branch_the_path_the_scripts_the_copies_the_links_and_the_submodule_mode() {
        let repo = repo("wt-plan");
        std::fs::write(repo.join(".gitignore"), ".env\nnode_modules/\n").unwrap();
        std::fs::write(repo.join(".worktreeinclude"), ".env\n").unwrap();
        project(&repo, serde_json::json!({"scripts": {"setup": "bun install", "cleanup": "docker compose down"}, "worktree": {"shared": ["node_modules", "missing"], "branchPrefix": "feat/"}}));
        commit_all(&repo, "project");
        std::fs::write(repo.join(".env"), "K=1").unwrap();
        std::fs::create_dir_all(repo.join("node_modules")).unwrap();
        let root = app_root(&repo);
        approve(&root, &repo, "docker compose down").unwrap();
        let before = git(&repo, &["worktree", "list"]).unwrap();
        let pick = Pick::New { start_from: String::new(), prefix: None, repositories: Vec::new() };
        let plan = plan(&root, &repo, &Layers::default(), &pick, "s1", &[]).unwrap();
        assert_eq!((plan.mode, plan.branch.as_str(), plan.start_from.as_str()), (Mode::New, "feat/s1", "main"));
        assert_eq!(plan.path, worktree_path(&root, &repo, "s1").to_string_lossy());
        assert_eq!(plan.base_commit, git(&repo, &["rev-parse", "main"]).unwrap());
        let setup = plan.setup.as_ref().unwrap();
        assert_eq!((setup.script.as_str(), setup.file.as_str(), setup.approved), ("bun install", "agent.json", false));
        assert_eq!(setup.hash, script_hash("bun install").unwrap());
        assert!(plan.cleanup.as_ref().unwrap().approved);
        assert_eq!((plan.copies.as_slice(), plan.copies_total), ([".env".to_string()].as_slice(), 1));
        assert_eq!(plan.shared, [SharedPlan { name: "node_modules".into(), present: true }, SharedPlan { name: "missing".into(), present: false }]);
        assert!(plan.problems.is_empty(), "{:?}", plan.problems);
        assert!(plan.warnings.iter().any(|warning| warning.contains("not approved")) && plan.warnings.iter().any(|warning| warning.contains("missing does not exist")), "{:?}", plan.warnings);
        assert_eq!(git(&repo, &["worktree", "list"]).unwrap(), before, "a plan changed the repository");
        assert!(!worktree_path(&root, &repo, "s1").exists());
    }

    #[test]
    fn a_plan_lists_the_problems_that_would_stop_the_creation_without_failing() {
        let repo = repo("wt-plan-problems");
        new_worktree(&repo, "s1");
        let root = app_root(&repo);
        let plan_of = |start: &str, id: &str, prefix: Option<&str>| {
            plan(&root, &repo, &Layers::default(), &Pick::New { start_from: start.into(), prefix: prefix.map(String::from), repositories: Vec::new() }, id, &[]).unwrap()
        };
        let taken = plan_of("main", "s1", None);
        assert!(taken.problems.iter().any(|problem| problem.contains("branch ade/s1 already exists")), "{:?}", taken.problems);
        let bad_ref = plan_of("nope", "s2", None);
        assert!(bad_ref.problems.iter().any(|problem| problem.contains("nope is not a branch")), "{:?}", bad_ref.problems);
        let bad_prefix = plan_of("main", "s2", Some("a b/"));
        assert!(bad_prefix.problems.iter().any(|problem| problem.contains("spaces")), "{:?}", bad_prefix.problems);
        let ok = plan_of("main", "s2", Some("mine/"));
        assert_eq!((ok.problems.len(), ok.branch.as_str()), (0, "mine/s2"));
    }

    #[test]
    fn a_plan_of_a_broken_agent_json_or_an_escaping_shared_path_is_an_error() {
        let repo = repo("wt-plan-broken");
        let root = app_root(&repo);
        let pick = Pick::New { start_from: String::new(), prefix: None, repositories: Vec::new() };
        std::fs::write(repo.join("agent.json"), "{").unwrap();
        assert!(plan(&root, &repo, &Layers::default(), &pick, "s1", &[]).unwrap_err().contains("agent.json"));
        project(&repo, serde_json::json!({"worktree": {"shared": ["../outside"]}}));
        assert!(plan(&root, &repo, &Layers::default(), &pick, "s1", &[]).unwrap_err().contains("../outside"));
    }

    #[test]
    fn local_and_existing_plans_change_nothing_and_warn_about_shared_files() {
        let repo = repo("wt-plan-modes");
        let root = app_root(&repo);
        let local = plan(&root, &repo, &Layers::default(), &Pick::Local, "s1", &[]).unwrap();
        assert_eq!((local.mode, local.branch.as_str(), local.path.as_str()), (Mode::Local, "main", repo.to_str().unwrap()));
        let worktree = new_worktree(&repo, "s1");
        std::fs::write(worktree.path.join("a.txt"), "x").unwrap();
        let busy = [worktree.path.clone()];
        let used = plan(&root, &repo, &Layers::default(), &Pick::Existing { path: worktree.path.to_string_lossy().into() }, "s2", &busy).unwrap();
        assert!(used.problems.is_empty() && used.warnings.len() == 2, "{used:?}");
        let refused = plan(&root, &repo, &Layers::default(), &Pick::Existing { path: "/nowhere".into() }, "s2", &[]).unwrap();
        assert_eq!(refused.problems.len(), 1);
    }

    #[test]
    fn a_plan_lists_the_submodules_of_gitmodules() {
        // git refuses file:// submodules by default; nextest gives each test its own process.
        unsafe {
            std::env::set_var("GIT_CONFIG_COUNT", "1");
            std::env::set_var("GIT_CONFIG_KEY_0", "protocol.file.allow");
            std::env::set_var("GIT_CONFIG_VALUE_0", "always");
        }
        let library = repo("wt-plan-library");
        let repo = repo("wt-plan-submodules");
        git(&repo, &["submodule", "add", "--quiet", &library.to_string_lossy(), "vendor/lib"]).unwrap();
        project(&repo, serde_json::json!({"worktree": {"submodules": "recursive", "sparse": ["app"]}}));
        commit_all(&repo, "sub");
        let plan = plan(&app_root(&repo), &repo, &Layers::default(), &Pick::New { start_from: String::new(), prefix: None, repositories: Vec::new() }, "s1", &[]).unwrap();
        assert_eq!((plan.submodules.as_str(), plan.submodule_paths.as_slice()), ("recursive", ["vendor/lib".to_string()].as_slice()));
        assert!(plan.warnings.iter().any(|warning| warning.contains("Sparse checkout and submodules")), "{:?}", plan.warnings);
    }

    // WT-06
    fn folder_with(name: &str, repos: &[&str]) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("ade-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        for path in repos {
            let dir = if *path == "." { folder.clone() } else { folder.join(path) };
            std::fs::create_dir_all(&dir).unwrap();
            git(&dir, &["init", "--quiet", "--initial-branch=main"]).unwrap();
            std::fs::write(dir.join("f"), "x").unwrap();
            commit_all(&dir, "first");
        }
        folder
    }

    #[test]
    fn layout_preview_checks_all_roots_before_making_a_single_worktree() {
        let project = folder_with("t3-6517-plan-layout", &["api", "packages/ui"]);
        let root = project.with_extension("data");
        let preview = |paths: &[&str], from: &str| {
            let repositories = paths.iter().map(|name| project.join(name).to_string_lossy().into_owned()).collect();
            plan(&root, &project, &Layers::default(), &Pick::New { start_from: from.into(), prefix: Some("review/".into()), repositories }, "stage", &[]).unwrap()
        };
        let valid = preview(&["api", "packages/ui"], "main");
        assert!(valid.problems.is_empty(), "{:?}", valid.problems);
        assert_eq!(Path::new(&valid.path), super::super::layout::layout_path(&root, &project, "stage"));
        assert!(!Path::new(&valid.path).exists());
        for selection in [&[][..], &["api", "api"], &["api", "../other"]] {
            assert!(!preview(selection, "main").problems.is_empty());
        }
        assert!(!preview(&["api"], "missing").problems.is_empty());
        assert!(!Path::new(&valid.path).exists());
    }

    #[test]
    fn discovery_finds_repositories_one_level_down_and_one_deeper_in_plain_folders() {
        let folder = folder_with("wt-discover", &["api", "web", "packages/ui", "packages/core", ".hidden/x", "node_modules/y"]);
        let empty = folder.join("unborn");
        std::fs::create_dir_all(&empty).unwrap();
        git(&empty, &["init", "--quiet", "--initial-branch=main"]).unwrap();
        // A linked worktree of api: its .git is a file.
        git(&folder.join("api"), &["worktree", "add", "--quiet", "-b", "wt", &folder.join("api-wt").to_string_lossy()]).unwrap();
        std::fs::write(folder.join("t3.json"), r#"{"ignoreRepositories": ["packages/core"]}"#).unwrap();
        let found = discover_repos(&folder).unwrap();
        let names: Vec<&str> = found.iter().map(|choice| choice.name.as_str()).collect();
        assert_eq!(names, ["api", "ui", "unborn", "web"], "{found:?}");
        assert!(found.iter().find(|choice| choice.name == "unborn").unwrap().unborn);
        assert_eq!(found.iter().filter(|choice| choice.selected).map(|choice| choice.name.as_str()).collect::<Vec<_>>(), ["api", "ui", "web"]);
        assert_eq!(found[0].branch, "main");
    }

    #[test]
    fn a_folder_that_is_a_repository_is_its_own_only_entry_and_many_repositories_start_unselected() {
        let one = folder_with("wt-discover-one", &["."]);
        let found = discover_repos(&one).unwrap();
        assert_eq!(found.len(), 1);
        let many: Vec<String> = (0..9).map(|n| format!("r{n}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        let folder = folder_with("wt-discover-many", &many);
        let found = discover_repos(&folder).unwrap();
        assert_eq!((found.len(), found.iter().filter(|choice| choice.selected).count()), (9, 0));
    }

    #[test]
    fn multi_repo_defaults_follow_the_settings_layers_and_never_introduce_an_outside_checkout() {
        let folder = folder_with("wt-options-layers", &["api", "web", "packages/ui"]);
        project(&folder, serde_json::json!({"worktree":{"repositories":["api"]}}));
        let selected = |layers: &Layers| options(&folder.join("app"), &folder, layers, &[]).repositories.into_iter().filter(|repo| repo.selected).map(|repo| repo.name).collect::<Vec<_>>();
        let mut layers = Layers::default();
        assert_eq!(selected(&layers), ["api"]);
        layers.user = serde_json::json!({"worktree":{"repositories":["web"]}});
        assert_eq!(selected(&layers), ["web"]);
        layers.project = serde_json::json!({"worktree":{"repositories":["packages/ui","../outside"]}});
        assert_eq!(selected(&layers), ["ui"]);
    }

    #[test]
    fn options_of_a_plain_folder_with_repositories_offer_the_new_mode_and_their_branches() {
        let folder = folder_with("wt-options-multi", &["api", "web"]);
        git(&folder.join("web"), &["branch", "feature"]).unwrap();
        let found = options(&folder.join("app"), &folder, &Layers::default(), &[]);
        assert_eq!((found.blocked, found.modes.as_slice(), found.repositories.len()), (None, [Mode::Local, Mode::New].as_slice(), 2));
        let names: Vec<&str> = found.refs.iter().map(|choice| choice.name.as_str()).collect();
        assert_eq!(names, ["main", "feature"]);
    }

    // WT-07
    #[test]
    fn actions_carry_every_field_of_t3_json_and_the_commands_of_agent_json() {
        let t3 = serde_json::json!({"scripts": [
            {"name": "Setup", "command": "pnpm install", "icon": "configure", "runOnWorktreeCreate": true, "async": false},
            {"name": "Dev", "command": "pnpm dev", "previewUrl": "http://localhost:3000", "autoOpenPreview": true, "stopOnSettle": true},
            {"name": "Clean", "command": "cargo clean", "icon": "build", "runOnSettle": true},
            {"name": "Odd icon", "command": "x", "icon": "nope"},
            {"name": "Empty", "command": "  "},
            {"name": "Dev", "command": "second"}
        ]});
        let commands = [QuickCommand { name: "test".into(), command: "cargo test".into() }, QuickCommand { name: "Dev".into(), command: "third".into() }];
        let (actions, warnings) = actions_of(&t3, &commands);
        let ids: Vec<&str> = actions.iter().map(|action| action.id.as_str()).collect();
        assert_eq!(ids, ["setup", "dev", "clean", "odd-icon", "dev-2", "test", "dev-3"]);
        let setup = &actions[0];
        assert_eq!((setup.icon.as_str(), setup.run_on_worktree_create, setup.wait_for_setup), ("configure", true, true));
        let dev = &actions[1];
        assert_eq!((dev.preview_url.as_deref(), dev.auto_open_preview, dev.stop_on_settle, dev.run_on_worktree_create, dev.wait_for_setup), (Some("http://localhost:3000"), true, true, false, false));
        assert!(actions[2].run_on_settle && actions[2].icon == "build");
        assert_eq!(actions[3].icon, "play");
        assert_eq!(actions[5].source, "agent.json");
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("Empty"));
    }

    #[test]
    fn a_create_script_does_not_make_the_agent_wait_unless_it_says_async_false() {
        let (actions, _) = actions_of(&serde_json::json!({"scripts": [{"name": "S", "command": "x", "runOnWorktreeCreate": true}]}), &[]);
        assert!(actions[0].run_on_worktree_create && !actions[0].wait_for_setup);
    }

    #[test]
    fn action_ids_are_slugs_of_at_most_24_characters_and_the_list_stops_at_50() {
        let long = "A very long action name that goes on and on";
        let (actions, _) = actions_of(&serde_json::json!({"scripts": [{"name": long, "command": "x"}, {"name": long, "command": "y"}, {"name": "!!!", "command": "z"}]}), &[]);
        assert_eq!(actions[0].id, "a-very-long-action-name");
        assert!(actions[1].id.len() <= 24 && actions[1].id.ends_with("-2") && actions[1].id != actions[0].id, "{}", actions[1].id);
        assert_eq!(actions[2].id, "script");
        let many: Vec<Value> = (0..60).map(|n| serde_json::json!({"name": format!("a{n}"), "command": "x"})).collect();
        let (actions, warnings) = actions_of(&serde_json::json!({ "scripts": many }), &[]);
        assert_eq!((actions.len(), warnings.len()), (50, 1));
    }
}
