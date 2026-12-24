//! A project folder that holds several repositories: one folder per session with a worktree of each chosen repository on
//! the same branch name, and the project's other files linked in, not copied. A failure in one repository takes the
//! worktrees already made away again.
//!
//! Each repository keeps its own `agent.json`: its prefix, shared paths, submodules and scripts apply to its worktree.
//! T3 Code reads only the project folder's `t3.json`; this differs on purpose, so a repository behaves the same inside
//! a layout and alone.

use super::job::{self, Control, Created, Event, Failure, Log, Stage, Stop, WorktreeInfo};
use super::plan::{attached_folders, check_start_ref, layout_relative, project_repos};
use super::*;

/// One repository's worktree inside a layout.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct LayoutRepo {
    /// The repository's path relative to the project folder.
    pub rel: String,
    pub worktree: WorktreeInfo,
    /// The setup script of this repository failed; its worktree stays.
    pub setup_failure: Option<Failure>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename = "WorktreeLayout")] // its name in bindings.ts: `Event`, `Layout` and `Kind` exist there already
pub struct Layout {
    /// The folder the session works in.
    pub root: String,
    pub repos: Vec<LayoutRepo>,
    /// The entries of the project folder linked into the layout, relative.
    pub links: Vec<String>,
    /// What was left out and why, such as a link that leads outside the project.
    pub warnings: Vec<String>,
}

/// Where the layout of session `id` lives: `<root>/worktrees/<project name>/<id>`.
pub fn layout_path(root: &Path, project: &Path, id: &str) -> PathBuf {
    worktrees_of(root, project).join(id)
}

fn failed(stage: Stage, message: String) -> Stop {
    Stop::Failed(Failure { stage, message, exit_code: None, signal: None, timed_out: false, cancelled: false, tail: Vec::new(), log: None })
}

pub struct Selection<'a> {
    pub project: &'a Path,
    pub selected: &'a [PathBuf],
    pub base: &'a str,
    pub id: &'a str,
}

pub(super) fn selected_repositories(known: &[super::plan::RepoChoice], selected: &[PathBuf], project: &Path) -> Result<Vec<PathBuf>, String> {
    if selected.is_empty() {
        return Err("No repository is selected. Pick at least one to start a worktree.".into());
    }
    let mut repos = Vec::new();
    for path in selected {
        let Some(found) = known.iter().find(|choice| same_dir(Path::new(&choice.path), path)) else {
            return Err(format!("{} is not one of the repositories of {}.", path.display(), project.display()));
        };
        if found.unborn {
            return Err(format!("{} has no commits yet, so it cannot start a worktree.", found.name));
        }
        let dir = PathBuf::from(&found.path);
        if repos.contains(&dir) {
            return Err(format!("{} occurs more than once. Pick each repository once.", found.name));
        }
        repos.push(dir);
    }
    Ok(repos)
}

pub(super) fn base_ref(repo: &Path, base: &str) -> Result<String, String> {
    if !base.is_empty() && check_start_ref(repo, base).is_ok() {
        Ok(base.to_owned())
    } else {
        git(repo, &["symbolic-ref", "--quiet", "--short", "HEAD"]).or_else(|_| git(repo, &["rev-parse", "--short", "HEAD"]))
    }
}

