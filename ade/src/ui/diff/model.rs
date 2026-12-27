//! What the Diff tab decides without drawing: its scopes, the patch of a single change, what a commit asks first and
//! what the eval builder is told (`review-model.ts`, `diff-large-model.ts`, `review-image.tsx`).

use std::collections::HashMap;

use ade_core::review::git::{CommitMode, DiffScope, FileStatusEntry, ReviewMode, ReviewSnapshot};
use ade_host::window::SessionInfo;

use crate::ui::files::comments::{Anchor, Comment};
use crate::ui::kit::diff_review::{Author, DiffComment, File, Lines, Side, Target};

/// One change of a file, as a patch Git can apply by itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub new_start: usize,
    pub patch: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Changes {
    pub binary: bool,
    pub changes: Vec<Change>,
}

/// Where the second line of a change's header says it starts: `@@ -1,2 +3 @@` is 3.
fn new_start(line: &str) -> Option<usize> {
    let mut words = line.strip_prefix("@@ -")?.split(' ');
    let number = |range: &str| {
        let mut parts = range.split(',').map(|part| part.parse::<usize>().ok());
        let start = parts.next()??;
        parts.all(|part| part.is_some()).then_some(start)
    };
    number(words.next()?)?;
    let start = number(words.next()?.strip_prefix('+')?)?;
    (words.next()? == "@@").then_some(start)
}

/// The changes of every file of a patch of Git, by the file's path. A file starts at an unprefixed `diff --git `, so
/// that a line which looks like a header, as an SQL comment does, stays inside its file.
pub fn changes(patch: &str) -> HashMap<String, Changes> {
    let mut files = HashMap::new();
    let mut lines = patch.split('\n').peekable();
    while lines.peek().is_some() {
        let (mut header, mut path, mut of) = (Vec::new(), String::new(), Changes::default());
        while let Some(line) = lines.next_if(|line| header.is_empty() || !line.starts_with("diff --git ") && new_start(line).is_none()) {
            header.push(line);
            if let Some(names) = line.strip_prefix("diff --git a/") {
                path = names.rfind(" b/").map(|at| names[at + 3..].to_string()).unwrap_or_default();
            } else if let Some(to) = line.strip_prefix("rename to ") {
                path = to.into();
            } else if line.starts_with("Binary files ") || line == "GIT binary patch" {
                of.binary = true;
            } else if let Some(to) = line.strip_prefix("+++ ").filter(|to| *to != "/dev/null") {
                path = to.strip_prefix("b/").unwrap_or(to).into();
            } else if let Some(from) = line.strip_prefix("--- ").filter(|from| *from != "/dev/null" && path.is_empty()) {
                path = from.strip_prefix("a/").unwrap_or(from).into();
            }
        }
        let header = header.join("\n") + "\n";
        while let Some(start) = lines.peek().and_then(|line| new_start(line)) {
            let mut body = vec![lines.next().unwrap_or_default()];
            while let Some(line) = lines.next_if(|line| !line.starts_with("diff --git ") && new_start(line).is_none()) {
                body.push(line);
            }
            while body.last().is_some_and(|line| line.is_empty()) {
                body.pop();
            }
            if !of.binary {
                of.changes.push(Change { new_start: start, patch: format!("{header}{}\n", body.join("\n")) });
            }
        }
        if !path.is_empty() {
            files.insert(path, of);
        }
    }
    files
}

/// The key that keeps the comments of one mode, scope, checkout, base, turn or commit apart from the others'.
pub fn scope_key(scope: &DiffScope, mode: ReviewMode, checkout: Option<&str>) -> String {
    let mode = if mode == ReviewMode::Changes { "changes" } else { "git" };
    let checkout = checkout.unwrap_or_default();
    match scope {
        DiffScope::Turn { turn_index } => format!("{mode}:turn:{}:{checkout}", turn_index.map_or("latest".into(), |index| index.to_string())),
        DiffScope::Session => format!("{mode}:session:{checkout}"),
        DiffScope::Unstaged => format!("{mode}:unstaged:{checkout}"),
        DiffScope::Staged => format!("{mode}:staged:{checkout}"),
        DiffScope::Uncommitted => format!("{mode}:uncommitted:{checkout}"),
        DiffScope::Branch { against } => format!("{mode}:branch:{}:{checkout}", against.as_deref().unwrap_or_default()),
        DiffScope::Commit { sha } => format!("{mode}:commit:{sha}:{checkout}"),
    }
}

