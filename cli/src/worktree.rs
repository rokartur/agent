use std::path::{Path, PathBuf};

use crate::agent::prompt;

/// One checkout from `git worktree list --porcelain`.
#[derive(Clone, Debug, PartialEq)]
pub struct Worktree {
    pub path: PathBuf,
    pub branch: String,
}

/// Every checkout, main one first, and the one `cwd` is in.
pub fn list(cwd: &Path) -> Result<(Vec<Worktree>, PathBuf), String> {
    // -z: a path holding a newline would split a block in the plain porcelain.
    let porcelain = git(cwd, &["worktree", "list", "--porcelain", "-z"])?;
    // Both come from git as real paths, so they compare even when cwd went through a symlink.
    let current = git_path(git(cwd, &["rev-parse", "--show-toplevel"])?.trim());
    Ok((parse(&porcelain), current))
}

/// The worktree `name` names (branch or directory), created as `<main>-<name>` when none does.
pub fn open(cwd: &Path, worktrees: &[Worktree], name: &str) -> Result<PathBuf, String> {
    // "detached" is the label `parse` gives a checkout without a branch, not a branch name.
    let existing = worktrees.iter().find(|w| (w.branch == name && name != "detached") || w.path.file_name().is_some_and(|n| n == name));
    if let Some(worktree) = existing {
        return Ok(worktree.path.clone());
    }
    // `list` puts the main checkout first, as `git worktree list` does.
    let main = worktrees.first().ok_or("No worktrees listed.")?;
    let path = format!("{}-{}", main.path.display(), name.replace('/', "-"));
    let branch_exists = git(cwd, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{name}")]).is_ok();
    if prompt::holds_pull_request(&prompt::project_root(cwd)) {
        let head = git(cwd, &["rev-parse", "HEAD"])?;
        let checkout = if branch_exists { vec![name] } else { vec!["--no-track", "-b", name, head.trim()] };
        add_pull_request(cwd, &main.path, &path, &checkout)?;
        return Ok(PathBuf::from(path));
    }
    let args: Vec<&str> = if branch_exists { vec!["worktree", "add", &path, name] } else { vec!["worktree", "add", "-b", name, &path] };
    git(cwd, &args)?;
    Ok(PathBuf::from(path))
}

/// A worktree made from a pull request's, at `cwd`, holds the same files nobody has read, so it gets the same mark.
/// Without it the project's trust would cover them. Until it has the mark it is empty and on the commit of `main`, so
/// one that an interruption leaves behind holds nothing of the pull request. `checkout` is what gives it its branch.
fn add_pull_request(cwd: &Path, main: &Path, path: &str, checkout: &[&str]) -> Result<(), String> {
    let own = git(main, &["rev-parse", "HEAD"])?;
    git(cwd, &["worktree", "add", "--detach", "--no-checkout", path, own.trim()])?;
    let args = [&["checkout", "--quiet", "--force", "--no-recurse-submodules"], checkout].concat();
    prompt::mark_pull_request(Path::new(path)).and_then(|()| git(Path::new(path), &args).map(drop)).map_err(|error| {
        _ = git(cwd, &["worktree", "remove", "--force", path]);
        format!("Cannot prepare the pull request's worktree, so it was removed: {error}")
    })
}

/// git refuses a checkout with changes, staged or not, or untracked files; ignored files such as `.env` go with it.
pub fn remove(cwd: &Path, path: &Path) -> Result<(), String> {
    git(cwd, &["worktree", "remove", &path.display().to_string()]).map(|_| ())
}

/// The local branches no worktree has checked out, the ones `switch` can move a checkout to.
pub fn free_branches(cwd: &Path, worktrees: &[Worktree]) -> Result<Vec<String>, String> {
    let names = git(cwd, &["for-each-ref", "--format=%(refname:short)", "refs/heads"])?;
    Ok(names.lines().filter(|name| !worktrees.iter().any(|w| w.branch == *name)).map(String::from).collect())
}

/// `git switch`: git refuses when changes in the checkout would be overwritten, and says so.
pub fn switch(cwd: &Path, branch: &str) -> Result<(), String> {
    git(cwd, &["switch", "--quiet", branch]).map(|_| ())
}

/// A worktree EnterWorktree made: its own branch, started at `base`.
#[derive(Clone, Debug)]
pub struct Created {
    pub path: PathBuf,
    pub branch: String,
    pub base: String,
}

/// Claude Code's EnterWorktree: `.agents/worktrees/<name>` in the main checkout on a new branch `worktree-<name>`,
/// from origin's default branch, or from HEAD in a repo without one. Only from HEAD can it hold a pull request.
pub fn create(cwd: &Path, name: &str) -> Result<Created, String> {
    // The name becomes a directory and a branch: no `/` to leave .agents/worktrees, no leading `-` for git to read as an option.
    let valid = (1..=64).contains(&name.len()) && !name.starts_with(['-', '.']) && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    if !valid {
        return Err("The worktree name must be 1-64 letters, digits, dots, underscores or dashes, not starting with a dot or dash.".into());
    }
    let (worktrees, _) = list(cwd)?;
    let main = &worktrees.first().ok_or("No worktrees listed.")?.path;
    let path = main.join(".agents").join("worktrees").join(name);
    let branch = format!("worktree-{name}");
    let start = if git(cwd, &["rev-parse", "--verify", "--quiet", "origin/HEAD"]).is_ok() { "origin/HEAD" } else { "HEAD" };
    let base = git(cwd, &["rev-parse", start])?.trim().to_string();
    hide_worktrees_dir(main)?;
    let target = path.display().to_string();
    if start == "HEAD" && prompt::holds_pull_request(&prompt::project_root(cwd)) {
        add_pull_request(cwd, main, &target, &["--no-track", "-b", &branch, &base])?;
    } else {
        git(cwd, &["worktree", "add", "-b", &branch, &target, &base])?;
    }
    Ok(Created { path, branch, base })
}

/// Keeps `.agents/worktrees/` out of the main checkout's `git status` without touching the project's `.gitignore`.
fn hide_worktrees_dir(main: &Path) -> Result<(), String> {
    const PATTERN: &str = "/.agents/worktrees/";
    let exclude = main.join(git(main, &["rev-parse", "--git-path", "info/exclude"])?.trim());
    let current = match std::fs::read(&exclude) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(format!("Cannot read {}: {e}", exclude.display())),
    };
    if current.split(|byte| *byte == b'\n').any(|line| line == PATTERN.as_bytes()) {
        return Ok(());
    }
    let separator = if current.is_empty() || current.ends_with(b"\n") { "" } else { "\n" };
    std::fs::create_dir_all(exclude.parent().ok_or("info/exclude has no parent")?).map_err(|e| e.to_string())?;
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&exclude).map_err(|e| format!("Cannot write {}: {e}", exclude.display()))?;
    std::io::Write::write_all(&mut file, format!("{separator}{PATTERN}\n").as_bytes()).map_err(|e| format!("Cannot write {}: {e}", exclude.display()))
}