/// Creates the layout of session `id` for the `selected` repositories of `project` (paths from `discover_repos`),
/// each starting from `base` where it has that ref and from its own default where it does not.
pub fn create(root: &Path, selection: Selection<'_>, layers: &Layers, control: &Control, log: &mut Log, emit: &mut dyn FnMut(Event)) -> Result<Layout, Stop> {
    let Selection { project, selected, base, id } = selection;
    let known = project_repos(project, layers).map_err(|error| failed(Stage::Validate, error))?;
    let repos = selected_repositories(&known, selected, project).map_err(|err| failed(Stage::Validate, err))?;
    let folder = layout_path(root, project, id);
    if folder.symlink_metadata().is_ok() {
        return Err(failed(Stage::Validate, format!("{} already exists; Agent does not share a worktree between sessions.", folder.display())));
    }
    if let Some(text) = custom::checked(root, project, layers, custom::CREATE).map_err(|why| failed(Stage::Validate, why))? {
        return custom_create(project, &folder, &repos, base, id, &text, control).map_err(|why| failed(Stage::Worktree, why));
    }
    let mut made: Vec<(String, Created)> = Vec::new();
    let undo_all = |made: &[(String, Created)]| {
        for (_, created) in made.iter().rev() {
            // Fresh worktrees of this call: nothing in them is anybody's work, the setup scripts aside.
            let _ = discard(&created.worktree, &[], None, root, layers).and_then(|done| match done {
                Discard::Removed(_) => Ok(()),
                Discard::Confirm(_) => Err("kept".to_string()),
            });
        }
        let _ = std::fs::remove_dir(&folder);
    };
    for repo in &repos {
        let rel = layout_relative(project, repo).map_err(|error| failed(Stage::Validate, error))?.to_string_lossy().into_owned();
        let start = super::plan::preferred_base(repo, base_ref(repo, base).map_err(|error| failed(Stage::Validate, error))?, layers);
        emit(Event::Step { text: format!("{rel}: starting from {start}") });
        let creation = Creation { repo: repo.clone(), path: folder.join(&rel), name: id.to_string(), start_from: start };
        let external = control.for_review();
        let control = if repo.starts_with(project) { control } else { &external };
        match job::run(&creation, root, layers, None, control, log, emit) {
            Ok(created) => made.push((rel, created)),
            Err(stop) => {
                undo_all(&made);
                return Err(match stop {
                    Stop::Failed(mut failure) => {
                        failure.message = format!("{rel}: {}\nThe worktrees of the other repositories were removed again.", failure.message);
                        Stop::Failed(failure)
                    }
                    cancelled => cancelled,
                });
            }
        }
    }
    let mut links = Vec::new();
    let mut warnings = Vec::new();
    let every_repo: Vec<PathBuf> = known.iter().map(|choice| PathBuf::from(&choice.path)).collect();
    let mut add_links = || -> Result<(), String> {
        if !project.join(".git").exists() {
            let local: Vec<_> = every_repo.iter().filter(|dir| dir.starts_with(project)).cloned().collect();
            link_the_rest(project, &folder, &local, &mut links, &mut warnings)?;
        }
        for dir in attached_folders(project, layers) {
            if dir.starts_with(project) || dir.join(".git").exists() || folder.starts_with(&dir) {
                continue;
            }
            let name = layout_relative(project, &dir)?;
            link(&dir, &folder.join(&name))?;
            links.push(name.to_string_lossy().into_owned());
        }
        Ok(())
    };
    if let Err(error) = add_links() {
        undo_all(&made);
        return Err(failed(Stage::Link, format!("{error}\nThe worktrees were removed again; nothing is left behind.")));
    }
    Ok(Layout {
        root: folder.to_string_lossy().into_owned(),
        repos: made.into_iter().map(|(rel, created)| LayoutRepo { rel, worktree: WorktreeInfo::from(&created.worktree), setup_failure: created.setup_failure }).collect(),
        links,
        warnings,
    })
}

