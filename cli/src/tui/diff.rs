//! A diff for the full-screen view: old and new line numbers in a gutter, the code highlighted by its language.

use super::*;
use render::Color;
use std::sync::{LazyLock, Mutex};
use syntect::easy::HighlightLines;
use syntect::highlighting::{FontStyle, Theme};
use syntect::parsing::{SyntaxReference, SyntaxSet};
use two_face::theme::LazyThemeSet;

pub(super) static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(two_face::syntax::extra_no_newlines);
static THEMES: LazyLock<LazyThemeSet> = LazyLock::new(|| two_face::theme::extra().into());
/// The `syntax_theme` setting, one of `settings::SYNTAX_THEMES`.
static SYNTAX_THEME: Mutex<&str> = Mutex::new("auto");

pub(super) fn set_syntax_theme(name: &str) {
    *SYNTAX_THEME.lock().unwrap() = settings::SYNTAX_THEMES.iter().find(|known| **known == name).copied().unwrap_or("auto");
}

/// The theme code is highlighted with: `auto` is OneHalfDark, recolored for the TUI theme like the house colors; a
/// named one goes out `exact`, as its author picked it.
#[derive(Clone, Copy)]
pub(super) struct SyntaxTheme {
    pub name: &'static str,
    pub theme: &'static Theme,
    pub exact: bool,
}

pub(super) fn syntax_theme() -> SyntaxTheme {
    let name = *SYNTAX_THEME.lock().unwrap();
    let exact = name != "auto";
    let theme = THEMES.get(if exact { name } else { "OneHalfDark" }).expect("SYNTAX_THEMES lists two_face's names");
    SyntaxTheme { name, theme, exact }
}

/// Vivid dark diff backgrounds (`palette.rs` maps them to crisp light-mode counterparts).
const ADDED_BG: Color = Color::Rgb(0x1b4d2e);
const REMOVED_BG: Color = Color::Rgb(0x5c1f28);
/// Longer diffs, lockfiles mostly, show uncolored: highlighting them would hold the UI thread for a visible moment.
pub(super) const HIGHLIGHTED_LINES: usize = 5000;

/// `file`'s hunks, each line as "old new ±code". Removed lines are highlighted as the old file reads and the others
/// as the new one, so a string or comment opened on one side does not color the other.
pub(super) fn diff_lines(file: &FileChange) -> Vec<Line> {
    let syntax = if file.diff.lines().count() > HIGHLIGHTED_LINES { SYNTAXES.find_syntax_plain_text() } else { syntax_for(&file.path) };
    // No line number passes the last hunk's start plus the diff's length.
    let last = file.diff.lines().filter_map(hunk_start).map(|(old, new)| old.max(new)).max().unwrap_or(0) + file.diff.lines().count();
    let digits = last.to_string().len() + 1;
    let theme = syntax_theme();
    let (mut old_side, mut new_side) = (HighlightLines::new(syntax, theme.theme), HighlightLines::new(syntax, theme.theme));
    let (mut old, mut new) = (0, 0);
    let mut lines = Vec::new();
    for line in file.diff.lines().skip_while(|line| !line.starts_with("@@")) {
        if let Some((old_start, new_start)) = hunk_start(line) {
            (old, new) = (old_start, new_start);
            (old_side, new_side) = (HighlightLines::new(syntax, theme.theme), HighlightLines::new(syntax, theme.theme));
            lines.push(vec![span(line, MUTED)]);
            continue;
        }
        let (marker, code) = line.split_at(line.len().min(1));
        let number = |n: usize| format!("{n:>digits$}");
        let blank = " ".repeat(digits);
        let (gutter, bg, side) = match marker {
            "+" => {
                new += 1;
                (format!("{blank}{} +", number(new)), Some(ADDED_BG), &mut new_side)
            }
            "-" => {
                old += 1;
                (format!("{}{blank} -", number(old)), Some(REMOVED_BG), &mut old_side)
            }
            // Some tools strip the space off a blank context line.
            " " | "" => {
                old += 1;
                new += 1;
                // Context lines carry state into both sides.
                let _ = old_side.highlight_line(code, &SYNTAXES);
                (format!("{}{}  ", number(old), number(new)), None, &mut new_side)
            }
            // "\ No newline at end of file"
            _ => {
                lines.push(vec![span(line, DIM)]);
                continue;
            }
        };
        let marker_style = match bg {
            Some(ADDED_BG) => OK,
            Some(_) => ERROR,
            None => DIM,
        };
        let mut row = vec![span(gutter, marker_style), span(" ", PLAIN)];
        row.extend(highlighted(side, code, theme.exact).into_iter().map(|mut piece| {
            piece.style.bg = bg;
            piece
        }));
        lines.push(row);
    }
    if lines.is_empty() {
        lines.push(vec![span("  No text diff: a binary file, a mode change or an untracked directory.", MUTED)]);
    }
    lines
}

