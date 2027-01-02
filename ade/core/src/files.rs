//! A session folder's files as the Files tab lists them: tracked and untracked ones git does not ignore, each changed
//! one with its `git status`.

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

use regex_automata::meta::Regex;
use regex_automata::util::syntax;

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

/// Past this many lines of one file a content search goes on to the next.
const FILE_LINES: usize = 20;
/// A line lists this many matches at most: a minified file can hold a hundred thousand in one.
const LINE_MARKS: usize = 100;
/// A pattern search leaves out files over this size, and what a line holds past its limit.
const PATTERN_FILE: u64 = 10 << 20;
const PATTERN_LINE: usize = 64 << 10;
/// Bounds the work per character, as the time limit is read once a line.
const PATTERN_SIZE: usize = 1 << 20;
const PATTERN_TIME: Duration = Duration::from_secs(5);

/// How a content search reads its query: by default as plain text, case aside.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Matching {
    pub case: bool,
    /// Whole words only.
    pub word: bool,
    /// The query is a regular expression.
    pub regex: bool,
}

/// A line a content search found: its file, 1-based line number and text.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Found {
    pub path: String,
    pub line: u32,
    pub text: String,
    /// Where each match starts and ends in `text`, in UTF-16 units as JavaScript counts.
    pub marks: Vec<(u32, u32)>,
}

struct Needle<'a> {
    query: &'a str,
    matching: Matching,
    regex: Regex,
    until: Instant,
}

/// The lines of the folder's tracked and untracked files that hold `query`, `FOUND_LIMIT` at most.
pub fn grep(cwd: &Path, query: &str, matching: Matching) -> Result<Vec<Found>, String> {
    if query.trim().is_empty() {
        return Ok(Vec::new());
    }
    // The spaces around a pattern are part of it.
    let query = if matching.regex { query } else { query.trim() };
    let needle = &Needle { query, matching, regex: pattern(query, matching)?, until: Instant::now() + PATTERN_TIME };
    let mut found = grep_repository(cwd, needle)?;
    if found.len() >= FOUND_LIMIT {
        return Ok(found);
    }
    // Git skips the contents of gitlinks. Search only tracked, checked-out repositories inside the project.
    let entries = workspace::git(cwd, &["ls-files", "--stage", "-z"])?;
    let root = crate::workspace::canonicalize(cwd).map_err(|error| error.to_string())?;
    for entry in entries.split('\0').filter(|entry| entry.starts_with("160000 ")) {
        let Some((_, relative)) = entry.split_once('\t') else { continue };
        let path = root.join(relative);
        if crate::workspace::canonicalize(&path).ok().as_ref() != Some(&path) || !path.starts_with(&root) || !path.join(".git").exists() {
            continue;
        }
        for mut hit in grep_repository(&path, needle)? {
            hit.path = format!("{relative}/{}", hit.path);
            found.push(hit);
            if found.len() == FOUND_LIMIT {
                return Ok(found);
            }
        }
    }
    Ok(found)
}

/// `query` as the regex that finds it in a line.
fn pattern(query: &str, matching: Matching) -> Result<Regex, String> {
    let invalid = |reason: &str| format!("Invalid regular expression: {reason}");
    let syntax = syntax::Config::new().case_insensitive(!matching.case);
    let mut pattern = if matching.regex { query.to_string() } else { escape(query) };
    // On its own first: `a)(b` is valid once it stands in the word's group. The last line of the error says what is wrong.
    if let Err(error) = syntax::parse_with(&pattern, &syntax) {
        return Err(invalid(error.to_string().lines().last().unwrap_or_default().trim_start_matches("error: ")));
    }
    if matching.word {
        pattern = format!(r"\b{{start-half}}(?:{pattern})\b{{end-half}}");
    }
    Regex::builder().configure(Regex::config().nfa_size_limit(Some(PATTERN_SIZE))).syntax(syntax).build(&pattern).map_err(|error| match error.size_limit() {
        Some(_) => invalid("the pattern is too large"),
        None => invalid(&error.to_string()),
    })
}

fn escape(text: &str) -> String {
    text.chars().flat_map(|letter| r"\.+*?()|[]{}^$#&-~".contains(letter).then_some('\\').into_iter().chain([letter])).collect()
}