/// A single project command creates all selected worktrees. Never adopt a clone
/// or a pre-existing branch, including when a later checkout in the list fails.
fn custom_create(project: &Path, folder: &Path, repos: &[PathBuf], base: &str, id: &str, text: &str, control: &Control) -> Result<Layout, String> {
    if !control.layout_allowed() {
        return Err("Project layout commands require Full access.".into());
    }
    let branch = format!("ade/{id}");
    if let Some(reason) = super::plan::branch_rule(&branch) {
        return Err(reason);
    }
    let mut expected = Vec::new();
    for repo in repos {
        let rel = layout_relative(project, repo)?;
        if rel.to_string_lossy().contains(['\n', '\r']) {
            return Err("Repository paths cannot contain line breaks.".into());
        }
        if git(repo, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{branch}")]).is_ok() {
            return Err(format!("The branch {branch} already exists in {}.", repo.display()));
        }
        let start_from = base_ref(repo, base)?;
        let commit = git(repo, &["rev-parse", "--verify", "--end-of-options", &format!("{start_from}^{{commit}}")])?;
        expected.push((rel.to_string_lossy().into_owned(), Worktree { repo: repo.clone(), path: folder.join(rel), branch: branch.clone(), base: commit, start_from }));
    }
    let names = expected.iter().map(|(rel, _)| rel.as_str()).collect::<Vec<_>>().join("\n");
    let parent = folder.parent().ok_or("Missing parent for layout.")?;
    std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    let location = crate::workspace::canonicalize(parent).map_err(|error| error.to_string())?.join(id);
    let result = custom::execute(text, project, folder, &branch, base, &names, Some(control.cancellation()));
    let valid = |(rel, tree): &(String, Worktree)| -> Result<(), String> {
        if !crate::workspace::canonicalize(&tree.path).is_ok_and(|path| path == location.join(rel)) {
            return Err(format!("Expected a linked worktree in {}.", tree.path.display()));
        }
        custom::validate(tree)
    };
    let done = result.and_then(|()| expected.iter().try_for_each(valid)).and_then(|()| {
        let _writing = writing();
        for (_, tree) in &expected {
            git(&tree.repo, &["config", &format!("branch.{branch}.{BASE_KEY}"), &tree.base])?;
            git(&tree.repo, &["config", &format!("branch.{branch}.{START_KEY}"), &tree.start_from])?;
        }
        Ok(())
    });
    if let Err(mut why) = done {
        for entry in expected.iter().rev() {
            if valid(entry).is_ok()
                && let Err(note) = job::undo(&entry.1, None, true)
            {
                why.push_str(&format!(" {note}"))
            }
        }
        let _ = std::fs::remove_dir(folder);
        if folder.exists() {
            why.push_str(&format!(" Review remaining files in {}.", folder.display()))
        }
        return Err(why);
    }
    Ok(Layout {
        root: folder.to_string_lossy().into_owned(),
        repos: expected.into_iter().map(|(rel, tree)| LayoutRepo { rel, worktree: WorktreeInfo::from(&tree), setup_failure: None }).collect(),
        links: Vec::new(),
        warnings: Vec::new(),
    })
}

/// Run the parent command only after the actual layout and its risks have been checked.
pub fn discard_project_layout(root: &Path, project: &Path, layout: &Layout, confirmed: &[String], layers: &Layers) -> Result<Discard, String> {
    let risk = at_risk_of(layout)?;
    if risk.iter().any(|entry| !confirmed.contains(entry)) {
        return Ok(Discard::Confirm(risk));
    }
    if let Some(text) = custom::checked(root, project, layers, custom::REMOVE)? {
        check_removal(root, layout, layers)?;
        let first = layout.repos.first().ok_or("No linked worktrees.")?;
        let names = layout.repos.iter().map(|entry| entry.rel.as_str()).collect::<Vec<_>>().join("\n");
        let folder = Path::new(&layout.root);
        let original = crate::workspace::canonicalize(folder).map_err(|error| error.to_string())?;
        let removing = Removing::begin(folder)?;
        removing.vacate()?;
        custom::execute(&text, project, folder, &first.worktree.branch, &first.worktree.start_from, &names, None)?;
        if !folder.exists() {
            return Ok(Discard::Removed(None));
        }
        if !folder.symlink_metadata().is_ok_and(|info| info.is_dir()) || !crate::workspace::canonicalize(folder).is_ok_and(|path| path == original) {
            return Err("The layout folder changed. Review it before continuing.".into());
        }
        let mut remaining = layout.clone();
        remaining.repos.retain(|entry| Path::new(&entry.worktree.path).exists());
        for entry in &remaining.repos {
            let now = Worktree::of(Path::new(&entry.worktree.path))?;
            if !crate::workspace::canonicalize(&now.path).is_ok_and(|path| path == original.join(&entry.rel))
                || !now.made_by_ade()
                || now.branch != entry.worktree.branch
                || !same_dir(&now.repo, Path::new(&entry.worktree.repo))
            {
                return Err("The layout changed during removal. Review it before continuing.".into());
            }
        }
        drop(removing);
        return discard_layout(root, &remaining, confirmed, layers);
    }
    discard_layout(root, layout, confirmed, layers)
}

