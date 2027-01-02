//! Optional APFS checkout seed. A seed comes only from the selected commit, never
//! from a user's working directory. Failure before registration uses ordinary Git.
use super::*;

const CACHE: &str = "worktree-checkout-cache";

pub fn enabled(layers: &Layers) -> bool {
    [&layers.policy, &layers.user, &layers.defaults].iter().find_map(|value| value["fastWorktreeCheckout"].as_bool()).unwrap_or(false)
}

/// `version` is what `git version` prints: `git version 2.47.1.windows.1`.
pub(super) fn git_at_least(version: &str, wanted: (u32, u32)) -> bool {
    let mut parts = version.trim_start_matches("git version ").split('.').map(|part| part.parse().ok());
    matches!((parts.next().flatten(), parts.next().flatten()), (Some(major), Some(minor)) if (major, minor) >= wanted)
}

fn object_id(name: &std::ffi::OsStr) -> bool {
    let bytes = name.as_encoded_bytes();
    matches!(bytes.len(), 40 | 64) && bytes.iter().all(u8::is_ascii_hexdigit)
}

fn clear_slots(cache: &Path) -> std::io::Result<()> {
    use std::{fs, io::ErrorKind};
    let prune = |dir: &Path| match fs::remove_dir(dir) {
        Err(err) if matches!(err.kind(), ErrorKind::DirectoryNotEmpty | ErrorKind::NotFound) => Ok(()),
        result => result,
    };
    match cache.symlink_metadata() {
        Ok(metadata) if !metadata.is_dir() => return Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        result => {
            result?;
        }
    }
    for slot in fs::read_dir(cache)? {
        let slot = slot?;
        if !object_id(&slot.file_name()) || !slot.file_type()?.is_dir() {
            continue;
        }
        for seed in fs::read_dir(slot.path())? {
            let seed = seed?;
            if object_id(&seed.file_name()) && seed.file_type()?.is_dir() {
                fs::remove_dir_all(seed.path())?;
            }
        }
        prune(&slot.path())?;
    }
    prune(cache)
}

pub fn clear(root: &Path) -> Result<(), String> {
    let _writing = writing();
    clear_slots(&root.join(CACHE)).map_err(|error| format!("Cannot clear worktree cache: {error}"))
}

#[cfg(target_os = "macos")]
pub(super) fn allowed(root: &Path, layers: &Layers) -> bool {
    // A job can sit in the queue while Labs clears the cache. Re-read the
    // device switch inside the same Git write lock used by clear().
    if !enabled(layers) {
        return false;
    }
    if layers.policy["fastWorktreeCheckout"].is_boolean() {
        return true;
    }
    match crate::store::read_json::<Value>(&root.join("settings.json")) {
        Err(_) => false,
        Ok(current) => current.and_then(|settings| settings["fastWorktreeCheckout"].as_bool()).or_else(|| layers.defaults["fastWorktreeCheckout"].as_bool()).unwrap_or(false),
    }
}

