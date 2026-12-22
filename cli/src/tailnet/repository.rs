//! Sidebar hints for an attached window. Resolve on the machine owning the folder.
//! Never send a config value, local remote path or URL credentials to the picker.

use serde_json::{Value, json};
use std::io::Read;
use std::path::{Path, PathBuf};

fn origin(config: &str) -> Option<String> {
    let mut selected = false;
    for line in config.lines().map(str::trim) {
        if line.starts_with('[') {
            selected = line.eq_ignore_ascii_case("[remote \"origin\"]");
        } else if selected
            && let Some((key, value)) = line.split_once('=')
            && key.trim().eq_ignore_ascii_case("url")
        {
            let url = value.trim().trim_matches('"').split(['?', '#']).next()?;
            let (authority, path) = if let Some((scheme, rest)) = url.split_once("://") {
                if !matches!(scheme, "http" | "https" | "git" | "ssh") {
                    return None;
                }
                rest.split_once('/')?
            } else {
                url.split_once(':')?
            };
            let host = authority.rsplit('@').next()?.split(':').next()?;
            if host.len() < 2 || !host.bytes().all(|c| c.is_ascii_alphanumeric() || b".-".contains(&c)) {
                return None;
            }
            let path = path.trim_matches('/');
            let path = path.strip_suffix(".git").unwrap_or(path);
            if !path.contains('/') || path.split('/').any(|p| matches!(p, "" | "." | "..") || !p.bytes().all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))) {
                return None;
            }
            return Some(format!("{host}/{path}").to_ascii_lowercase());
        }
    }
    None
}

/// A small regular file's text; a link or anything larger is not Git's own.
fn small_file(path: &Path) -> Option<String> {
    const LIMIT: u64 = 256 * 1024;
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > LIMIT {
        return None;
    }
    let mut text = String::new();
    std::fs::File::open(path).ok()?.take(LIMIT + 1).read_to_string(&mut text).ok()?;
    Some(text)
}

/// The directory holding the repository's `config`. A linked worktree's `.git` is a file that names its own Git
/// directory, and `commondir` there names the shared one; a submodule has the first alone.
fn common_dir(root: &Path) -> Option<PathBuf> {
    let git = root.join(".git");
    if git.is_dir() {
        return Some(git);
    }
    let dir = root.join(small_file(&git)?.strip_prefix("gitdir:")?.trim());
    Some(match small_file(&dir.join("commondir")) {
        Some(common) => dir.join(common.trim()),
        None => dir,
    })
}

pub(super) fn identity(cwd: &str) -> Option<Value> {
    let dir = Path::new(cwd);
    if !dir.is_absolute() || !dir.is_dir() {
        return None;
    }
    let root = dir.ancestors().find(|p| p.join(".git").exists())?;
    let key = origin(&small_file(&common_dir(root)?.join("config"))?)?;
    let relative = dir.strip_prefix(root).ok()?.to_str()?.replace('\\', "/");
    Some(json!({"key":key,"relative":relative}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_linked_worktree_and_a_submodule_find_their_repository() {
        let root = std::env::temp_dir().join(format!("agent-repository-{}", std::process::id()));
        let config = |url: &str| format!("[remote \"origin\"]\n url = https://example.org/org/{url}\n");
        for (path, text) in [
            ("app/.git/config", config("app")),
            ("app/.git/worktrees/fix/commondir", "../..\n".into()),
            ("fix/.git", format!("gitdir: {}\n", root.join("app/.git/worktrees/fix").display())),
            ("app/.git/modules/lib/config", config("lib")),
            ("app/lib/.git", "gitdir: ../.git/modules/lib\n".into()),
        ] {
            std::fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
            std::fs::write(root.join(path), text).unwrap();
        }
        let key = |dir: &str| identity(root.join(dir).to_str().unwrap()).unwrap()["key"].clone();
        let found = [key("app"), key("fix"), key("app/lib")];
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(found, ["example.org/org/app", "example.org/org/app", "example.org/org/lib"]);
    }

    #[test]
    fn only_a_network_repository_name_survives() {
        for url in ["https://user:pass@Example.org/Org/Repo.git?token=hidden", "git@example.org:org/repo.git", "ssh://user@example.org:22/org/repo"] {
            assert_eq!(origin(&format!("[remote \"origin\"]\n url = {url}")).as_deref(), Some("example.org/org/repo"));
        }
        for url in ["file:///path/to/repo", "/path/to/repo", "C:/path/to/repo", "https://example.org/a/../b"] {
            assert_eq!(origin(&format!("[remote \"origin\"]\nurl = {url}")), None);
        }
    }
}
