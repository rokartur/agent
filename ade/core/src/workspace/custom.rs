//! Commands declared in the project's t3.json. A setup approval is never an approval to remove a checkout.
use super::*;

pub const CREATE: &str = "worktreeLayout.create";
pub const REMOVE: &str = "worktreeLayout.remove";

pub fn key(kind: &str, text: &str) -> String {
    format!("{kind}\0{text}")
}

pub fn declared(repo: &Path, kind: &str) -> Result<Option<String>, String> {
    let file = read_json::<Value>(&repo.join("t3.json"))?.unwrap_or_default();
    let layout = &file["worktreeLayout"];
    if layout.is_null() {
        return Ok(None);
    }
    if !layout.is_object() {
        return Err("Expected an object for worktreeLayout in t3.json.".into());
    }
    let field = match kind {
        CREATE => "create",
        REMOVE => "remove",
        _ => return Err("Unknown layout action.".into()),
    };
    let value = &layout[field];
    if value.is_null() {
        return Ok(None);
    }
    let text = value.as_str().filter(|text| !text.trim().is_empty() && !text.contains('\0')).ok_or_else(|| format!("{kind} in t3.json must be a non-empty command."))?;
    Ok(Some(text.to_owned()))
}

pub fn allow(root: &Path, repo: &Path, kind: &str, text: &str) -> Result<(), String> {
    if declared(repo, kind)?.as_deref() != Some(text) {
        return Err(format!("{kind} changed. Review it in Project settings."));
    }
    approve(root, repo, &key(kind, text))
}

pub fn checked(root: &Path, repo: &Path, layers: &Layers, kind: &str) -> Result<Option<String>, String> {
    let Some(text) = declared(repo, kind)? else { return Ok(None) };
    let policy = crate::policy::read(&crate::policy::file())?;
    if policy.worktree_layout_commands == Some(false) || layers.policy["worktreeLayoutCommands"] == false || policy.settings["worktreeLayoutCommands"] == false {
        return Err(format!("{} turned {kind} off.", policy.owner()));
    }
    if !approved(root, repo, &key(kind, &text))? {
        return Err(format!("Review and approve {kind} in Project settings before continuing."));
    }
    Ok(Some(text))
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use super::*;
    #[test]
    fn layout_approval_checks_exact_text_operation_and_managed_policy() {
        let repo = repo("wt-custom-approval");
        let root = app_root(&repo);
        let set = |text: &str| std::fs::write(repo.join("t3.json"), serde_json::json!({"worktreeLayout":{"create":text,"remove":text}}).to_string()).unwrap();
        let layers = Layers::default();
        set("echo ok");
        approve(&root, &repo, "echo ok").unwrap();
        assert!(checked(&root, &repo, &layers, CREATE).is_err());
        allow(&root, &repo, CREATE, "echo ok").unwrap();
        assert_eq!(checked(&root, &repo, &layers, CREATE).unwrap().as_deref(), Some("echo ok"));
        assert!(checked(&root, &repo, &layers, REMOVE).is_err());
        let blocked = Layers { policy: serde_json::json!({"worktreeLayoutCommands":false}), ..Layers::default() };
        assert!(checked(&root, &repo, &blocked, CREATE).unwrap_err().ends_with("turned worktreeLayout.create off."));
        set("echo ok ");
        assert!(allow(&root, &repo, CREATE, "echo ok").is_err());
        assert!(checked(&root, &repo, &layers, CREATE).is_err());
    }
}

