//! Git review model: turn/session/repository diff scopes (`/changes` vs `/git`), multi-repo/worktree discovery,
//! staged/unstaged file status, recent local commits, and safe commit confirmation with error recovery.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::event::{self, Event, Record};
use crate::review::{self, PATCH_LIMIT, UNTRACKED_LIMIT};
use crate::workspace::{self, Worktree, git, git_raw};

/// Empty git tree object id: lets `git diff --cached` work on repositories before their first commit.
const EMPTY_TREE_SHA: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
/// Maximum local commits exposed in the Commits picker (matches T3 Code).
const MAX_COMMITS: usize = 100;
/// Untracked files larger than this skip line counting so status stays fast.
const COUNTED_BYTES: u64 = 1 << 20;
/// Directories skipped while discovering nested repositories for `/git`.
const SKIPPED_DIRS: [&str; 3] = ["node_modules", "target", "vendor"];
const GIT_TIMEOUT: Duration = Duration::from_secs(30);

/// Distinguishes `/changes` (session & turn agent edits) from `/git` (repository & worktree state).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ReviewMode {
    Changes,
    Git,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DiffScope {
    /// `/changes`: changes authored by the agent in a single turn (`None` selects the latest turn with edits).
    Turn { turn_index: Option<u32> },
    /// `/changes`: all changes authored by the agent across active (non-rewound) turns of the session.
    Session,
    /// `/git`: working-tree edits not yet staged, plus untracked files.
    Unstaged,
    /// `/git`: index edits ready for the next commit.
    Staged,
    /// `/git`: all uncommitted changes (staged + unstaged + untracked) against HEAD.
    Uncommitted,
    /// Branch comparison against the session's start commit or an explicit git ref via `merge-base`.
    Branch { against: Option<String> },
    /// `/git`: diff of a single local commit.
    Commit { sha: String },
}

