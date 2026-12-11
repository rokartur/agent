//! The review model: a worktree's changes against the commit its session started from, the lines the agent wrote
//! through `fs/write_text_file` or a Codex file change, and diff comments folded into one prompt.

use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;

use gpui_kit::component::diff::{DiffFile, DiffLinePosition, DiffParseOptions};

use crate::event::{Event, Record};
use crate::workspace::{Worktree, git, git_raw};

/// Mechanic 4: a diff past this is cut at a line end and its last hunk shown as truncated.
const PATCH_LIMIT: usize = 3 << 20;
/// Each untracked file is one git process: past this many, the rest are counted, not shown.
const UNTRACKED_LIMIT: usize = 300;

pub struct Changes {
    pub files: Vec<DiffFile>,
    /// Per path relative to the worktree, the 1-based lines of the current file the agent wrote.
    pub agent_lines: HashMap<String, Vec<usize>>,
    /// Untracked files left out: past `UNTRACKED_LIMIT`, or larger than the diff has room for.
    pub omitted: usize,
}

/// A comment on lines `start..=end` of `path`: of the current file, or of the base when `removed`.
#[derive(Clone, Debug, PartialEq)]
pub struct Comment {
    pub path: String,
    pub start: usize,
    pub end: usize,
    pub removed: bool,
    pub text: String,
}

/// The tracked changes since the base plus every untracked file, and the agent's lines among them. `wrote` holds the
/// session's `Event::Wrote` records.
pub fn changes(worktree: &Worktree, wrote: &[Record]) -> Result<Changes, String> {
    let mut patch = diff(&worktree.path, &[&worktree.base, "--"])?;
    let untracked = git(&worktree.path, &["ls-files", "-z", "--others", "--exclude-standard"])?;
    let mut omitted = 0;
    for (ix, name) in untracked.split('\0').filter(|name| !name.is_empty()).enumerate() {
        // Sized first: git reads a file whole, and one huge log would push every file after it out of the diff.
        let room = PATCH_LIMIT.saturating_sub(patch.len()) as u64;
        if ix >= UNTRACKED_LIMIT || std::fs::metadata(worktree.path.join(name)).is_ok_and(|meta| meta.len() > room) {
            omitted += 1;
            continue;
        }
        patch.push_str(&diff(&worktree.path, &["--no-index", "--", "/dev/null", name])?);
    }
    let truncated = cut(&mut patch)?;
    let files = if patch.is_empty() { Vec::new() } else { DiffFile::parse_with(&patch, DiffParseOptions::new().truncated_hunks(truncated)).map_err(|error| error.message().to_string())? };
    let root = worktree.path.canonicalize().map_err(|error| format!("Cannot resolve {}: {error}", worktree.path.display()))?;
    Ok(Changes { files, agent_lines: agent_lines(wrote, &root), omitted })
}

/// What "Commit all" commits, for the agent to write the message from: the diff against HEAD, its first 32,000
/// characters, then the names of the untracked files.
pub fn summary(worktree: &Worktree) -> Result<String, String> {
    let mut text: String = diff(&worktree.path, &["HEAD", "--"])?.chars().take(32_000).collect();
    let untracked = git(&worktree.path, &["ls-files", "--others", "--exclude-standard"])?;
    if !untracked.is_empty() {
        text.push_str("\nNew files:\n");
        text.push_str(&untracked);
    }
    Ok(text)
}

/// What a pull request of the worktree's branch holds, for the agent to describe: its commits since the base, then
/// their diff, the first 32,000 characters.
pub fn pr_summary(worktree: &Worktree) -> Result<String, String> {
    let range = format!("{}..HEAD", worktree.base);
    let log = git(&worktree.path, &["log", "--format=%s%n%b", &range, "--"])?;
    let patch = diff(&worktree.path, &[&worktree.base, "HEAD", "--"])?;
    Ok(format!("Commits:\n{log}\n\nDiff:\n{patch}").chars().take(32_000).collect())
}

