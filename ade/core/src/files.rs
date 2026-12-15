//! A session folder's files as the Files tab lists them: tracked and untracked ones git does not ignore, each changed
//! one with its `git status`.

use std::collections::HashMap;
use std::path::Path;

use crate::workspace;

/// Written into the folder once the watcher starts, to prove it delivers, and removed when its event comes.
pub const CANARY: &str = ".ade-watch-canary";

/// A file's state in `git status`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    Added,
    Modified,
    Deleted,
    Untracked,
    Conflicted,
}

impl Change {
    pub fn from_xy(x: u8, y: u8) -> Change {
        match (x, y) {
            (b'?', _) => Change::Untracked,
            (b'U', _) | (_, b'U') | (b'A', b'A') | (b'D', b'D') => Change::Conflicted,
            (b'D', _) | (_, b'D') => Change::Deleted,
            (b'A', _) => Change::Added,
            _ => Change::Modified,
        }
    }

    pub fn letter(self) -> &'static str {
        match self {
            Change::Added => "A",
            Change::Modified => "M",
            Change::Deleted => "D",
            Change::Untracked => "U",
            Change::Conflicted => "!",
        }
    }
}

/// What one read of the folder found.
pub struct Listing {
    pub paths: Vec<String>,
    pub changes: HashMap<String, Change>,
    /// Ignored files and folders (`target/`), whose writes the watcher skips.
    pub ignored: Vec<String>,
}

/// The listing, the status of each changed file, and what git ignores. Outside a repository every file under `cwd`.
pub fn read(cwd: &Path) -> Result<Listing, String> {
    let paths = list(cwd)?;
    let Ok(status) = workspace::git(cwd, &["status", "--porcelain=v1", "-z", "--untracked-files=all", "--no-renames"]) else {
        return Ok(Listing { paths, changes: HashMap::new(), ignored: vec!["node_modules/".into()] });
    };
    let changes = status.split('\0').filter(|entry| entry.len() > 3).map(|entry| (entry[3..].to_string(), Change::from_xy(entry.as_bytes()[0], entry.as_bytes()[1]))).collect();
    let ignored = workspace::git(cwd, &["ls-files", "-z", "--others", "--ignored", "--exclude-standard", "--directory"])?;
    Ok(Listing { paths, changes, ignored: ignored.split('\0').filter(|path| !path.is_empty()).map(String::from).collect() })
}

/// Tracked files and untracked ones not ignored, dot folders such as `.claude/` and `.agents/` included. Outside a
/// repository, such as a scratch session's folder, every file under `cwd`.
pub fn list(cwd: &Path) -> Result<Vec<String>, String> {
    let listed = match workspace::git(cwd, &["ls-files", "-z", "--cached", "--others", "--exclude-standard"]) {
        Ok(listed) => listed,
        Err(_) if workspace::repo_of(cwd).is_err() => return walk(cwd),
        Err(error) => return Err(error),
    };
    let mut paths: Vec<String> = listed.split('\0').filter(|path| !path.is_empty() && *path != CANARY).map(String::from).collect();
    paths.dedup();
    Ok(paths)
}

/// Past this many files a folder outside a repository is listed in part.
const WALK_LIMIT: usize = 10_000;

/// The files under `root`, relative to it, without `.git` and `node_modules` and without following symlinks.
fn walk(root: &Path) -> Result<Vec<String>, String> {
    let mut paths = Vec::new();
    std::fs::read_dir(root).map_err(|error| format!("Cannot read {}: {error}", root.display()))?;
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        // An unreadable folder inside is left out, not the whole list.
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                if !matches!(entry.file_name().to_str(), Some(".git" | "node_modules")) {
                    dirs.push(entry.path());
                }
            } else {
                // `/` between parts on Windows too, as git writes them: the tree and the reads split on it.
                let path = entry.path();
                let relative = path.strip_prefix(root).expect("a path under the root");
                paths.push(relative.components().map(|part| part.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"));
                if paths.len() == WALK_LIMIT {
                    dirs.clear();
                    break;
                }
            }
        }
    }
    paths.sort();
    Ok(paths)
}