/// Links what the project folder holds besides its repositories into `folder`: top-level entries as one link each, and
/// inside a folder that holds repositories every entry that is not one. `repos` is every repository of the project,
/// chosen or not: a link to a folder with an unchosen one would reach its main checkout. A link whose target leaves
/// the project, a hidden entry, and the folder the layout itself lives in are left out.
fn link_the_rest(project: &Path, folder: &Path, repos: &[PathBuf], links: &mut Vec<String>, warnings: &mut Vec<String>) -> Result<(), String> {
    let inside = crate::workspace::canonicalize(project).map_err(|error| format!("Cannot read {}: {error}", project.display()))?;
    let holds_repo = |dir: &Path| repos.iter().any(|repo| repo.starts_with(dir) && repo != dir);
    let mut link_dir = |from: &Path, to: &Path, prefix: &str| -> Result<(), String> {
        for entry in std::fs::read_dir(from).map_err(|error| format!("Cannot read {}: {error}", from.display()))?.flatten() {
            let name = entry.file_name();
            let path = entry.path();
            // Ignored repositories, linked worktrees and submodules are excluded
            // from discovery as well. Never expose their main files via a link.
            if path.join(".git").symlink_metadata().is_ok() || name.to_string_lossy().starts_with('.') || repos.contains(&path) || (holds_repo(&path) && prefix.is_empty()) || folder.starts_with(&path)
            {
                continue;
            }
            let target = to.join(&name);
            if target.symlink_metadata().is_ok() {
                continue;
            }
            let label = format!("{prefix}{}", name.to_string_lossy());
            if !crate::workspace::canonicalize(&path).is_ok_and(|real| real.starts_with(&inside)) {
                warnings.push(format!("{label} leads outside the project folder and is not linked."));
                continue;
            }
            std::fs::create_dir_all(to).map_err(|error| format!("Cannot create {}: {error}", to.display()))?;
            link(&path, &target)?;
            links.push(label);
        }
        Ok(())
    };
    link_dir(project, folder, "")?;
    // A folder that holds repositories exists in the layout as a real folder; its other entries are linked into it.
    let mut parents: Vec<PathBuf> = repos.iter().filter_map(|repo| repo.parent().map(Path::to_path_buf)).filter(|parent| parent != project).collect();
    parents.sort();
    parents.dedup();
    for parent in parents {
        let rel = parent.strip_prefix(project).unwrap_or(&parent).to_path_buf();
        link_dir(&parent, &folder.join(&rel), &format!("{}/", rel.display()))?;
    }
    Ok(())
}

#[cfg(unix)]
fn link(source: &Path, link: &Path) -> Result<(), String> {
    std::os::unix::fs::symlink(source, link).map_err(|error| format!("Cannot link {}: {error}", link.display()))
}

#[cfg(windows)]
fn link(source: &Path, link: &Path) -> Result<(), String> {
    let made = if source.is_dir() { std::os::windows::fs::symlink_dir(source, link) } else { std::os::windows::fs::symlink_file(source, link) };
    made.map_err(|error| format!("Cannot link {}: {error}", link.display()))
}

/// The layout in `folder` as it is on disk: for each repository of `project`, its worktrees under `folder` that Agent
/// made. The page names the folder; nothing else it says is believed. Only a folder under `<root>/worktrees/<project>`.
pub fn load(root: &Path, project: &Path, folder: &Path) -> Result<Layout, String> {
    load_with_layers(root, project, folder, &Layers::default())
}

pub fn load_with_layers(root: &Path, project: &Path, folder: &Path, layers: &Layers) -> Result<Layout, String> {
    if !managed_worktree_folder(root, project, folder) || folder.components().any(|part| matches!(part, std::path::Component::ParentDir)) || !folder.is_dir() {
        return Err(format!("{} is not a layout folder of {}.", folder.display(), project.display()));
    }
    let inside = crate::workspace::canonicalize(folder).map_err(|error| format!("Cannot read {}: {error}", folder.display()))?;
    let mut repos = Vec::new();
    let mut roots: Vec<PathBuf> = project_repos(project, layers)?.into_iter().map(|choice| PathBuf::from(choice.path)).collect();
    for dir in layers.project["previousAttachedFolders"].as_array().into_iter().flatten().filter_map(Value::as_str).map(PathBuf::from) {
        if !roots.contains(&dir) && crate::workspace::canonicalize(&dir).is_ok_and(|real| real == dir) && dir.join(".git").symlink_metadata().is_ok_and(|info| info.is_dir()) {
            roots.push(dir);
        }
    }
    for repo in roots {
        for listed in super::plan::list_worktrees(&repo)? {
            let Ok(real) = crate::workspace::canonicalize(&listed.path) else { continue };
            let Ok(rel) = real.strip_prefix(&inside) else { continue };
            if let Ok(worktree) = Worktree::of(&listed.path)
                && worktree.made_by_ade()
            {
                repos.push(LayoutRepo { rel: rel.to_string_lossy().into_owned(), worktree: WorktreeInfo::from(&worktree), setup_failure: None });
            }
        }
    }
    if repos.is_empty() {
        return Err(format!("{} holds no worktree Agent made.", folder.display()));
    }
    Ok(Layout { root: folder.to_string_lossy().into_owned(), repos, links: Vec::new(), warnings: Vec::new() })
}