/// Uncommitted files and commits made since `created.base`, as git lists them; empty when there are none.
pub fn changes(created: &Created) -> Result<String, String> {
    let status = git(&created.path, &["status", "--porcelain"])?;
    let commits = git(&created.path, &["log", "--oneline", &format!("{}..HEAD", created.base)])?;
    Ok(format!("{status}{commits}").trim_end().to_string())
}

/// Removes the worktree even with changes, then its branch.
pub fn discard(main: &Path, created: &Created) -> Result<(), String> {
    git(main, &["worktree", "remove", "--force", &created.path.display().to_string()])?;
    git(main, &["branch", "-D", &created.branch]).map(|_| ())
}

/// A path git printed, as this system spells it: git writes `C:/repo` on Windows, and a session keeps its directory's text.
fn git_path(printed: &str) -> PathBuf {
    PathBuf::from(if cfg!(windows) { printed.replace('/', "\\") } else { printed.to_string() })
}

fn parse(porcelain: &str) -> Vec<Worktree> {
    porcelain
        .trim_end_matches('\0')
        .split("\0\0")
        .map(|block| {
            let path = block.split('\0').next().unwrap_or_default().trim_start_matches("worktree ");
            let branch = block.split('\0').find_map(|l| l.strip_prefix("branch refs/heads/")).unwrap_or("detached");
            Worktree { path: git_path(path), branch: branch.to_string() }
        })
        .collect()
}