pub fn default_scope(mode: ReviewMode) -> DiffScope {
    if mode == ReviewMode::Changes { DiffScope::Turn { turn_index: None } } else { DiffScope::Uncommitted }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub staged: usize,
    pub unstaged: usize,
    pub untracked: usize,
    pub conflicted: usize,
    pub total: usize,
}

pub fn counts(files: &[FileStatusEntry]) -> Counts {
    let of = |is: fn(&FileStatusEntry) -> bool| files.iter().filter(|file| is(file)).count();
    Counts { staged: of(|file| file.staged), unstaged: of(|file| file.unstaged), untracked: of(|file| file.untracked), conflicted: of(|file| file.conflicted), total: files.len() }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Protected,
    Detached,
    Untracked,
}

/// What a commit asks before it is made.
#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    pub reason: Reason,
    pub title: String,
    pub description: String,
    pub confirm: String,
}

impl Question {
    pub fn protected(branch: &str, description: String) -> Question {
        Question { reason: Reason::Protected, title: format!("Commit directly to {branch}?"), description, confirm: format!("Commit to {branch}") }
    }

    pub fn detached(description: String) -> Question {
        Question { reason: Reason::Detached, title: "Commit on detached HEAD?".into(), description, confirm: "Commit on detached HEAD".into() }
    }
}

pub fn commit_question(snapshot: &ReviewSnapshot, mode: &CommitMode) -> Option<Question> {
    let branch = &snapshot.branch;
    if snapshot.detached {
        return Some(Question::detached("You are not on a branch. This commit will not advance any branch until you create or check out one.".into()));
    }
    if snapshot.protected_branch && !branch.is_empty() {
        return Some(Question::protected(branch, format!("{branch} is a protected default branch. Confirm that you want to create this commit directly on {branch}.")));
    }
    let untracked = counts(&snapshot.files).untracked;
    (*mode == CommitMode::All && untracked > 0).then(|| Question {
        reason: Reason::Untracked,
        title: "Commit all changes including untracked files?".into(),
        description: format!("Commit all will stage and commit {} changed file(s), including {untracked} untracked file(s).", snapshot.files.len()),
        confirm: "Stage & commit all".into(),
    })
}

/// The command that tests the code review on earlier changes, or tunes who reviews.
pub fn eval_builder(reviewer: bool, base_ref: &str) -> String {
    match (reviewer, base_ref) {
        (true, _) => "/eval-builder reviewer".into(),
        (false, "" | "INDEX") => "/eval-builder".into(),
        (false, base) => format!("/eval-builder focus on {base}"),
    }
}

/// A changed picture: Git reports a renamed but unchanged one as neither binary nor text.
pub fn is_picture(file: &File) -> bool {
    let ending = file.path.rsplit_once('.').map(|(_, ending)| ending.to_ascii_lowercase());
    (file.binary || file.hunks.is_empty()) && ending.is_some_and(|ending| ["png", "jpg", "jpeg", "gif", "webp"].contains(&ending.as_str()))
}

/// Whether the diff shows as one list of changes with a strip over each, in place of a card for every file.
pub fn is_long(files: &[std::rc::Rc<File>]) -> bool {
    let rows = |file: &File| file.hunks.iter().map(|hunk| hunk.rows.len() + 2).sum::<usize>();
    files.len() > 16 || files.iter().map(|file| rows(file)).sum::<usize>() > 400
}

/// Where a session's agent runs, as far as its review is concerned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reach {
    /// The CLI runs it, and expands its own commands.
    pub served: bool,
    /// On another computer.
    pub remote: bool,
}

pub fn reach(session: &SessionInfo) -> Reach {
    let served = session.command.get(1).is_some_and(|word| word == "serve");
    let host = session.command.iter().position(|word| word == "--on").map(|at| session.command.get(at + 1).map(String::as_str));
    Reach { served, remote: served && host.is_some_and(|host| host != Some("local")) }
}