/// The matches in `text`. An empty one, as `x*` has before every letter, is none.
fn marks(regex: &Regex, text: &str) -> Vec<(u32, u32)> {
    let (mut at, mut units) = (0, 0);
    let mut reach = |to: usize| {
        units += text[at..to].encode_utf16().count() as u32;
        at = to;
        units
    };
    regex.find_iter(text).filter(|found| !found.is_empty()).take(LINE_MARKS).map(|found| (reach(found.start()), reach(found.end()))).collect()
}

/// The lines a pattern matches. Git's own regexes backtrack and lack `\d`, so the files are read here.
fn scan(cwd: &Path, needle: &Needle) -> Result<Vec<Found>, String> {
    let mut found = Vec::new();
    for path in list(cwd)? {
        let file = cwd.join(&path);
        // As git grep: a link is not followed, and a nested repository is a folder here.
        if !file.symlink_metadata().is_ok_and(|meta| meta.is_file() && meta.len() <= PATTERN_FILE) {
            continue;
        }
        let Ok(bytes) = std::fs::read(&file) else { continue };
        // As git tells a binary file.
        if bytes[..bytes.len().min(8000)].contains(&0) {
            continue;
        }
        let before = found.len();
        for (index, line) in String::from_utf8_lossy(&bytes).lines().enumerate() {
            if Instant::now() > needle.until {
                return Err("The search took too long. Make the pattern more specific.".into());
            }
            let text = head(line, PATTERN_LINE);
            let marks = marks(&needle.regex, text);
            if marks.is_empty() {
                continue;
            }
            found.push(Found { path: path.clone(), line: index as u32 + 1, text: text.to_string(), marks });
            if found.len() == FOUND_LIMIT {
                return Ok(found);
            }
            if found.len() - before == FILE_LINES {
                break;
            }
        }
    }
    Ok(found)
}

fn head(line: &str, limit: usize) -> &str {
    if line.len() <= limit {
        return line;
    }
    let end = (0..=limit).rev().find(|at| line.is_char_boundary(*at)).unwrap_or_default();
    &line[..end]
}