#[cfg(target_os = "macos")]
pub(super) fn add(root: &Path, worktree: &Worktree) -> Result<bool, String> {
    mac::add(root, worktree)
}

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use std::{
        ffi::CString,
        fs,
        os::unix::{
            ffi::OsStrExt,
            fs::{DirBuilderExt, MetadataExt},
        },
    };

    fn clone_tree(src: &Path, target: &Path) -> Option<()> {
        let from = CString::new(src.as_os_str().as_bytes()).ok()?;
        let to = CString::new(target.as_os_str().as_bytes()).ok()?;
        const CLONE_NOFOLLOW: u32 = 1;
        // SAFETY: both owned NUL-terminated paths stay alive until clonefile returns.
        (unsafe { libc::clonefile(from.as_ptr(), to.as_ptr(), CLONE_NOFOLLOW) } == 0).then_some(())
    }

    fn candidate(root: &Path, w: &Worktree) -> Option<tempfile::TempDir> {
        let repo = &w.repo;
        if !git_at_least(&git(repo, &["version"]).ok()?, (2, 42)) || git(repo, &["config", "--bool", "core.sparseCheckout"]).is_ok_and(|value| value == "true") {
            return None;
        }
        let parent = w.path.parent()?;
        fs::create_dir_all(parent).ok()?;
        let cache = root.join(CACHE);
        fs::DirBuilder::new().recursive(true).mode(0o700).create(&cache).ok()?;
        let metadata = cache.symlink_metadata().ok()?;
        if !metadata.is_dir() || metadata.dev() != parent.metadata().ok()?.dev() {
            return None;
        }
        let temp = tempfile::tempdir_in(&cache).ok()?;
        let index = temp.path().join("index");
        let run_at = |args: &[&str], input: Option<&[u8]>| {
            let mut command = git_command(repo, args);
            command.env("GIT_INDEX_FILE", &index);
            let output = run(command, input, LOCAL_LIMIT).ok()?;
            output.status.success().then_some(output.stdout)
        };
        run_at(&["read-tree", &w.base], None)?;
        let paths = run_at(&["ls-files", "-z"], None)?;
        let attrs = run_at(&["check-attr", "--cached", "--all", "-z", "--stdin"], Some(&paths))?;
        if attrs.split(|byte| *byte == 0).skip(1).step_by(3).any(|key| key == b"filter") {
            return None;
        }
        let key = git_command(repo, &["hash-object", "--stdin"]);
        let identity = run(key, Some(repo.as_os_str().as_bytes()), LOCAL_LIMIT).ok()?;
        if !identity.status.success() {
            return None;
        }
        let key = std::str::from_utf8(&identity.stdout).ok()?.trim();
        if key.len() < 40 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let slot = cache.join(key);
        if !slot.exists() {
            fs::create_dir(&slot).ok()?;
        }
        if !slot.symlink_metadata().ok()?.is_dir() {
            return None;
        }
        let seed = slot.join(&w.base);
        if !seed.exists() {
            let tree = temp.path().join("seed");
            fs::create_dir(&tree).ok()?;
            run_at(&["checkout-index", "-a", &format!("--prefix={}/", tree.to_str()?)], None)?;
            fs::rename(&tree, &seed).ok()?;
            // Bound storage to one completed commit per repository.
            for old in fs::read_dir(&slot).ok()?.flatten() {
                let name = old.file_name();
                if old.path() != seed && object_id(&name) && old.file_type().ok()?.is_dir() {
                    let _ = fs::remove_dir_all(old.path());
                }
            }
        }
        if !seed.symlink_metadata().ok()?.is_dir() {
            return None;
        }
        let stage = tempfile::tempdir_in(parent).ok()?;
        let files = stage.path().join("files");
        clone_tree(&seed, &files)?;
        // A seed can be stale or edited. Check it against a fresh index before moving
        // anything into the final directory. Include ignored files in the extra-file check.
        let tree = format!("--work-tree={}", files.to_str()?);
        if !run_at(&[&tree, "ls-files", "--others", "-z"], None)?.is_empty() || files.join(".git").symlink_metadata().is_ok() {
            return None;
        }
        run_at(&[&tree, "update-index", "--really-refresh"], None)?;
        Some(stage)
    }

    pub(super) fn add(root: &Path, w: &Worktree) -> Result<bool, String> {
        let Some(stage) = candidate(root, w) else {
            return Ok(false);
        };
        git(&w.repo, &["worktree", "add", "--no-checkout", "-b", &w.branch, &w.path.to_string_lossy(), &w.base])?;
        let install = || -> std::io::Result<()> {
            for entry in fs::read_dir(stage.path().join("files"))? {
                let entry = entry?;
                fs::rename(entry.path(), w.path.join(entry.file_name()))?;
            }
            Ok(())
        };
        install().map_err(|error| error.to_string())?;
        git(&w.path, &["read-tree", "HEAD"])?;
        git(&w.path, &["update-index", "--really-refresh"])?;
        git(&w.path, &["hook", "run", "--ignore-missing", "post-checkout", "--", &"0".repeat(w.base.len()), &w.base, "1"])?;
        Ok(true)
    }
}
