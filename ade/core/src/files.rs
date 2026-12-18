//! A session folder's files as the Files tab lists them: tracked and untracked ones git does not ignore, each changed
//! one with its `git status`.

use std::collections::HashMap;
use std::path::Path;

use crate::workspace;

/// Who last changed one line, from `git blame`.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Blame {
    pub author: String,
    /// Unix seconds.
    pub time: u64,
    pub summary: String,
    /// The line is not committed yet.
    pub uncommitted: bool,
}

/// Each line's last change in `path` of `dir`'s repository, as the working tree holds it.
pub fn blame(dir: &Path, path: &str) -> Result<Vec<Blame>, String> {
    let porcelain = crate::workspace::git(dir, &["blame", "--porcelain", "--", path])?;
    Ok(parse_blame(&porcelain))
}

/// `git blame --porcelain`: a header per line, `<sha> <old line> <new line>`, then the commit's fields the first time
/// the commit shows, then the line after a tab.
fn parse_blame(porcelain: &str) -> Vec<Blame> {
    let mut commits: std::collections::HashMap<&str, Blame> = std::collections::HashMap::new();
    let mut lines = Vec::new();
    let mut sha = "";
    for line in porcelain.lines() {
        if line.starts_with('\t') {
            lines.push(commits.get(sha).cloned().expect("git names a commit before its line"));
            continue;
        }
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        if matches!(key.len(), 40 | 64) && key.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            sha = key;
            let uncommitted = key.bytes().all(|byte| byte == b'0');
            commits.entry(key).or_insert_with(|| Blame { author: String::new(), time: 0, summary: String::new(), uncommitted });
            continue;
        }
        let Some(commit) = commits.get_mut(sha) else { continue };
        match key {
            "author" => commit.author = value.to_string(),
            "author-time" => commit.time = value.parse().unwrap_or_default(),
            "summary" => commit.summary = value.to_string(),
            _ => {}
        }
    }
    lines
}

/// The last change to one saved line. Untracked files have no Git attribution.
pub fn blame_line(dir: &Path, path: &str, line: u32) -> Option<Blame> {
    let range = format!("{line},{line}");
    let porcelain = workspace::git(dir, &["blame", "-L", &range, "--porcelain", "--", path]).ok()?;
    parse_blame(&porcelain).pop()
}

/// Past this many lines a content search stops listing.
pub const FOUND_LIMIT: usize = 200;

/// A line `git grep` found: its file, 1-based line number and text. A session search's `path` is the session id.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Found {
    pub path: String,
    pub line: u32,
    pub text: String,
}

/// The lines of the folder's tracked and untracked files that hold `query`, case aside, `FOUND_LIMIT` at most.
pub fn grep(cwd: &Path, query: &str) -> Result<Vec<Found>, String> {
    let output = workspace::git_raw(cwd, &["grep", "-n", "-z", "-I", "-i", "--untracked", "--fixed-strings", "--max-count=20", "-e", query.trim(), "--"])?;
    // 1: nothing found.
    if !output.status.success() && output.status.code() != Some(1) {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    let mut found = Vec::new();
    for line in String::from_utf8_lossy(&output.stdout).lines().take(FOUND_LIMIT) {
        let mut fields = line.splitn(3, '\0');
        let (Some(path), Some(number), Some(text)) = (fields.next(), fields.next(), fields.next()) else { continue };
        let Ok(number) = number.parse() else { continue };
        found.push(Found { path: path.to_string(), line: number, text: text.to_string() });
    }
    Ok(found)
}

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
    let Ok(status) = workspace::git(cwd, &["--no-optional-locks", "status", "--porcelain=v1", "-z", "--untracked-files=all", "--no-renames"]) else {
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
                if relative == Path::new(CANARY) {
                    continue;
                }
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

#[cfg(test)]
mod tests {
    use super::{Found, grep};

    #[test]
    fn a_search_lists_each_line_with_its_file_and_number() {
        let repo = crate::workspace::test_support::repo("m11-grep");
        std::fs::write(repo.join("notes.txt"), "alpha\nthe Needle here\n").unwrap();
        let found = grep(&repo, "needle").unwrap();
        assert_eq!(found, [Found { path: "notes.txt".into(), line: 2, text: "the Needle here".into() }]);
        assert_eq!(grep(&repo, "absent").unwrap(), []);
        let _ = std::fs::remove_dir_all(repo.parent().unwrap());
    }
}