/// A comment of the shared queue as the review shows it.
pub fn shown(comment: &Comment) -> DiffComment {
    let side = |removed| if removed { Side::Old } else { Side::New };
    DiffComment {
        id: comment.id.to_string(),
        target: Target {
            path: comment.at.path.clone(),
            side: side(comment.removed),
            start_side: side(comment.from_removed),
            lines: Lines { start: comment.at.start as usize, end: comment.at.end as usize },
            excerpt: comment.at.excerpt.clone(),
        },
        text: comment.text.clone(),
        created_at: comment.made,
        author: Author { name: "You".into(), image: None },
        read_only: false,
    }
}

/// The comment as the queue keeps it; `new_id` is for one that was written just now.
pub fn queued(comment: &DiffComment, new_id: impl FnOnce() -> u64) -> Comment {
    let Target { path, side, start_side, lines, excerpt } = &comment.target;
    Comment {
        id: comment.id.parse().unwrap_or_else(|_| new_id()),
        at: Anchor { path: path.clone(), start: lines.start as u32, end: lines.end as u32, excerpt: excerpt.clone() },
        removed: *side == Side::Old,
        from_removed: *start_side == Side::Old,
        text: comment.text.clone(),
        made: comment.created_at,
    }
}

/// A folder of changed files, or one of them by its place in the list it was made of.
#[derive(Debug, PartialEq)]
pub enum Node {
    Folder { path: String, name: String, children: Vec<Node> },
    File(usize),
}

/// The files under their folders, folders first at each depth, both in the order they came.
pub fn tree(paths: &[&str]) -> Vec<Node> {
    fn level(paths: &[&str], at: &[usize], depth: usize) -> Vec<Node> {
        let (mut folders, mut leaves): (Vec<(&str, Vec<usize>)>, Vec<Node>) = Default::default();
        for &index in at {
            let parts: Vec<&str> = paths[index].split('/').collect();
            if parts.len() <= depth + 1 {
                leaves.push(Node::File(index));
            } else if let Some((_, group)) = folders.iter_mut().find(|(name, _)| *name == parts[depth]) {
                group.push(index);
            } else {
                folders.push((parts[depth], vec![index]));
            }
        }
        let folder = |(name, group): (&str, Vec<usize>)| {
            let path = paths[group[0]].split('/').take(depth + 1).collect::<Vec<_>>().join("/");
            Node::Folder { path, name: name.into(), children: level(paths, &group, depth + 1) }
        };
        folders.into_iter().map(folder).chain(leaves).collect()
    }
    level(paths, &(0..paths.len()).collect::<Vec<_>>(), 0)
}

