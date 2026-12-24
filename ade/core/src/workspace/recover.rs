//! What is on disk after a crash, a closed session or a long time: every worktree of a repository sorted into what is
//! in use, what Agent made and nobody uses, what git lists but is gone, what a creation left half-made, and what is
//! the user's own. Clean-up and recovery act on the first kinds only, and never past work nobody confirmed losing.

use super::plan::{Listed, list_worktrees};
use super::*;

/// What a worktree of the repository is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename = "EntryKind")] // its name in bindings.ts: `Event`, `Layout` and `Kind` exist there already
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A session knows it.
    Active,
    /// Agent made it and no session knows it.
    Orphan,
    /// Git lists it, its folder is gone.
    Missing,
    /// In Agent's folder with a branch but without Agent's marks: a creation stopped half-way.
    Unmarked,
    /// The user's own. Listed, never touched.
    Foreign,
    /// A branch Agent made whose worktree is gone.
    StaleBranch,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Entry {
    pub kind: Kind,
    pub path: String,
    pub branch: String,
    /// What removing it would lose: uncommitted files, commits not on the start ref or pushed.
    pub risk: Vec<String>,
    /// A turn of a running session works in it.
    pub in_use: bool,
    pub modified: u64,
}

fn canonical(path: &Path) -> PathBuf {
    crate::workspace::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn modified(path: &Path) -> u64 {
    std::fs::metadata(path).and_then(|meta| meta.modified()).ok().and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |since| since.as_millis() as u64)
}

/// Commits of `branch` that no other branch, remote or tag holds: work that exists nowhere else.
fn unique_commits(repo: &Path, branch: &str) -> Result<Vec<String>, String> {
    let branch_ref = format!("refs/heads/{branch}");
    let listed = git(repo, &["log", "--format=commit %h %s", &branch_ref, "--not", &format!("--exclude={branch}"), "--branches", "--remotes", "--tags"])?;
    Ok(listed.lines().map(String::from).collect())
}

/// The branches Agent made (it set `adeStartFrom` on them).
fn agent_branches(repo: &Path) -> Vec<String> {
    git(repo, &["config", "--get-regexp", r"^branch\..*\.adestartfrom$"])
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.split_once(' ').map(|(key, _)| key))
        .filter_map(|key| key.strip_prefix("branch.")?.strip_suffix(".adestartfrom"))
        .map(String::from)
        .collect()
}

/// Every worktree of `repo` sorted by kind. `known` are the folders sessions work in, `busy` those a turn runs in.
pub fn inventory(root: &Path, repo: &Path, known: &[PathBuf], busy: &[PathBuf]) -> Result<Vec<Entry>, String> {
    let mut entries = Vec::new();
    let mut with_worktree = Vec::new();
    for Listed { path, branch, prunable } in list_worktrees(repo)? {
        let in_use = busy.iter().any(|dir| canonical(dir).starts_with(canonical(&path)));
        let mut entry = Entry { kind: Kind::Foreign, path: path.to_string_lossy().into_owned(), branch: branch.clone(), risk: Vec::new(), in_use, modified: modified(&path) };
        if !branch.is_empty() {
            with_worktree.push(branch.clone());
        }
        if prunable || !path.exists() {
            entry.kind = Kind::Missing;
        } else if known.iter().any(|dir| same_dir(dir, &path)) {
            entry.kind = Kind::Active;
        } else if let Ok(worktree) = Worktree::of(&path) {
            if worktree.made_by_ade() {
                entry.kind = Kind::Orphan;
                entry.risk = at_risk(&worktree)?;
            } else if managed_worktree_folder(root, repo, &path) && !branch.is_empty() {
                entry.kind = Kind::Unmarked;
                entry.risk = uncommitted(&path)?;
                entry.risk.extend(unique_commits(repo, &branch)?);
            }
        }
        entries.push(entry);
    }
    for branch in agent_branches(repo) {
        if with_worktree.contains(&branch) || git(repo, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{branch}")]).is_err() {
            continue;
        }
        let risk = unique_commits(repo, &branch)?;
        entries.push(Entry { kind: Kind::StaleBranch, path: String::new(), branch, risk, in_use: false, modified: 0 });
    }
    Ok(entries)
}

/// What a prune did.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Pruned {
    /// Registry entries of folders that are gone.
    pub entries: u32,
    /// Branches deleted: Agent's own, still where it put them.
    pub deleted: Vec<String>,
    /// Branches that stay because they hold commits, with the reason.
    pub kept: Vec<String>,
}

