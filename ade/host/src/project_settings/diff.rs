//! A line diff for the review: what a save changes, with a few lines of context.

use super::model::{DiffKind, DiffLine};

/// Unchanged lines shown around a change.
const CONTEXT: usize = 2;
/// Past this many cells the longest-common-subsequence table would be too big: the lines between the shared head and
/// tail are shown as replaced, which is still true.
const LIMIT: usize = 4_000_000;

pub fn lines(old: &str, new: &str) -> Vec<DiffLine> {
    let (a, b): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    collapse(compare(&a, &b))
}

fn replaced<'a>(a: &[&'a str], b: &[&'a str]) -> Vec<(DiffKind, &'a str)> {
    a.iter().map(|line| (DiffKind::Remove, *line)).chain(b.iter().map(|line| (DiffKind::Add, *line))).collect()
}

fn compare<'a>(a: &[&'a str], b: &[&'a str]) -> Vec<(DiffKind, &'a str)> {
    // Trim what both ends share so the table covers only the middle.
    let head = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let tail = a[head..].iter().rev().zip(b[head..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (mid_a, mid_b) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);
    let (n, m) = (mid_a.len(), mid_b.len());
    if n.saturating_mul(m) > LIMIT {
        let mut ops: Vec<(DiffKind, &str)> = a[..head].iter().map(|line| (DiffKind::Same, *line)).collect();
        ops.extend(replaced(mid_a, mid_b));
        ops.extend(a[a.len() - tail..].iter().map(|line| (DiffKind::Same, *line)));
        return ops;
    }
    let mut table = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            table[i][j] = if mid_a[i] == mid_b[j] { table[i + 1][j + 1] + 1 } else { table[i + 1][j].max(table[i][j + 1]) };
        }
    }
    let mut ops: Vec<(DiffKind, &str)> = a[..head].iter().map(|line| (DiffKind::Same, *line)).collect();
    let (mut i, mut j) = (0, 0);
    while i < n || j < m {
        if i < n && j < m && mid_a[i] == mid_b[j] {
            ops.push((DiffKind::Same, mid_a[i]));
            i += 1;
            j += 1;
        } else if j < m && (i == n || table[i][j + 1] >= table[i + 1][j]) {
            ops.push((DiffKind::Add, mid_b[j]));
            j += 1;
        } else {
            ops.push((DiffKind::Remove, mid_a[i]));
            i += 1;
        }
    }
    ops.extend(a[a.len() - tail..].iter().map(|line| (DiffKind::Same, *line)));
    ops
}

/// Keeps `CONTEXT` unchanged lines around each change and folds the rest into one line that says how many.
fn collapse(ops: Vec<(DiffKind, &str)>) -> Vec<DiffLine> {
    let near: Vec<bool> = (0..ops.len())
        .map(|at| {
            let from = at.saturating_sub(CONTEXT);
            let to = (at + CONTEXT + 1).min(ops.len());
            ops[from..to].iter().any(|(kind, _)| *kind != DiffKind::Same)
        })
        .collect();
    let mut out = Vec::new();
    let mut skipped = 0;
    for (at, (kind, text)) in ops.into_iter().enumerate() {
        if kind == DiffKind::Same && !near[at] {
            skipped += 1;
            continue;
        }
        if skipped > 0 {
            out.push(skip(skipped));
            skipped = 0;
        }
        out.push(DiffLine { kind, text: text.to_string() });
    }
    // Nothing changed at all: the review shows no lines, not a fold of the whole file.
    if skipped > 0 && !out.is_empty() {
        out.push(skip(skipped));
    }
    out
}

fn skip(count: usize) -> DiffLine {
    DiffLine { kind: DiffKind::Skip, text: format!("{count} unchanged line{}", if count == 1 { "" } else { "s" }) }
}