/// What a layout holds that a removal would lose, per repository, as `discard` counts it, prefixed by the repository.
pub fn at_risk_of(layout: &Layout) -> Result<Vec<String>, String> {
    let mut risk = Vec::new();
    for repo in &layout.repos {
        let worktree = Worktree::of(Path::new(&repo.worktree.path))?;
        risk.extend(at_risk(&worktree)?.into_iter().map(|item| format!("{}: {item}", repo.rel)));
    }
    Ok(risk)
}

/// Refuses when a repository's own cleanup script or remove command does, before a removal ends or changes anything.
fn check_removal(root: &Path, layout: &Layout, layers: &Layers) -> Result<(), String> {
    layout.repos.iter().try_for_each(|repo| {
        let checked = Worktree::of(Path::new(&repo.worktree.path)).and_then(|worktree| removal_commands(&worktree, None, root, layers));
        checked.map(drop).map_err(|error| format!("{}: {error}", repo.rel))
    })
}

/// Removes the layout like `discard` does one worktree: with its risks unconfirmed it removes nothing and returns them.
/// The links go with the folder, and never what they lead to.
pub fn discard_layout(root: &Path, layout: &Layout, confirmed: &[String], layers: &Layers) -> Result<Discard, String> {
    let risk = at_risk_of(layout)?;
    if risk.iter().any(|item| !confirmed.contains(item)) {
        return Ok(Discard::Confirm(risk));
    }
    check_removal(root, layout, layers)?;
    let folder = Path::new(&layout.root);
    // A session of several repositories runs in the layout's own folder.
    let removing = Removing::begin(folder)?;
    removing.vacate()?;
    let mut notice = None;
    for repo in layout.repos.iter().rev() {
        let worktree = Worktree::of(Path::new(&repo.worktree.path))?;
        // What the user confirmed is the layout's list, each item prefixed by its repository: the worktree's own check
        // gets only its items, so a file written since the confirmation still stops the removal.
        let prefix = format!("{}: ", repo.rel);
        let own: Vec<String> = confirmed.iter().filter_map(|item| item.strip_prefix(&prefix).map(String::from)).collect();
        match discard(&worktree, &own, None, root, layers)? {
            Discard::Removed(error) => notice = notice.or(error),
            Discard::Confirm(more) => return Ok(Discard::Confirm(more)),
        }
    }
    // Only links and the folders that held repositories are left: take them away, a link as itself.
    if let Err(error) = remove_links(folder) {
        let left = format!("The worktrees were removed, but the folder {} is still there: {error}", folder.display());
        notice = Some(notice.map_or_else(|| left.clone(), |notice| format!("{notice}\n{left}")));
    }
    Ok(Discard::Removed(notice))
}