/// Forgets the worktrees git lists whose folder is gone, and deletes their branches and Agent's stale branches, but
/// only a branch that never got a commit of its own.
pub fn prune(repo: &Path) -> Result<Pruned, String> {
    let _writing = writing();
    let missing: Vec<Listed> = list_worktrees(repo)?.into_iter().filter(|entry| entry.prunable || !entry.path.exists()).collect();
    let mut pruned = Pruned { entries: missing.len() as u32, ..Pruned::default() };
    git(repo, &["worktree", "prune"])?;
    let live: Vec<String> = list_worktrees(repo)?.into_iter().map(|entry| entry.branch).collect();
    let mut candidates: Vec<String> = missing.into_iter().map(|entry| entry.branch).filter(|branch| !branch.is_empty()).collect();
    candidates.extend(agent_branches(repo));
    candidates.sort();
    candidates.dedup();
    for branch in candidates.into_iter().filter(|branch| !live.contains(branch)) {
        let Ok(tip) = git(repo, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{branch}")]) else { continue };
        // Only Agent's branches, only while the tip is the commit they started from.
        let base =
            git(repo, &["config", "--get", &format!("branch.{branch}.{BASE_KEY}")]).ok().and_then(|base| git(repo, &["rev-parse", "--verify", "--end-of-options", &format!("{base}^{{commit}}")]).ok());
        match base {
            Some(base) if base == tip => {
                git(repo, &["branch", "-D", &branch])?;
                pruned.deleted.push(branch);
            }
            Some(_) => pruned.kept.push(format!("{branch}: it has commits of its own")),
            None => {}
        }
    }
    Ok(pruned)
}

/// Marks the half-made worktree at `path` as Agent's own, started from `start_from`: its diff shows what the branch
/// holds past the merge base, and merge and discard work on it. Only inside Agent's folder, only for a branch.
pub fn adopt(root: &Path, repo: &Path, path: &Path, start_from: &str) -> Result<Worktree, String> {
    if !list_worktrees(repo)?.iter().any(|listed| same_dir(&listed.path, path)) {
        return Err(format!("{} is not a worktree of {}.", path.display(), repo.display()));
    }
    if !managed_worktree_folder(root, repo, path) {
        return Err(format!("{} is not in Agent's worktree folder, so Agent does not take it over.", path.display()));
    }
    let branch = git(path, &["branch", "--show-current"])?;
    if branch.is_empty() {
        return Err("The worktree is on a detached HEAD: there is no branch to take over.".into());
    }
    if Worktree::of(path)?.made_by_ade() {
        return Worktree::of(path);
    }
    let start = plan::check_start_ref(repo, start_from)?;
    let base = git(path, &["merge-base", "HEAD", &start.commit]).unwrap_or(start.commit);
    {
        let _writing = writing();
        git(repo, &["config", &format!("branch.{branch}.{BASE_KEY}"), &base])?;
        git(repo, &["config", &format!("branch.{branch}.{START_KEY}"), start_from])?;
    }
    Worktree::of(path)
}

#[derive(Default)]
pub struct Occupancy<'a> {
    pub known: &'a [PathBuf],
    pub busy: &'a [PathBuf],
}

/// Removes the worktree at `path` of kind `Orphan` or `Unmarked` the way `discard` does: what it would lose comes back
/// as `Confirm` first and nothing is removed until that list is confirmed. The user's own worktrees, active ones and
/// any a turn runs in are refused.
pub fn remove(root: &Path, repo: &Path, path: &Path, confirmed: &[String], consent: Option<&str>, layers: &Layers, occupancy: Occupancy<'_>) -> Result<Discard, String> {
    let Occupancy { known, busy } = occupancy;
    let entries = inventory(root, repo, known, busy)?;
    let Some(entry) = entries.iter().find(|entry| !entry.path.is_empty() && same_dir(Path::new(&entry.path), path)) else {
        return Err(format!("{} is not a worktree of {}.", path.display(), repo.display()));
    };
    match entry.kind {
        Kind::Orphan => {
            let worktree = Worktree::of(path)?;
            not_in_use(&worktree, busy, false)?;
            discard(&worktree, confirmed, consent, root, layers)
        }
        Kind::Unmarked => {
            not_in_use(&Worktree { repo: repo.to_path_buf(), path: path.to_path_buf(), branch: entry.branch.clone(), base: String::new(), start_from: String::new() }, busy, false)?;
            if entry.risk.iter().any(|item| !confirmed.contains(item)) {
                return Ok(Discard::Confirm(entry.risk.clone()));
            }
            let removing = super::Removing::begin(path)?;
            removing.vacate()?;
            let _writing = writing();
            git(repo, &["worktree", "remove", "--force", &path.to_string_lossy()])?;
            git(repo, &["branch", "-D", &entry.branch])?;
            Ok(Discard::Removed(None))
        }
        Kind::Active => Err("A session works in this worktree; close or delete the session first.".into()),
        Kind::Foreign => Err("Agent did not create this worktree, so it does not remove it.".into()),
        Kind::Missing => Err("This worktree's folder is gone; prune the stale entry instead.".into()),
        Kind::StaleBranch => Err("This is a branch, not a worktree.".into()),
    }
}

