//! Moves a thread to another computer (#394): its session file, and its checkout as a git bundle of HEAD plus
//! patches of the staged and the unstaged changes and a tar of the untracked files, so the other computer ends with
//! the same HEAD and the same `git status --porcelain`. A merge, rebase or cherry-pick in progress refuses the move.

use std::path::{Path, PathBuf};

const BUNDLE: &str = "repo.bundle";
const BRANCH: &str = "branch";
const STAGED: &str = "staged.patch";
const UNSTAGED: &str = "unstaged.patch";
const UNTRACKED: &str = "untracked.tar";
const SESSION: &str = "session.jsonl";

/// Writes the checkout `cwd` and the session file `session` into the empty directory `out`.
pub fn pack(cwd: &Path, session: &Path, out: &Path) -> Result<(), String> {
    for marker in ["MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD", "rebase-merge", "rebase-apply"] {
        if cwd.join(git(cwd, &["rev-parse", "--git-path", marker])?.trim_end()).exists() {
            return Err(format!("{} is in the middle of a merge, rebase or cherry-pick; finish or abort it, then move the thread.", cwd.display()));
        }
    }
    std::fs::create_dir_all(out).map_err(|e| format!("Cannot create {}: {e}", out.display()))?;
    // shortcut: the whole history of HEAD, so the other computer needs no commit in common; send only the commits it
    // lacks (`git bundle create f HEAD ^<its HEAD>`) once a move of a large repository is too slow.
    git(cwd, &["bundle", "create", &path(&out.join(BUNDLE)), "HEAD"])?;
    let branch = git(cwd, &["branch", "--show-current"])?;
    write(&out.join(BRANCH), branch.trim_end())?;
    write(&out.join(STAGED), &git(cwd, &["diff", "--cached", "--binary"])?)?;
    write(&out.join(UNSTAGED), &git(cwd, &["diff", "--binary"])?)?;
    let untracked = git(cwd, &["ls-files", "-z", "--others", "--exclude-standard"])?;
    if !untracked.is_empty() {
        let list = out.join("untracked.list");
        write(&list, &untracked)?;
        run(cwd, "tar", &["-cf", &path(&out.join(UNTRACKED)), "--null", "-T", &path(&list)])?;
    }
    std::fs::copy(session, out.join(SESSION)).map_err(|e| format!("Cannot copy {}: {e}", session.display()))?;
    Ok(())
}

/// Recreates a packed checkout in `cwd`, a clone of the same repository without changes of its own, and returns the
/// session file to save under `~/.agents/sessions`.
pub fn unpack(pack: &Path, cwd: &Path) -> Result<PathBuf, String> {
    if !git(cwd, &["status", "--porcelain"])?.is_empty() {
        return Err(format!("{} has changes of its own on this computer; commit or stash them, then move the thread again.", cwd.display()));
    }
    git(cwd, &["fetch", "--quiet", &path(&pack.join(BUNDLE)), "HEAD"])?;
    let branch = std::fs::read_to_string(pack.join(BRANCH)).map_err(|e| format!("Cannot read the moved branch: {e}"))?;
    if branch.is_empty() {
        git(cwd, &["checkout", "--quiet", "--detach", "FETCH_HEAD"])?;
    } else {
        let local = format!("refs/heads/{branch}");
        if git(cwd, &["rev-parse", "--verify", "--quiet", &local]).is_ok() && git(cwd, &["merge-base", "--is-ancestor", &local, "FETCH_HEAD"]).is_err() {
            return Err(format!("{branch} in {} has commits the moved thread lacks; push, rename or delete it, then move the thread again.", cwd.display()));
        }
        git(cwd, &["checkout", "--quiet", "-B", &branch, "FETCH_HEAD"])?;
    }
    for (patch, index) in [(STAGED, true), (UNSTAGED, false)] {
        let file = pack.join(patch);
        if std::fs::metadata(&file).is_ok_and(|meta| meta.len() > 0) {
            let file = path(&file);
            git(cwd, &if index { vec!["apply", "--index", "--binary", &file] } else { vec!["apply", "--binary", &file] })?;
        }
    }
    if pack.join(UNTRACKED).exists() {
        run(cwd, "tar", &["-xf", &path(&pack.join(UNTRACKED))])?;
    }
    Ok(session(pack))
}

/// The session file in a pack.
pub fn session(pack: &Path) -> PathBuf {
    pack.join(SESSION)
}

fn git(cwd: &Path, args: &[&str]) -> Result<String, String> {
    run(cwd, "git", args)
}