impl DiffScope {
    pub fn mode(&self) -> ReviewMode {
        match self {
            DiffScope::Turn { .. } | DiffScope::Session => ReviewMode::Changes,
            DiffScope::Unstaged | DiffScope::Staged | DiffScope::Uncommitted | DiffScope::Branch { .. } | DiffScope::Commit { .. } => ReviewMode::Git,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct TurnSummary {
    pub index: u32,
    pub prompt: String,
    pub started_seq: u64,
    pub ended_seq: Option<u64>,
    pub files: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CommitSummary {
    pub sha: String,
    pub short_sha: String,
    pub subject: String,
    pub author: String,
    pub committed_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CheckoutInfo {
    pub repo_name: String,
    pub repo_root: String,
    pub path: String,
    pub branch: String,
    pub detached: bool,
    pub linked: bool,
    pub is_current: bool,
    pub changed_count: u32,
    pub staged_count: u32,
    pub unstaged_count: u32,
    pub conflicted_count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct FileStatusEntry {
    pub path: String,
    pub old_path: Option<String>,
    pub index_status: String,
    pub worktree_status: String,
    pub staged: bool,
    pub unstaged: bool,
    pub untracked: bool,
    pub conflicted: bool,
    pub binary: bool,
    pub staged_additions: u32,
    pub staged_deletions: u32,
    pub unstaged_additions: u32,
    pub unstaged_deletions: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ReviewSnapshot {
    pub mode: ReviewMode,
    pub scope: DiffScope,
    pub repo_root: String,
    pub checkout_path: String,
    pub branch: String,
    pub detached: bool,
    pub protected_branch: bool,
    pub unborn_head: bool,
    pub start_from: String,
    pub base_ref: String,
    pub refs: Vec<String>,
    pub patch: String,
    pub truncated: bool,
    pub omitted: u32,
    pub files: Vec<FileStatusEntry>,
    pub conflicts: Vec<String>,
    pub agent_lines: HashMap<String, Vec<u32>>,
    pub authored_files: Vec<String>,
    pub turns: Vec<TurnSummary>,
    pub selected_turn: Option<u32>,
    pub commits: Vec<CommitSummary>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CommitMode {
    Staged,
    All,
    Paths { paths: Vec<String> },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CommitRequest {
    pub message: String,
    pub mode: CommitMode,
    pub expected_branch: Option<String>,
    pub allow_protected_branch: bool,
    pub allow_detached_head: bool,
}

/// The hooks Git runs for a commit.
pub const COMMIT_HOOKS: &[&str] = &["pre-commit", "prepare-commit-msg", "commit-msg", "post-commit"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CommitOutcome {
    pub sha: String,
    pub short_sha: String,
    pub subject: String,
    pub branch: String,
    pub files_committed: u32,
    /// What the user should know about it, or empty.
    pub note: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum CommitErrorKind {
    EmptyMessage,
    NothingToCommit,
    UnresolvedConflicts,
    ProtectedBranchConfirmationRequired,
    DetachedHeadConfirmationRequired,
    BranchMismatch,
    IndexLocked,
    HookFailed,
    GitFailed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CommitError {
    pub kind: CommitErrorKind,
    pub message: String,
    pub detail: String,
    pub preserved: String,
    pub recovery_hint: String,
    pub current_branch: Option<String>,
    pub conflicted_files: Vec<String>,
}

struct TurnBucket {
    summary: TurnSummary,
    wrote_records: Vec<Record>,
}

/// Extracts active (non-rewound) turns from session `records`, listing only files the agent authored under `root`.
pub fn extract_turns(records: &[Record], root: &Path) -> Vec<TurnSummary> {
    extract_turn_buckets(records, root).into_iter().map(|bucket| bucket.summary).collect()
}

fn extract_turn_buckets(records: &[Record], root: &Path) -> Vec<TurnBucket> {
    let active = event::retire(records.to_vec());
    let canonical_root = crate::workspace::canonicalize(root).ok();
    let mut buckets: Vec<TurnBucket> = Vec::new();
    let mut pending_prompt = String::new();

    for record in active {
        match &record.event {
            Event::User { text, .. } => {
                pending_prompt = first_line_preview(text);
            }
            Event::TurnStart => {
                let index = buckets.len() as u32;
                let prompt = std::mem::take(&mut pending_prompt);
                buckets.push(TurnBucket { summary: TurnSummary { index, prompt, started_seq: record.seq, ended_seq: None, files: Vec::new() }, wrote_records: Vec::new() });
            }
            Event::Wrote { path, .. } => {
                if buckets.is_empty() {
                    let prompt = std::mem::take(&mut pending_prompt);
                    buckets.push(TurnBucket { summary: TurnSummary { index: 0, prompt, started_seq: record.seq, ended_seq: None, files: Vec::new() }, wrote_records: Vec::new() });
                }
                if let Some(bucket) = buckets.last_mut() {
                    if let Some(rel) = relative_to_root(path, root, canonical_root.as_deref())
                        && !bucket.summary.files.contains(&rel)
                    {
                        bucket.summary.files.push(rel);
                    }
                    bucket.wrote_records.push(record);
                }
            }
            Event::TurnEnd { .. } => {
                if let Some(bucket) = buckets.last_mut() {
                    bucket.summary.ended_seq = Some(record.seq);
                }
            }
            _ => {}
        }
    }

    for bucket in &mut buckets {
        bucket.summary.files.sort();
    }
    buckets
}

fn first_line_preview(text: &str) -> String {
    let line = text.lines().find(|line| !line.trim().is_empty()).unwrap_or_default().trim();
    let mut out: String = line.chars().take(72).collect();
    if line.chars().count() > 72 {
        out.push('…');
    }
    out
}

fn relative_to_root(path: &str, raw_root: &Path, canonical_root: Option<&Path>) -> Option<String> {
    let candidate = Path::new(path);
    if let Some(canon) = canonical_root {
        if let Ok(rel) = candidate.strip_prefix(canon) {
            return normalize_rel_path(rel);
        }
        if let Ok(canon_candidate) = crate::workspace::canonicalize(candidate)
            && let Ok(rel) = canon_candidate.strip_prefix(canon)
        {
            return normalize_rel_path(rel);
        }
    }
    if let Ok(rel) = candidate.strip_prefix(raw_root) {
        return normalize_rel_path(rel);
    }
    if candidate.is_relative() {
        return normalize_rel_path(candidate);
    }
    None
}

fn normalize_rel_path(rel: &Path) -> Option<String> {
    let mut parts = Vec::new();
    for component in rel.components() {
        match component {
            Component::Normal(seg) => parts.push(seg.to_string_lossy().into_owned()),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    if parts.is_empty() {
        return None;
    }
    Some(parts.join("/"))
}

/// Validates that `rel` is a safe relative path inside a repository (no `..`, no absolute path, no NUL bytes).
fn validate_repo_relative_path(rel: &str) -> Result<PathBuf, String> {
    if rel.is_empty() || rel.contains('\0') {
        return Err("Invalid file path.".into());
    }
    let path = Path::new(rel);
    if path.is_absolute() {
        return Err(format!("Path '{rel}' must be relative to the repository root."));
    }
    for component in path.components() {
        if matches!(component, Component::ParentDir | Component::RootDir | Component::Prefix(_)) {
            return Err(format!("Path '{rel}' escapes the repository root."));
        }
    }
    Ok(path.to_path_buf())
}

/// Discovers the repository containing `cwd`, its linked worktrees, and nested repositories up to 2 levels deep.
///
/// Mirrors CLI `/git` (`git_sidebar.rs`) and T3 Code multi-repo discovery; runs git with `-c core.fsmonitor=false`.
pub fn discover_checkouts(cwd: &Path) -> Vec<CheckoutInfo> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Ok(top) = guarded_git(cwd, &["rev-parse", "--show-toplevel"]) {
        let trimmed = top.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            roots.push(crate::workspace::canonicalize(&p).unwrap_or(p));
        }
    }
    nested_repos(cwd, 2, &mut roots);

    let current_canon = crate::workspace::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut checkouts: Vec<CheckoutInfo> = Vec::new();

    for root in roots {
        let listed = parse_worktree_list(&root);
        let main_path = listed.first().map(|(p, _, _)| p.clone()).unwrap_or_else(|| root.clone());
        let repo_name = main_path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_else(|| root.to_string_lossy().into_owned());
        let repo_root = main_path.to_string_lossy().into_owned();

        let entries = if listed.is_empty() { vec![(root.clone(), current_branch_name(&root).unwrap_or_default(), is_detached(&root))] } else { listed };

        for (index, (wt_path, branch, detached)) in entries.into_iter().enumerate() {
            if !wt_path.is_dir() {
                continue;
            }
            let canon = crate::workspace::canonicalize(&wt_path).unwrap_or_else(|_| wt_path.clone());
            if !seen.insert(canon.clone()) {
                continue;
            }
            let statuses = file_statuses(&canon).unwrap_or_default();
            let changed_count = statuses.len() as u32;
            let staged_count = statuses.iter().filter(|f| f.staged).count() as u32;
            let unstaged_count = statuses.iter().filter(|f| f.unstaged || f.untracked).count() as u32;
            let conflicted_count = statuses.iter().filter(|f| f.conflicted).count() as u32;
            let is_current = current_canon == canon || current_canon.starts_with(&canon);
            checkouts.push(CheckoutInfo {
                repo_name: repo_name.clone(),
                repo_root: repo_root.clone(),
                path: canon.to_string_lossy().into_owned(),
                branch,
                detached,
                linked: index > 0,
                is_current,
                changed_count,
                staged_count,
                unstaged_count,
                conflicted_count,
            });
        }
    }

    // Only mark the deepest matching checkout as `is_current` when nested repos exist inside a parent repo.
    if let Some(best_idx) = checkouts.iter().enumerate().filter(|(_, c)| c.is_current).max_by_key(|(_, c)| Path::new(&c.path).components().count()).map(|(idx, _)| idx) {
        for (idx, checkout) in checkouts.iter_mut().enumerate() {
            checkout.is_current = idx == best_idx;
        }
    }

    checkouts
}

fn nested_repos(dir: &Path, depth: usize, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut dirs: Vec<PathBuf> = entries.flatten().filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir())).map(|entry| entry.path()).collect();
    dirs.sort();
    for path in dirs {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if name.starts_with('.') || SKIPPED_DIRS.contains(&name.as_ref()) {
            continue;
        }
        if path.join(".git").exists() {
            found.push(crate::workspace::canonicalize(&path).unwrap_or(path));
        } else if depth > 1 {
            nested_repos(&path, depth - 1, found);
        }
    }
}

fn parse_worktree_list(repo: &Path) -> Vec<(PathBuf, String, bool)> {
    let Ok(output) = guarded_git(repo, &["worktree", "list", "--porcelain"]) else {
        return Vec::new();
    };
    let mut results = Vec::new();
    let mut path: Option<PathBuf> = None;
    let mut branch = String::new();
    let mut detached = false;
    let mut bare = false;

    let flush = |results: &mut Vec<(PathBuf, String, bool)>, path: &mut Option<PathBuf>, branch: &mut String, detached: &mut bool, bare: &mut bool| {
        if let Some(p) = path.take()
            && !*bare
        {
            results.push((p, std::mem::take(branch), *detached));
        }
        branch.clear();
        *detached = false;
        *bare = false;
    };

    for line in output.lines() {
        if line.is_empty() {
            flush(&mut results, &mut path, &mut branch, &mut detached, &mut bare);
        } else if let Some(rest) = line.strip_prefix("worktree ") {
            flush(&mut results, &mut path, &mut branch, &mut detached, &mut bare);
            path = Some(crate::workspace::git_path(rest));
        } else if let Some(rest) = line.strip_prefix("branch ") {
            branch = rest.strip_prefix("refs/heads/").unwrap_or(rest).to_string();
        } else if line == "detached" {
            detached = true;
        } else if line == "bare" {
            bare = true;
        }
    }
    flush(&mut results, &mut path, &mut branch, &mut detached, &mut bare);
    results
}

/// Returns detailed staged, unstaged, untracked, and conflict status for every changed file in `dir`.
pub fn file_statuses(dir: &Path) -> Result<Vec<FileStatusEntry>, String> {
    let status = guarded_git(dir, &["status", "--porcelain=v1", "-z", "--untracked-files=all"])?;
    let unborn = !has_head(dir);
    let staged_numstat = if unborn {
        guarded_git(dir, &["diff", "--cached", "--no-ext-diff", "--no-textconv", "--numstat", "-z", EMPTY_TREE_SHA]).unwrap_or_default()
    } else {
        guarded_git(dir, &["diff", "--cached", "--no-ext-diff", "--no-textconv", "--numstat", "-z"]).unwrap_or_default()
    };
    let unstaged_numstat = guarded_git(dir, &["diff", "--no-ext-diff", "--no-textconv", "--numstat", "-z"]).unwrap_or_default();

    let staged_counts = parse_numstat_z(&staged_numstat);
    let unstaged_counts = parse_numstat_z(&unstaged_numstat);

    let mut entries = status.split('\0').filter(|entry| !entry.is_empty());
    let mut files: Vec<FileStatusEntry> = Vec::new();
    while let Some(entry) = entries.next() {
        if entry.len() < 4 {
            continue;
        }
        let x = entry.as_bytes()[0] as char;
        let y = entry.as_bytes()[1] as char;
        let path = entry[3..].to_string();
        let old_path = if matches!(x, 'R' | 'C') || matches!(y, 'R' | 'C') { entries.next().map(ToString::to_string) } else { None };
        if path == crate::files::CANARY {
            continue;
        }
        let untracked = x == '?' && y == '?';
        let conflicted = matches!((x, y), ('D', 'D') | ('A', 'U') | ('U', 'D') | ('U', 'A') | ('D', 'U') | ('A', 'A') | ('U', 'U'));
        let staged = !untracked && !conflicted && x != ' ';
        let unstaged = !untracked && !conflicted && y != ' ';

        let (staged_additions, staged_deletions, staged_bin) = staged_counts.get(&path).copied().unwrap_or((0, 0, false));
        let (mut unstaged_additions, unstaged_deletions, mut unstaged_bin) = unstaged_counts.get(&path).copied().unwrap_or((0, 0, false));
        if untracked {
            let full = dir.join(&path);
            if std::fs::metadata(&full).is_ok_and(|meta| meta.is_file() && meta.len() <= COUNTED_BYTES)
                && let Ok(bytes) = std::fs::read(&full)
            {
                if bytes.contains(&0) {
                    unstaged_bin = true;
                } else {
                    let count = bytes.iter().filter(|&&b| b == b'\n').count() + usize::from(!bytes.is_empty() && !bytes.ends_with(b"\n"));
                    unstaged_additions = count as u32;
                }
            }
        }
        files.push(FileStatusEntry {
            path,
            old_path,
            index_status: x.to_string(),
            worktree_status: y.to_string(),
            staged,
            unstaged,
            untracked,
            conflicted,
            binary: staged_bin || unstaged_bin,
            staged_additions,
            staged_deletions,
            unstaged_additions,
            unstaged_deletions,
        });
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

/// Lines added to and removed from one file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LineCount {
    pub path: String,
    pub additions: u32,
    pub deletions: u32,
}

/// The changed lines of a checkout, file by file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct LineCounts {
    /// The branch the checkout is compared with; none when only uncommitted changes are counted.
    pub base: Option<String>,
    pub files: Vec<LineCount>,
}

/// Counts everything `dir`'s branch adds to the one it came from, uncommitted work with it. A branch without a base, or
/// one that adds nothing to it, gives the uncommitted changes alone.
pub fn line_counts(dir: &Path) -> Result<LineCounts, String> {
    let root = PathBuf::from(guarded_git(dir, &["rev-parse", "--show-toplevel"])?.trim());
    let untracked: Vec<LineCount> =
        file_statuses(&root)?.into_iter().filter(|file| file.untracked).map(|file| LineCount { path: file.path, additions: file.unstaged_additions, deletions: 0 }).collect();
    let against = |commit: &str| -> Result<Vec<LineCount>, String> {
        let raw = guarded_git(&root, &["diff", "--no-ext-diff", "--no-textconv", "--no-relative", "--numstat", "-z", commit, "--"])?;
        let mut files: Vec<LineCount> = parse_numstat_z(&raw).into_iter().map(|(path, (additions, deletions, _))| LineCount { path, additions, deletions }).collect();
        files.extend(untracked.iter().cloned());
        files.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(files)
    };
    if let Some((name, commit)) = branch_base(&root) {
        let files = against(&commit)?;
        if !files.is_empty() {
            return Ok(LineCounts { base: Some(name), files });
        }
    }
    let head = if has_head(&root) { "HEAD" } else { EMPTY_TREE_SHA };
    Ok(LineCounts { base: None, files: against(head)? })
}

/// The branch the checked out one came from and the commit where they part; none on the default branch itself.
fn branch_base(root: &Path) -> Option<(String, String)> {
    let branch = current_branch_name(root).ok().filter(|branch| !branch.is_empty())?;
    let read = |args: &[&str]| guarded_git(root, args).ok().map(|text| text.trim().to_string()).filter(|text| !text.is_empty());
    let short = |reference: &str| reference.strip_prefix("origin/").unwrap_or(reference).to_string();
    let reference = Worktree::of(root)
        .ok()
        .map(|worktree| worktree.start_from)
        .filter(|start| !start.is_empty())
        .or_else(|| read(&["symbolic-ref", "--quiet", "--short", "refs/remotes/origin/HEAD"]))
        .or_else(|| ["main", "master"].into_iter().find(|name| read(&["rev-parse", "--verify", "--quiet", &format!("refs/heads/{name}")]).is_some()).map(ToString::to_string))?;
    let name = short(&reference);
    if name == branch {
        return None;
    }
    Some((name, workspace::merge_base(root, &reference).ok()?))
}

fn parse_numstat_z(raw: &str) -> HashMap<String, (u32, u32, bool)> {
    let mut map = HashMap::new();
    let records: Vec<&str> = raw.split('\0').collect();
    let mut i = 0;
    while i < records.len() {
        let record = records[i];
        i += 1;
        if record.is_empty() {
            continue;
        }
        let mut parts = record.splitn(3, '\t');
        let (Some(add), Some(del), Some(rest)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let path = if rest.is_empty() {
            // Rename format in `git diff --numstat -z`: empty path, followed by old_path\0new_path\0.
            let _old = records.get(i).copied().unwrap_or_default();
            let new = records.get(i + 1).copied().unwrap_or_default();
            i += 2;
            new
        } else {
            rest
        };
        if path.is_empty() {
            continue;
        }
        let binary = add == "-" || del == "-";
        let added = add.parse::<u32>().unwrap_or(0);
        let deleted = del.parse::<u32>().unwrap_or(0);
        map.insert(path.to_string(), (added, deleted, binary));
    }
    map
}

/// Stages or unstages all changes of `path` inside `dir`, handling unborn HEAD safely.
pub fn stage_file(dir: &Path, path: &str, staged: bool) -> Result<(), String> {
    validate_repo_relative_path(path)?;
    if staged {
        guarded_git(dir, &["add", "--all", "--", path]).map(drop)
    } else if has_head(dir) {
        guarded_git(dir, &["restore", "--staged", "--", path]).map(drop)
    } else {
        guarded_git(dir, &["rm", "--cached", "--quiet", "--", path]).map(drop)
    }
}

/// Stages or unstages all files inside `dir` (excluding ADE's watch canary).
pub fn stage_all(dir: &Path, staged: bool) -> Result<(), String> {
    if staged {
        let paths: Vec<String> = file_statuses(dir)?.into_iter().filter(|f| !f.conflicted).map(|f| f.path).collect();
        if paths.is_empty() {
            return Ok(());
        }
        let mut args = vec!["add", "--all", "--"];
        args.extend(paths.iter().map(String::as_str));
        guarded_git(dir, &args).map(drop)
    } else if has_head(dir) {
        guarded_git(dir, &["reset", "HEAD", "--"]).map(drop)
    } else {
        guarded_git(dir, &["rm", "-r", "--cached", "--quiet", "--ignore-unmatch", "."]).map(drop)
    }
}

/// Discards working-tree changes for a single file (or deletes it if untracked), guarding against path traversal.
pub fn discard_file(dir: &Path, path: &str, untracked: bool) -> Result<(), String> {
    let rel = validate_repo_relative_path(path)?;
    if untracked {
        let full = dir.join(&rel);
        if full.is_dir() {
            std::fs::remove_dir_all(&full).map_err(|error| format!("Cannot remove untracked directory '{path}': {error}"))?;
        } else if full.exists() {
            std::fs::remove_file(&full).map_err(|error| format!("Cannot remove untracked file '{path}': {error}"))?;
        }
        return Ok(());
    }
    guarded_git(dir, &["restore", "--worktree", "--", path]).map(drop)
}

/// Lists up to `limit` (capped at 100) newest local commits in `dir`. Returns an empty list on unborn HEAD.
pub fn recent_commits(dir: &Path, limit: usize) -> Result<Vec<CommitSummary>, String> {
    if !has_head(dir) {
        return Ok(Vec::new());
    }
    let capped = limit.clamp(1, MAX_COMMITS);
    let max_arg = format!("-n{capped}");
    let out = guarded_git(dir, &["log", &max_arg, "--format=%H%x1f%h%x1f%s%x1f%an%x1f%aI"])?;
    let mut commits = Vec::new();
    for line in out.lines().filter(|line| !line.is_empty()) {
        let mut cols = line.split('\x1f');
        let (Some(sha), Some(short_sha), Some(subject), Some(author), Some(committed_at)) = (cols.next(), cols.next(), cols.next(), cols.next(), cols.next()) else {
            continue;
        };
        commits.push(CommitSummary { sha: sha.into(), short_sha: short_sha.into(), subject: subject.into(), author: author.into(), committed_at: committed_at.into() });
    }
    Ok(commits)
}

/// The two sides of the selected diff, never an unbounded or external file.
pub struct ImagePair {
    pub before: Option<Vec<u8>>,
    pub after: Option<Vec<u8>>,
}

const IMAGE_LIMIT: u64 = 10 * 1024 * 1024;

fn image_blob(dir: &Path, spec: &str) -> Result<Option<Vec<u8>>, String> {
    let Ok(oid) = git(dir, &["rev-parse", "--verify", "--end-of-options", spec]) else { return Ok(None) };
    let size = git(dir, &["cat-file", "-s", &oid])?.parse::<u64>().map_err(|_| "Invalid image size.")?;
    if size > IMAGE_LIMIT {
        return Err("This image exceeds the 10 MiB preview limit.".into());
    }
    let output = git_raw(dir, &["cat-file", "blob", &oid])?;
    if !output.status.success() {
        return Err("Cannot read the selected image.".into());
    }
    Ok(Some(output.stdout))
}

fn working_image(dir: &Path, rel: &Path) -> Result<Option<Vec<u8>>, String> {
    use std::io::Read as _;
    let path = dir.join(rel);
    let meta = match path.symlink_metadata() {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    if !meta.is_file() || crate::workspace::canonicalize(&path).map_err(|e| e.to_string())? != path {
        return Err("The image must be a regular file in this checkout.".into());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path).and_then(|f| f.take(IMAGE_LIMIT + 1).read_to_end(&mut bytes)).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > IMAGE_LIMIT {
        return Err("This image exceeds the 10 MiB preview limit.".into());
    }
    Ok(Some(bytes))
}

/// `before_path` differs from `path` for a renamed file.
pub fn review_image(dir: &Path, scope: &DiffScope, path: &str, before_path: &str) -> Result<ImagePair, String> {
    let rel = validate_repo_relative_path(path)?;
    for (name, rel) in [(path, &rel), (before_path, &validate_repo_relative_path(before_path)?)] {
        if crate::prompt::image_mime(name).is_none() || rel.components().any(|c| c.as_os_str().eq_ignore_ascii_case(".git")) {
            return Err("Select a supported raster image.".into());
        }
    }
    let dir = crate::workspace::canonicalize(PathBuf::from(git(dir, &["rev-parse", "--show-toplevel"])?)).map_err(|e| e.to_string())?;
    let blob = |revision: &str| image_blob(&dir, &format!("{revision}:{path}"));
    let old = |revision: &str| image_blob(&dir, &format!("{revision}:{before_path}"));
    let (before, after) = match scope {
        DiffScope::Staged => (old("HEAD")?, blob("")?),
        DiffScope::Unstaged => (old("")?, working_image(&dir, &rel)?),
        DiffScope::Commit { sha } => {
            validate_revision(sha)?;
            let id = git(&dir, &["rev-parse", "--verify", "--end-of-options", &format!("{sha}^{{commit}}")])?;
            (old(&format!("{id}^1"))?, blob(&id)?)
        }
        _ => {
            let base = match scope {
                DiffScope::Uncommitted => "HEAD".to_owned(),
                DiffScope::Branch { against: Some(reference) } => workspace::merge_base(&dir, reference)?,
                _ => Worktree::of(&dir).map(|w| w.base).unwrap_or_else(|_| "HEAD".into()),
            };
            (old(&base)?, working_image(&dir, &rel)?)
        }
    };
    Ok(ImagePair { before, after })
}

#[cfg(test)]
#[test]
fn review_image_distinguishes_the_index_disk_and_commits() {
    use crate::workspace::test_support;
    let repo = test_support::repo("review-image-scope");
    let file = repo.join("sample.png");
    std::fs::write(&file, b"first").unwrap();
    test_support::commit_all(&repo, "add");
    std::fs::write(&file, b"second").unwrap();
    test_support::commit_all(&repo, "edit");
    std::fs::write(&file, b"index").unwrap();
    git(&repo, &["add", "sample.png"]).unwrap();
    std::fs::write(&file, b"disk").unwrap();
    for (scope, left, right) in
        [(DiffScope::Staged, "second", "index"), (DiffScope::Unstaged, "index", "disk"), (DiffScope::Uncommitted, "second", "disk"), (DiffScope::Commit { sha: "HEAD".into() }, "first", "second")]
    {
        let sides = review_image(&repo, &scope, "sample.png", "sample.png").unwrap();
        assert_eq!(sides.before.unwrap(), left.as_bytes());
        assert_eq!(sides.after.unwrap(), right.as_bytes());
    }
    std::fs::remove_file(&file).unwrap();
    assert!(review_image(&repo, &DiffScope::Unstaged, "sample.png", "sample.png").unwrap().after.is_none());
    assert!(review_image(&repo, &DiffScope::Unstaged, "../other.png", "../other.png").is_err());
    assert!(review_image(&repo, &DiffScope::Uncommitted, "sample.png", "../other.png").is_err());
    let renamed = review_image(&repo, &DiffScope::Uncommitted, "moved.png", "sample.png").unwrap();
    assert!(renamed.before.is_some() && renamed.after.is_none());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(repo.join("README.md"), file).unwrap();
        assert!(review_image(&repo, &DiffScope::Unstaged, "sample.png", "sample.png").is_err());
    }
    std::fs::remove_dir_all(repo).unwrap();
}

/// Builds a complete `ReviewSnapshot` for `dir` under `scope`, respecting `/changes` vs `/git`.
pub fn snapshot(dir: &Path, scope: &DiffScope, records: &[Record], ignore_whitespace: bool) -> Result<ReviewSnapshot, String> {
    let repo_root_path = workspace::repo_of(dir)?;
    let checkout_canon = crate::workspace::canonicalize(dir).map_err(|error| format!("Cannot resolve {}: {error}", dir.display()))?;
    let unborn_head = !has_head(&checkout_canon);
    let (branch, detached, start_from, default_base) = if unborn_head {
        (current_branch_name(&checkout_canon).unwrap_or_default(), false, String::new(), String::new())
    } else {
        match Worktree::of(&checkout_canon) {
            Ok(wt) => {
                let detached = wt.branch.is_empty();
                (wt.branch, detached, wt.start_from, wt.base)
            }
            Err(_) => (current_branch_name(&checkout_canon).unwrap_or_default(), is_detached(&checkout_canon), String::new(), "HEAD".into()),
        }
    };
    let protected_branch = !branch.is_empty() && workspace::protected(&branch);
    let refs = workspace::start_points(&repo_root_path).unwrap_or_default();
    let files = file_statuses(&checkout_canon)?;
    let conflicts: Vec<String> = files.iter().filter(|f| f.conflicted).map(|f| f.path.clone()).collect();
    let commits = recent_commits(&checkout_canon, MAX_COMMITS).unwrap_or_default();

    let buckets = extract_turn_buckets(records, &checkout_canon);
    let turns: Vec<TurnSummary> = buckets.iter().map(|b| b.summary.clone()).collect();

    let (mut patch, omitted, agent_lines_raw, authored_files, selected_turn, base_ref) = match scope {
        DiffScope::Turn { turn_index } => {
            let chosen_idx = match turn_index {
                Some(idx) => buckets.get(*idx as usize).map(|_| *idx),
                None => buckets.iter().rposition(|b| !b.summary.files.is_empty()).or_else(|| buckets.len().checked_sub(1)).map(|i| i as u32),
            };
            if let Some(idx) = chosen_idx
                && let Some(bucket) = buckets.get(idx as usize)
            {
                let authored = bucket.summary.files.clone();
                let base = if unborn_head { EMPTY_TREE_SHA.to_string() } else { default_base.clone() };
                let (patch, omitted) = diff_for_paths(&checkout_canon, &base, &authored, ignore_whitespace)?;
                let marks = review::agent_lines_for(&bucket.wrote_records, &checkout_canon);
                (patch, omitted, marks, authored, Some(idx), base)
            } else {
                (String::new(), 0, HashMap::new(), Vec::new(), None, default_base.clone())
            }
        }
        DiffScope::Session => {
            let mut authored_set: BTreeSet<String> = BTreeSet::new();
            let mut all_wrote: Vec<Record> = Vec::new();
            for bucket in &buckets {
                for file in &bucket.summary.files {
                    authored_set.insert(file.clone());
                }
                all_wrote.extend(bucket.wrote_records.iter().cloned());
            }
            let authored: Vec<String> = authored_set.into_iter().collect();
            let base = if unborn_head { EMPTY_TREE_SHA.to_string() } else { default_base.clone() };
            let (patch, omitted) = diff_for_paths(&checkout_canon, &base, &authored, ignore_whitespace)?;
            let marks = review::agent_lines_for(&all_wrote, &checkout_canon);
            (patch, omitted, marks, authored, None, base)
        }
        DiffScope::Unstaged => {
            let mut patch = diff_with_options(&checkout_canon, &[], ignore_whitespace)?;
            let omitted = append_untracked_diffs(&checkout_canon, &mut patch, None)?;
            (patch, omitted, HashMap::new(), Vec::new(), None, "INDEX".into())
        }
        DiffScope::Staged => {
            let patch = if unborn_head {
                diff_with_options(&checkout_canon, &["--cached", EMPTY_TREE_SHA, "--"], ignore_whitespace)?
            } else {
                diff_with_options(&checkout_canon, &["--cached", "--"], ignore_whitespace)?
            };
            (patch, 0, HashMap::new(), Vec::new(), None, if unborn_head { "EMPTY".into() } else { "HEAD".into() })
        }
        DiffScope::Uncommitted => {
            let base = if unborn_head { EMPTY_TREE_SHA } else { "HEAD" };
            let mut patch = diff_with_options(&checkout_canon, &[base, "--"], ignore_whitespace)?;
            let omitted = append_untracked_diffs(&checkout_canon, &mut patch, None)?;
            let all_wrote: Vec<Record> = buckets.iter().flat_map(|b| b.wrote_records.iter().cloned()).collect();
            let marks = review::agent_lines_for(&all_wrote, &checkout_canon);
            (patch, omitted, marks, Vec::new(), None, base.into())
        }
        DiffScope::Branch { against } => {
            let base = if unborn_head {
                EMPTY_TREE_SHA.to_string()
            } else if let Some(reference) = against {
                workspace::merge_base(&checkout_canon, reference)?
            } else {
                default_base.clone()
            };
            let mut patch = diff_with_options(&checkout_canon, &[&base, "--"], ignore_whitespace)?;
            let omitted = append_untracked_diffs(&checkout_canon, &mut patch, None)?;
            let all_wrote: Vec<Record> = buckets.iter().flat_map(|b| b.wrote_records.iter().cloned()).collect();
            let marks = review::agent_lines_for(&all_wrote, &checkout_canon);
            (patch, omitted, marks, Vec::new(), None, against.clone().unwrap_or(base))
        }
        DiffScope::Commit { sha } => {
            validate_revision(sha)?;
            let mut args = vec![
                "-c",
                "core.quotePath=false",
                "-c",
                "core.fsmonitor=false",
                "show",
                "--format=",
                "--patch",
                "--no-color",
                "--no-ext-diff",
                "--no-textconv",
                "--no-relative",
                "--src-prefix=a/",
                "--dst-prefix=b/",
            ];
            if ignore_whitespace {
                args.push("-w");
            }
            args.push(sha);
            let output = git_raw(&checkout_canon, &args)?;
            if !output.status.success() {
                return Err(format!("Cannot read commit '{sha}': {}", String::from_utf8_lossy(&output.stderr).trim()));
            }
            let patch = String::from_utf8_lossy(&output.stdout).into_owned();
            (patch, 0, HashMap::new(), Vec::new(), None, sha.clone())
        }
    };

    let truncated = review::cut_patch(&mut patch)?;
    let agent_lines = agent_lines_raw.into_iter().map(|(k, v)| (k, v.into_iter().map(|n| n as u32).collect())).collect();

    Ok(ReviewSnapshot {
        mode: scope.mode(),
        scope: scope.clone(),
        repo_root: repo_root_path.to_string_lossy().into_owned(),
        checkout_path: workspace::plain_path(checkout_canon).to_string_lossy().into_owned(),
        branch,
        detached,
        protected_branch,
        unborn_head,
        start_from,
        base_ref,
        refs,
        patch,
        truncated,
        omitted: omitted as u32,
        files,
        conflicts,
        agent_lines,
        authored_files,
        turns,
        selected_turn,
        commits,
    })
}

/// Commits changes in `dir` with branch, conflict, and confirmation guards, preserving user state on failure.
pub fn commit_changes(dir: &Path, req: &CommitRequest) -> Result<CommitOutcome, Box<CommitError>> {
    let preserved_default = "Your commit message and staged changes were preserved.".to_string();
    let message = req.message.trim();
    if message.is_empty() {
        return Err(Box::new(CommitError {
            kind: CommitErrorKind::EmptyMessage,
            message: "Write a commit message before committing.".into(),
            detail: String::new(),
            preserved: "Your staged and unstaged changes were not modified.".into(),
            recovery_hint: "Enter a short summary line describing your changes, then try committing again.".into(),
            current_branch: None,
            conflicted_files: Vec::new(),
        }));
    }

    let statuses = file_statuses(dir).map_err(|err| CommitError {
        kind: CommitErrorKind::GitFailed,
        message: "Could not read repository status before committing.".into(),
        detail: err,
        preserved: preserved_default.clone(),
        recovery_hint: "Refresh the diff panel and check git status.".into(),
        current_branch: None,
        conflicted_files: Vec::new(),
    })?;

    let conflicts: Vec<String> = statuses.iter().filter(|f| f.conflicted).map(|f| f.path.clone()).collect();
    if !conflicts.is_empty() {
        return Err(Box::new(CommitError {
            kind: CommitErrorKind::UnresolvedConflicts,
            message: format!("Resolve {} conflicted file(s) before committing.", conflicts.len()),
            detail: conflicts.join("\n"),
            preserved: preserved_default,
            recovery_hint: "Resolve the merge conflicts, stage the resolved files, then retry committing.".into(),
            current_branch: current_branch_name(dir).ok(),
            conflicted_files: conflicts,
        }));
    }

    let detached = is_detached(dir);
    let current_branch = if detached { String::new() } else { current_branch_name(dir).unwrap_or_default() };

    if let Some(expected) = req.expected_branch.as_deref()
        && expected != current_branch
    {
        let shown = if current_branch.is_empty() { "detached HEAD".to_string() } else { current_branch.clone() };
        return Err(Box::new(CommitError {
            kind: CommitErrorKind::BranchMismatch,
            message: format!("Branch changed from '{expected}' to '{shown}'."),
            detail: format!("Expected branch '{expected}', found '{shown}'."),
            preserved: preserved_default,
            recovery_hint: format!("Refresh to review changes on '{shown}', then confirm committing there."),
            current_branch: Some(current_branch),
            conflicted_files: Vec::new(),
        }));
    }

    if detached && !req.allow_detached_head {
        return Err(Box::new(CommitError {
            kind: CommitErrorKind::DetachedHeadConfirmationRequired,
            message: "Repository is on a detached HEAD. Confirm committing without a branch.".into(),
            detail: "Commits made on a detached HEAD do not advance any branch.".into(),
            preserved: preserved_default,
            recovery_hint: "Confirm committing on detached HEAD, or create/switch to a branch first.".into(),
            current_branch: Some(String::new()),
            conflicted_files: Vec::new(),
        }));
    }

    if !detached && !current_branch.is_empty() && workspace::protected(&current_branch) && !req.allow_protected_branch {
        return Err(Box::new(CommitError {
            kind: CommitErrorKind::ProtectedBranchConfirmationRequired,
            message: format!("Confirm committing directly to protected branch '{current_branch}'."),
            detail: format!("'{current_branch}' is a default/protected branch."),
            preserved: preserved_default,
            recovery_hint: format!("Confirm the commit on '{current_branch}', or switch to a feature branch."),
            current_branch: Some(current_branch),
            conflicted_files: Vec::new(),
        }));
    }

    let files_to_commit: u32 = match &req.mode {
        CommitMode::Staged => statuses.iter().filter(|f| f.staged).count() as u32,
        CommitMode::All => statuses.len() as u32,
        CommitMode::Paths { paths } => {
            if paths.is_empty() {
                0
            } else {
                for p in paths {
                    validate_repo_relative_path(p).map_err(|detail| CommitError {
                        kind: CommitErrorKind::GitFailed,
                        message: format!("Invalid file path '{p}'."),
                        detail,
                        preserved: preserved_default.clone(),
                        recovery_hint: "Deselect invalid paths and retry.".into(),
                        current_branch: Some(current_branch.clone()),
                        conflicted_files: Vec::new(),
                    })?;
                }
                paths.len() as u32
            }
        }
    };

    if files_to_commit == 0 {
        let msg = match req.mode {
            CommitMode::Staged => "No staged changes to commit. Stage files or hunks, or choose Commit all.",
            CommitMode::All => "Working tree is clean. There are no changes to commit.",
            CommitMode::Paths { .. } => "Select at least one changed file to commit.",
        };
        return Err(Box::new(CommitError {
            kind: CommitErrorKind::NothingToCommit,
            message: msg.into(),
            detail: String::new(),
            preserved: "Your commit message was preserved.".into(),
            recovery_hint: "Stage at least one file or hunk, then try committing again.".into(),
            current_branch: Some(current_branch),
            conflicted_files: Vec::new(),
        }));
    }

    match &req.mode {
        CommitMode::Staged => {}
        CommitMode::All => {
            if let Err(err) = stage_all(dir, true) {
                return Err(classify_git_commit_error(&err, current_branch).into());
            }
        }
        CommitMode::Paths { paths } => {
            let mut add_args = vec!["add", "--all", "--"];
            add_args.extend(paths.iter().map(String::as_str));
            if let Err(err) = guarded_git(dir, &add_args) {
                return Err(classify_git_commit_error(&err, current_branch).into());
            }
        }
    }

    let mut command = workspace::pull_request::git_in(dir);
    command.args(["-c", "core.quotePath=false", "-c", "core.fsmonitor=false", "--literal-pathspecs", "commit", "--message", message]);
    if let CommitMode::Paths { paths } = &req.mode {
        command.arg("--only");
        command.arg("--");
        command.args(paths);
    }

    let output = workspace::run(command, None, GIT_TIMEOUT).map_err(|err| classify_git_commit_error(&err, current_branch.clone()))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let combined = match (stderr.is_empty(), stdout.is_empty()) {
            (false, false) => format!("{stderr}\n{stdout}"),
            (false, true) => stderr,
            (true, false) => stdout,
            (true, true) => format!("git commit exited with {}", output.status),
        };
        return Err(classify_git_commit_error(&combined, current_branch).into());
    }

    let sha = guarded_git(dir, &["rev-parse", "HEAD"]).unwrap_or_default().trim().to_string();
    let short_sha = guarded_git(dir, &["rev-parse", "--short", "HEAD"]).unwrap_or_default().trim().to_string();
    let subject = message.lines().next().unwrap_or_default().trim().to_string();

    let note = workspace::pull_request::skipped_hooks(dir, COMMIT_HOOKS).unwrap_or_default().to_string();

    Ok(CommitOutcome { sha, short_sha, subject, branch: current_branch, files_committed: files_to_commit, note })
}

fn classify_git_commit_error(detail: &str, current_branch: String) -> CommitError {
    let lower = detail.to_ascii_lowercase();
    let preserved = "Your commit message and staged changes were preserved.".to_string();
    if lower.contains("index.lock") || lower.contains("unable to create") && lower.contains(".lock") {
        return CommitError {
            kind: CommitErrorKind::IndexLocked,
            message: "Git index is locked by another process.".into(),
            detail: detail.to_string(),
            preserved,
            recovery_hint: "Wait for any running git command to finish (or remove a stale .git/index.lock) and retry.".into(),
            current_branch: Some(current_branch),
            conflicted_files: Vec::new(),
        };
    }
    if lower.contains("hook") || lower.contains("pre-commit") || lower.contains("commit-msg") || lower.contains("husky") || lower.contains("lefthook") {
        return CommitError {
            kind: CommitErrorKind::HookFailed,
            message: "Commit rejected by a Git hook.".into(),
            detail: detail.to_string(),
            preserved,
            recovery_hint: "Fix the issues reported by the hook below, re-stage any edits, and retry the commit.".into(),
            current_branch: Some(current_branch),
            conflicted_files: Vec::new(),
        };
    }
    if lower.contains("nothing to commit") || lower.contains("no changes added to commit") {
        return CommitError {
            kind: CommitErrorKind::NothingToCommit,
            message: "Nothing to commit.".into(),
            detail: detail.to_string(),
            preserved: "Your commit message was preserved.".into(),
            recovery_hint: "Stage at least one file or hunk and try again.".into(),
            current_branch: Some(current_branch),
            conflicted_files: Vec::new(),
        };
    }
    CommitError {
        kind: CommitErrorKind::GitFailed,
        message: "Git commit failed.".into(),
        detail: detail.to_string(),
        preserved,
        recovery_hint: "Review the Git error output below, fix the issue, and retry the commit.".into(),
        current_branch: Some(current_branch),
        conflicted_files: Vec::new(),
    }
}

fn validate_revision(rev: &str) -> Result<(), String> {
    let trimmed = rev.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') || trimmed.contains('\0') {
        return Err(format!("Invalid git revision '{rev}'."));
    }
    Ok(())
}

fn diff_for_paths(dir: &Path, base: &str, paths: &[String], ignore_whitespace: bool) -> Result<(String, usize), String> {
    if paths.is_empty() {
        return Ok((String::new(), 0));
    }
    let mut args: Vec<&str> = vec![base, "--"];
    for path in paths {
        args.push(path.as_str());
    }
    let mut patch = diff_with_options(dir, &args, ignore_whitespace)?;
    let filter: HashSet<&str> = paths.iter().map(String::as_str).collect();
    let omitted = append_untracked_diffs(dir, &mut patch, Some(&filter))?;
    Ok((patch, omitted))
}

fn append_untracked_diffs(dir: &Path, patch: &mut String, only: Option<&HashSet<&str>>) -> Result<usize, String> {
    let untracked = guarded_git(dir, &["ls-files", "-z", "--others", "--exclude-standard"])?;
    let mut omitted = 0;
    for (ix, name) in untracked.split('\0').filter(|name| !name.is_empty() && *name != crate::files::CANARY && only.is_none_or(|allowed| allowed.contains(*name))).enumerate() {
        let room = PATCH_LIMIT.saturating_sub(patch.len()) as u64;
        if ix >= UNTRACKED_LIMIT || std::fs::metadata(dir.join(name)).is_ok_and(|meta| meta.len() > room) {
            omitted += 1;
            continue;
        }
        patch.push_str(&diff_with_options(dir, &["--no-index", "--", "/dev/null", name], false)?);
    }
    Ok(omitted)
}

fn diff_with_options(dir: &Path, args: &[&str], ignore_whitespace: bool) -> Result<String, String> {
    let mut command = vec![
        "-c",
        "core.quotePath=false",
        "-c",
        "core.fsmonitor=false",
        "--literal-pathspecs",
        "diff",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--no-relative",
        "--src-prefix=a/",
        "--dst-prefix=b/",
    ];
    if ignore_whitespace {
        command.push("-w");
    }
    command.extend(args);
    let output = git_raw(dir, &command)?;
    if !matches!(output.status.code(), Some(0 | 1)) {
        return Err(format!("git {} failed: {}", command.join(" "), String::from_utf8_lossy(&output.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn guarded_git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let mut full = vec!["-c", "core.quotePath=false", "-c", "core.fsmonitor=false", "--literal-pathspecs"];
    full.extend(args);
    git(dir, &full)
}

fn has_head(dir: &Path) -> bool {
    git_raw(dir, &["rev-parse", "--verify", "--quiet", "HEAD"]).is_ok_and(|output| output.status.success())
}

fn is_detached(dir: &Path) -> bool {
    if !has_head(dir) {
        return false;
    }
    git_raw(dir, &["symbolic-ref", "--quiet", "HEAD"]).is_ok_and(|output| !output.status.success())
}

fn current_branch_name(dir: &Path) -> Result<String, String> {
    let output = git_raw(dir, &["symbolic-ref", "--quiet", "--short", "HEAD"])?;
    if output.status.success() { Ok(String::from_utf8_lossy(&output.stdout).trim().to_string()) } else { Ok(String::new()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::test_support;

    fn make_record(seq: u64, event: Event) -> Record {
        Record { seq, at: seq * 1000, event }
    }

    #[test]
    fn line_counts_cover_the_branch_and_fall_back_to_uncommitted_work() {
        let count = |path: &str, additions, deletions| LineCount { path: path.into(), additions, deletions };
        let repo = test_support::repo("ade-line-counts");
        std::fs::write(repo.join("a.txt"), "one\ntwo\n").unwrap();
        test_support::commit_all(&repo, "add");
        assert_eq!(line_counts(&repo).unwrap(), LineCounts::default());

        // On the default branch: staged, unstaged and untracked lines, each once, seen from a subfolder too.
        std::fs::write(repo.join("a.txt"), "one\nstaged\n").unwrap();
        git(&repo, &["add", "a.txt"]).unwrap();
        std::fs::write(repo.join("a.txt"), "one\nlast\nmore\n").unwrap();
        std::fs::create_dir_all(repo.join("docs")).unwrap();
        std::fs::write(repo.join("docs/new.md"), "x\ny").unwrap();
        let dirty = LineCounts { base: None, files: vec![count("a.txt", 2, 1), count("docs/new.md", 2, 0)] };
        assert_eq!(line_counts(&repo.join("docs")).unwrap(), dirty);

        // On a branch: its commits and the uncommitted work together, against the branch it came from.
        let main = git(&repo, &["branch", "--show-current"]).unwrap();
        git(&repo, &["checkout", "-q", "-b", "topic"]).unwrap();
        assert_eq!(line_counts(&repo).unwrap(), LineCounts { base: Some(main.clone()), files: dirty.files.clone() });
        test_support::commit_all(&repo, "topic");
        std::fs::write(repo.join("b.txt"), "b\n").unwrap();
        let files = vec![count("a.txt", 2, 1), count("b.txt", 1, 0), count("docs/new.md", 2, 0)];
        assert_eq!(line_counts(&repo).unwrap(), LineCounts { base: Some(main), files });
        std::fs::remove_dir_all(repo).unwrap();
    }

    #[test]
    fn turn_diff_excludes_unrelated_files_and_rewound_turns() {
        let repo = test_support::repo("ade-review-turn-scope");
        let worktree = test_support::new_worktree(&repo, "turn-scope");
        let root = crate::workspace::canonicalize(&worktree.path).unwrap();

        let file_a = root.join("a.txt");
        let file_b = root.join("b.txt");
        let unrelated = root.join("pulled.txt");
        std::fs::write(&file_a, "turn one\n").unwrap();
        std::fs::write(&file_b, "turn two\n").unwrap();
        std::fs::write(&unrelated, "from git pull\n").unwrap();

        let records = vec![
            make_record(1, Event::User { text: "First task".into(), attachments: Vec::new() }),
            make_record(2, Event::TurnStart),
            make_record(3, review::wrote(&file_a, "", "turn one\n")),
            make_record(4, Event::TurnEnd { stop_reason: "end_turn".into(), tokens: None }),
            make_record(5, Event::User { text: "Second task".into(), attachments: Vec::new() }),
            make_record(6, Event::TurnStart),
            make_record(7, review::wrote(&file_b, "", "turn two\n")),
            make_record(8, Event::TurnEnd { stop_reason: "end_turn".into(), tokens: None }),
            // A rewound third turn should vanish from turns and session diff.
            make_record(9, Event::User { text: "Rewound task".into(), attachments: Vec::new() }),
            make_record(10, Event::TurnStart),
            make_record(11, review::wrote(&unrelated, "", "from git pull\n")),
            make_record(12, Event::TurnEnd { stop_reason: "end_turn".into(), tokens: None }),
            make_record(13, Event::Rewind { from: 9 }),
        ];

        // Turn 0 (/changes): only a.txt, never b.txt or pulled.txt.
        let turn0 = snapshot(&worktree.path, &DiffScope::Turn { turn_index: Some(0) }, &records, false).unwrap();
        assert_eq!(turn0.mode, ReviewMode::Changes);
        assert_eq!(turn0.turns.len(), 2);
        assert_eq!(turn0.authored_files, vec!["a.txt"]);
        assert!(turn0.patch.contains("a.txt"));
        assert!(!turn0.patch.contains("b.txt"));
        assert!(!turn0.patch.contains("pulled.txt"));
        assert_eq!(turn0.agent_lines.get("a.txt").map(Vec::as_slice), Some(&[1u32][..]));

        // Latest turn (/changes): b.txt only.
        let latest = snapshot(&worktree.path, &DiffScope::Turn { turn_index: None }, &records, false).unwrap();
        assert_eq!(latest.selected_turn, Some(1));
        assert_eq!(latest.authored_files, vec!["b.txt"]);
        assert!(latest.patch.contains("b.txt") && !latest.patch.contains("pulled.txt"));

        // Session (/changes): a.txt + b.txt, still excluding pulled.txt.
        let sess = snapshot(&worktree.path, &DiffScope::Session, &records, false).unwrap();
        assert_eq!(sess.mode, ReviewMode::Changes);
        assert_eq!(sess.authored_files, vec!["a.txt", "b.txt"]);
        assert!(sess.patch.contains("a.txt") && sess.patch.contains("b.txt") && !sess.patch.contains("pulled.txt"));

        // Git uncommitted (/git): includes pulled.txt as well.
        let git_view = snapshot(&worktree.path, &DiffScope::Uncommitted, &records, false).unwrap();
        assert_eq!(git_view.mode, ReviewMode::Git);
        assert!(git_view.patch.contains("pulled.txt"));
    }

    #[test]
    fn staged_unstaged_partial_file_and_unborn_head_work_cleanly() {
        // Fresh unborn repo (no commits yet).
        let unborn = std::env::temp_dir().join(format!("ade-review-unborn-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&unborn);
        std::fs::create_dir_all(&unborn).unwrap();
        git(&unborn, &["init", "-q", "-b", "feature/first"]).unwrap();
        git(&unborn, &["config", "user.name", "Test"]).unwrap();
        git(&unborn, &["config", "user.email", "test@example.invalid"]).unwrap();
        std::fs::write(unborn.join("hello.txt"), "one\ntwo\n").unwrap();

        stage_file(&unborn, "hello.txt", true).unwrap();
        let staged_snap = snapshot(&unborn, &DiffScope::Staged, &[], false).unwrap();
        assert!(staged_snap.unborn_head);
        assert!(staged_snap.patch.contains("+one\n+two"));
        assert!(staged_snap.commits.is_empty());

        // Unstage on unborn HEAD must succeed via `git rm --cached`.
        stage_file(&unborn, "hello.txt", false).unwrap();
        let after = file_statuses(&unborn).unwrap();
        assert_eq!(after.len(), 1);
        assert!(after[0].untracked && !after[0].staged);

        // Partial staging (MM) after initial commit.
        stage_file(&unborn, "hello.txt", true).unwrap();
        let committed = commit_changes(
            &unborn,
            &CommitRequest { message: "Initial commit".into(), mode: CommitMode::Staged, expected_branch: Some("feature/first".into()), allow_protected_branch: false, allow_detached_head: false },
        )
        .unwrap();
        assert_eq!(committed.subject, "Initial commit");
        assert!(!committed.sha.is_empty());

        std::fs::write(unborn.join("hello.txt"), "one\nTWO\n").unwrap();
        stage_file(&unborn, "hello.txt", true).unwrap();
        std::fs::write(unborn.join("hello.txt"), "one\nTWO\nthree\n").unwrap();

        let partial = file_statuses(&unborn).unwrap();
        assert_eq!(partial.len(), 1);
        assert!(partial[0].staged && partial[0].unstaged, "MM file must report both staged and unstaged");
        let _ = std::fs::remove_dir_all(&unborn);
    }

    #[test]
    fn commit_confirmation_guards_and_hook_error_recovery_preserve_state() {
        let repo = test_support::repo("ade-review-commit-guards");
        std::fs::write(repo.join("app.txt"), "v2\n").unwrap();

        // 1. Empty message rejected.
        let empty =
            commit_changes(&repo, &CommitRequest { message: "   ".into(), mode: CommitMode::All, expected_branch: None, allow_protected_branch: true, allow_detached_head: false }).unwrap_err();
        assert_eq!(empty.kind, CommitErrorKind::EmptyMessage);

        // 2. Branch mismatch rejected.
        let mismatch = commit_changes(
            &repo,
            &CommitRequest { message: "feat: test".into(), mode: CommitMode::All, expected_branch: Some("wrong-branch".into()), allow_protected_branch: true, allow_detached_head: false },
        )
        .unwrap_err();
        assert_eq!(mismatch.kind, CommitErrorKind::BranchMismatch);

        // 3. Protected branch (main) requires explicit confirmation.
        let protected_err = commit_changes(
            &repo,
            &CommitRequest { message: "feat: direct".into(), mode: CommitMode::All, expected_branch: Some("main".into()), allow_protected_branch: false, allow_detached_head: false },
        )
        .unwrap_err();
        assert_eq!(protected_err.kind, CommitErrorKind::ProtectedBranchConfirmationRequired);

        // 4. Staged commit with nothing staged rejected cleanly.
        let nothing = commit_changes(
            &repo,
            &CommitRequest { message: "feat: nothing staged".into(), mode: CommitMode::Staged, expected_branch: Some("main".into()), allow_protected_branch: true, allow_detached_head: false },
        )
        .unwrap_err();
        assert_eq!(nothing.kind, CommitErrorKind::NothingToCommit);

        // 5. Failing pre-commit hook preserves staged changes and reports hook output.
        stage_file(&repo, "app.txt", true).unwrap();
        let hook_path = repo.join(".git/hooks/pre-commit");
        std::fs::write(&hook_path, "#!/bin/sh\necho 'pre-commit hook lint error' >&2\nexit 1\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = std::fs::metadata(&hook_path).unwrap().permissions();
            perms.set_mode(0o755);
            std::fs::set_permissions(&hook_path, perms).unwrap();
        }
        let hook_err = commit_changes(
            &repo,
            &CommitRequest { message: "feat: guarded".into(), mode: CommitMode::Staged, expected_branch: Some("main".into()), allow_protected_branch: true, allow_detached_head: false },
        )
        .unwrap_err();
        assert_eq!(hook_err.kind, CommitErrorKind::HookFailed);
        assert!(hook_err.detail.contains("pre-commit hook lint error"), "{:?}", hook_err);
        assert!(hook_err.preserved.contains("preserved"));
        // Staged file is still staged!
        let still_staged = file_statuses(&repo).unwrap();
        assert!(still_staged.iter().any(|f| f.path == "app.txt" && f.staged));

        // Remove failing hook -> retry succeeds and commit appears in recent_commits + Commit scope diff.
        std::fs::remove_file(&hook_path).unwrap();
        let ok = commit_changes(
            &repo,
            &CommitRequest { message: "feat: guarded".into(), mode: CommitMode::Staged, expected_branch: Some("main".into()), allow_protected_branch: true, allow_detached_head: false },
        )
        .unwrap();
        assert_eq!(ok.subject, "feat: guarded");

        let commits = recent_commits(&repo, 10).unwrap();
        assert_eq!(commits[0].sha, ok.sha);
        let commit_diff = snapshot(&repo, &DiffScope::Commit { sha: ok.sha.clone() }, &[], false).unwrap();
        assert!(commit_diff.patch.contains("+v2"));
    }

    #[test]
    fn detached_head_and_merge_conflicts_block_or_require_confirmation() {
        let repo = test_support::repo("ade-review-detached-conflict");
        let head = git(&repo, &["rev-parse", "HEAD"]).unwrap();
        git(&repo, &["checkout", "--detach", head.trim()]).unwrap();
        std::fs::write(repo.join("detached.txt"), "hi\n").unwrap();

        let err =
            commit_changes(&repo, &CommitRequest { message: "detached".into(), mode: CommitMode::All, expected_branch: None, allow_protected_branch: false, allow_detached_head: false }).unwrap_err();
        assert_eq!(err.kind, CommitErrorKind::DetachedHeadConfirmationRequired);

        // Confirmed detached commit succeeds.
        let ok =
            commit_changes(&repo, &CommitRequest { message: "detached ok".into(), mode: CommitMode::All, expected_branch: None, allow_protected_branch: false, allow_detached_head: true }).unwrap();
        assert_eq!(ok.branch, "");
        assert_eq!(ok.subject, "detached ok");

        // Real merge conflict blocks commit with `UnresolvedConflicts` and names the conflicted file.
        git(&repo, &["checkout", "-b", "branch-a"]).unwrap();
        std::fs::write(repo.join("conflict.txt"), "from a\n").unwrap();
        test_support::commit_all(&repo, "a");
        git(&repo, &["checkout", "main"]).unwrap();
        std::fs::write(repo.join("conflict.txt"), "from main\n").unwrap();
        test_support::commit_all(&repo, "main");
        let _ = git_raw(&repo, &["merge", "branch-a"]);
        let conflict_err = commit_changes(
            &repo,
            &CommitRequest { message: "try commit conflict".into(), mode: CommitMode::All, expected_branch: Some("main".into()), allow_protected_branch: true, allow_detached_head: false },
        )
        .unwrap_err();
        assert_eq!(conflict_err.kind, CommitErrorKind::UnresolvedConflicts);
        assert_eq!(conflict_err.conflicted_files, vec!["conflict.txt"]);
    }

    #[test]
    fn a_commit_in_a_pull_requests_worktree_says_that_its_hooks_did_not_run() {
        let pull = test_support::HostilePull::new("pr-commit-note");
        for (worktree, ran, noted) in [(&pull.open, true, false), (&pull.worktree, false, true)] {
            std::fs::write(worktree.path.join("README.md"), "changed").unwrap();
            let request = CommitRequest { message: "Change".into(), mode: CommitMode::All, expected_branch: None, allow_protected_branch: true, allow_detached_head: false };
            let note = commit_changes(&worktree.path, &request).unwrap().note;
            assert_eq!((!pull.ran().is_empty(), note.contains("hooks did not run")), (ran, noted), "{note}");
        }
    }

    #[test]
    fn discover_checkouts_finds_main_linked_worktree_and_nested_repo() {
        let repo = test_support::repo("ade-review-discover");
        let wt = test_support::new_worktree(&repo, "linked");
        let nested = repo.join("packages/subrepo");
        std::fs::create_dir_all(&nested).unwrap();
        git(&nested, &["init", "-q", "-b", "main"]).unwrap();
        std::fs::write(nested.join("sub.txt"), "nested\n").unwrap();

        let found = discover_checkouts(&repo);
        let paths: Vec<String> = found.iter().map(|c| c.path.clone()).collect();
        let wt_canon = crate::workspace::canonicalize(&wt.path).unwrap().to_string_lossy().into_owned();
        let nested_canon = crate::workspace::canonicalize(&nested).unwrap().to_string_lossy().into_owned();
        assert!(paths.contains(&wt_canon), "linked worktree missing: {paths:?}");
        assert!(paths.contains(&nested_canon), "nested repo missing: {paths:?}");
        assert!(found.iter().any(|c| c.path == nested_canon && c.changed_count == 1));
    }

    #[test]
    fn discard_file_rejects_path_traversal() {
        let repo = test_support::repo("ade-review-traversal");
        let err = discard_file(&repo, "../outside.txt", true).unwrap_err();
        assert!(err.contains("escapes the repository root"));
    }
}