/// What the keep-local-changes policy protects, as T3 Code's setting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Keep {
    /// Tracked edits and untracked files; ignored files such as `.env` and build output may go.
    #[default]
    Uncommitted,
    /// Also the ignored files, except `node_modules`.
    AnyLocal,
    /// Tracked edits only.
    EditedTracked,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Rules {
    /// Remove a worktree no session touched for this many days.
    pub inactive_days: Option<u32>,
    /// Remove one settled this many days ago; 0 removes it at the next sweep.
    pub settled_days: Option<u32>,
    /// Remove one whose branch is merged into the ref it started from, or never got a commit.
    pub merged: bool,
    pub keep: Keep,
}

/// What the sessions say about a worktree.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Candidate {
    pub path: String,
    /// When a session last worked in it, in milliseconds. An orphan has no session: pass its `Entry::modified`.
    pub last_active: u64,
    pub settled_at: Option<u64>,
    /// A session is open or running there.
    pub active: bool,
    /// More than one session works in it.
    pub shared: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "verdict", rename_all = "snake_case")]
pub enum Verdict {
    Remove { reason: String },
    Keep { reason: String },
}

const DAY_MS: u64 = 86_400_000;

fn judge(candidate: &Candidate, rules: &Rules, now: u64, busy: &[PathBuf]) -> Result<Verdict, String> {
    let keep = |reason: String| Ok(Verdict::Keep { reason });
    let path = Path::new(&candidate.path);
    if candidate.active {
        return keep("a session is open in it".into());
    }
    if candidate.shared {
        return keep("more than one session shares it".into());
    }
    let worktree = match Worktree::of(path) {
        Ok(worktree) if worktree.made_by_ade() => worktree,
        _ => return keep("Agent did not create it".into()),
    };
    if not_in_use(&worktree, busy, false).is_err() {
        return keep("a turn is running in it".into());
    }
    // Commits that exist nowhere else are never swept, whatever the policy says.
    let risk = at_risk(&worktree)?;
    if let Some(commit) = risk.iter().find(|item| item.starts_with("commit ")) {
        return keep(format!("it has work not merged or pushed ({commit})"));
    }
    match rules.keep {
        Keep::Uncommitted if !risk.is_empty() => return keep(format!("it has uncommitted changes ({})", risk[0])),
        Keep::AnyLocal => {
            if let Some(first) = risk.first() {
                return keep(format!("it has local files ({first})"));
            }
            if let Some(file) = ignored(&worktree)?.into_iter().find(|name| name != "node_modules/") {
                return keep(format!("it has ignored local files ({file})"));
            }
        }
        Keep::EditedTracked => {
            let edited = git(path, &["status", "--porcelain", "-z", "--untracked-files=no"])?;
            if !edited.is_empty() {
                return keep("it has edits to tracked files".into());
            }
        }
        Keep::Uncommitted => {}
    }
    let inactive = rules.inactive_days.is_some_and(|days| now.saturating_sub(candidate.last_active) >= u64::from(days) * DAY_MS);
    let settled = rules.settled_days.zip(candidate.settled_at).is_some_and(|(days, at)| now.saturating_sub(at) >= u64::from(days) * DAY_MS);
    let merged = rules.merged && git(&worktree.repo, &["merge-base", "--is-ancestor", &format!("refs/heads/{}", worktree.branch), &worktree.start_from]).is_ok();
    let reason = if merged {
        "its branch is merged into where it started"
    } else if settled {
        "its session was settled long enough ago"
    } else if inactive {
        "nobody worked in it for the set time"
    } else {
        return keep("no rule matches".into());
    };
    Ok(Verdict::Remove { reason: reason.into() })
}

