//! The branch of a folder from its files. `git branch --show-current` starts a process, and a list asks for hundreds of
//! folders. Whatever may make git answer differently is left to git.

use std::ffi::OsString;
use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

use super::canonicalize;

/// Variables that move what git reads. `git_command` removes `GIT_DIR` and `GIT_WORK_TREE`.
const MOVED: [&str; 3] = ["GIT_COMMON_DIR", "GIT_OBJECT_DIRECTORY", "GIT_REFERENCE_BACKEND"];

/// The branch checked out in `dir`, None in it for a detached HEAD and for a folder in no repository; None when git
/// has to answer.
pub(super) fn branch(dir: &Path, user: u32, env: impl Fn(&str) -> Option<OsString>) -> Option<Option<String>> {
    if !dir.is_dir() {
        return Some(None);
    }
    if MOVED.iter().any(|name| env(name).is_some()) {
        return None;
    }
    let dir = canonicalize(dir).ok()?;
    let ceilings: Vec<PathBuf> = env("GIT_CEILING_DIRECTORIES").iter().flat_map(std::env::split_paths).map(|ceiling| canonicalize(&ceiling).unwrap_or(ceiling)).collect();
    let device = dir.metadata().ok()?.dev();
    // git ends its search at a ceiling and at a mount point, which matters only when there is a repository further up.
    let mut ended = false;
    for folder in dir.ancestors() {
        ended |= folder != dir && (ceilings.iter().any(|ceiling| ceiling == folder) || folder.metadata().ok()?.dev() != device);
        if folder.join(".git").try_exists().ok()? {
            return if ended { None } else { checked_out(folder, user) };
        }
        // A bare repository and the inside of a `.git` hold their HEAD themselves.
        if folder.join("HEAD").symlink_metadata().is_ok() {
            return None;
        }
    }
    Some(None)
}

fn checked_out(top: &Path, user: u32) -> Option<Option<String>> {
    let link = top.join(".git");
    let git = if link.symlink_metadata().ok()?.is_dir() { link.clone() } else { top.join(read(&link)?.strip_prefix("gitdir: ")?.trim_end_matches(['\n', '\r'])) };
    // git refuses a repository of another user unless `safe.directory` names it.
    for path in [top, &link, &git] {
        if path.metadata().ok()?.uid() != user {
            return None;
        }
    }
    let pointer = git.join("commondir");
    let common = if pointer.symlink_metadata().is_ok() { git.join(read(&pointer)?.trim_end_matches(['\n', '\r'])) } else { git.clone() };
    if !common.join("objects").is_dir() || !common.join("refs").is_dir() {
        return None;
    }
    let head = read(&git.join("HEAD"))?;
    if is_commit(&head) {
        return Some(None);
    }
    let name = head.strip_prefix("ref: refs/heads/")?.trim_end_matches('\n');
    if !is_plain(name) {
        return None;
    }
    // A branch may be a symbolic ref to another, whose name git prints. No file: the branch is packed or has no commit.
    let branch = common.join("refs/heads").join(name);
    let missing = branch.symlink_metadata().is_err_and(|error| error.kind() == ErrorKind::NotFound);
    (missing || read(&branch).is_some_and(|commit| is_commit(&commit))).then(|| Some(name.to_string()))
}

/// The text of a small regular file that is not empty: a link or a pipe in a stranger's repository could lead anywhere or never end.
fn read(path: &Path) -> Option<String> {
    path.symlink_metadata().ok().filter(|meta| meta.is_file() && (1..1 << 16).contains(&meta.len()))?;
    std::fs::read_to_string(path).ok()
}