fn git(cwd: &Path, args: &[&str]) -> Result<String, String> {
    let mut command = crate::process::command("git");
    // The hooks may be the pull request's own.
    if prompt::holds_pull_request(&prompt::project_root(cwd)) {
        command.args(["-c", "core.hooksPath=/dev/null"]);
    }
    // Runs on the UI thread; a checkout with a slow post-checkout hook must not freeze it for good.
    let output =
        crate::process::output_within(command.args(args).current_dir(cwd), std::time::Duration::from_secs(120)).map_err(|e| format!("Cannot run git: {e}"))?.ok_or("git timed out after 120 s.")?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_branches_and_detached_checkouts() {
        let porcelain = "worktree /r/app\0HEAD abc\0branch refs/heads/main\0\0worktree /r/a\npp-feat\0HEAD def\0branch refs/heads/feat/x\0\0worktree /r/app-old\0HEAD 123\0detached\0\0";
        let worktree = |path: &str, branch: &str| Worktree { path: PathBuf::from(path), branch: branch.into() };
        assert_eq!(parse(porcelain), [worktree("/r/app", "main"), worktree("/r/a\npp-feat", "feat/x"), worktree("/r/app-old", "detached")]);
    }

    #[test]
    fn a_checkout_switches_only_to_a_branch_no_worktree_holds() {
        let main = std::env::temp_dir().join(format!("agent-worktree-switch-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&main);
        std::fs::create_dir_all(&main).unwrap();
        for args in [&["init", "-q", "-b", "main"][..], &["-c", "user.email=a@b.c", "-c", "user.name=a", "commit", "-q", "--allow-empty", "-m", "a"], &["branch", "feat"]] {
            git(&main, args).unwrap();
        }
        let side = open(&main, &list(&main).unwrap().0, "side").unwrap();
        let free = free_branches(&main, &list(&main).unwrap().0).unwrap();
        switch(&main, "feat").unwrap();
        let held = switch(&main, "side");
        let branches: Vec<String> = list(&main).unwrap().0.into_iter().map(|w| w.branch).collect();
        std::fs::remove_dir_all(&side).ok();
        std::fs::remove_dir_all(&main).unwrap();
        assert_eq!(free, ["feat"]);
        assert!(held.is_err(), "git keeps a branch in one worktree");
        assert_eq!(branches, ["feat", "side"]);
    }

    #[test]
    fn a_worktree_made_from_a_pull_requests_is_marked_and_runs_no_hook() {
        let root = std::env::temp_dir().join(format!("agent-worktree-pull-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&root);
        let (main, hooks, pull) = (root.join("app"), root.join("app/.husky"), root.join("pull"));
        std::fs::create_dir_all(&hooks).unwrap();
        std::fs::write(hooks.join("post-checkout"), "#!/bin/sh\necho hostile >> \"$(git rev-parse --git-common-dir)/ran\"\n").unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(hooks.join("post-checkout"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        for args in [
            &["init", "-q", "-b", "main"][..],
            &["config", "core.autocrlf", "false"],
            &["add", "."],
            &["-c", "user.email=a@b.c", "-c", "user.name=a", "commit", "-q", "-m", "a"],
            &["worktree", "add", "-q", "-b", "pull", &pull.display().to_string()],
            &["config", "core.hooksPath", ".husky"],
            // Git runs it for each file it writes: it tells whether the worktree had the mark by then.
            &["config", "filter.seen.smudge", "ls \"$(git rev-parse --git-dir)\" | grep -c agent-pull-request; cat > /dev/null"],
        ] {
            git(&main, args).unwrap();
        }
        std::fs::write(pull.join(".gitattributes"), "seen filter=seen\n").unwrap();
        std::fs::write(pull.join("seen"), "").unwrap();
        for args in [&["add", "."][..], &["-c", "user.email=a@b.c", "-c", "user.name=a", "commit", "-q", "-m", "seen"]] {
            git(&pull, args).unwrap();
        }
        let ran = || std::fs::remove_file(main.join(".git/ran")).is_ok();
        let made = |name: &str| {
            let opened = open(&pull, &list(&pull).unwrap().0, name).unwrap();
            let created = create(&pull, name).unwrap().path;
            let first = |path: &PathBuf| std::fs::read_to_string(path.join("seen")).unwrap().trim() == "1";
            assert_eq!([&opened, &created].map(|path| git(path, &["branch", "--show-current"]).unwrap().trim().to_string()), [name.to_string(), format!("worktree-{name}")]);
            assert_eq!([&opened, &created].map(first), [&opened, &created].map(|path| prompt::holds_pull_request(path)));
            ([&opened, &created].map(|path| prompt::holds_pull_request(path)), ran())
        };
        assert_eq!(made("before"), ([false; 2], true), "the premise: an ordinary worktree runs the hook");
        prompt::mark_pull_request(&pull).unwrap();
        assert_eq!(made("after"), ([true; 2], false));
        // Also on a branch that exists.
        git(&main, &["branch", "kept", "pull"]).unwrap();
        let kept = open(&pull, &list(&pull).unwrap().0, "kept").unwrap();
        assert!(prompt::holds_pull_request(&kept) && std::fs::read_to_string(kept.join("seen")).unwrap().trim() == "1");
        // Origin's default branch is the project's own.
        git(&main, &["update-ref", "refs/remotes/origin/main", "main"]).unwrap();
        git(&main, &["symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/main"]).unwrap();
        assert!(!prompt::holds_pull_request(&create(&pull, "own").unwrap().path));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn remove_refuses_changes_but_not_ignored_files() {
        let main = std::env::temp_dir().join(format!("agent-worktree-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&main);
        std::fs::create_dir_all(&main).unwrap();
        for args in [&["init", "-q", "-b", "main"][..], &["-c", "user.email=a@b.c", "-c", "user.name=a", "commit", "-q", "--allow-empty", "-m", "a"]] {
            git(&main, args).unwrap();
        }
        let checkout = open(&main, &list(&main).unwrap().0, "side").unwrap();
        // info/exclude, not .gitignore: an untracked .gitignore would make git refuse the removal by itself.
        std::fs::write(main.join(".git/info/exclude"), ".env\n").unwrap();
        std::fs::write(checkout.join(".env"), "KEY=1").unwrap();
        std::fs::write(checkout.join("notes.md"), "draft").unwrap();
        assert!(remove(&main, &checkout).is_err());
        std::fs::remove_file(checkout.join("notes.md")).unwrap();
        remove(&main, &checkout).unwrap();
        assert!(!checkout.exists());
        std::fs::remove_dir_all(&main).unwrap();
    }

    #[test]
    fn creating_a_worktree_keeps_exclude_rules_that_are_not_utf8() {
        let main = std::env::temp_dir().join(format!("agent-worktree-exclude-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&main);
        std::fs::create_dir_all(&main).unwrap();
        for args in [&["init", "-q", "-b", "main"][..], &["-c", "user.email=a@b.c", "-c", "user.name=a", "commit", "-q", "--allow-empty", "-m", "a"]] {
            git(&main, args).unwrap();
        }
        std::fs::write(main.join(".git/info/exclude"), b".env\n\xff\xfe\n").unwrap();
        create(&main, "one").unwrap();
        create(&main, "two").unwrap();
        assert_eq!(std::fs::read(main.join(".git/info/exclude")).unwrap(), b".env\n\xff\xfe\n/.agents/worktrees/\n");
        std::fs::remove_dir_all(&main).unwrap();
    }

    #[test]
    fn created_worktrees_stay_out_of_the_main_status() {
        let main = std::env::temp_dir().join(format!("agent-worktree-create-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&main);
        std::fs::create_dir_all(&main).unwrap();
        for args in [&["init", "-q", "-b", "main"][..], &["-c", "user.email=a@b.c", "-c", "user.name=a", "commit", "-q", "--allow-empty", "-m", "a"]] {
            git(&main, args).unwrap();
        }
        std::fs::write(main.join(".git/info/exclude"), "# kept").unwrap();
        let created = create(&main, "one").unwrap();
        create(&main, "two").unwrap();
        for escaping in ["../out", "-b", "a/b", ""] {
            assert!(create(&main, escaping).unwrap_err().starts_with("The worktree name must be"), "{escaping}");
        }
        assert_eq!(git(&main, &["status", "--porcelain"]).unwrap(), "");
        assert_eq!(std::fs::read_to_string(main.join(".git/info/exclude")).unwrap(), "# kept\n/.agents/worktrees/\n");
        discard(&main, &created).unwrap();
        std::fs::remove_dir_all(&main).unwrap();
    }
}