/// Cuts a patch past `PATCH_LIMIT` at its last line end before the limit; true when it cut.
fn cut(patch: &mut String) -> Result<bool, String> {
    if patch.len() <= PATCH_LIMIT {
        return Ok(false);
    }
    // A byte after a newline always starts a character.
    let end = patch.as_bytes()[..PATCH_LIMIT].iter().rposition(|&byte| byte == b'\n').map_or(0, |at| at + 1);
    if end == 0 {
        return Err("The diff's first line is longer than 3 MiB; ADE does not show it.".into());
    }
    patch.truncate(end);
    Ok(true)
}

/// `git diff` with `args`, whatever the user's diff config: plain paths, `a/` and `b/` prefixes, no text
/// conversion. `--no-index` exits 1 when it finds a difference.
fn diff(dir: &Path, args: &[&str]) -> Result<String, String> {
    let mut command = vec!["-c", "core.quotePath=false", "diff", "--no-color", "--no-ext-diff", "--no-textconv", "--no-relative", "--src-prefix=a/", "--dst-prefix=b/"];
    command.extend(args);
    let output = git_raw(dir, &command)?;
    if !matches!(output.status.code(), Some(0 | 1)) {
        return Err(format!("git {} failed: {}", command.join(" "), String::from_utf8_lossy(&output.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The agent's write of `new` over `old` as one splice: from line `first` (0-based), `removed` lines became `added`.
pub fn wrote(path: &Path, old: &str, new: &str) -> Event {
    let (old, new): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let first = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let room = old.len().min(new.len()) - first;
    let last = old.iter().rev().zip(new.iter().rev()).take(room).take_while(|(a, b)| a == b).count();
    let added = &new[first..new.len() - last];
    Event::Wrote { path: path.to_string_lossy().into_owned(), first, removed: old.len() - first - last, added: added.len(), hashes: line_hashes(added.iter().copied()) }
}

/// The CRC-32 of each line, what a mark of `Event::Wrote` matches its line by.
pub fn line_hashes<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<u32> {
    lines.map(|line| crc32fast::hash(line.as_bytes())).collect()
}

/// An edit the agent made as a unified diff (a Codex file change) as its writes: one splice per run of changed lines,
/// in the order they apply, each at its line in the file as the runs before it left it.
pub fn patched(path: &Path, diff: &str) -> Vec<Event> {
    let mut writes = Vec::new();
    let mut run: Option<(usize, usize, Vec<u32>)> = None;
    let mut flush = |run: &mut Option<(usize, usize, Vec<u32>)>| {
        if let Some((first, removed, hashes)) = run.take() {
            writes.push(Event::Wrote { path: path.to_string_lossy().into_owned(), first, removed, added: hashes.len(), hashes });
        }
    };
    let (mut line, mut in_hunk) = (0, false);
    for text in diff.lines() {
        if let Some(header) = text.strip_prefix("@@ ") {
            flush(&mut run);
            // `@@ -a,b +c,d @@`: the hunk starts at line c of the new file, or after it when d is 0.
            let new = header.split_once('+').and_then(|(_, rest)| rest.split(' ').next()).unwrap_or_default();
            let (start, count) = new.split_once(',').unwrap_or((new, "1"));
            let start = start.parse::<usize>().unwrap_or(1);
            line = if count == "0" { start } else { start.saturating_sub(1) };
            in_hunk = true;
        } else if !in_hunk {
            continue;
        } else if let Some(added) = text.strip_prefix('+') {
            run.get_or_insert((line, 0, Vec::new())).2.push(crc32fast::hash(added.as_bytes()));
            line += 1;
        } else if text.starts_with('-') {
            run.get_or_insert((line, 0, Vec::new())).1 += 1;
        } else if text.starts_with(' ') || text.is_empty() {
            flush(&mut run);
            line += 1;
        }
    }
    flush(&mut run);
    writes
}

/// Replays the agent's writes under `root` into the lines each one left marked, then finds each marked line in the
/// file as it is now: a person's edit since moves the marks below it, and a line the person changed loses its mark.
fn agent_lines(records: &[Record], root: &Path) -> HashMap<String, Vec<usize>> {
    // Per line of the file as the agent's writes left it: None for a line not the agent's, else its hash, or None
    // inside for a record from before hashes, which keeps its place.
    let mut marks: HashMap<String, Vec<Option<Option<u32>>>> = HashMap::new();
    for record in records {
        let Event::Wrote { path, first, removed, added, hashes } = &record.event else { continue };
        let Ok(relative) = Path::new(path).strip_prefix(root) else { continue };
        let lines = marks.entry(relative.to_string_lossy().into_owned()).or_default();
        if lines.len() < first + removed {
            lines.resize(first + removed, None);
        }
        let written = (0..*added).map(|ix| Some(hashes.get(ix).copied()));
        lines.splice(*first..first + removed, written);
    }
    let mut numbers = HashMap::new();
    for (path, lines) in marks {
        let Ok(bytes) = std::fs::read(root.join(&path)) else { continue };
        let now = line_hashes(String::from_utf8_lossy(&bytes).lines());
        numbers.insert(path, find_marks(&lines, &now));
    }
    numbers
}

/// The 1-based lines of `now` the agent's `marks` land on: each searched nearest where the marks before it put it.
fn find_marks(marks: &[Option<Option<u32>>], now: &[u32]) -> Vec<usize> {
    let mut found = Vec::new();
    let (mut shift, mut next) = (0isize, 0usize);
    for (at, mark) in marks.iter().enumerate() {
        let Some(hash) = mark else { continue };
        let expected = (at as isize + shift).max(next as isize) as usize;
        let line = match hash {
            None => Some(expected).filter(|&line| line < now.len()),
            Some(hash) => nearest(now, next, expected, *hash),
        };
        let Some(line) = line else { continue };
        found.push(line + 1);
        shift = line as isize - at as isize;
        next = line + 1;
    }
    found
}

/// The line of `now` at or after `from` with `hash` closest to `expected`.
fn nearest(now: &[u32], from: usize, expected: usize, hash: u32) -> Option<usize> {
    let after = now.get(expected..).unwrap_or_default().iter().position(|&line| line == hash).map(|ix| expected + ix);
    // \`from\` is a line after the last mark found, so at most \`now.len()\`.
    let before = now[from..expected.min(now.len())].iter().rposition(|&line| line == hash).map(|ix| from + ix);
    match (before, after) {
        (Some(before), Some(after)) => Some(if expected - before < after - expected { before } else { after }),
        (before, after) => after.or(before),
    }
}

/// The image at `path` before and after: the base commit's blob and the file on disk, each absent when missing.
pub fn image_sides(worktree: &Worktree, path: &str) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
    let before = git_raw(&worktree.path, &["show", &format!("{}:{path}", worktree.base)]).ok().filter(|output| output.status.success());
    (before.map(|output| output.stdout), std::fs::read(worktree.path.join(path)).ok())
}

/// A character span on one line of the diff: the unit of a span highlight.
pub type Span = (DiffLinePosition, Range<usize>);

/// The whitespace a reader cannot see: each tab, and each run of spaces or tabs that ends a line.
pub fn whitespace_spans(files: &[DiffFile]) -> Vec<Span> {
    let mut spans = Vec::new();
    for file in files {
        for (position, text) in file.source_lines() {
            let trailing = text.trim_end_matches([' ', '\t']).len();
            for (at, _) in text[..trailing].match_indices('\t') {
                spans.push((position.clone(), at..at + 1));
            }
            if trailing < text.len() {
                spans.push((position, trailing..text.len()));
            }
        }
    }
    spans
}

/// Each place `query` occurs in the diff's lines, ASCII letters matched in either case, in diff order.
pub fn find_spans(files: &[DiffFile], query: &str) -> Vec<Span> {
    if query.is_empty() {
        return Vec::new();
    }
    // ASCII-only lowering keeps every byte offset, so a match in the lowered line is a span of the line itself.
    let query = query.to_ascii_lowercase();
    let mut spans = Vec::new();
    for file in files {
        for (position, text) in file.source_lines() {
            for (at, _) in text.to_ascii_lowercase().match_indices(&query) {
                spans.push((position.clone(), at..at + query.len()));
            }
        }
    }
    spans
}

const COMMENTS_INTRO: &str = "Review comments on your changes. Address each one:\n";

/// Every comment as one prompt, anchored by path and line, in file order.
pub fn comments_prompt(comments: &[Comment]) -> String {
    let mut sorted = comments.to_vec();
    sorted.sort_by(|a, b| (&a.path, a.start).cmp(&(&b.path, b.start)));
    let mut prompt = String::from(COMMENTS_INTRO);
    for comment in sorted {
        let lines = if comment.start == comment.end { format!("{}", comment.start) } else { format!("{}-{}", comment.start, comment.end) };
        let anchor = if comment.removed { format!("{} (removed line {lines})", comment.path) } else { format!("{}:{lines}", comment.path) };
        // Indented continuation lines keep a comment one list item, so its own "\n- " does not split it.
        prompt.push_str(&format!("\n- {anchor}: {}", comment.text.trim().replace('\n', "\n  ")));
    }
    prompt
}

/// The anchor and text of each comment in a prompt `comments_prompt` wrote; None for any other prompt.
pub fn prompt_comments(prompt: &str) -> Option<Vec<(String, String)>> {
    let list = prompt.strip_prefix(COMMENTS_INTRO)?;
    list.split("\n- ").skip(1).map(|item| item.split_once(": ").map(|(anchor, text)| (anchor.to_string(), text.replace("\n  ", "\n")))).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::agents::acp;
    use crate::agents::rpc::Rpc;
    use crate::workspace::{self, Discard, discard};

    #[test]
    fn a_comments_prompt_reads_back_as_its_comments_and_a_typed_prompt_as_none() {
        let comment = |path: &str, start, removed, text: &str| Comment { path: path.into(), start, end: start, removed, text: text.into() };
        let prompt = comments_prompt(&[comment("b.rs", 3, false, "name it\n- and\n  test it"), comment("a.rs", 1, true, "why: gone?")]);
        let read = prompt_comments(&prompt).unwrap();
        assert_eq!(read, [("a.rs (removed line 1)".to_string(), "why: gone?".to_string()), ("b.rs:3".into(), "name it\n- and\n  test it".into())]);
        assert_eq!(prompt_comments("fix the build"), None);
    }

    impl Changes {
        fn paths(&self) -> Vec<&str> {
            self.files.iter().map(|file| file.path().as_ref()).collect()
        }

        fn marked(&self, path: &str) -> &[usize] {
            self.agent_lines.get(path).map_or(&[], Vec::as_slice)
        }
    }

    #[test]
    fn a_unified_diff_becomes_one_write_per_run_of_changed_lines() {
        let diff = "--- a/x\n+++ b/x\n@@ -1,4 +1,4 @@\n one\n-two\n+TWO\n+2b\n three\n-four\n@@ -10,2 +10,0 @@\n-ten\n-eleven\n@@ -20 +18 @@\n-x\n+y\n";
        let runs: Vec<_> = patched(Path::new("/w/x"), diff)
            .into_iter()
            .map(|write| {
                let Event::Wrote { first, removed, added, .. } = write else { panic!("not a write") };
                (first, removed, added)
            })
            .collect();
        assert_eq!(runs, [(1, 1, 2), (4, 1, 0), (10, 2, 0), (17, 1, 1)]);
    }

    #[test]
    fn a_file_codex_changed_carries_the_agent_mark_in_the_diff() {
        let repo = workspace::tests::repo("ade-426-codex-mark");
        let worktree = workspace::tests::new_worktree(&repo, "s1");
        let file = worktree.path.join("README.md");
        let before = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, format!("agent\n{before}")).unwrap();
        let diff = format!("@@ -1 +1,2 @@\n+agent\n {}", before.lines().next().unwrap());
        let root = worktree.path.canonicalize().unwrap();
        let wrote: Vec<Record> = patched(&root.join("README.md"), &diff).into_iter().map(|event| Record { seq: 0, at: 0, event }).collect();
        assert_eq!(changes(&worktree, &wrote).unwrap().marked("README.md"), [1]);
    }

    /// What `acp::handle` makes of an agent's `fs/write_text_file` request for `path`.
    fn write_through_acp(root: &Path, path: &Path, content: &str) -> Record {
        let (rpc, _) = Rpc::spawn(&["cat".into()], ".", &[]).unwrap();
        let request = json!({"jsonrpc": "2.0", "id": 7, "method": "fs/write_text_file", "params": {"sessionId": "s", "path": path, "content": content}});
        let event = acp::handle(&rpc, root, &request).expect("a write becomes an event");
        rpc.kill();
        Record { seq: 0, at: 0, event }
    }

    #[test]
    fn a_session_lists_the_agents_file_then_discard_removes_worktree_and_branch() {
        let repo = workspace::tests::repo("review");
        let worktree = workspace::tests::new_worktree(&repo, "s1");
        let written = write_through_acp(&worktree.path, &worktree.path.join("agent.txt"), "from the agent\n");
        let changes = changes(&worktree, &[written]).unwrap();
        assert_eq!(changes.paths(), ["agent.txt"]);
        assert_eq!(discard(&worktree, &[], None, &workspace::tests::app_root(&repo), &Default::default()).unwrap(), Discard::Confirm(vec!["agent.txt".into()]));
        assert_eq!(discard(&worktree, &["agent.txt".into()], None, &workspace::tests::app_root(&repo), &Default::default()).unwrap(), Discard::Removed(None));
        assert!(!worktree.path.exists());
        assert!(!git(&repo, &["branch", "--list"]).unwrap().contains("ade/s1"));
    }

    #[test]
    fn only_the_file_written_through_acp_carries_the_agent_mark() {
        let repo = workspace::tests::repo("marks");
        let worktree = workspace::tests::new_worktree(&repo, "s1");
        let written = write_through_acp(&worktree.path, &worktree.path.join("README.md"), "one\nagent line\ntwo\n");
        std::fs::write(worktree.path.join("person.txt"), "typed by hand\n").unwrap();
        let changes = changes(&worktree, &[written]).unwrap();
        assert_eq!(changes.paths(), ["README.md", "person.txt"]);
        assert_eq!(changes.marked("README.md"), [2]);
        assert!(changes.marked("person.txt").is_empty());
        assert!(changes.files.iter().all(|file| file.additions() == 1));
    }

    #[test]
    fn lines_a_person_inserts_above_move_the_agent_mark_with_its_line() {
        let repo = workspace::tests::repo("ade-431-shift");
        let worktree = workspace::tests::new_worktree(&repo, "s1");
        let file = worktree.path.join("README.md");
        let written = [write_through_acp(&worktree.path, &file, "one\nagent line\ntwo\n")];
        std::fs::write(&file, "typed\nby hand\none\nagent line\ntwo\n").unwrap();
        assert_eq!(changes(&worktree, &written).unwrap().marked("README.md"), [4]);
        std::fs::write(&file, "typed\none\nagent line, edited\ntwo\n").unwrap();
        assert!(changes(&worktree, &written).unwrap().marked("README.md").is_empty(), "a line the person changed keeps its mark");
    }

    #[test]
    fn paths_match_the_agents_marks_whatever_the_users_diff_config() {
        let repo = workspace::tests::repo("diff-config");
        for (key, value) in [("diff.noprefix", "true"), ("diff.mnemonicPrefix", "true"), ("core.quotePath", "true"), ("diff.upper.textconv", "tr a-z A-Z")] {
            git(&repo, &["config", key, value]).unwrap();
        }
        std::fs::write(repo.join(".gitattributes"), "*.md diff=upper\n").unwrap();
        workspace::tests::commit_all(&repo, "attributes");
        let worktree = workspace::tests::new_worktree(&repo, "s1");
        let edited = write_through_acp(&worktree.path, &worktree.path.join("README.md"), "one\nagent\ntwo\n");
        let added = write_through_acp(&worktree.path, &worktree.path.join("zażółć.txt"), "agent\n");
        let changes = changes(&worktree, &[edited, added]).unwrap();
        assert_eq!(changes.paths(), ["README.md", "zażółć.txt"]);
        assert_eq!(changes.marked("zażółć.txt"), [1]);
        let lines: Vec<String> = changes.files[0].source_lines().map(|(_, text)| text.trim_end().to_string()).collect();
        assert!(lines.contains(&"agent".to_string()), "the diff shows text conversion output: {lines:?}");
    }

    #[test]
    fn a_file_that_is_not_utf8_keeps_its_unchanged_lines_unmarked() {
        let repo = workspace::tests::repo("latin1");
        let worktree = workspace::tests::new_worktree(&repo, "s1");
        let file = worktree.path.join("old.txt");
        std::fs::write(&file, b"kept\ncaf\xe9\n").unwrap();
        let written = write_through_acp(&worktree.path, &file, "kept\ncafe\nnew\n");
        let Event::Wrote { first, removed, added, .. } = written.event else { panic!("not a write") };
        assert_eq!((first, removed, added), (1, 1, 2));
    }

    #[test]
    fn untracked_files_past_the_limit_or_too_large_are_counted_not_diffed() {
        let repo = workspace::tests::repo("ade-m3-untracked-limit");
        let worktree = workspace::tests::new_worktree(&repo, "s1");
        std::fs::write(worktree.path.join("a-huge.log"), "x\n".repeat(PATCH_LIMIT)).unwrap();
        std::fs::write(worktree.path.join("b.txt"), "small\n").unwrap();
        let listed = changes(&worktree, &[]).unwrap();
        assert_eq!((listed.paths(), listed.omitted), (vec!["b.txt"], 1));
        std::fs::remove_file(worktree.path.join("a-huge.log")).unwrap();
        for n in 0..UNTRACKED_LIMIT {
            std::fs::write(worktree.path.join(format!("c{n}.txt")), "x\n").unwrap();
        }
        let listed = changes(&worktree, &[]).unwrap();
        assert_eq!((listed.files.len(), listed.omitted), (UNTRACKED_LIMIT, 1));
    }

    #[test]
    fn a_patch_past_the_limit_is_cut_at_a_line_end_even_inside_multibyte_text() {
        // Two-byte characters from an odd offset: byte PATCH_LIMIT falls inside one.
        let mut patch = format!("ab\n{}", "ą".repeat(PATCH_LIMIT));
        assert!(!patch.is_char_boundary(PATCH_LIMIT));
        assert!(cut(&mut patch).unwrap());
        assert_eq!(patch, "ab\n");
        let mut line = "ą".repeat(PATCH_LIMIT);
        assert!(cut(&mut line).is_err(), "one line past the limit is not \"No changes\"");
    }

    #[test]
    fn later_writes_move_and_replace_earlier_marks() {
        let root = std::env::temp_dir().join(format!("ade-replay-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let record = |old: &str, new: &str| {
            std::fs::write(root.join("a.txt"), new).unwrap();
            Record { seq: 0, at: 0, event: wrote(&root.join("a.txt"), old, new) }
        };
        let appended = [record("p\nq\n", "p\nq\nr\n"), record("p\nq\nr\n", "z\np\nq\nr\n")];
        assert_eq!(agent_lines(&appended, &root)["a.txt"], [1, 4]);
        let deleted = [record("", "a\nb\nc\n"), record("a\nb\nc\n", "a\nc\n")];
        assert_eq!(agent_lines(&deleted, &root)["a.txt"], [1, 2]);
    }

    #[test]
    fn whitespace_marks_tabs_and_trailing_runs_and_find_matches_either_case() {
        let patch = "diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n@@ -1,1 +1,2 @@\n-Old line\n+\tnew Line  \n+old\n";
        let files = DiffFile::parse(patch).unwrap();
        let shown = |spans: Vec<Span>| -> Vec<(bool, usize, Range<usize>)> {
            spans.into_iter().map(|(position, span)| (position.side() == gpui_kit::component::diff::DiffSide::Modified, position.line(), span)).collect()
        };
        assert_eq!(shown(whitespace_spans(&files)), [(true, 1, 0..1), (true, 1, 9..11)]);
        assert_eq!(shown(find_spans(&files, "LINE")), [(false, 1, 4..8), (true, 1, 5..9)]);
        assert_eq!(shown(find_spans(&files, "old")), [(false, 1, 0..3), (true, 2, 0..3)]);
        assert!(find_spans(&files, "").is_empty());
    }

    #[test]
    fn comments_become_one_prompt_in_file_order() {
        let comment = |path: &str, start, end, removed, text: &str| Comment { path: path.into(), start, end, removed, text: text.into() };
        let prompt = comments_prompt(&[comment("b.rs", 3, 3, false, "rename"), comment("a.rs", 10, 12, false, " split this "), comment("c.rs", 4, 4, true, "keep this")]);
        assert_eq!(prompt, "Review comments on your changes. Address each one:\n\n- a.rs:10-12: split this\n- b.rs:3: rename\n- c.rs (removed line 4): keep this");
    }
}