fn grep_repository(cwd: &Path, needle: &Needle) -> Result<Vec<Found>, String> {
    if needle.matching.regex {
        return scan(cwd, needle);
    }
    let per_file = format!("--max-count={FILE_LINES}");
    let mut args = vec!["grep", "-n", "-z", "-I", "--untracked", "--fixed-strings", &per_file];
    if !needle.matching.case {
        args.push("-i");
    }
    if needle.matching.word {
        args.push("-w");
    }
    args.extend(["-e", needle.query, "--"]);
    let output = workspace::git_raw(cwd, &args)?;
    // 1: nothing found.
    if !output.status.success() && output.status.code() != Some(1) {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    let mut found = Vec::new();
    for line in String::from_utf8_lossy(&output.stdout).lines().take(FOUND_LIMIT) {
        let mut fields = line.splitn(3, '\0');
        let (Some(path), Some(number), Some(text)) = (fields.next(), fields.next(), fields.next()) else { continue };
        let Ok(number) = number.parse() else { continue };
        // Git takes the edge of `é` for the end of a word.
        let marks = marks(&needle.regex, text);
        if !marks.is_empty() {
            found.push(Found { path: path.to_string(), line: number, text: text.to_string(), marks });
        }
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
    /// Ignored files and folders (`target/`). A folder with a tracked file inside is not named, one whose files all
    /// happen to be ignored (`logs/` of `*.log`) is.
    pub ignored: Vec<String>,
    /// The `ignored` ones a rule matches: a new file inside is ignored too, so the watcher need not list at once.
    pub by_rule: Vec<String>,
}

/// The listing, the status of each changed file, and what git ignores. Outside a repository every file under `cwd`.
pub fn read(cwd: &Path) -> Result<Listing, String> {
    let paths = list(cwd)?;
    let Ok(status) = workspace::git(cwd, &["--no-optional-locks", "status", "--porcelain=v1", "-z", "--untracked-files=all", "--no-renames", "--", "."]) else {
        return Ok(Listing { paths, changes: HashMap::new(), ignored: vec!["node_modules/".into()], by_rule: vec!["node_modules/".into()] });
    };
    // Porcelain always names paths relative to the repository root, even
    // with an explicit pathspec. The tree and editor use the session root.
    let prefix = if cwd.join(".git").exists() { String::new() } else { workspace::git(cwd, &["rev-parse", "--show-prefix"])? };
    let changes = status
        .split('\0')
        .filter_map(|entry| {
            let name = entry.get(3..)?.strip_prefix(&prefix)?;
            if name.is_empty() || name == CANARY {
                return None;
            }
            Some((name.to_owned(), Change::from_xy(entry.as_bytes()[0], entry.as_bytes()[1])))
        })
        .collect();
    let ignored = workspace::git(cwd, &["ls-files", "-z", "--others", "--ignored", "--exclude-standard", "--directory"])?;
    // `--no-index`: no tracked file is among them, and Git would look for each in the whole index. Without its last `/`,
    // or `star/` matches `star/*` although `!star/*.rs` lets a new file in. `./` is `cwd` itself, the same case, and first.
    let inside = ignored.strip_prefix("./\0").unwrap_or(&ignored).replace("/\0", "\0");
    let by_rule = workspace::run(workspace::git_command(cwd, &["check-ignore", "--no-index", "-z", "--stdin"]), Some(inside.as_bytes()), workspace::LOCAL_LIMIT)?;
    let names = |listed: &str| listed.split('\0').filter(|path| !path.is_empty()).map(String::from).collect();
    Ok(Listing { paths, changes, ignored: names(&ignored), by_rule: names(&String::from_utf8_lossy(&by_rule.stdout)) })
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

/// Empty directories have no file to represent them in `ls-files`. Ask Git
/// which directory roots it did not enumerate, then visit only those roots.
/// The watcher and file picker still use only regular file paths.
pub fn extra_folders(cwd: &Path, listing: &Listing) -> Vec<String> {
    let Ok(root) = crate::workspace::canonicalize(cwd) else { return Vec::new() };
    let mut pending = match workspace::git(&root, &["ls-files", "-z", "--others", "--directory", "--exclude-standard"]) {
        Ok(paths) => paths.split('\0').filter(|path| path.ends_with('/')).map(|path| if path == "./" { String::new() } else { path.to_string() }).collect(),
        Err(_) if workspace::repo_of(&root).is_err() => vec![String::new()],
        Err(_) => return Vec::new(),
    };
    if pending.is_empty() {
        return Vec::new();
    }
    let known: std::collections::HashSet<_> = listing.paths.iter().flat_map(|path| path.match_indices('/').map(move |(at, _)| &path[..=at])).collect();
    let ignored: std::collections::HashSet<_> = listing.ignored.iter().map(String::as_str).collect();
    let mut result = Vec::new();
    for _ in 0..WALK_LIMIT {
        let Some(folder) = pending.pop() else { break };
        if ignored.contains(folder.as_str()) || folder.split('/').any(|part| matches!(part, ".git" | "node_modules" | "." | "..")) {
            continue;
        }
        let path = root.join(folder.trim_end_matches('/'));
        if !path.symlink_metadata().is_ok_and(|m| m.is_dir()) || !crate::workspace::canonicalize(&path).is_ok_and(|path| path.starts_with(&root)) {
            continue;
        }
        if !folder.is_empty() && !known.contains(folder.as_str()) {
            result.push(folder.clone());
        }
        let Ok(entries) = std::fs::read_dir(path) else { continue };
        for entry in entries.flatten() {
            if pending.len() >= WALK_LIMIT {
                break;
            }
            if entry.file_type().is_ok_and(|kind| kind.is_dir())
                && let Ok(name) = entry.file_name().into_string()
            {
                pending.push(format!("{folder}{name}/"));
            }
        }
    }
    result.sort_unstable();
    result
}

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
    use super::*;
    use crate::workspace::test_support::repo;

    const PLAIN: Matching = Matching { case: false, word: false, regex: false };
    const CASE: Matching = Matching { case: true, ..PLAIN };
    const WORD: Matching = Matching { word: true, ..PLAIN };
    const REGEX: Matching = Matching { regex: true, ..PLAIN };

    fn found(repo: &Path, query: &str, matching: Matching) -> Vec<(u32, Vec<(u32, u32)>)> {
        grep(repo, query, matching).unwrap().into_iter().map(|found| (found.line, found.marks)).collect()
    }

    #[test]
    fn a_content_search_can_match_case_whole_words_and_a_pattern() {
        let repo = repo("grep-matching");
        std::fs::write(repo.join("a.ts"), "Limit the limits\r\nrate_limit = 100\nlimit\n\u{1F600} \u{e9}limit limit 42\n").unwrap();
        assert_eq!(found(&repo, " limit ", PLAIN), [(1, vec![(0, 5), (10, 15)]), (2, vec![(5, 10)]), (3, vec![(0, 5)]), (4, vec![(4, 9), (10, 15)])]);
        assert_eq!(found(&repo, "Limit", CASE), [(1, vec![(0, 5)])]);
        assert_eq!(found(&repo, "limit", WORD), [(1, vec![(0, 5)]), (3, vec![(0, 5)]), (4, vec![(10, 15)])]);
        assert_eq!(found(&repo, "limit", Matching { case: true, ..WORD }), [(3, vec![(0, 5)]), (4, vec![(10, 15)])]);
        assert_eq!(found(&repo, r"^limits?$", REGEX), [(3, vec![(0, 5)])]);
        assert_eq!(found(&repo, r"limits$", REGEX), [(1, vec![(10, 16)])]);
        assert_eq!(found(&repo, r" \d+", REGEX), [(2, vec![(12, 16)]), (4, vec![(15, 18)])]);
        assert_eq!(found(&repo, r"li|limits", Matching { word: true, ..REGEX }), [(1, vec![(10, 16)])]);
        assert!(found(&repo, r"x*", REGEX).is_empty(), "an empty match is none");
        // Git reads the punctuation of plain text as text, and so must the marks.
        std::fs::write(repo.join("a.ts"), "a.b(c)[d]{e}|^$*+?\\#&-~%<>\naxb\n").unwrap();
        assert_eq!(found(&repo, r"a.b(c)[d]{e}|^$*+?\#&-~%<>", PLAIN), [(1, vec![(0, 26)])]);
    }

    #[test]
    fn a_pattern_that_cannot_run_says_why() {
        let repo = repo("grep-invalid");
        let refused = |query: &str, matching| grep(&repo, query, matching).unwrap_err();
        assert_eq!(refused("limit(", REGEX), "Invalid regular expression: unclosed group");
        assert_eq!(refused("a)(b", Matching { word: true, ..REGEX }), "Invalid regular expression: unopened group");
        assert_eq!(refused("(((a{1000}){1000}){1000})", REGEX), "Invalid regular expression: the pattern is too large");
    }

    #[test]
    fn a_pattern_that_makes_others_backtrack_ends_in_time() {
        let repo = repo("grep-slow");
        std::fs::write(repo.join("a.txt"), "a".repeat(200_000) + "\n").unwrap();
        let started = Instant::now();
        assert!(found(&repo, "(a+)+b", REGEX).is_empty());
        assert!(started.elapsed() < PATTERN_TIME);
    }

    #[test]
    fn a_pattern_search_leaves_out_what_git_grep_does() {
        let repo = repo("grep-scan");
        std::fs::write(repo.join(".gitignore"), "ignored.txt\n").unwrap();
        std::fs::write(repo.join("ignored.txt"), "needle\n").unwrap();
        std::fs::write(repo.join("binary"), b"\0needle\n").unwrap();
        std::fs::write(repo.join("many.txt"), "needle\n".repeat(50)).unwrap();
        let outside = repo.parent().unwrap().join("outside.txt");
        std::fs::write(&outside, "needle\n").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, repo.join("link.txt")).unwrap();
        let plain = grep(&repo, "needle", PLAIN).unwrap();
        assert_eq!(plain.len(), FILE_LINES);
        assert_eq!(plain, grep(&repo, "need.e", REGEX).unwrap());
    }
}