/// The 1-based first old and new line numbers in a "@@ -12,3 +12,4 @@" header.
fn hunk_start(line: &str) -> Option<(usize, usize)> {
    let mut ranges = line.strip_prefix("@@ ")?.split(' ');
    let start = |range: Option<&str>, sign: char| range?.strip_prefix(sign)?.split(',').next()?.parse::<usize>().ok();
    let (old, new) = (start(ranges.next(), '-')?, start(ranges.next(), '+')?);
    // The counters step before each line; an empty side starts at 0.
    Some((old.saturating_sub(1), new.saturating_sub(1)))
}

fn syntax_for(path: &str) -> &'static SyntaxReference {
    let path = Path::new(path);
    let extension = path.extension().map(|ext| ext.to_string_lossy());
    let name = path.file_name().map(|name| name.to_string_lossy());
    // Sublime syntaxes list names like "Makefile" and "Dockerfile" among their extensions.
    [extension, name].into_iter().flatten().find_map(|key| SYNTAXES.find_syntax_by_extension(&key)).unwrap_or_else(|| SYNTAXES.find_syntax_plain_text())
}

pub(super) fn highlighted(side: &mut HighlightLines, code: &str, exact: bool) -> Line {
    let Ok(pieces) = side.highlight_line(code, &SYNTAXES) else { return vec![span(code, PLAIN)] };
    pieces
        .into_iter()
        .map(|(style, text)| {
            let color = style.foreground;
            let rgb = (u32::from(color.r) << 16) | (u32::from(color.g) << 8) | u32::from(color.b);
            let mut out = Style { fg: if exact { Color::Exact(rgb) } else { Color::Rgb(rgb) }, ..PLAIN };
            out.bold = style.font_style.contains(FontStyle::BOLD);
            out.italic = style.font_style.contains(FontStyle::ITALIC);
            span(text, out)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(line: &Line) -> String {
        line.iter().map(|piece| piece.text.as_str()).collect()
    }

    #[test]
    fn numbers_old_and_new_lines_and_colors_rust() {
        let diff = "diff --git a/m.rs b/m.rs\n--- a/m.rs\n+++ b/m.rs\n@@ -9,3 +9,3 @@ fn main\n let a = 1;\n-let b = 2;\n+let b = 3;\n let c = 4;\n";
        let lines = diff_lines(&FileChange { path: "src/m.rs".into(), diff: diff.into() });
        let texts: Vec<String> = lines.iter().map(text).collect();
        assert_eq!(texts, ["@@ -9,3 +9,3 @@ fn main", "  9  9   let a = 1;", " 10    - let b = 2;", "    10 + let b = 3;", " 11 11   let c = 4;"]);
        let keyword = lines[1].iter().find(|piece| piece.text == "let").expect("`let` is its own piece");
        assert_ne!(keyword.style.fg, PLAIN.fg, "Rust is highlighted");
        assert!(lines[3].iter().skip(2).all(|piece| piece.style.bg == Some(ADDED_BG)));
    }

    #[test]
    fn a_diff_past_the_limit_stays_uncolored() {
        let diff = format!("@@ -0,0 +1,{0} @@\n{1}", HIGHLIGHTED_LINES, "+let a = 1;\n".repeat(HIGHLIGHTED_LINES));
        let lines = diff_lines(&FileChange { path: "m.rs".into(), diff });
        let colors: HashSet<_> = lines[1].iter().skip(2).map(|piece| format!("{:?}", piece.style.fg)).collect();
        assert_eq!(colors.len(), 1, "{:?}", lines[1]);
    }

    #[test]
    fn finds_typescript_and_makefiles() {
        assert_eq!(syntax_for("app/page.tsx").name, "TypeScriptReact");
        assert_eq!(syntax_for("Makefile").name, "Makefile");
        assert_eq!(syntax_for("notes.unknown").name, "Plain Text");
    }

    #[test]
    fn every_syntax_theme_setting_names_a_two_face_theme() {
        for name in settings::SYNTAX_THEMES.iter().skip(1) {
            assert!(THEMES.get(name).is_some(), "{name}");
        }
    }

    #[test]
    fn a_named_syntax_theme_goes_out_exact_and_auto_recolorable() {
        let mut side = HighlightLines::new(SYNTAXES.find_syntax_by_extension("rs").unwrap(), syntax_theme().theme);
        assert!(highlighted(&mut side, "let a = 1;", false).iter().all(|piece| matches!(piece.style.fg, Color::Rgb(_))));
        assert!(highlighted(&mut side, "let a = 1;", true).iter().all(|piece| matches!(piece.style.fg, Color::Exact(_))));
    }
}