/// Only the exact command accepted for this operation. Do not inherit a calling Git hook's repository.
pub(super) fn execute(text: &str, project: &Path, folder: &Path, branch: &str, base: &str, repositories: &str, cancelled: Option<&std::sync::atomic::AtomicBool>) -> Result<(), String> {
    #[cfg(windows)]
    let mut cmd = {
        let mut cmd = Command::new("cmd.exe");
        cmd.args(["/d", "/s", "/c", text]);
        cmd
    };
    #[cfg(not(windows))]
    let mut cmd = {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", text]);
        cmd
    };
    cmd.current_dir(project)
        .env("T3_PROJECT_ROOT", project)
        .env("T3_WORKTREE_ROOT", folder)
        .env("T3_WORKTREE_PROJECT_PATH", folder)
        .env("T3_WORKTREE_BRANCH", branch)
        .env("T3_WORKTREE_BASE", base)
        .env("T3_WORKTREE_REPOSITORIES", repositories)
        .env("GIT_TERMINAL_PROMPT", "0");
    for key in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_COMMON_DIR",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_PREFIX",
        "GIT_NAMESPACE",
        "GIT_CONFIG_PARAMETERS",
        "GIT_CONFIG_COUNT",
    ] {
        cmd.env_remove(key);
    }
    let result = run_streaming_with(cmd, Duration::from_secs(600), cancelled, &mut |_| {})?;
    if result.cancelled {
        return Err("Cancelled the project worktree layout command.".into());
    }
    if result.timed_out {
        return Err("The project worktree layout command exceeded ten minutes.".into());
    }
    if !result.status.success() {
        return Err(format!("Project worktree layout command failed ({}). {}", result.status, result.tail.join("\n")));
    }
    Ok(())
}

/// A successful shell exit alone is insufficient. Neither a clone, a link nor an unrelated checkout belongs to us.
pub(super) fn validate(worktree: &Worktree) -> Result<(), String> {
    let path = &worktree.path;
    if !path.symlink_metadata().is_ok_and(|m| m.is_dir())
        || !path.join(".git").symlink_metadata().is_ok_and(|m| m.is_file())
        || !plan::list_worktrees(&worktree.repo)?.iter().any(|entry| entry.branch == worktree.branch && same_dir(path, &entry.path))
        || !same_dir(&repo_of(path)?, &worktree.repo)
        || git(path, &["rev-parse", "HEAD"])? != worktree.base
    {
        return Err(format!("Expected git worktree add on {} at {} from the selected base. Clones and unrelated checkouts are not accepted.", worktree.branch, path.display()));
    }
    Ok(())
}

pub(super) fn preflight_remove(root: &Path, worktree: &Worktree, layers: &Layers) -> Result<Option<String>, String> {
    checked(root, &worktree.repo, layers, REMOVE)
}

#[cfg(all(test, unix))]
mod run_tests {
    use super::super::test_support::*;
    use super::*;
    #[test]
    fn layout_commands_require_linked_worktree_rollback_a_failed_add_and_approve_remove_separately() {
        let repo = repo("wt-custom-command");
        let root = app_root(&repo);
        let layers = Layers::default();
        let path = worktrees_of(&root, &repo).join("topic");
        let creation = Creation::new(&repo, &path, "topic", "main");
        let run = || create(&creation, &root, &layers, None, &mut |_| {});
        let remove = r#"test "$PWD" = "$T3_PROJECT_ROOT" && echo removed > removed.txt"#;
        let set = |command: &str| std::fs::write(repo.join("t3.json"), serde_json::json!({"worktreeLayout":{"create":command,"remove":remove}}).to_string()).unwrap();
        let add = r#"test "$T3_WORKTREE_PROJECT_PATH" = "$T3_WORKTREE_ROOT" && test "$T3_WORKTREE_REPOSITORIES" = "." && git worktree add -q -b "$T3_WORKTREE_BRANCH" "$T3_WORKTREE_PROJECT_PATH" "$T3_WORKTREE_BASE""#;
        let fail = format!("{add}; exit 9");
        set(&fail);
        assert!(run().is_err() && !path.exists());
        allow(&root, &repo, CREATE, &fail).unwrap();
        assert!(run().is_err() && !path.exists());
        assert!(plan::list_worktrees(&repo).unwrap().is_empty());
        let clone = r#"git clone -q "$T3_PROJECT_ROOT" "$T3_WORKTREE_PROJECT_PATH""#;
        set(clone);
        allow(&root, &repo, CREATE, clone).unwrap();
        assert!(run().unwrap_err().contains("Clones"));
        assert!(path.join(".git").is_dir());
        std::fs::remove_dir_all(&path).unwrap();
        set(add);
        allow(&root, &repo, CREATE, add).unwrap();
        let tree = run().unwrap();
        assert!(tree.made_by_ade());
        assert!(discard(&tree, &[], None, &root, &layers).is_err() && path.exists());
        allow(&root, &repo, REMOVE, remove).unwrap();
        assert!(matches!(discard(&tree, &[], None, &root, &layers).unwrap(), Discard::Removed(_)));
        assert!(!path.exists() && repo.join("removed.txt").is_file());
    }
}