fn is_commit(text: &str) -> bool {
    let id = text.trim_end_matches('\n');
    matches!(id.len(), 40 | 64) && id.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Whether git surely takes `name` for a branch. `.invalid` is what HEAD holds when a reftable has the real one.
fn is_plain(name: &str) -> bool {
    name.chars().all(|c| c.is_alphanumeric() || "/-_.#+@".contains(c))
        && name.split('/').all(|part| !part.is_empty() && !part.starts_with('.') && !part.ends_with(".lock"))
        && !name.contains("..")
        && !name.ends_with('.')
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use super::super::{LOCAL_LIMIT, git, git_command, run};
    use super::*;

    fn user() -> u32 {
        // SAFETY: geteuid has no preconditions and cannot fail.
        unsafe { libc::geteuid() }
    }

    fn read_with(dir: &Path, env: &[(&str, &Path)]) -> Option<Option<String>> {
        branch(dir, user(), |name| env.iter().find(|(key, _)| *key == name).map(|(_, value)| value.into()))
    }

    #[track_caller]
    fn git_says(dir: &Path, env: &[(&str, &Path)], expected: Option<&str>) {
        let mut command = git_command(dir, &["branch", "--show-current"]);
        command.envs(env.iter().copied());
        let printed = run(command, None, LOCAL_LIMIT).ok().filter(|output| output.status.success()).map(|output| String::from_utf8(output.stdout).unwrap());
        assert_eq!(printed.as_deref().map(|name| name.trim_end_matches('\n')).filter(|name| !name.is_empty()), expected, "git in {}", dir.display());
    }

    /// `dir` is answered without git, and git says the same.
    #[track_caller]
    fn is_read(dir: &Path, expected: Option<&str>) {
        git_says(dir, &[], expected);
        assert_eq!(read_with(dir, &[]), Some(expected.map(String::from)), "{}", dir.display());
    }

    /// `dir` is left to git.
    #[track_caller]
    fn is_asked(dir: &Path, env: &[(&str, &Path)], expected: Option<&str>) {
        git_says(dir, env, expected);
        assert_eq!(read_with(dir, env), None, "{}", dir.display());
    }

    #[test]
    fn the_branch_of_a_checkout_is_read_as_git_names_it() {
        let repo = repo("head-read");
        let outside = repo.parent().unwrap();
        is_read(&repo, Some("main"));
        is_read(outside, None);
        is_read(&outside.join("deleted"), None);
        is_read(&repo.join("README.md"), None);
        std::fs::create_dir_all(repo.join("src/deep")).unwrap();
        is_read(&repo.join("src/deep"), Some("main"));
        std::os::unix::fs::symlink(repo.join("src"), outside.join("linked-src")).unwrap();
        is_read(&outside.join("linked-src"), Some("main"));

        git(&repo, &["checkout", "--quiet", "-b", "ade/za\u{17c}\u{f3}\u{142}\u{107}/#1"]).unwrap();
        is_read(&repo, Some("ade/za\u{17c}\u{f3}\u{142}\u{107}/#1"));
        git(&repo, &["pack-refs", "--all"]).unwrap();
        is_read(&repo, Some("ade/za\u{17c}\u{f3}\u{142}\u{107}/#1"));
        git(&repo, &["checkout", "--quiet", "--orphan", "unborn"]).unwrap();
        is_read(&repo, Some("unborn"));
    }

    #[test]
    fn a_detached_head_and_a_rebase_in_progress_have_no_branch() {
        let repo = repo("head-detached");
        std::fs::write(repo.join("second"), "x").unwrap();
        commit_all(&repo, "second");
        assert!(git(&repo, &["rebase", "--exec", "false", "HEAD~1"]).is_err());
        assert!(repo.join(".git/rebase-merge").exists());
        is_read(&repo, None);
        git(&repo, &["rebase", "--abort"]).unwrap();
        is_read(&repo, Some("main"));
        git(&repo, &["checkout", "--quiet", "--detach"]).unwrap();
        is_read(&repo, None);
    }

    #[test]
    fn a_linked_worktree_and_a_submodule_are_read_through_their_link() {
        let repo = repo("head-links");
        let tree = repo.parent().unwrap().join("tree");
        git(&repo, &["worktree", "add", "--quiet", "-b", "work", &tree.to_string_lossy()]).unwrap();
        is_read(&tree, Some("work"));
        std::fs::write(tree.join(".git"), "gitdir: ../repo/.git/worktrees/tree\n").unwrap();
        is_read(&tree, Some("work"));
        git(&repo, &["-c", "protocol.file.allow=always", "submodule", "--quiet", "add", &tree.to_string_lossy(), "sub"]).unwrap();
        assert!(repo.join("sub/.git").is_file());
        is_read(&repo.join("sub"), Some("work"));

        std::fs::write(tree.join(".git"), "gitdir: ../gone\n").unwrap();
        is_asked(&tree, &[], None);
    }

    #[test]
    fn what_git_may_answer_differently_is_left_to_git() {
        let repo = repo("head-asked");
        let outside = repo.parent().unwrap();
        is_asked(&repo.join(".git"), &[], Some("main"));
        is_asked(&repo.join(".git/refs"), &[], Some("main"));
        let bare = outside.join("bare.git");
        git(&repo, &["clone", "--quiet", "--bare", ".", &bare.to_string_lossy()]).unwrap();
        is_asked(&bare, &[], Some("main"));
        std::fs::create_dir_all(repo.join("empty/.git")).unwrap();
        is_asked(&repo.join("empty"), &[], Some("main"));

        let common = repo.join(".git/commondir");
        std::fs::write(&common, "").unwrap();
        is_asked(&repo, &[], None);
        std::fs::remove_file(&common).unwrap();
        std::fs::write(outside.join("here"), ".\n").unwrap();
        std::os::unix::fs::symlink(outside.join("here"), &common).unwrap();
        is_asked(&repo, &[], Some("main"));
        std::fs::remove_file(&common).unwrap();

        git(&repo, &["symbolic-ref", "refs/heads/alias", "refs/heads/main"]).unwrap();
        git(&repo, &["symbolic-ref", "HEAD", "refs/heads/alias"]).unwrap();
        is_asked(&repo, &[], Some("main"));
        let head = repo.join(".git/HEAD");
        for damaged in ["", "\0\0\0\0", "ref: refs/heads/a..b\n", "ref: refs/heads/../../main\n", "ref: refs/heads/main.lock\n", "ref: refs/tags/v1\n"] {
            std::fs::write(&head, damaged).unwrap();
            is_asked(&repo, &[], None);
        }
        std::fs::remove_file(&head).unwrap();
        std::os::unix::fs::symlink("refs/heads/main", &head).unwrap();
        is_asked(&repo, &[], Some("main"));
    }

    #[test]
    fn a_reftable_repository_is_left_to_git() {
        let repo = repo("head-reftable");
        let table = repo.parent().unwrap().join("table");
        // git before 2.45 has no reftable.
        if git(&repo, &["init", "--quiet", "--ref-format=reftable", "--initial-branch=main", &table.to_string_lossy()]).is_err() {
            return;
        }
        commit_all_in(&table);
        is_asked(&table, &[], Some("main"));
        let tree = repo.parent().unwrap().join("tree");
        git(&table, &["worktree", "add", "--quiet", "-b", "work", &tree.to_string_lossy()]).unwrap();
        is_asked(&tree, &[], Some("work"));
    }

    fn commit_all_in(dir: &Path) {
        std::fs::write(dir.join("file"), "x").unwrap();
        commit_all(dir, "first");
    }

    #[test]
    fn a_ceiling_a_moved_repository_and_another_owner_are_left_to_git() {
        let repo = repo("head-limits");
        let sub = repo.join("sub");
        std::fs::create_dir_all(sub.join("deep")).unwrap();
        for ceiling in [&repo, &sub] {
            is_asked(&sub.join("deep"), &[("GIT_CEILING_DIRECTORIES", ceiling)], None);
        }
        let alias = repo.parent().unwrap().join("alias");
        std::os::unix::fs::symlink(&repo, &alias).unwrap();
        is_asked(&sub, &[("GIT_CEILING_DIRECTORIES", &alias)], None);
        // The app always sets one, above the worktrees it makes.
        for (dir, ceiling) in [(&repo, &repo), (&sub, &sub), (&sub, &repo.parent().unwrap().to_path_buf())] {
            git_says(dir, &[("GIT_CEILING_DIRECTORIES", ceiling)], Some("main"));
            assert_eq!(read_with(dir, &[("GIT_CEILING_DIRECTORIES", ceiling)]), Some(Some("main".into())));
        }
        is_asked(&repo, &[("GIT_COMMON_DIR", &sub)], None);
        assert_eq!(branch(&repo, user() + 1, |_| None), None);
    }
}