fn run(cwd: &Path, program: &str, args: &[&str]) -> Result<String, String> {
    let output = crate::process::command(program).args(args).current_dir(cwd).output().map_err(|e| format!("Cannot run {program}: {e}"))?;
    if !output.status.success() {
        return Err(format!("{program} {} failed: {}", args.first().unwrap_or(&""), String::from_utf8_lossy(&output.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn write(file: &Path, text: &str) -> Result<(), String> {
    std::fs::write(file, text).map_err(|e| format!("Cannot write {}: {e}", file.display()))
}

fn path(file: &Path) -> String {
    file.display().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo(dir: &Path) {
        std::fs::create_dir_all(dir).unwrap();
        for args in [&["init", "-q", "-b", "main"][..], &["config", "user.email", "t@t"], &["config", "user.name", "t"]] {
            git(dir, args).unwrap();
        }
        std::fs::write(dir.join("kept.txt"), "one\n").unwrap();
        std::fs::write(dir.join("staged.txt"), "one\n").unwrap();
        git(dir, &["add", "."]).unwrap();
        git(dir, &["commit", "-qm", "first"]).unwrap();
    }

    #[test]
    fn a_moved_thread_arrives_with_the_same_head_and_status() {
        let root = std::env::temp_dir().join(format!("agent-move-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (here, there, pack) = (root.join("here"), root.join("there"), root.join("pack"));
        repo(&here);
        // windows-latest sets core.autocrlf, which would check `there` out with CRLF.
        git(&root, &["clone", "-q", "-c", "core.autocrlf=false", &path(&here), &path(&there)]).unwrap();
        git(&here, &["checkout", "-qb", "feature"]).unwrap();
        std::fs::write(here.join("kept.txt"), "two\n").unwrap();
        git(&here, &["commit", "-qam", "second"]).unwrap();
        std::fs::write(here.join("staged.txt"), "staged\n").unwrap();
        git(&here, &["add", "staged.txt"]).unwrap();
        std::fs::write(here.join("staged.txt"), "staged, then edited\n").unwrap();
        std::fs::write(here.join("kept.txt"), "unstaged\n").unwrap();
        std::fs::write(here.join("new file.txt"), "untracked\n").unwrap();
        let session = root.join("abc.jsonl");
        std::fs::write(&session, "{\"type\":\"session\"}\n").unwrap();

        let status = git(&here, &["status", "--porcelain"]).unwrap();
        assert!(status.contains("MM staged.txt") && status.contains(" M kept.txt") && status.contains("?? \"new file.txt\""), "{status}");
        super::pack(&here, &session, &pack).unwrap();
        let saved = unpack(&pack, &there).unwrap();

        assert_eq!(git(&there, &["rev-parse", "HEAD"]), git(&here, &["rev-parse", "HEAD"]));
        assert_eq!(git(&there, &["branch", "--show-current"]).unwrap(), "feature\n");
        assert_eq!(git(&there, &["status", "--porcelain"]), git(&here, &["status", "--porcelain"]));
        assert_eq!(std::fs::read_to_string(there.join("staged.txt")).unwrap(), "staged, then edited\n");
        assert_eq!(std::fs::read_to_string(saved).unwrap(), "{\"type\":\"session\"}\n");
        assert!(unpack(&pack, &there).unwrap_err().contains("changes of its own"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_branch_with_commits_of_its_own_refuses_the_move() {
        let root = std::env::temp_dir().join(format!("agent-move-diverged-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (here, there, pack) = (root.join("here"), root.join("there"), root.join("pack"));
        repo(&here);
        git(&root, &["clone", "-q", &path(&here), &path(&there)]).unwrap();
        for dir in [&here, &there] {
            git(dir, &["-c", "user.email=t@t", "-c", "user.name=t", "commit", "-q", "--allow-empty", "-m", &path(dir)]).unwrap();
        }
        let kept = git(&there, &["rev-parse", "main"]).unwrap();
        super::pack(&here, &here.join("kept.txt"), &pack).unwrap();
        assert!(unpack(&pack, &there).unwrap_err().contains("commits the moved thread lacks"));
        assert_eq!(git(&there, &["rev-parse", "main"]).unwrap(), kept);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_rebase_in_progress_refuses_the_move() {
        let root = std::env::temp_dir().join(format!("agent-move-rebase-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        repo(&root);
        std::fs::create_dir_all(root.join(".git/rebase-merge")).unwrap();
        let error = pack(&root, &root.join("kept.txt"), &root.join("pack")).unwrap_err();
        assert!(error.contains("rebase"), "{error}");
        let _ = std::fs::remove_dir_all(&root);
    }
}
