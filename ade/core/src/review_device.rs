//! What a paired device reads of a thread's repository: the thread's own checkout and history. Another worktree may be
//! a private thread's, so its branch goes unnamed here and its commits do not open.

use std::collections::HashSet;
use std::path::Path;

use super::git::{self, DiffScope, ImagePair, ReviewSnapshot};
use crate::event::Record;
use crate::workspace::{self, Worktree, recover};

pub fn snapshot(dir: &Path, scope: &DiffScope, records: &[Record], ignore_whitespace: bool) -> Result<ReviewSnapshot, String> {
    let scope = own_scope(dir, scope)?;
    let refs = own_refs(dir)?;
    Ok(ReviewSnapshot { refs, ..git::snapshot(dir, &scope, records, ignore_whitespace)? })
}

pub fn image(dir: &Path, scope: &DiffScope, path: &str, before_path: &str) -> Result<ImagePair, String> {
    git::review_image(dir, &own_scope(dir, scope)?, path, before_path)
}

fn own_scope(dir: &Path, scope: &DiffScope) -> Result<DiffScope, String> {
    match scope {
        DiffScope::Commit { sha } => Ok(DiffScope::Commit { sha: own_commit(dir, sha).ok_or("That commit is not in this thread's history.")? }),
        DiffScope::Branch { against: Some(reference) } if !own_refs(dir)?.contains(reference) => Err("That branch is not one this thread can be compared with.".into()),
        scope => Ok(scope.clone()),
    }
}

/// The commit `sha` names by its full id, when the thread's HEAD has it in its history.
fn own_commit(dir: &Path, sha: &str) -> Option<String> {
    // Anything shorter could be a branch, `stash@{0}` or `HEAD:path`.
    if !matches!(sha.len(), 40 | 64) || !sha.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let id = workspace::git(dir, &["rev-parse", "--verify", "--end-of-options", &format!("{sha}^{{commit}}")]).ok()?;
    workspace::git_raw(dir, &["merge-base", "--is-ancestor", &id, "HEAD"]).is_ok_and(|output| output.status.success()).then_some(id)
}

/// The start points without the branches of other worktrees and threads, and without their copies on a remote. The
/// thread's own start stays, and so do names such as `main`, which say nothing about a thread.
fn own_refs(dir: &Path) -> Result<Vec<String>, String> {
    let repo = workspace::repo_of(dir)?;
    let own = workspace::git(dir, &["branch", "--show-current"])?;
    let start = Worktree::of(dir).map(|worktree| worktree.start_from).unwrap_or_default();
    let listed = workspace::git(dir, &["worktree", "list", "--porcelain", "-z"])?;
    let mut others: HashSet<String> = listed.split('\0').filter_map(|field| field.strip_prefix("branch refs/heads/")).map(String::from).collect();
    others.extend(recover::agent_branches(&repo));
    others.retain(|branch| *branch != own && !workspace::protected(branch));
    let remotes = workspace::git(dir, &["remote"])?;
    let on_remote = |name: &str| remotes.lines().any(|remote| name.strip_prefix(remote).and_then(|rest| rest.strip_prefix('/')).is_some_and(|branch| others.contains(branch)));
    let mut refs = workspace::start_points(&repo)?;
    refs.retain(|name| *name == start || !(others.contains(name) || on_remote(name)));
    Ok(refs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::git;
    use crate::workspace::test_support::{self, commit_all};

    const SECRET: &str = "private plans";

    fn head(dir: &Path) -> String {
        git(dir, &["rev-parse", "HEAD"]).unwrap()
    }

    #[test]
    fn a_device_reads_the_commits_of_its_thread_and_names_no_other_worktrees_branch() {
        let repo = test_support::repo("ade-review-device");
        let [own, private, gone] = ["own", "private", "gone"].map(|id| test_support::new_worktree(&repo, id));
        for (worktree, text) in [(&own, "shown\n"), (&private, SECRET), (&gone, SECRET)] {
            std::fs::write(worktree.path.join("notes.txt"), text).unwrap();
            std::fs::write(worktree.path.join("plan.png"), text).unwrap();
            commit_all(&worktree.path, text.trim());
        }
        let secrets = [head(&private.path), head(&gone.path)];
        git(&repo, &["remote", "add", "origin", "https://example.test/app.git"]).unwrap();
        for (name, commit) in [("main", "main"), (private.branch.as_str(), secrets[0].as_str())] {
            git(&repo, &["update-ref", &format!("refs/remotes/origin/{name}"), commit]).unwrap();
        }
        git(&repo, &["worktree", "remove", "--force", gone.path.to_str().unwrap()]).unwrap();
        std::fs::write(repo.join("README.md"), SECRET).unwrap();
        git(&repo, &["stash", "push", "--quiet"]).unwrap();

        let read = |scope: DiffScope| snapshot(&own.path, &scope, &[], false);
        let commit = |sha: &str| DiffScope::Commit { sha: sha.into() };
        let seen = read(DiffScope::Uncommitted).unwrap();
        let mut refs = seen.refs.clone();
        refs.sort();
        assert_eq!(refs, [own.branch.as_str(), "main", "origin/main"]);
        assert!(seen.commits.len() == 2 && seen.commits.iter().all(|each| read(commit(&each.sha)).is_ok()), "every commit the page lists opens");
        assert!(read(commit(&head(&own.path))).unwrap().patch.contains("+shown"));
        assert!(image(&own.path, &commit(&head(&own.path)), "plan.png", "plan.png").unwrap().after.is_some());

        let named = [secrets[0].clone(), secrets[1].clone(), private.branch.clone(), format!("{}~1", private.branch), gone.branch.clone()];
        let spelled = ["stash@{0}", "stash", "HEAD", "HEAD:notes.txt", "HEAD~1", "main", "--all", "", &secrets[0][..12]].map(String::from);
        for sha in named.iter().chain(&spelled) {
            assert_eq!(read(commit(sha)).unwrap_err(), "That commit is not in this thread's history.", "{sha}");
            assert!(image(&own.path, &commit(sha), "plan.png", "plan.png").is_err(), "{sha}");
        }

        let against = |name: &str| DiffScope::Branch { against: Some(name.into()) };
        assert!(read(against("main")).unwrap().patch.contains("+shown") && read(against("origin/main")).is_ok());
        for name in [private.branch.as_str(), &format!("origin/{}", private.branch), &gone.branch, "no-such-branch", "stash@{0}"] {
            assert_eq!(read(against(name)).unwrap_err(), "That branch is not one this thread can be compared with.", "{name}");
            assert!(image(&own.path, &against(name), "plan.png", "plan.png").is_err(), "{name}");
        }
    }
}