/// An error says why `dir` itself stays, such as a file in it that is not a link.
fn remove_links(dir: &Path) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        match entry.file_type() {
            Ok(kind) if kind.is_symlink() => {
                #[cfg(unix)]
                let _ = std::fs::remove_file(&path);
                #[cfg(windows)]
                let _ = std::fs::remove_dir(&path).or_else(|_| std::fs::remove_file(&path));
            }
            Ok(kind) if kind.is_dir() => drop(remove_links(&path)),
            _ => {}
        }
    }
    std::fs::remove_dir(dir)
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use super::*;

    fn folder_with_repos(name: &str, repos: &[&str]) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("ade-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        for path in repos {
            let dir = folder.join(path);
            std::fs::create_dir_all(&dir).unwrap();
            git(&dir, &["init", "--quiet", "--initial-branch=main"]).unwrap();
            std::fs::write(dir.join("f"), "x").unwrap();
            commit_all(&dir, "first");
        }
        folder
    }

    fn make(folder: &Path, selected: &[&str], base: &str, id: &str) -> Result<Layout, Stop> {
        let paths: Vec<PathBuf> = selected.iter().map(|rel| folder.join(rel)).collect();
        create(&folder.join("app"), Selection { project: folder, selected: &paths, base, id }, &Layers::default(), &Control::default(), &mut Log::none(), &mut |_| {})
    }

    #[cfg(unix)]
    #[test]
    fn project_layout_uses_one_command_checks_each_checkout_and_rechecks_removal() {
        let folder = folder_with_repos("wt-custom-layout", &["api", "web"]);
        let root = folder.join("app");
        let text = r#"set -e
echo once >> count
for repo in $T3_WORKTREE_REPOSITORIES; do
git -C "$repo" worktree add -q -b "$T3_WORKTREE_BRANCH" "$T3_WORKTREE_PROJECT_PATH/$repo" "$T3_WORKTREE_BASE"
done"#;
        let remove = "echo removed > removed";
        std::fs::write(folder.join("t3.json"), serde_json::json!({"worktreeLayout":{"create":text,"remove":remove}}).to_string()).unwrap();
        assert!(make(&folder, &["api", "web"], "main", "s1").is_err());
        assert!(!folder.join("count").exists());
        custom::allow(&root, &folder, custom::CREATE, text).unwrap();
        let layout = make(&folder, &["api", "web"], "main", "s1").unwrap();
        assert_eq!(std::fs::read_to_string(folder.join("count")).unwrap(), "once\n");
        assert_eq!(layout.repos.len(), 2);
        let discard = || discard_project_layout(&root, &folder, &layout, &[], &Layers::default());
        assert!(discard().is_err());
        custom::allow(&root, &folder, custom::REMOVE, remove).unwrap();
        assert!(matches!(discard().unwrap(), Discard::Removed(_)));
        assert!(folder.join("removed").exists());
        assert!(!Path::new(&layout.root).exists());
    }

    #[test]
    fn a_project_layout_is_not_removed_while_a_repositorys_own_command_waits_for_approval() {
        let folder = folder_with_repos("wt-layout-unapproved", &["api", "web"]);
        let root = folder.join("app");
        let layout = make(&folder, &["api", "web"], "main", "s1").unwrap();
        let remove = |command: &str| serde_json::json!({"worktreeLayout": {"remove": command}}).to_string();
        std::fs::write(folder.join("t3.json"), remove("echo removed> removed")).unwrap();
        custom::allow(&root, &folder, custom::REMOVE, "echo removed> removed").unwrap();
        std::fs::write(folder.join("web/t3.json"), remove("echo own")).unwrap();
        assert!(!vacated(&crate::workspace::canonicalize(&layout.root).unwrap()));
        let discard = || discard_project_layout(&root, &folder, &layout, &[], &Layers::default());
        let refused = discard().unwrap_err();
        assert!(refused.starts_with("web: ") && refused.contains("Review and approve worktreeLayout.remove"), "{refused}");
        assert!(!folder.join("removed").exists() && !vacated(&crate::workspace::canonicalize(&layout.root).unwrap()));
        std::fs::remove_file(folder.join("web/t3.json")).unwrap();
        assert_eq!(discard().unwrap(), Discard::Removed(None));
        assert!(folder.join("removed").exists());
    }

    // WT-30
    #[test]
    fn a_layout_has_a_worktree_of_each_chosen_repository_on_the_same_branch_name() {
        let folder = folder_with_repos("wt-layout", &["api", "web", "packages/ui"]);
        git(&folder.join("web"), &["branch", "develop"]).unwrap();
        std::fs::write(folder.join("README.md"), "plain file\n").unwrap();
        let layout = make(&folder, &["api", "web"], "develop", "s1").unwrap();
        assert_eq!(Path::new(&layout.root), layout_path(&folder.join("app"), &folder, "s1"));
        let shape: Vec<(&str, &str, &str)> = layout.repos.iter().map(|repo| (repo.rel.as_str(), repo.worktree.branch.as_str(), repo.worktree.start_from.as_str())).collect();
        // api has no develop: it starts from its own branch.
        assert_eq!(shape, [("api", "ade/s1", "main"), ("web", "ade/s1", "develop")]);
        for rel in ["api", "web"] {
            let worktree = Worktree::of(&Path::new(&layout.root).join(rel)).unwrap();
            assert!(worktree.made_by_ade() && worktree.path.join("f").exists(), "{rel}");
        }
        assert!(!Path::new(&layout.root).join("packages/ui").exists(), "an unselected repository is not in the layout");
    }

    #[test]
    fn a_failure_in_the_second_repository_takes_the_first_one_away() {
        let folder = folder_with_repos("wt-layout-rollback", &["api", "web"]);
        git(&folder.join("web"), &["branch", "ade/s1"]).unwrap();
        let Err(Stop::Failed(failure)) = make(&folder, &["api", "web"], "main", "s1") else { panic!("did not fail") };
        assert_eq!(failure.stage, Stage::Validate);
        assert!(failure.message.starts_with("web: ") && failure.message.contains("other repositories were removed"), "{}", failure.message);
        let root = layout_path(&folder.join("app"), &folder, "s1");
        assert!(!root.exists(), "the layout folder is left behind");
        assert!(!git(&folder.join("api"), &["branch", "--list"]).unwrap().contains("ade/s1"));
        assert_eq!(git(&folder.join("api"), &["worktree", "list"]).unwrap().lines().count(), 1);
    }

    #[test]
    fn a_repository_that_is_not_in_the_project_or_has_no_commits_is_refused_before_anything_exists() {
        let folder = folder_with_repos("wt-layout-refused", &["api"]);
        let stranger = folder_with_repos("wt-layout-stranger", &["x"]);
        let empty = folder.join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        git(&empty, &["init", "--quiet", "--initial-branch=main"]).unwrap();
        let attempt = |path: &Path| match create(
            &folder.join("app"),
            Selection { project: &folder, selected: &[path.to_path_buf()], base: "main", id: "s1" },
            &Layers::default(),
            &Control::default(),
            &mut Log::none(),
            &mut |_| {},
        ) {
            Err(Stop::Failed(failure)) => failure.message,
            other => panic!("{other:?}"),
        };
        assert!(attempt(&stranger.join("x")).contains("not one of the repositories"));
        assert!(attempt(&empty).contains("no commits"));
        let none = create(&folder.join("app"), Selection { project: &folder, selected: &[], base: "main", id: "s1" }, &Layers::default(), &Control::default(), &mut Log::none(), &mut |_| {});
        assert!(matches!(none, Err(Stop::Failed(failure)) if failure.message.contains("No repository is selected")));
        assert!(!layout_path(&folder.join("app"), &folder, "s1").exists());
    }

    // WT-31
    #[cfg(unix)]
    #[test]
    fn files_outside_the_repositories_are_linked_and_a_link_leading_out_is_not() {
        let folder = folder_with_repos("wt-layout-links", &["api", "packages/ui", "packages/core"]);
        let outside = folder.parent().unwrap().join(format!("ade-wt-layout-outside-{}", std::process::id()));
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(folder.join("README.md"), "docs\n").unwrap();
        std::fs::create_dir_all(folder.join("scripts")).unwrap();
        std::fs::write(folder.join("scripts/build.sh"), "x").unwrap();
        std::fs::write(folder.join("packages/shared.json"), "{}").unwrap();
        std::fs::write(folder.join(".secret"), "hidden").unwrap();
        std::fs::create_dir_all(folder.join("checkout")).unwrap();
        std::fs::write(folder.join("checkout/.git"), "gitdir: redirected").unwrap();
        std::os::unix::fs::symlink(&outside, folder.join("escape")).unwrap();
        let layout = make(&folder, &["api", "packages/ui"], "main", "s1").unwrap();
        let root = PathBuf::from(&layout.root);
        let mut links = layout.links.clone();
        links.sort();
        // packages/core is a repository nobody chose: linking it would reach its main checkout, so it is not there at all.
        assert_eq!(links, ["README.md", "packages/shared.json", "scripts"], "{:?} {:?}", layout.links, layout.warnings);
        assert!(!root.join("packages/core").exists() && !root.join("app").exists());
        assert!(root.join("README.md").symlink_metadata().unwrap().file_type().is_symlink());
        assert!(root.join("packages").is_dir() && !root.join("packages").symlink_metadata().unwrap().file_type().is_symlink(), "packages holds a repository, so it is a real folder");
        assert!(root.join("packages/ui/f").exists() && root.join("scripts/build.sh").exists());
        assert!(!root.join(".secret").exists() && !root.join("escape").exists() && !root.join("checkout").exists());
        assert!(layout.warnings.iter().any(|warning| warning.contains("escape leads outside")), "{:?}", layout.warnings);
        // Editing through a link edits the project's own file: that is what a link is.
        std::fs::write(root.join("README.md"), "edited\n").unwrap();
        assert_eq!(std::fs::read_to_string(folder.join("README.md")).unwrap(), "edited\n");
    }

    #[test]
    fn a_layout_is_read_back_from_disk_only_inside_the_projects_folder() {
        let folder = folder_with_repos("wt-layout-load", &["api", "web"]);
        let app = folder.join("app");
        let made = make(&folder, &["api", "web"], "main", "s1").unwrap();
        let loaded = load(&app, &folder, Path::new(&made.root)).unwrap();
        let mut rels: Vec<&str> = loaded.repos.iter().map(|repo| repo.rel.as_str()).collect();
        rels.sort();
        assert_eq!(rels, ["api", "web"]);
        assert!(load(&app, &folder, &folder.join("api")).unwrap_err().contains("not a layout folder"));
        assert!(load(&app, &folder, &Path::new(&made.root).join("../../..")).is_err());
        let empty = layout_path(&app, &folder, "none");
        std::fs::create_dir_all(&empty).unwrap();
        assert!(load(&app, &folder, &empty).unwrap_err().contains("holds no worktree"));
    }

    #[cfg(unix)]
    #[test]
    fn discarding_a_layout_asks_first_removes_every_worktree_and_keeps_what_the_links_lead_to() {
        let folder = folder_with_repos("wt-layout-discard", &["api", "web"]);
        std::fs::write(folder.join("README.md"), "docs\n").unwrap();
        let layout = make(&folder, &["api", "web"], "main", "s1").unwrap();
        let root = PathBuf::from(&layout.root);
        std::fs::write(root.join("web/new.txt"), "mine").unwrap();
        let app = folder.join("app");
        let asked = discard_layout(&app, &layout, &[], &Layers::default()).unwrap();
        assert_eq!(asked, Discard::Confirm(vec!["web: new.txt".into()]));
        assert!(root.join("web/new.txt").exists() && root.join("api").exists());
        let done = discard_layout(&app, &layout, &["web: new.txt".into()], &Layers::default()).unwrap();
        assert_eq!(done, Discard::Removed(None));
        assert!(!root.exists(), "the layout folder is gone");
        assert_eq!(std::fs::read_to_string(folder.join("README.md")).unwrap(), "docs\n");
        for repo in ["api", "web"] {
            assert!(!git(&folder.join(repo), &["branch", "--list"]).unwrap().contains("ade/s1"), "{repo}");
        }
    }

    #[test]
    fn a_discarded_layout_says_that_its_folder_stays_for_a_file_in_it() {
        let folder = folder_with_repos("wt-layout-stays", &["api", "web"]);
        let layout = make(&folder, &["api", "web"], "main", "s1").unwrap();
        let note = Path::new(&layout.root).join("note.txt");
        std::fs::write(&note, "mine").unwrap();
        let Discard::Removed(Some(notice)) = discard_layout(&folder.join("app"), &layout, &[], &Layers::default()).unwrap() else { panic!("nothing said") };
        assert!(notice.contains(&format!("the folder {} is still there", layout.root)), "{notice}");
        assert!(note.exists() && !Path::new(&layout.root).join("api").exists());
    }

    #[cfg(windows)]
    #[test]
    fn a_layout_that_a_program_runs_in_keeps_its_worktrees_until_it_ends() {
        let folder = folder_with_repos("wt-layout-held", &["api", "web"]);
        let layout = make(&folder, &["api", "web"], "main", "s1").unwrap();
        let root = Path::new(&layout.root);
        assert!(!vacated(root));
        let mut held = std::process::Command::new("ping").args(["-n", "120", "127.0.0.1"]).current_dir(root).stdout(std::process::Stdio::piped()).spawn().unwrap();
        // It opens its folder as it starts, before it prints.
        std::io::Read::read_exact(held.stdout.as_mut().unwrap(), &mut [0]).unwrap();
        let discard = || discard_layout(&folder.join("app"), &layout, &[], &Layers::default());
        let error = discard().unwrap_err();
        held.kill().unwrap();
        held.wait().unwrap();
        assert!(error.contains("Nothing was removed") && root.join("api/f").exists() && root.join("web/f").exists(), "{error}");
        assert!(vacated(&super::super::canonicalize(root).unwrap()), "the app ends the sessions of the layout's folder");
        assert_eq!(discard().unwrap(), Discard::Removed(None));
        assert!(!root.exists());
    }
}
