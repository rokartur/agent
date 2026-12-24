//! Unified git patch parsing and hunk-level stage, unstage, and discard operations.

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::workspace;

const APPLY_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum FileChangeKind {
    Added,
    Deleted,
    Modified,
    Renamed,
    Conflicted,
    Untracked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum HunkAction {
    Stage,
    Unstage,
    Discard,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ParsedHunk {
    pub index: u32,
    pub header: String,
    pub old_start: u32,
    pub old_lines: u32,
    pub new_start: u32,
    pub new_lines: u32,
    pub body: String,
    pub added: u32,
    pub removed: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct FilePatch {
    pub header: String,
    pub old_path: String,
    pub new_path: String,
    pub status: FileChangeKind,
    pub binary: bool,
    pub hunks: Vec<ParsedHunk>,
}

/// Parses a `git diff` output into per-file patches and hunks.
///
/// Splits strictly on `diff --git ` lines at column 0 so file lines that resemble patch headers (such as SQL `-- `
/// or `--- ` comments inside a hunk) never split a file or corrupt its anchor.
pub fn parse_git_patch(patch: &str) -> Vec<FilePatch> {
    if patch.is_empty() {
        return Vec::new();
    }
    let mut sections: Vec<&str> = Vec::new();
    let mut start = 0;
    let bytes = patch.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let line_start = i;
        while i < bytes.len() && bytes[i] != b'\n' {
            i += 1;
        }
        let line_end = i;
        if i < bytes.len() && bytes[i] == b'\n' {
            i += 1;
        }
        let line = &patch[line_start..line_end];
        if line.starts_with("diff --git ") && line_start > start {
            sections.push(&patch[start..line_start]);
            start = line_start;
        }
    }
    if start < patch.len() {
        sections.push(&patch[start..]);
    }
    sections.into_iter().filter_map(parse_file_section).collect()
}

fn parse_file_section(section: &str) -> Option<FilePatch> {
    let mut header_lines: Vec<&str> = Vec::new();
    let mut hunks: Vec<ParsedHunk> = Vec::new();
    let mut old_path = String::new();
    let mut new_path = String::new();
    let mut status = FileChangeKind::Modified;
    let mut binary = false;

    let mut current_header: Option<String> = None;
    let mut current_coords: (u32, u32, u32, u32) = (0, 0, 0, 0);
    let mut current_lines: Vec<&str> = Vec::new();
    let mut current_added: u32 = 0;
    let mut current_removed: u32 = 0;

    let flush_hunk =
        |hunks: &mut Vec<ParsedHunk>, current_header: &mut Option<String>, current_coords: (u32, u32, u32, u32), current_lines: &mut Vec<&str>, current_added: &mut u32, current_removed: &mut u32| {
            if let Some(header) = current_header.take() {
                let mut body = String::new();
                body.push_str(&header);
                body.push('\n');
                for line in current_lines.drain(..) {
                    body.push_str(line);
                    body.push('\n');
                }
                let (old_start, old_lines, new_start, new_lines) = current_coords;
                hunks.push(ParsedHunk { index: hunks.len() as u32, header, old_start, old_lines, new_start, new_lines, body, added: *current_added, removed: *current_removed });
                *current_added = 0;
                *current_removed = 0;
            }
        };

    for raw_line in section.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if current_header.is_none() {
            if let Some(coords) = parse_hunk_header(line) {
                current_header = Some(line.to_string());
                current_coords = coords;
                continue;
            }
            if !line.is_empty() || !header_lines.is_empty() {
                header_lines.push(line);
            }
            if let Some(rest) = line.strip_prefix("diff --git ")
                && let Some((a, b)) = parse_diff_git_paths(rest)
            {
                if old_path.is_empty() {
                    old_path = a;
                }
                if new_path.is_empty() {
                    new_path = b;
                }
            } else if line.starts_with("new file mode ") {
                status = FileChangeKind::Added;
            } else if line.starts_with("deleted file mode ") {
                status = FileChangeKind::Deleted;
            } else if let Some(from) = line.strip_prefix("rename from ") {
                old_path = from.to_string();
                status = FileChangeKind::Renamed;
            } else if let Some(to) = line.strip_prefix("rename to ") {
                new_path = to.to_string();
                status = FileChangeKind::Renamed;
            } else if line.starts_with("Binary files ") || line == "GIT binary patch" {
                binary = true;
            } else if let Some(path) = line.strip_prefix("--- ") {
                if path == "/dev/null" {
                    status = FileChangeKind::Added;
                } else {
                    old_path = path.strip_prefix("a/").unwrap_or(path).to_string();
                }
            } else if let Some(path) = line.strip_prefix("+++ ") {
                if path == "/dev/null" {
                    status = FileChangeKind::Deleted;
                } else {
                    new_path = path.strip_prefix("b/").unwrap_or(path).to_string();
                }
            }
        } else if let Some(coords) = parse_hunk_header(line) {
            flush_hunk(&mut hunks, &mut current_header, current_coords, &mut current_lines, &mut current_added, &mut current_removed);
            current_header = Some(line.to_string());
            current_coords = coords;
        } else {
            // Trailing empty string after final '\n' of section is not a hunk line.
            if line.is_empty() && raw_line.is_empty() {
                continue;
            }
            if line.starts_with('+') {
                current_added += 1;
            } else if line.starts_with('-') {
                current_removed += 1;
            }
            current_lines.push(line);
        }
    }
    flush_hunk(&mut hunks, &mut current_header, current_coords, &mut current_lines, &mut current_added, &mut current_removed);

    while header_lines.last().is_some_and(|line| line.is_empty()) {
        header_lines.pop();
    }
    let effective_path = if !new_path.is_empty() { new_path.clone() } else { old_path.clone() };
    if effective_path.is_empty() {
        return None;
    }
    if old_path.is_empty() {
        old_path = effective_path.clone();
    }
    if new_path.is_empty() {
        new_path = effective_path;
    }
    let header = if header_lines.is_empty() { String::new() } else { format!("{}\n", header_lines.join("\n")) };
    Some(FilePatch { header, old_path, new_path, status, binary, hunks })
}

fn parse_diff_git_paths(rest: &str) -> Option<(String, String)> {
    let rest = rest.strip_prefix("a/")?;
    let (old, new) = rest.split_once(" b/")?;
    Some((old.to_string(), new.to_string()))
}

fn parse_hunk_header(line: &str) -> Option<(u32, u32, u32, u32)> {
    let rest = line.strip_prefix("@@ -")?;
    let (ranges, _) = rest.split_once(" @@")?;
    let (old_part, new_part) = ranges.split_once(" +")?;
    let parse_range =
        |part: &str| -> Option<(u32, u32)> { if let Some((start, count)) = part.split_once(',') { Some((start.parse().ok()?, count.parse().ok()?)) } else { Some((part.parse().ok()?, 1)) } };
    let (old_start, old_lines) = parse_range(old_part)?;
    let (new_start, new_lines) = parse_range(new_part)?;
    Some((old_start, old_lines, new_start, new_lines))
}

/// Builds a standalone unified patch containing only `file.hunks[hunk_index]`, suitable for `git apply`.
pub fn build_single_hunk_patch(file: &FilePatch, hunk_index: usize) -> Result<String, String> {
    if file.binary {
        return Err(format!("Cannot apply a single hunk to binary file '{}'. Stage or discard the whole file instead.", file.new_path));
    }
    let hunk = file.hunks.get(hunk_index).ok_or_else(|| format!("Hunk #{hunk_index} does not exist in '{}'. Refresh the diff and try again.", file.new_path))?;
    let mut patch = String::with_capacity(file.header.len() + hunk.body.len() + 32);
    if file.header.contains("--- ") && file.header.contains("+++ ") {
        patch.push_str(&file.header);
        if !patch.ends_with('\n') {
            patch.push('\n');
        }
    } else {
        let old_hdr = if file.status == FileChangeKind::Added { "/dev/null".to_string() } else { format!("a/{}", file.old_path) };
        let new_hdr = if file.status == FileChangeKind::Deleted { "/dev/null".to_string() } else { format!("b/{}", file.new_path) };
        patch.push_str(&format!("--- {old_hdr}\n+++ {new_hdr}\n"));
    }
    patch.push_str(&hunk.body);
    if !patch.ends_with('\n') {
        patch.push('\n');
    }
    Ok(patch)
}

/// Applies a unified hunk patch to `repo_dir`'s index (`Stage` / `Unstage`) or working tree (`Discard`).
pub fn apply_hunk(repo_dir: &Path, hunk_patch: &str, action: HunkAction) -> Result<(), String> {
    if hunk_patch.trim().is_empty() {
        return Err("Hunk patch is empty; refresh the diff and try again.".into());
    }
    let mut command = Command::new("git");
    command.current_dir(repo_dir);
    command.args(["-c", "core.quotePath=false", "-c", "core.fsmonitor=false", "apply", "--whitespace=nowarn"]);
    match action {
        HunkAction::Stage => {
            command.arg("--cached");
        }
        HunkAction::Unstage => {
            command.args(["--cached", "--reverse"]);
        }
        HunkAction::Discard => {
            command.arg("--reverse");
        }
    }
    command.arg("-");
    let output = workspace::run(command, Some(hunk_patch.as_bytes()), APPLY_TIMEOUT)?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    let verb = match action {
        HunkAction::Stage => "stage",
        HunkAction::Unstage => "unstage",
        HunkAction::Discard => "discard",
    };
    if stderr.contains("patch does not apply") || stderr.contains("patch failed") {
        return Err(format!("Could not {verb} hunk because the file changed since the diff was loaded. Your file and index were left untouched. Refresh the diff and try again.\n{stderr}"));
    }
    if stderr.contains("index.lock") {
        return Err(format!("Could not {verb} hunk because another git process holds index.lock. Wait for it to finish and retry.\n{stderr}"));
    }
    Err(format!("Could not {verb} hunk: {stderr}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::{git, test_support};

    #[test]
    fn sql_comments_resembling_patch_headers_do_not_split_files() {
        let patch = concat!(
            "diff --git a/query.sql b/query.sql\n",
            "index 1111111..2222222 100644\n",
            "--- a/query.sql\n",
            "+++ b/query.sql\n",
            "@@ -1,2 +1,2 @@\n",
            " select 1;\n",
            "--- old comment\n",
            "+-- new comment\n",
            "diff --git a/other.txt b/other.txt\n",
            "--- a/other.txt\n",
            "+++ b/other.txt\n",
            "@@ -1 +1 @@\n",
            "-a\n",
            "+b\n",
        );
        let parsed = parse_git_patch(patch);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].new_path, "query.sql");
        assert_eq!(parsed[0].hunks.len(), 1);
        assert_eq!(parsed[0].hunks[0].removed, 1);
        assert_eq!(parsed[0].hunks[0].added, 1);
        assert!(parsed[0].hunks[0].body.contains("--- old comment\n+-- new comment\n"));
        assert_eq!(parsed[1].new_path, "other.txt");
    }

    #[test]
    fn stage_unstage_and_discard_individual_hunks_preserve_other_hunks() {
        let repo = test_support::repo("ade-review-hunks-ops");
        let file = repo.join("lines.txt");
        let original = (1..=20).map(|n| format!("line {n}")).collect::<Vec<_>>().join("\n") + "\n";
        std::fs::write(&file, &original).unwrap();
        test_support::commit_all(&repo, "init lines");

        let edited = original.replace("line 2\n", "line 2 edited\n").replace("line 18\n", "line 18 edited\n");
        std::fs::write(&file, &edited).unwrap();

        let unstaged_diff = git(&repo, &["diff", "--no-color", "--src-prefix=a/", "--dst-prefix=b/", "--", "lines.txt"]).unwrap();
        let files = parse_git_patch(&unstaged_diff);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].hunks.len(), 2, "expected two separate hunks");

        // Stage only hunk #1 (line 18).
        let hunk1 = build_single_hunk_patch(&files[0], 1).unwrap();
        apply_hunk(&repo, &hunk1, HunkAction::Stage).unwrap();

        let cached = git(&repo, &["diff", "--cached", "--", "lines.txt"]).unwrap();
        let remaining = git(&repo, &["diff", "--", "lines.txt"]).unwrap();
        assert!(cached.contains("+line 18 edited") && !cached.contains("+line 2 edited"));
        assert!(remaining.contains("+line 2 edited") && !remaining.contains("+line 18 edited"));

        // Unstage hunk #1 back out of the index.
        let cached_files = parse_git_patch(&cached);
        let cached_hunk = build_single_hunk_patch(&cached_files[0], 0).unwrap();
        apply_hunk(&repo, &cached_hunk, HunkAction::Unstage).unwrap();
        assert!(git(&repo, &["diff", "--cached"]).unwrap().is_empty());

        // Discard only hunk #0 (line 2), keeping hunk #1 (line 18).
        let hunk0 = build_single_hunk_patch(&files[0], 0).unwrap();
        apply_hunk(&repo, &hunk0, HunkAction::Discard).unwrap();
        let disk = std::fs::read_to_string(&file).unwrap();
        // By line: git writes the file with the line ends of `core.autocrlf`, which Git for Windows turns on.
        assert!(disk.lines().eq(edited.replace("line 2 edited\n", "line 2\n").lines()), "{disk:?}");
    }

    #[test]
    fn binary_file_and_stale_hunk_fail_cleanly_without_corrupting_repo() {
        let binary = FilePatch {
            header: "diff --git a/img.png b/img.png\nBinary files a/img.png and b/img.png differ\n".into(),
            old_path: "img.png".into(),
            new_path: "img.png".into(),
            status: FileChangeKind::Modified,
            binary: true,
            hunks: Vec::new(),
        };
        let err = build_single_hunk_patch(&binary, 0).unwrap_err();
        assert!(err.contains("binary file"));

        let repo = test_support::repo("ade-review-hunks-stale");
        let file = repo.join("a.txt");
        std::fs::write(&file, "one\ntwo\nthree\n").unwrap();
        test_support::commit_all(&repo, "init");
        std::fs::write(&file, "one\nTWO\nthree\n").unwrap();
        let diff = git(&repo, &["diff", "--no-color", "--src-prefix=a/", "--dst-prefix=b/", "--", "a.txt"]).unwrap();
        let patch = build_single_hunk_patch(&parse_git_patch(&diff)[0], 0).unwrap();

        // Concurrent edit invalidates the old hunk before discard.
        std::fs::write(&file, "one\nDIFFERENT\nthree\n").unwrap();
        let err = apply_hunk(&repo, &patch, HunkAction::Discard).unwrap_err();
        assert!(err.contains("changed since the diff was loaded"), "{err}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "one\nDIFFERENT\nthree\n");
    }

    #[test]
    fn hunk_without_trailing_newline_stages_cleanly() {
        let repo = test_support::repo("ade-review-hunks-nonewline");
        let file = repo.join("noeol.txt");
        std::fs::write(&file, "alpha").unwrap();
        test_support::commit_all(&repo, "init");
        std::fs::write(&file, "beta").unwrap();
        let diff = git(&repo, &["diff", "--no-color", "--src-prefix=a/", "--dst-prefix=b/", "--", "noeol.txt"]).unwrap();
        let parsed = parse_git_patch(&diff);
        let patch = build_single_hunk_patch(&parsed[0], 0).unwrap();
        assert!(patch.contains("\\ No newline at end of file"));
        apply_hunk(&repo, &patch, HunkAction::Stage).unwrap();
        assert!(git(&repo, &["diff", "--cached", "--", "noeol.txt"]).unwrap().contains("+beta"));
    }
}
