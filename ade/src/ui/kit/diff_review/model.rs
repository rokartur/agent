//! What a review shows, read from patches: files, their changes, the rows of each and the words that differ.

use std::collections::{HashMap, HashSet};
use std::hash::{Hash as _, Hasher as _};
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::SharedString;
use serde::{Deserialize, Serialize};
use unicode_segmentation::UnicodeSegmentation as _;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RowKind {
    Context,
    Add,
    Remove,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub kind: RowKind,
    pub text: SharedString,
    pub old: Option<usize>,
    pub new: Option<usize>,
}

impl Row {
    fn sign(&self) -> char {
        match self.kind {
            RowKind::Context => ' ',
            RowKind::Add => '+',
            RowKind::Remove => '-',
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Old,
    New,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Added,
    Deleted,
    Modified,
    Renamed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Unified,
    Split,
}

/// A file as it is given: its patch, or both its texts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiffFile {
    pub path: String,
    pub old_path: Option<String>,
    pub status: Option<Status>,
    pub language: Option<String>,
    pub before: Option<String>,
    pub after: Option<String>,
    pub patch: Option<String>,
    pub binary: bool,
    /// It is still being written.
    pub streaming: bool,
    /// It changed on disk after this edit.
    pub stale: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hunk {
    pub id: SharedString,
    pub old_start: usize,
    pub old_lines: usize,
    pub new_start: usize,
    pub new_lines: usize,
    pub heading: Option<SharedString>,
    pub rows: Rc<[Row]>,
    pub added: usize,
    pub removed: usize,
}

impl Hunk {
    /// The line before its first one, on a side; one without lines there names that line itself, as git writes it.
    fn before(&self, side: Side) -> usize {
        let (start, lines) = match side {
            Side::Old => (self.old_start, self.old_lines),
            Side::New => (self.new_start, self.new_lines),
        };
        if lines == 0 { start } else { start - 1 }
    }

    pub fn range(&self) -> String {
        let (start, lines, word) = if self.new_lines == 0 { (self.old_start, self.old_lines, "Removed line") } else { (self.new_start, self.new_lines, "Line") };
        if lines <= 1 { format!("{word} {start}") } else { format!("{word}s {start}–{}", start + lines - 1) }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct File {
    pub id: SharedString,
    pub path: SharedString,
    pub old_path: Option<SharedString>,
    pub status: Status,
    pub language: SharedString,
    pub binary: bool,
    pub streaming: bool,
    pub stale: bool,
    pub hunks: Vec<Hunk>,
    pub added: usize,
    pub removed: usize,
    /// Its text before and after, where they were given: the lines between the changes can then be shown.
    pub texts: [Option<Rc<[SharedString]>>; 2],
}

impl File {
    /// What is decided and stepped through one by one: its changes, or the file where it has none.
    pub fn units(&self) -> Vec<SharedString> {
        if self.hunks.is_empty() { vec![format!("{}:file", self.id).into()] } else { self.hunks.iter().map(|hunk| hunk.id.clone()).collect() }
    }

    /// The text the lines between the changes are taken from.
    fn source(&self) -> Option<(Side, &Rc<[SharedString]>)> {
        let sides = [Side::Old, Side::New].into_iter().zip(&self.texts);
        sides.filter(|_| !matches!(self.status, Status::Added | Status::Deleted)).find_map(|(side, text)| Some((side, text.as_ref()?)))
    }

    /// Unchanged lines `from..from + count` of a gap.
    pub fn unchanged(&self, gap: &Gap, from: usize, count: usize) -> Vec<Row> {
        let Some((side, lines)) = self.source() else { return Vec::new() };
        let row = |index: usize| {
            let (old, new) = (gap.old_start + from + index, gap.new_start + from + index);
            let at = if side == Side::Old { old } else { new };
            Row { kind: RowKind::Context, text: lines.get(at - 1).cloned().unwrap_or_default(), old: Some(old), new: Some(new) }
        };
        (0..count).map(row).collect()
    }

    /// The digits of its highest line number.
    pub fn digits(&self) -> usize {
        self.hunks.iter().map(|hunk| (hunk.old_start + hunk.old_lines).max(hunk.new_start + hunk.new_lines)).max().unwrap_or(1).to_string().len()
    }
}

fn split_lines(text: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = text.split('\n').map(|line| line.strip_suffix('\r').unwrap_or(line)).collect();
    if lines.last() == Some(&"") {
        lines.pop();
    }
    lines
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Remove,
    Keep,
    Add,
}

/// Myers' linear-space diff, step for step as the web runs it: the same texts give the same rows.
fn myers<T: PartialEq>(a: &[T], b: &[T]) -> Vec<(Op, usize)> {
    let mut ops = Vec::new();
    walk(a, b, &mut ops);
    ops
}

fn push(ops: &mut Vec<(Op, usize)>, op: Op, count: usize) {
    match ops.last_mut() {
        _ if count == 0 => {}
        Some((last, sum)) if *last == op => *sum += count,
        _ => ops.push((op, count)),
    }
}

fn walk<T: PartialEq>(a: &[T], b: &[T], ops: &mut Vec<(Op, usize)>) {
    let prefix = a.iter().zip(b).take_while(|(a, b)| a == b).count();
    push(ops, Op::Keep, prefix);
    let (a, b) = (&a[prefix..], &b[prefix..]);
    let suffix = a.iter().rev().zip(b.iter().rev()).take_while(|(a, b)| a == b).count();
    let (a, b) = (&a[..a.len() - suffix], &b[..b.len() - suffix]);
    if a.is_empty() || b.is_empty() {
        push(ops, Op::Remove, a.len());
        push(ops, Op::Add, b.len());
    } else if let Some((x, y)) = middle_snake(a, b) {
        walk(&a[..x], &b[..y], ops);
        walk(&a[x..], &b[y..], ops);
    } else {
        push(ops, Op::Remove, a.len());
        push(ops, Op::Add, b.len());
    }
    push(ops, Op::Keep, suffix);
}

fn middle_snake<T: PartialEq>(a: &[T], b: &[T]) -> Option<(usize, usize)> {
    let (n, m) = (a.len() as isize, b.len() as isize);
    let max = (n + m + 1) / 2;
    let size = 2 * max;
    let mut forward = vec![-1isize; size as usize + 2];
    let mut backward = forward.clone();
    forward[max as usize + 1] = 0;
    backward[max as usize + 1] = 0;
    let delta = n - m;
    let odd = delta % 2 != 0;
    let (mut forward_start, mut forward_end, mut backward_start, mut backward_end) = (0, 0, 0, 0);
    let reach = |rows: &[isize], d: isize, k: isize| {
        let index = (max + k) as usize;
        if k == -d || k != d && rows[index - 1] < rows[index + 1] { rows[index + 1] } else { rows[index - 1] + 1 }
    };
    for d in 0..max {
        let mut k = -d + forward_start;
        while k <= d - forward_end {
            let mut x = reach(&forward, d, k);
            let mut y = x - k;
            while x < n && y < m && a[x as usize] == b[y as usize] {
                (x, y) = (x + 1, y + 1);
            }
            forward[(max + k) as usize] = x;
            if x > n {
                forward_end += 2;
            } else if y > m {
                forward_start += 2;
            } else if odd {
                let other = max + delta - k;
                if (0..size).contains(&other) && backward[other as usize] != -1 && x >= n - backward[other as usize] {
                    return Some((x as usize, y as usize));
                }
            }
            k += 2;
        }
        let mut k = -d + backward_start;
        while k <= d - backward_end {
            let mut x = reach(&backward, d, k);
            let mut y = x - k;
            while x < n && y < m && a[(n - x - 1) as usize] == b[(m - y - 1) as usize] {
                (x, y) = (x + 1, y + 1);
            }
            backward[(max + k) as usize] = x;
            if x > n {
                backward_end += 2;
            } else if y > m {
                backward_start += 2;
            } else if !odd {
                let other = max + delta - k;
                if (0..size).contains(&other) && forward[other as usize] != -1 {
                    let ahead = forward[other as usize];
                    if ahead >= n - x {
                        return Some((ahead as usize, (max + ahead - other) as usize));
                    }
                }
            }
            k += 2;
        }
    }
    None
}

fn diff_lines(before: &[&str], after: &[&str]) -> Vec<Row> {
    let old: HashSet<&&str> = before.iter().collect();
    let ops = if after.iter().any(|line| old.contains(line)) { myers(before, after) } else { vec![(Op::Remove, before.len()), (Op::Add, after.len())] };
    let mut rows = Vec::with_capacity(before.len().max(after.len()));
    let (mut removed, mut added) = (Vec::new(), Vec::new());
    let (mut old, mut new) = (0, 0);
    for (op, count) in ops {
        for _ in 0..count {
            match op {
                Op::Keep => {
                    rows.append(&mut removed);
                    rows.append(&mut added);
                    (old, new) = (old + 1, new + 1);
                    rows.push(Row { kind: RowKind::Context, text: after[new - 1].to_owned().into(), old: Some(old), new: Some(new) });
                }
                Op::Remove => {
                    old += 1;
                    removed.push(Row { kind: RowKind::Remove, text: before[old - 1].to_owned().into(), old: Some(old), new: None });
                }
                Op::Add => {
                    new += 1;
                    added.push(Row { kind: RowKind::Add, text: after[new - 1].to_owned().into(), old: None, new: Some(new) });
                }
            }
        }
    }
    rows.append(&mut removed);
    rows.append(&mut added);
    rows
}

/// The changed runs of `rows`: each a run of removed lines and the added ones after it, then what stands between.
fn runs(rows: &[Row]) -> impl Iterator<Item = (Range<usize>, Range<usize>)> {
    let mut at = 0;
    std::iter::from_fn(move || {
        at += rows[at..].iter().take_while(|row| row.kind == RowKind::Context).count();
        let removed = at..at + rows[at..].iter().take_while(|row| row.kind == RowKind::Remove).count();
        let added = removed.end..removed.end + rows[removed.end..].iter().take_while(|row| row.kind == RowKind::Add).count();
        at = added.end;
        (removed.start < added.end).then_some((removed, added))
    })
}

pub type Ranges = Vec<Range<usize>>;

/// The words of a line and what is between them, as Chromium cuts it: "a.b" and "a:b" are three, while "1.5" is one.
fn split(text: &str) -> Vec<&str> {
    let mut words = Vec::new();
    for word in text.split_word_bounds() {
        let mut from = 0;
        for (at, sign) in word.match_indices(['.', ':']) {
            let digit = |char: Option<char>| char.is_some_and(char::is_numeric);
            if word.len() == sign.len() || digit(word[..at].chars().next_back()) && digit(word[at + 1..].chars().next()) {
                continue;
            }
            words.extend([&word[from..at], sign]);
            from = at + 1;
        }
        words.push(&word[from..]);
    }
    words
}

/// The words that differ between a removed line and the added one it is paired with, none when they share less than half.
fn changed_words(before: &str, after: &str) -> Option<(Ranges, Ranges)> {
    let length = |text: &str| text.chars().map(char::len_utf16).sum::<usize>();
    let (old, new) = (length(before), length(after));
    if before == after || old > 1000 || new > 1000 {
        return None;
    }
    let (a, b) = (split(before), split(after));
    let (mut removed, mut added) = (Ranges::new(), Ranges::new());
    let extend = |ranges: &mut Ranges, at: &mut usize, word: &str| {
        let end = *at + word.len();
        match ranges.last_mut() {
            Some(last) if last.end == *at => last.end = end,
            _ => ranges.push(*at..end),
        }
        *at = end;
    };
    let (mut from, mut to, mut left, mut right, mut same) = (0, 0, 0, 0, 0);
    for (op, count) in myers(&a, &b) {
        for _ in 0..count {
            match op {
                Op::Keep => {
                    (from, to) = (from + a[left].len(), to + a[left].len());
                    same += length(a[left]);
                    (left, right) = (left + 1, right + 1);
                }
                Op::Remove => {
                    extend(&mut removed, &mut from, a[left]);
                    left += 1;
                }
                Op::Add => {
                    extend(&mut added, &mut to, b[right]);
                    right += 1;
                }
            }
        }
    }
    (4 * same >= old + new).then(|| (joined(removed, before), joined(added, after)))
}

/// Ranges with only blanks between them are one.
fn joined(ranges: Ranges, text: &str) -> Ranges {
    let mut joined = Ranges::new();
    for range in ranges {
        match joined.last_mut() {
            Some(last) if text[last.end..range.start].trim().is_empty() => last.end = range.end,
            _ => joined.push(range),
        }
    }
    joined.retain(|range| !text[range.clone()].trim().is_empty());
    joined
}

/// The rows that say the same line before and after, each by the other's place.
pub fn partners(rows: &[Row]) -> HashMap<usize, usize> {
    runs(rows).flat_map(|(removed, added)| removed.zip(added)).flat_map(|(old, new)| [(old, new), (new, old)]).collect()
}

/// The words of a row that its partner does not have.
pub fn words(rows: &[Row], row: usize, partner: usize) -> Ranges {
    let (old, new) = (row.min(partner), row.max(partner));
    changed_words(&rows[old].text, &rows[new].text).map(|(before, after)| if row == old { before } else { after }).unwrap_or_default()
}

/// The rows side by side, by their places.
pub fn pairs(rows: &[Row]) -> Vec<[Option<usize>; 2]> {
    let mut pairs = Vec::with_capacity(rows.len());
    let mut at = 0;
    for (removed, added) in runs(rows) {
        pairs.extend((at..removed.start).map(|row| [Some(row), Some(row)]));
        at = added.end;
        let length = removed.len().max(added.len());
        let of = |range: &Range<usize>, index: usize| Some(range.start + index).filter(|row| *row < range.end);
        pairs.extend((0..length).map(|index| [of(&removed, index), of(&added, index)]));
    }
    pairs.extend((at..rows.len()).map(|row| [Some(row), Some(row)]));
    pairs
}

/// The rows with lines that changed only in their blanks as unchanged ones.
pub fn without_whitespace(rows: &[Row]) -> Vec<Row> {
    let bare = |row: &Row| row.text.chars().filter(|char| !char.is_whitespace()).collect::<String>();
    let mut out = Vec::with_capacity(rows.len());
    let mut at = 0;
    for (removed, added) in runs(rows) {
        out.extend_from_slice(&rows[at..removed.start]);
        at = added.end;
        let same = removed.len() == added.len() && removed.clone().zip(added.clone()).all(|(old, new)| bare(&rows[old]) == bare(&rows[new]));
        if same {
            out.extend(removed.zip(added).map(|(old, new)| Row { kind: RowKind::Context, text: rows[new].text.clone(), old: rows[old].old, new: rows[new].new }));
        } else {
            out.extend_from_slice(&rows[removed.start..added.end]);
        }
    }
    out.extend_from_slice(&rows[at..]);
    out
}

/// Unchanged lines around a change.
const CONTEXT: usize = 3;

fn hunk(rows: Vec<Row>, old_start: usize, new_start: usize, heading: Option<SharedString>) -> Hunk {
    let count = |kind| rows.iter().filter(|row| row.kind == kind).count();
    let (added, removed) = (count(RowKind::Add), count(RowKind::Remove));
    Hunk { id: SharedString::default(), old_start, old_lines: rows.len() - added, new_start, new_lines: rows.len() - removed, heading, added, removed, rows: rows.into() }
}

fn hunks_of_texts(rows: &[Row]) -> Vec<Hunk> {
    let mut spans: Vec<Range<usize>> = Vec::new();
    for (index, _) in rows.iter().enumerate().filter(|(_, row)| row.kind != RowKind::Context) {
        let span = index.saturating_sub(CONTEXT)..(index + CONTEXT + 1).min(rows.len());
        match spans.last_mut() {
            Some(last) if span.start <= last.end => last.end = span.end,
            _ => spans.push(span),
        }
    }
    let first = |rows: &[Row], before: &[Row], line: fn(&Row) -> Option<usize>| rows.iter().find_map(line).or_else(|| before.iter().rev().find_map(line)).unwrap_or(0);
    spans
        .into_iter()
        .map(|span| {
            let (own, before) = (&rows[span.clone()], &rows[..span.start]);
            hunk(own.to_vec(), first(own, before, |row| row.old), first(own, before, |row| row.new), None)
        })
        .collect()
}

/// The numbers of `@@ -1,3 +1,4 @@ heading`.
fn hunk_header(line: &str) -> Option<([usize; 4], &str)> {
    let (ranges, heading) = line.strip_prefix("@@ -")?.split_once(" @@")?;
    let (old, new) = ranges.split_once(" +")?;
    let range = |range: &str| {
        let (start, lines) = range.split_once(',').unwrap_or((range, "1"));
        Some((start.parse().ok()?, lines.parse().ok()?))
    };
    let ((old_start, old_lines), (new_start, new_lines)) = (range(old)?, range(new)?);
    Some(([old_start, old_lines, new_start, new_lines], heading.strip_prefix(' ').unwrap_or(heading)))
}

fn hunks_of_patch(patch: &str) -> Vec<Hunk> {
    let mut hunks = Vec::new();
    let mut open: Option<(Vec<Row>, usize, usize, Option<SharedString>)> = None;
    let (mut old, mut new) = (1, 1);
    let next = |number: &mut usize| {
        *number += 1;
        Some(*number - 1)
    };
    for line in split_lines(patch) {
        if line.starts_with("diff --git ") {
            break;
        }
        if line.starts_with("@@") {
            hunks.extend(open.take().map(|(rows, old, new, heading)| hunk(rows, old, new, heading)));
            let header = hunk_header(line);
            if let Some(([old_start, _, new_start, _], _)) = header {
                (old, new) = (old_start, new_start);
            }
            let heading = header.map(|(_, heading)| heading.trim()).filter(|heading| !heading.is_empty());
            open = Some((Vec::new(), old, new, heading.map(|heading| heading.to_owned().into())));
            continue;
        }
        let Some((rows, ..)) = &mut open else { continue };
        let row = |kind, text: &str, old, new| Row { kind, text: text.to_owned().into(), old, new };
        match line.chars().next() {
            Some('+') => rows.push(row(RowKind::Add, &line[1..], None, next(&mut new))),
            Some('-') => rows.push(row(RowKind::Remove, &line[1..], next(&mut old), None)),
            Some(' ') => rows.push(row(RowKind::Context, &line[1..], next(&mut old), next(&mut new))),
            None => rows.push(row(RowKind::Context, "", next(&mut old), next(&mut new))),
            _ => {}
        }
    }
    hunks.extend(open.map(|(rows, old, new, heading)| hunk(rows, old, new, heading)));
    hunks
}

fn infer_status(file: &DiffFile, hunks: &[Hunk]) -> Status {
    if file.old_path.as_ref().is_some_and(|old| *old != file.path) {
        return Status::Renamed;
    }
    match (&file.before, &file.after, &file.patch, hunks) {
        (None, Some(_), None, _) => Status::Added,
        (Some(_), None, None, _) => Status::Deleted,
        (.., [hunk]) if hunk.old_start == 0 && hunk.old_lines == 0 && hunk.removed == 0 => Status::Added,
        (.., [hunk]) if hunk.new_start == 0 && hunk.new_lines == 0 && hunk.added == 0 => Status::Deleted,
        _ => Status::Modified,
    }
}

fn normalize(file: &DiffFile, id: String) -> File {
    let mut hunks = match (&file.patch, &file.before, &file.after) {
        _ if file.binary => Vec::new(),
        (Some(patch), ..) => hunks_of_patch(patch),
        (None, None, None) => Vec::new(),
        (None, before, after) => {
            let lines = |text: &Option<String>| text.clone().unwrap_or_default();
            let (before, after) = (lines(before), lines(after));
            hunks_of_texts(&diff_lines(&split_lines(&before), &split_lines(&after)))
        }
    };
    // A change is the same one while its lines are, whatever stands around it.
    let mut seen = HashMap::new();
    for hunk in &mut hunks {
        let mut hasher = std::hash::DefaultHasher::new();
        (hunk.old_start, hunk.old_lines).hash(&mut hasher);
        hunk.rows.iter().for_each(|row| (row.kind, &row.text).hash(&mut hasher));
        let key = hasher.finish();
        let count = seen.entry(key).and_modify(|count| *count += 1).or_insert(0);
        hunk.id = if *count == 0 { format!("{id}:{key:x}") } else { format!("{id}:{key:x}-{count}") }.into();
    }
    let status = file.status.unwrap_or_else(|| infer_status(file, &hunks));
    let lines = |text: &String| split_lines(text).into_iter().map(|line| line.to_owned().into()).collect();
    let texts = [file.before.as_ref().map(lines), file.after.as_ref().map(lines)];
    let extension = file.path.rsplit_once('.').map(|(_, extension)| extension).filter(|extension| !extension.is_empty() && extension.chars().all(|char| char.is_ascii_alphanumeric()));
    File {
        id: id.into(),
        path: file.path.clone().into(),
        old_path: file.old_path.clone().filter(|old| *old != file.path).map(Into::into),
        status,
        language: file.language.clone().or_else(|| extension.map(str::to_lowercase)).unwrap_or_default().into(),
        binary: file.binary,
        streaming: file.streaming,
        stale: file.stale,
        added: hunks.iter().map(|hunk| hunk.added).sum(),
        removed: hunks.iter().map(|hunk| hunk.removed).sum(),
        hunks,
        texts,
    }
}

/// The files as they are shown; `kept` gives the one it was before where nothing in it changed.
pub fn files(input: &[DiffFile], mut kept: impl FnMut(&str, &DiffFile) -> Option<Rc<File>>) -> Vec<Rc<File>> {
    let mut counts = HashMap::new();
    input
        .iter()
        .map(|file| {
            let count = counts.entry(&file.path).and_modify(|count| *count += 1).or_insert(1);
            let id = if *count == 1 { file.path.clone() } else { format!("{}#{count}", file.path) };
            kept(&id, file).unwrap_or_else(|| Rc::new(normalize(file, id)))
        })
        .collect()
}

/// The files of a `git diff`, each with its own patch.
pub fn parse_patch(diff: &str) -> Vec<DiffFile> {
    let mut files: Vec<DiffFile> = Vec::new();
    let mut file: Option<(DiffFile, Vec<&str>)> = None;
    let mut close = |file: Option<(DiffFile, Vec<&str>)>| {
        files.extend(file.map(|(mut file, patch)| {
            file.patch = (!file.binary).then(|| patch.join("\n"));
            file
        }));
    };
    for line in split_lines(diff) {
        // The last " b/" parts the paths, as the web's greedy expression did.
        if let Some((old, new)) = line.strip_prefix("diff --git a/").and_then(|paths| paths.rsplit_once(" b/")) {
            close(file.take());
            file = Some((DiffFile { path: new.into(), old_path: (old != new).then(|| old.into()), ..Default::default() }, Vec::new()));
            continue;
        }
        // A patch without git's own line starts its next file at "--- ".
        if line.starts_with("--- ") && file.as_ref().is_none_or(|(file, patch)| file.path.is_empty() || !patch.is_empty()) {
            close(file.take());
            file = Some(Default::default());
        }
        let Some((file, patch)) = &mut file else { continue };
        if line.starts_with("@@") || !patch.is_empty() {
            patch.push(line);
        } else if line.starts_with("new file mode") {
            file.status = Some(Status::Added);
        } else if line.starts_with("deleted file mode") {
            file.status = Some(Status::Deleted);
        } else if let Some(path) = line.strip_prefix("rename from ") {
            file.old_path = Some(path.into());
        } else if let Some(path) = line.strip_prefix("rename to ") {
            (file.path, file.status) = (path.into(), Some(Status::Renamed));
        } else if line.starts_with("Binary files") {
            file.binary = true;
        } else if let Some(path) = line.strip_prefix("+++ ").filter(|path| *path != "/dev/null") {
            file.path = path.strip_prefix("b/").unwrap_or(path).into();
        } else if let Some(path) = line.strip_prefix("--- ").filter(|path| *path != "/dev/null" && file.path.is_empty()) {
            file.path = path.strip_prefix("a/").unwrap_or(path).into();
        }
    }
    close(file);
    files.retain(|file| !file.path.is_empty());
    files
}

/// The files of git's own diff. It is parted only at "diff --git ", which no line of a file can start with there, so a
/// line like SQL's "-- " never reads as a file's header.
pub fn parse_git_patch(patch: &str) -> Vec<DiffFile> {
    let mut sections: Vec<String> = Vec::new();
    for line in patch.split('\n') {
        match sections.last_mut().filter(|_| !line.starts_with("diff --git ")) {
            Some(section) => {
                section.push('\n');
                section.push_str(line);
            }
            None => sections.push(line.to_owned()),
        }
    }
    let files = sections.iter().filter(|section| !section.trim().is_empty()).flat_map(|section| {
        let Some(boundary) = section.find("\n@@ ") else { return parse_patch(section) };
        let mut files = parse_patch(&section[..boundary]);
        files.iter_mut().for_each(|file| file.patch = Some(section[boundary + 1..].to_owned()));
        files
    });
    files.collect()
}

/// Whether "Hide tests" hides it.
pub fn is_test_file(path: &str) -> bool {
    let path = path.replace('\\', "/").to_lowercase();
    let mut parts = path.split('/').collect::<Vec<_>>();
    let name = parts.pop().unwrap_or_default();
    if parts.iter().any(|part| matches!(*part, "__tests__" | "tests" | "e2e")) {
        return true;
    }
    let Some((stem, extension)) = name.rsplit_once('.') else { return false };
    let plain = !extension.is_empty() && extension.chars().all(|char| char.is_ascii_alphanumeric());
    plain && (stem.ends_with("_test") || [".test", ".spec", ".e2e"].iter().any(|end| stem.ends_with(end)))
}

/// The comments where their lines went when a fresh diff moved them; one whose lines are gone stays where it was.
pub fn relocate(comments: &[DiffComment], files: &[Rc<File>]) -> Vec<DiffComment> {
    let moved = |comment: &DiffComment| {
        let file = files.iter().find(|file| *file.path == comment.target.path)?;
        let unsigned = |line: &'_ str| line.strip_prefix(['+', '-', ' ']).unwrap_or(line).to_owned();
        let wanted: Vec<String> = comment.target.excerpt.lines().map(unsigned).map(|line| line.trim().to_owned()).filter(|line| !line.is_empty()).collect();
        let line = |row: &Row| if comment.target.side == Side::Old { row.old } else { row.new };
        let lines: Vec<(usize, &str)> = file.hunks.iter().flat_map(|hunk| hunk.rows.iter()).filter_map(|row| Some((line(row)?, row.text.trim()))).collect();
        let Lines { start, end } = comment.target.lines;
        let here = lines.iter().filter(|(line, _)| (start..=end).contains(line)).map(|(_, text)| *text);
        if wanted.is_empty() || here.take(wanted.len()).eq(wanted.iter().map(String::as_str)) {
            return None;
        }
        let found = lines.windows(wanted.len()).filter(|window| window.iter().map(|(_, text)| *text).eq(wanted.iter().map(String::as_str)));
        let found = found.min_by_key(|window| window[0].0.abs_diff(start))?;
        let lines = Lines { start: found[0].0, end: found[found.len() - 1].0 };
        Some(DiffComment { target: Target { lines, ..comment.target.clone() }, ..comment.clone() })
    };
    comments.iter().map(|comment| moved(comment).unwrap_or_else(|| comment.clone())).collect()
}

/// A place "Find in diff" found: the bytes of a row that hold it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    pub file: SharedString,
    pub hunk: usize,
    pub row: usize,
    pub line: Option<usize>,
    pub range: Range<usize>,
}

/// The bytes of `text` where `needle` stands, whichever case its letters have. The find field takes no tabs, so those
/// between the letters do not count.
pub fn occurrences(text: &str, needle: &str) -> Ranges {
    let fold = |text: &str| text.replace('\t', "").to_ascii_lowercase();
    let needle = fold(needle);
    if needle.is_empty() {
        return Ranges::new();
    }
    let bare = fold(text);
    let found = bare.match_indices(&needle).map(|(at, found)| at..at + found.len());
    if bare.len() == text.len() {
        return found.collect();
    }
    // Where each byte that is left stands in the whole text.
    let places: Vec<usize> = text.bytes().enumerate().filter(|(_, byte)| *byte != b'\t').map(|(at, _)| at).collect();
    found.map(|range| places[range.start]..places[range.end - 1] + 1).collect()
}

pub fn find(files: &[Rc<File>], query: &str) -> Vec<Match> {
    let needle = query.trim();
    let mut matches = Vec::new();
    for file in files {
        for (hunk, of) in file.hunks.iter().enumerate() {
            for (row, text) in of.rows.iter().enumerate() {
                matches.extend(occurrences(&text.text, needle).into_iter().map(|range| Match { file: file.id.clone(), hunk, row, line: text.new.or(text.old), range }));
            }
        }
    }
    matches
}

/// Unchanged lines that are not shown, over a change or after the last.
#[derive(Clone, Debug, PartialEq)]
pub struct Gap {
    pub old_start: usize,
    pub new_start: usize,
    /// None after the last change of a file whose length is not known.
    pub count: Option<usize>,
    pub edge: Edge,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Start,
    Middle,
    End,
}

/// The gap over each change, then the one after the last if there is one.
pub fn gaps(file: &File) -> (Vec<Gap>, Option<Gap>) {
    let mut over = Vec::with_capacity(file.hunks.len());
    let (mut old_start, mut new_start) = (1, 1);
    for (index, hunk) in file.hunks.iter().enumerate() {
        let edge = if index == 0 { Edge::Start } else { Edge::Middle };
        over.push(Gap { old_start, new_start, count: Some((hunk.before(Side::Old) + 1).saturating_sub(old_start)), edge });
        (old_start, new_start) = (hunk.before(Side::Old) + hunk.old_lines + 1, hunk.before(Side::New) + hunk.new_lines + 1);
    }
    let ends = !file.hunks.is_empty() && !matches!(file.status, Status::Added | Status::Deleted) && !file.streaming;
    let count = file.source().map(|(side, lines)| (lines.len() + 1).saturating_sub(if side == Side::Old { old_start } else { new_start }));
    (over, ends.then_some(Gap { old_start, new_start, count, edge: Edge::End }))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Author {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lines {
    pub start: usize,
    pub end: usize,
}

/// A comment as the web keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffComment {
    pub id: String,
    #[serde(flatten)]
    pub target: Target,
    pub text: String,
    /// Milliseconds since 1970.
    pub created_at: i64,
    pub author: Author,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub read_only: bool,
}

/// The lines a comment is on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub path: String,
    pub side: Side,
    pub start_side: Side,
    pub lines: Lines,
    /// Each line with its sign.
    pub excerpt: String,
}

/// The column a line is taken from: both sides in one, or one of the two.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Column {
    Unified,
    Of(Side),
}

pub fn target(path: &str, rows: &[&Row], column: Column) -> Option<Target> {
    let side = |row: &Row| match column {
        Column::Of(side) => side,
        Column::Unified if row.kind == RowKind::Remove => Side::Old,
        Column::Unified => Side::New,
    };
    let line = |row: &Row| if side(row) == Side::Old { row.old } else { row.new };
    let (first, last) = (rows.first()?, rows.last()?);
    let excerpt = rows.iter().map(|row| format!("{}{}", row.sign(), row.text)).collect::<Vec<_>>().join("\n");
    Some(Target { path: path.into(), side: side(last), start_side: side(first), lines: Lines { start: line(first)?, end: line(last)? }, excerpt })
}

/// Where a comment on a row would end: the line it has on each side the column shows.
pub fn positions(row: &Row, column: Column) -> impl Iterator<Item = (Side, usize)> {
    let old = row.old.filter(|_| column == Column::Of(Side::Old) || column == Column::Unified && row.kind != RowKind::Add);
    let new = row.new.filter(|_| column == Column::Of(Side::New) || column == Column::Unified && row.kind != RowKind::Remove);
    old.map(|line| (Side::Old, line)).into_iter().chain(new.map(|line| (Side::New, line)))
}

impl Target {
    /// "Line 4", "Removed lines 2–3" or, over both sides, "Lines −2 to +4".
    pub fn describe(&self) -> String {
        let Lines { start, end } = self.lines;
        let removed = self.excerpt.split('\n').filter(|line| line.starts_with('-')).count();
        if self.side != self.start_side || removed > 0 && removed < self.excerpt.split('\n').count() {
            let sign = |side| if side == Side::Old { '−' } else { '+' };
            return format!("Lines {}{start} to {}{end}", sign(self.start_side), sign(self.side));
        }
        let word = if self.side == Side::Old { "Removed line" } else { "Line" };
        if start == end { format!("{word} {start}") } else { format!("{word}s {start}–{end}") }
    }

    /// "line 4" or "lines 2–4".
    pub fn range(&self) -> String {
        let Lines { start, end } = self.lines;
        if start != end || self.side != self.start_side { format!("lines {start}–{end}") } else { format!("line {start}") }
    }

    /// Whether all of it was added, removed, or some of both.
    pub fn change(&self) -> Option<&'static str> {
        let has = |sign: char| self.excerpt.split('\n').any(|line| line.starts_with(sign));
        let context = self.excerpt.split('\n').any(|line| !line.starts_with(['+', '-']));
        match (has('-'), has('+')) {
            (true, true) => Some("changed"),
            (true, false) if !context => Some("removed"),
            (false, true) if !context => Some("added"),
            _ => None,
        }
    }
}

/// A file's place in the tree of folders; a folder that holds only a folder is one with it.
#[derive(Debug, PartialEq)]
pub enum Node {
    Folder {
        path: String,
        name: String,
        children: Vec<Node>,
    },
    /// By its place among the files.
    File(usize),
}

pub fn tree(files: &[Rc<File>]) -> Vec<Node> {
    let mut root = Vec::new();
    for (index, file) in files.iter().enumerate() {
        let mut level = &mut root;
        let mut parts: Vec<&str> = file.path.split('/').collect();
        parts.pop();
        for depth in 0..parts.len() {
            let path = parts[..=depth].join("/");
            let at = level.iter().position(|node| matches!(node, Node::Folder { path: known, .. } if *known == path)).unwrap_or_else(|| {
                level.push(Node::Folder { path, name: parts[depth].into(), children: Vec::new() });
                level.len() - 1
            });
            let Node::Folder { children, .. } = &mut level[at] else { unreachable!("it was found as a folder") };
            level = children;
        }
        level.push(Node::File(index));
    }
    root.into_iter().map(compact).collect()
}

fn compact(node: Node) -> Node {
    match node {
        Node::Folder { name, mut children, .. } if matches!(children[..], [Node::Folder { .. }]) => {
            let Some(Node::Folder { path, name: inner, children }) = children.pop() else { unreachable!("it holds one folder") };
            compact(Node::Folder { path, name: format!("{name}/{inner}"), children })
        }
        Node::Folder { path, name, children } => Node::Folder { path, name, children: children.into_iter().map(compact).collect() },
        file => file,
    }
}

pub fn plural(count: usize, word: &str) -> String {
    format!("{count} {word}{}", if count == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_comment_is_stored_as_the_web_stored_it() {
        let stored =
            r#"{"path":"a.rs","side":"new","startSide":"new","lines":{"start":2,"end":3},"excerpt":"+b\n+c","id":"comment-x-1","text":"Why?","createdAt":1700000000000,"author":{"name":"You"}}"#;
        let comment: DiffComment = serde_json::from_str(stored).expect("the web's own shape");
        assert_eq!(serde_json::to_value(&comment).expect("plain data"), serde_json::from_str::<serde_json::Value>(stored).expect("it is JSON"));
    }
}