/// The verdict for each candidate, in order. Nothing is removed.
pub fn sweep(candidates: &[Candidate], rules: &Rules, now: u64, busy: &[PathBuf]) -> Vec<(String, Verdict)> {
    candidates
        .iter()
        .map(|candidate| (candidate.path.clone(), judge(candidate, rules, now, busy).unwrap_or_else(|error| Verdict::Keep { reason: format!("it could not be checked: {error}") })))
        .collect()
}

/// Removes the candidates verdicts name, through `discard` with nothing confirmed: whatever changed since the verdict,
/// even a file written a moment ago, keeps its worktree. What was removed and what stayed, by path.
pub fn apply(root: &Path, layers: &Layers, verdicts: &[(String, Verdict)], busy: &[PathBuf]) -> Vec<(String, Verdict)> {
    verdicts
        .iter()
        .map(|(path, verdict)| {
            let Verdict::Remove { reason } = verdict else { return (path.clone(), verdict.clone()) };
            let done = (|| {
                let worktree = Worktree::of(Path::new(path))?;
                not_in_use(&worktree, busy, false)?;
                discard(&worktree, &[], None, root, layers)
            })();
            let outcome = match done {
                Ok(Discard::Removed(_)) => Verdict::Remove { reason: reason.clone() },
                Ok(Discard::Confirm(risk)) => Verdict::Keep { reason: format!("it changed since the check: {}", risk.first().cloned().unwrap_or_default()) },
                Err(error) => Verdict::Keep { reason: error },
            };
            (path.clone(), outcome)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use super::*;

    #[test]
    fn changing_worktree_directory_keeps_old_locations_for_recovery() {
        let repo = repo("wt-relocate");
        let root = app_root(&repo);
        let mut store = crate::store::Store::open(&root).unwrap();
        let first = half_made(&repo, &root, "default");
        let key = ["worktreesDirectory"];
        for path in ["relative", "..", &std::env::temp_dir().ancestors().last().unwrap().to_string_lossy()] {
            assert!(store.set_key(None, &key, Some(Value::from(path))).is_err());
        }
        let external = root.join("custom worktrees");
        let target = Some(serde_json::json!(external));
        assert!(store.set_key(Some(repo.to_str().unwrap()), &key, target.clone()).is_err());
        store.set_key(None, &key, target).unwrap();
        let second = half_made(&repo, &root, "custom");
        assert_eq!(second, external.join("repo/custom"));
        store.set_key(None, &key, None).unwrap();
        assert_eq!(store.settings(None).previous_worktrees_directories, [external.to_string_lossy()]);
        assert_eq!(worktree_path(&root, &repo, "other"), root.join("worktrees/repo/other"));
        let entries = inventory(&root, &repo, &[], &[]).unwrap();
        for path in [&first, &second] {
            assert!(entries.iter().any(|entry| entry.kind == Kind::Unmarked && Path::new(&entry.path) == path));
            assert!(adopt(&root, &repo, path, "main").unwrap().made_by_ade());
        }
        assert!(!managed_worktree_folder(&root, &repo, &repo));
    }

    fn kinds(entries: &[Entry]) -> Vec<(Kind, String)> {
        let mut kinds: Vec<(Kind, String)> =
            entries.iter().map(|entry| (entry.kind, Path::new(&entry.path).file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_else(|| entry.branch.clone()))).collect();
        kinds.sort_by_key(|(_, name)| name.clone());
        kinds
    }

    /// A worktree under Agent's folder as `create` would leave it after a crash between `worktree add` and the config.
    fn half_made(repo: &Path, root: &Path, id: &str) -> PathBuf {
        let path = worktree_path(root, repo, id);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        git(repo, &["worktree", "add", "--quiet", "-b", &format!("ade/{id}"), &path.to_string_lossy(), "main"]).unwrap();
        path
    }

    fn at(root: &Path, repo: &Path, id: &str) -> Worktree {
        // Made the way `create` does, in Agent's folder.
        let path = worktree_path(root, repo, id);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        create(&Creation::new(repo, &path, id, "main"), root, &Layers::default(), None, &mut |_| {}).unwrap()
    }

    // WT-20
    #[test]
    fn the_inventory_sorts_every_worktree_into_what_it_is() {
        let repo = repo("wt-inventory");
        let root = app_root(&repo);
        let active = at(&root, &repo, "active");
        let orphan = at(&root, &repo, "orphan");
        let missing = at(&root, &repo, "missing");
        std::fs::remove_dir_all(&missing.path).unwrap();
        let unmarked = half_made(&repo, &root, "half");
        let own = repo.parent().unwrap().join("mine");
        git(&repo, &["worktree", "add", "--quiet", "-b", "mine", &own.to_string_lossy()]).unwrap();
        std::fs::write(orphan.path.join("scratch.txt"), "x").unwrap();
        // A branch Agent made whose worktree is gone, with a commit on it.
        let gone = at(&root, &repo, "gone");
        commit_all_with_file(&gone.path, "work.txt");
        git(&repo, &["worktree", "remove", "--force", &gone.path.to_string_lossy()]).unwrap();
        let entries = inventory(&root, &repo, std::slice::from_ref(&active.path), &[]).unwrap();
        assert_eq!(
            kinds(&entries),
            [
                (Kind::Active, "active".into()),
                (Kind::StaleBranch, "ade/gone".into()),
                (Kind::Unmarked, "half".into()),
                (Kind::Foreign, "mine".into()),
                (Kind::Missing, "missing".into()),
                (Kind::Orphan, "orphan".into()),
            ]
        );
        let by = |name: &str| entries.iter().find(|entry| entry.path.ends_with(name) || entry.branch == name).unwrap();
        assert_eq!(by("orphan").risk, ["scratch.txt"]);
        assert!(by("ade/gone").risk.iter().any(|risk| risk.contains("work.txt")), "{:?}", by("ade/gone").risk);
        assert!(by("mine").risk.is_empty(), "a foreign worktree is not even inspected");
        assert_eq!(by("half").branch, "ade/half");
        let _ = unmarked;
    }

    fn commit_all_with_file(dir: &Path, file: &str) {
        std::fs::write(dir.join(file), "x\n").unwrap();
        commit_all(dir, file);
    }

    #[test]
    fn a_worktree_a_turn_runs_in_is_flagged() {
        let repo = repo("wt-inventory-busy");
        let root = app_root(&repo);
        let orphan = at(&root, &repo, "o1");
        let entries = inventory(&root, &repo, &[], std::slice::from_ref(&orphan.path.join("src"))).unwrap();
        assert!(entries[0].in_use);
    }

    // WT-21
    #[test]
    fn pruning_forgets_gone_folders_and_deletes_only_branches_that_never_got_a_commit() {
        let repo = repo("wt-prune");
        let root = app_root(&repo);
        let empty = at(&root, &repo, "empty");
        let worked = at(&root, &repo, "worked");
        commit_all_with_file(&worked.path, "work.txt");
        std::fs::remove_dir_all(&empty.path).unwrap();
        std::fs::remove_dir_all(&worked.path).unwrap();
        // The user's own branch in a vanished worktree is never deleted.
        let own = repo.parent().unwrap().join("mine");
        git(&repo, &["worktree", "add", "--quiet", "-b", "mine", &own.to_string_lossy()]).unwrap();
        std::fs::remove_dir_all(&own).unwrap();
        let pruned = prune(&repo).unwrap();
        assert_eq!(pruned.entries, 3);
        assert_eq!(pruned.deleted, ["ade/empty"]);
        assert_eq!(pruned.kept.len(), 1);
        assert!(pruned.kept[0].starts_with("ade/worked"), "{:?}", pruned.kept);
        let branches = git(&repo, &["branch", "--list"]).unwrap();
        assert!(!branches.contains("ade/empty") && branches.contains("ade/worked") && branches.contains("mine"), "{branches}");
        assert_eq!(git(&repo, &["worktree", "list"]).unwrap().lines().count(), 1);
        let again = prune(&repo).unwrap();
        assert_eq!((again.entries, again.deleted.len()), (0, 0), "a second prune has nothing to forget or delete");
    }

    // WT-22
    #[test]
    fn adopting_marks_a_half_made_worktree_so_merge_and_discard_work_on_it() {
        let repo = repo("wt-adopt");
        let root = app_root(&repo);
        let path = half_made(&repo, &root, "half");
        assert!(!Worktree::of(&path).unwrap().made_by_ade());
        assert!(adopt(&root, &repo, &path, "nope").unwrap_err().contains("not a branch"));
        assert!(!Worktree::of(&path).unwrap().made_by_ade(), "a refused adoption changed nothing");
        let worktree = adopt(&root, &repo, &path, "main").unwrap();
        assert!(worktree.made_by_ade());
        assert_eq!((worktree.branch.as_str(), worktree.start_from.as_str()), ("ade/half", "main"));
        assert_eq!(worktree.base, git(&repo, &["rev-parse", "main"]).unwrap());
        assert_eq!(discard(&worktree, &[], None, &root, &Layers::default()).unwrap(), Discard::Removed(None));
    }

    #[test]
    fn adoption_is_refused_outside_agents_folder_and_for_a_detached_head() {
        let repo = repo("wt-adopt-refused");
        let root = app_root(&repo);
        let own = repo.parent().unwrap().join("mine");
        git(&repo, &["worktree", "add", "--quiet", "-b", "mine", &own.to_string_lossy()]).unwrap();
        assert!(adopt(&root, &repo, &own, "main").unwrap_err().contains("not in Agent's worktree folder"));
        assert!(adopt(&root, &repo, &repo.parent().unwrap().join("nowhere"), "main").unwrap_err().contains("not a worktree"));
        let path = worktree_path(&root, &repo, "d");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        git(&repo, &["worktree", "add", "--quiet", "--detach", &path.to_string_lossy(), "main"]).unwrap();
        assert!(adopt(&root, &repo, &path, "main").unwrap_err().contains("detached"));
    }

    // WT-23
    #[test]
    fn an_orphan_is_removed_only_after_its_risk_is_confirmed_and_never_with_the_shared_link_target() {
        let repo = repo("wt-orphan");
        let root = app_root(&repo);
        std::fs::write(repo.join(".gitignore"), "node_modules/\n").unwrap();
        std::fs::write(repo.join("agent.json"), r#"{"worktree": {"shared": ["node_modules"]}}"#).unwrap();
        commit_all(&repo, "project");
        std::fs::create_dir_all(repo.join("node_modules/pkg")).unwrap();
        std::fs::write(repo.join("node_modules/pkg/index.js"), "1").unwrap();
        let orphan = at(&root, &repo, "o1");
        std::fs::write(orphan.path.join("notes.txt"), "mine").unwrap();
        let asked = remove(&root, &repo, &orphan.path, &[], None, &Layers::default(), Occupancy::default()).unwrap();
        assert_eq!(asked, Discard::Confirm(vec!["notes.txt".into()]));
        assert!(orphan.path.exists());
        std::fs::write(orphan.path.join("late.txt"), "late").unwrap();
        let again = remove(&root, &repo, &orphan.path, &["notes.txt".into()], None, &Layers::default(), Occupancy::default()).unwrap();
        assert!(matches!(again, Discard::Confirm(_)), "a file written after the confirmation stops the removal");
        let done = remove(&root, &repo, &orphan.path, &["notes.txt".into(), "late.txt".into()], None, &Layers::default(), Occupancy::default()).unwrap();
        assert_eq!(done, Discard::Removed(None));
        assert!(!orphan.path.exists() && repo.join("node_modules/pkg/index.js").exists());
    }

    #[test]
    fn removal_refuses_active_foreign_busy_and_unlisted_worktrees() {
        let repo = repo("wt-remove-refused");
        let root = app_root(&repo);
        let active = at(&root, &repo, "a1");
        let busy = at(&root, &repo, "b1");
        let own = repo.parent().unwrap().join("mine");
        git(&repo, &["worktree", "add", "--quiet", "-b", "mine", &own.to_string_lossy()]).unwrap();
        let known = [active.path.clone()];
        let layers = Layers::default();
        assert!(remove(&root, &repo, &active.path, &[], None, &layers, Occupancy { known: &known, busy: &[] }).unwrap_err().contains("session works"));
        assert!(remove(&root, &repo, &own, &[], None, &layers, Occupancy { known: &known, busy: &[] }).unwrap_err().contains("did not create"));
        assert!(remove(&root, &repo, &busy.path, &[], None, &layers, Occupancy { known: &known, busy: std::slice::from_ref(&busy.path) }).unwrap_err().contains("Another session's turn"));
        assert!(remove(&root, &repo, Path::new("/tmp"), &[], None, &layers, Occupancy { known: &known, busy: &[] }).unwrap_err().contains("not a worktree"));
        assert!(active.path.exists() && own.exists() && busy.path.exists());
    }

    #[test]
    fn an_unmarked_worktree_with_unique_commits_asks_and_a_clean_one_goes() {
        let repo = repo("wt-unmarked");
        let root = app_root(&repo);
        let clean = half_made(&repo, &root, "clean");
        let worked = half_made(&repo, &root, "worked");
        commit_all_with_file(&worked, "work.txt");
        let layers = Layers::default();
        let Discard::Confirm(risk) = remove(&root, &repo, &worked, &[], None, &layers, Occupancy::default()).unwrap() else { panic!("removed work") };
        assert!(risk.len() == 1 && risk[0].contains("work.txt"), "{risk:?}");
        assert!(worked.exists());
        assert_eq!(remove(&root, &repo, &clean, &[], None, &layers, Occupancy::default()).unwrap(), Discard::Removed(None));
        assert!(!clean.exists() && !git(&repo, &["branch", "--list"]).unwrap().contains("ade/clean"));
        assert_eq!(remove(&root, &repo, &worked, &risk, None, &layers, Occupancy::default()).unwrap(), Discard::Removed(None));
    }

    // WT-24
    fn candidate(worktree: &Worktree) -> Candidate {
        Candidate { path: worktree.path.to_string_lossy().into_owned(), last_active: 0, settled_at: None, active: false, shared: false }
    }

    fn verdict(verdicts: &[(String, Verdict)], worktree: &Worktree) -> Verdict {
        verdicts.iter().find(|(path, _)| *path == worktree.path.to_string_lossy()).unwrap().1.clone()
    }

    #[test]
    fn a_sweep_removes_by_rule_and_keeps_what_is_in_use_shared_unpushed_or_not_agents() {
        let repo = repo("wt-sweep");
        let root = app_root(&repo);
        let now = 100 * DAY_MS;
        let old = at(&root, &repo, "old");
        let settled = at(&root, &repo, "settled");
        let fresh = at(&root, &repo, "fresh");
        let active = at(&root, &repo, "active");
        let shared = at(&root, &repo, "shared");
        let busy = at(&root, &repo, "busy");
        let commits = at(&root, &repo, "commits");
        commit_all_with_file(&commits.path, "work.txt");
        let own = repo.parent().unwrap().join("mine");
        git(&repo, &["worktree", "add", "--quiet", "-b", "mine", &own.to_string_lossy()]).unwrap();
        let own = Worktree::of(&own).unwrap();
        let rules = Rules { inactive_days: Some(30), settled_days: Some(0), merged: false, keep: Keep::Uncommitted };
        let candidates = [
            Candidate { last_active: now - 40 * DAY_MS, ..candidate(&old) },
            Candidate { settled_at: Some(now), last_active: now, ..candidate(&settled) },
            Candidate { last_active: now - DAY_MS, ..candidate(&fresh) },
            Candidate { active: true, last_active: 0, ..candidate(&active) },
            Candidate { shared: true, last_active: 0, ..candidate(&shared) },
            Candidate { last_active: 0, ..candidate(&busy) },
            Candidate { last_active: 0, ..candidate(&commits) },
            Candidate { last_active: 0, ..candidate(&own) },
        ];
        let verdicts = sweep(&candidates, &rules, now, std::slice::from_ref(&busy.path));
        let reason = |worktree: &Worktree| match verdict(&verdicts, worktree) {
            Verdict::Remove { reason } => format!("remove: {reason}"),
            Verdict::Keep { reason } => format!("keep: {reason}"),
        };
        assert!(reason(&old).starts_with("remove: nobody worked"), "{}", reason(&old));
        assert!(reason(&settled).starts_with("remove: its session was settled"), "{}", reason(&settled));
        assert_eq!(reason(&fresh), "keep: no rule matches");
        assert!(reason(&active).contains("session is open") && reason(&shared).contains("shares it") && reason(&busy).contains("turn is running"), "{}", reason(&busy));
        assert!(reason(&commits).contains("work not merged or pushed") && reason(&own).contains("Agent did not create"), "{}", reason(&commits));
        let applied = apply(&root, &Layers::default(), &verdicts, std::slice::from_ref(&busy.path));
        assert!(!old.path.exists() && !settled.path.exists());
        assert!(fresh.path.exists() && active.path.exists() && shared.path.exists() && busy.path.exists() && commits.path.exists() && own.path.exists());
        assert!(matches!(verdict(&applied, &old), Verdict::Remove { .. }));
        // The commit-holding worktree never reached `apply` as a removal, whatever the rules.
        assert!(git(&repo, &["branch", "--list"]).unwrap().contains("ade/commits"));
    }

    #[test]
    fn the_keep_policy_decides_what_local_files_protect_but_never_commits() {
        let repo = repo("wt-sweep-policy");
        let root = app_root(&repo);
        std::fs::write(repo.join(".gitignore"), ".env\nnode_modules/\n").unwrap();
        commit_all(&repo, "ignore");
        let rules = |keep| Rules { inactive_days: Some(0), settled_days: None, merged: false, keep };
        let now = DAY_MS;
        let judged = |id: &str, prepare: &dyn Fn(&Path), keep: Keep| {
            let worktree = at(&root, &repo, id);
            prepare(&worktree.path);
            match &sweep(&[candidate(&worktree)], &rules(keep), now, &[])[0].1 {
                Verdict::Remove { .. } => "remove".to_string(),
                Verdict::Keep { reason } => reason.clone(),
            }
        };
        let untracked = |path: &Path| std::fs::write(path.join("new.txt"), "x").unwrap();
        let env = |path: &Path| std::fs::write(path.join(".env"), "K=1").unwrap();
        let modules = |path: &Path| {
            std::fs::create_dir_all(path.join("node_modules")).unwrap();
            std::fs::write(path.join("node_modules/x"), "x").unwrap();
        };
        let edited = |path: &Path| std::fs::write(path.join("README.md"), "changed\n").unwrap();
        // Uncommitted: protects tracked edits and untracked files, not ignored ones.
        assert!(judged("u1", &untracked, Keep::Uncommitted).contains("uncommitted"));
        assert_eq!(judged("u2", &env, Keep::Uncommitted), "remove");
        // AnyLocal: also ignored files, except node_modules.
        assert!(judged("a1", &env, Keep::AnyLocal).contains("ignored local files"));
        assert_eq!(judged("a2", &modules, Keep::AnyLocal), "remove");
        // EditedTracked: tracked edits only.
        assert!(judged("e1", &edited, Keep::EditedTracked).contains("edits to tracked"));
        assert_eq!(judged("e2", &untracked, Keep::EditedTracked), "remove");
        // Commits are kept by every policy.
        let commit = |path: &Path| commit_all_with_file(path, "c.txt");
        for (n, keep) in [Keep::Uncommitted, Keep::AnyLocal, Keep::EditedTracked].into_iter().enumerate() {
            assert!(judged(&format!("c{n}"), &commit, keep).contains("work not merged or pushed"));
        }
    }

    #[test]
    fn the_merged_rule_removes_a_branch_that_never_got_a_commit_or_was_merged() {
        let repo = repo("wt-sweep-merged");
        let root = app_root(&repo);
        let rules = Rules { merged: true, ..Rules::default() };
        let empty = at(&root, &repo, "empty");
        let merged = at(&root, &repo, "merged");
        commit_all_with_file(&merged.path, "work.txt");
        git(&repo, &["merge", "--quiet", "--no-edit", "ade/merged"]).unwrap();
        let open = at(&root, &repo, "open");
        commit_all_with_file(&open.path, "open.txt");
        let verdicts = sweep(&[candidate(&empty), candidate(&merged), candidate(&open)], &rules, 0, &[]);
        assert!(matches!(verdict(&verdicts, &empty), Verdict::Remove { .. }), "{:?}", verdict(&verdicts, &empty));
        assert!(matches!(verdict(&verdicts, &merged), Verdict::Remove { .. }), "{:?}", verdict(&verdicts, &merged));
        assert!(matches!(verdict(&verdicts, &open), Verdict::Keep { .. }));
    }

    #[test]
    fn a_file_written_between_the_verdict_and_the_removal_keeps_the_worktree() {
        let repo = repo("wt-sweep-late");
        let root = app_root(&repo);
        let worktree = at(&root, &repo, "late");
        let rules = Rules { inactive_days: Some(0), ..Rules::default() };
        let verdicts = sweep(&[candidate(&worktree)], &rules, DAY_MS, &[]);
        assert!(matches!(verdicts[0].1, Verdict::Remove { .. }));
        std::fs::write(worktree.path.join("written-after.txt"), "x").unwrap();
        let applied = apply(&root, &Layers::default(), &verdicts, &[]);
        assert!(matches!(&applied[0].1, Verdict::Keep { reason } if reason.contains("written-after.txt")), "{applied:?}");
        assert!(worktree.path.join("written-after.txt").exists());
    }
}