/// How a recorded edit's texts differ: a mark and a line, with two lines around the changed ones.
pub fn recorded<'a>(old: &'a str, new: &'a str) -> Vec<(char, &'a str)> {
    const AROUND: usize = 2;
    const MOST: usize = 200;
    let (a, b): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    if a == b {
        return Vec::new();
    }
    let before = a.iter().zip(&b).take_while(|(a, b)| a == b).count();
    let after = a[before..].iter().rev().zip(b[before..].iter().rev()).take_while(|(a, b)| a == b).count();
    let end = a.len() - after;
    let marked = |mark: char, lines: &[&'a str]| lines.iter().map(|line| (mark, *line)).collect::<Vec<_>>();
    let mut rows = marked(' ', &a[before.saturating_sub(AROUND)..before]);
    rows.extend(marked('-', &a[before..end]));
    rows.extend(marked('+', &b[before..b.len() - after]));
    rows.extend(marked(' ', &a[end..end + after.min(AROUND)]));
    rows.truncate(MOST);
    rows
}

/// A script as it is read before it runs: what would not be seen shows as its number.
pub fn visible_script(script: &str) -> String {
    let hidden = |char: char| {
        matches!(char, '\0'..='\u{8}' | '\u{b}'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{180b}'..='\u{180f}')
            || matches!(char, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0d}' | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}')
            || matches!(char, '\u{1bca0}'..='\u{1bca3}' | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}')
    };
    let mut out = String::new();
    for char in script.chars() {
        if hidden(char) { out.push_str(&format!("\\u{{{:04x}}}", char as u32)) } else { out.push(char) }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SQL: &str = "diff --git a/query.sql b/query.sql\nindex 1111111..2222222 100644\n--- a/query.sql\n+++ b/query.sql\n@@ -1,2 +1,2 @@\n select 1;\n--- old comment\n+-- new comment\ndiff --git a/second.txt b/second.txt\n--- a/second.txt\n+++ b/second.txt\n@@ -1 +1 @@\n-alpha\n+beta\n\\ No newline at end of file\n";

    fn entry(path: &str) -> FileStatusEntry {
        FileStatusEntry {
            path: path.into(),
            old_path: None,
            index_status: "M".into(),
            worktree_status: " ".into(),
            staged: true,
            unstaged: false,
            untracked: false,
            conflicted: false,
            binary: false,
            staged_additions: 1,
            staged_deletions: 1,
            unstaged_additions: 0,
            unstaged_deletions: 0,
        }
    }

    fn snapshot() -> ReviewSnapshot {
        ReviewSnapshot {
            mode: ReviewMode::Git,
            scope: DiffScope::Uncommitted,
            repo_root: "/repo".into(),
            checkout_path: "/repo".into(),
            branch: "feature/review".into(),
            detached: false,
            protected_branch: false,
            unborn_head: false,
            start_from: "main".into(),
            base_ref: "main".into(),
            refs: vec!["main".into()],
            patch: SQL.into(),
            truncated: false,
            omitted: 0,
            files: vec![entry("query.sql"), FileStatusEntry { staged: false, untracked: true, ..entry("new.txt") }],
            conflicts: Vec::new(),
            agent_lines: HashMap::new(),
            authored_files: Vec::new(),
            turns: Vec::new(),
            selected_turn: None,
            commits: Vec::new(),
        }
    }

    #[test]
    fn a_comment_that_looks_like_a_header_stays_inside_its_file() {
        let files = changes(SQL);
        assert_eq!(files.len(), 2);
        let first = &files["query.sql"].changes;
        assert_eq!((first.len(), first[0].new_start), (1, 1));
        assert!(first[0].patch.contains("--- a/query.sql\n+++ b/query.sql\n") && first[0].patch.contains("--- old comment\n+-- new comment\n"));
        assert!(files["second.txt"].changes[0].patch.ends_with("\\ No newline at end of file\n"));
    }

    #[test]
    fn each_change_is_a_patch_of_its_own() {
        let patch = "diff --git a/app.ts b/app.ts\n--- a/app.ts\n+++ b/app.ts\n@@ -1,3 +1,3 @@\n a\n-b\n+B\n c\n@@ -20,3 +20,3 @@ fn x()\n x\n-y\n+Y\n z\n";
        let files = changes(patch);
        let [one, two] = &files["app.ts"].changes[..] else { panic!("two changes") };
        assert!(one.patch.contains("+B") && !one.patch.contains("+Y"));
        assert!(two.patch.contains("+Y") && !two.patch.contains("+B"));
        assert_eq!(two.patch, "diff --git a/app.ts b/app.ts\n--- a/app.ts\n+++ b/app.ts\n@@ -20,3 +20,3 @@ fn x()\n x\n-y\n+Y\n z\n");
    }

    #[test]
    fn renamed_deleted_and_binary_files_keep_their_names() {
        let patch = "diff --git a/old b.txt b/new b.txt\nsimilarity index 100%\nrename from old b.txt\nrename to new b.txt\ndiff --git a/gone.txt b/gone.txt\ndeleted file mode 100644\n--- a/gone.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-x\ndiff --git a/p.png b/p.png\nBinary files a/p.png and b/p.png differ\n";
        let files = changes(patch);
        assert_eq!((files["new b.txt"].changes.len(), files["gone.txt"].changes[0].new_start, files["p.png"].binary), (0, 0, true));
        assert!(changes("").is_empty());
    }

    #[test]
    fn comments_of_every_scope_and_checkout_are_kept_apart() {
        assert_eq!((default_scope(ReviewMode::Changes), default_scope(ReviewMode::Git)), (DiffScope::Turn { turn_index: None }, DiffScope::Uncommitted));
        let (changes, git) = (ReviewMode::Changes, ReviewMode::Git);
        let against = DiffScope::Branch { against: Some("main".into()) };
        let keys = std::collections::HashSet::from([
            scope_key(&DiffScope::Turn { turn_index: Some(0) }, changes, Some("/repo")),
            scope_key(&DiffScope::Turn { turn_index: Some(1) }, changes, Some("/repo")),
            scope_key(&DiffScope::Session, changes, Some("/repo")),
            scope_key(&DiffScope::Unstaged, git, Some("/repo")),
            scope_key(&DiffScope::Staged, git, Some("/repo")),
            scope_key(&against, git, Some("/repo")),
            scope_key(&against, git, Some("/repo/wt2")),
            scope_key(&DiffScope::Commit { sha: "abc1234".into() }, git, Some("/repo")),
        ]);
        assert_eq!(keys.len(), 8);
        // The Files tab writes its comments under this one.
        assert_eq!(scope_key(&DiffScope::Uncommitted, git, None), crate::ui::files::comments::SCOPE);
    }

    #[test]
    fn a_commit_asks_on_a_protected_branch_without_one_and_with_untracked_files() {
        let reason = |snapshot: &ReviewSnapshot, mode| commit_question(snapshot, &mode).map(|question| question.reason);
        assert_eq!(reason(&snapshot(), CommitMode::Staged), None);
        assert_eq!(reason(&snapshot(), CommitMode::All), Some(Reason::Untracked));
        assert_eq!(reason(&ReviewSnapshot { branch: "main".into(), protected_branch: true, ..snapshot() }, CommitMode::Staged), Some(Reason::Protected));
        assert_eq!(reason(&ReviewSnapshot { branch: String::new(), detached: true, ..snapshot() }, CommitMode::Staged), Some(Reason::Detached));
    }

    #[test]
    fn files_are_counted_by_their_state() {
        assert_eq!(counts(&snapshot().files), Counts { staged: 1, unstaged: 0, untracked: 1, conflicted: 0, total: 2 });
    }

    #[test]
    fn the_eval_builder_is_told_the_base_or_that_it_tunes_the_reviewer() {
        assert_eq!(
            [eval_builder(false, "main"), eval_builder(false, "INDEX"), eval_builder(false, ""), eval_builder(true, "main")],
            ["/eval-builder focus on main", "/eval-builder", "/eval-builder", "/eval-builder reviewer"]
        );
    }

    #[test]
    fn a_comment_goes_to_the_queue_and_back_unchanged() {
        let target = Target { path: "a.ts".into(), side: Side::New, start_side: Side::Old, lines: Lines { start: 3, end: 4 }, excerpt: "-a\n+b".into() };
        let written = DiffComment { id: "comment-x-1".into(), target, text: "Why?".into(), created_at: 5, author: Author { name: "You".into(), image: None }, read_only: false };
        let kept = queued(&written, || 7);
        assert_eq!((kept.id, kept.removed, kept.from_removed), (7, false, true));
        assert_eq!(shown(&kept), DiffComment { id: "7".into(), ..written });
        assert_eq!(queued(&shown(&kept), || unreachable!("it has an id")), kept);
    }

    #[test]
    fn files_stand_under_their_folders() {
        let folder = |path: &str, name: &str, children| Node::Folder { path: path.into(), name: name.into(), children };
        let made = tree(&["b.txt", "src/ui/a.rs", "src/b.rs", "docs/x.md"]);
        assert_eq!(made, [folder("src", "src", vec![folder("src/ui", "ui", vec![Node::File(1)]), Node::File(2)]), folder("docs", "docs", vec![Node::File(3)]), Node::File(0)]);
    }

    #[test]
    fn a_recorded_edit_shows_its_lines_with_two_around_them() {
        assert_eq!(recorded("a\nb\nc\nd\ne\nf\n", "a\nb\nc\nX\ne\nf\n"), [(' ', "b"), (' ', "c"), ('-', "d"), ('+', "X"), (' ', "e"), (' ', "f")]);
        assert!(recorded("same\n", "same").is_empty());
        assert_eq!(recorded("", "x\r\n"), [('+', "x")]);
    }

    #[test]
    fn a_script_shows_what_would_not_be_seen() {
        assert_eq!(visible_script("rm\u{200b} -rf\r\n\tx\u{202e}"), "rm\\u{200b} -rf\\u{000d}\n\tx\\u{202e}");
    }
}
