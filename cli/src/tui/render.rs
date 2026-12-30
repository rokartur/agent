use std::cell::{Cell, RefCell};
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};

use super::file_links::FileLinkMode;
use super::hidden::{CODE_END, CODE_START, reveal};
use super::palette::{Palette, Theme, color_code, dimmed_code};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

static NEXT_LINK_ID: AtomicU64 = AtomicU64::new(1);

/// Allocates a unique per-occurrence link identity shared across styled spans and wrapped rows.
pub fn next_link_id() -> u64 {
    NEXT_LINK_ID.fetch_add(1, Ordering::Relaxed)
}

pub const OSC22_POINTER: &str = "\x1b]22;pointer\x07";
pub const OSC22_DEFAULT: &str = "\x1b]22;default\x07";

/// Whether the terminal is known to support OSC 22 mouse pointer shapes cleanly.
pub fn supports_osc22(env: impl Fn(&str) -> Option<String>, is_windows: bool) -> bool {
    if env("TERM").is_some_and(|t| t == "dumb") {
        return false;
    }
    if env("TMUX").is_some() || env("STY").is_some() {
        return false;
    }
    if is_windows && env("WT_SESSION").is_none() && env("WEZTERM_EXECUTABLE").is_none() && env("TERM_PROGRAM").is_none() {
        return false;
    }
    if env("GHOSTTY_RESOURCES_DIR").is_some() || env("KITTY_WINDOW_ID").is_some() || env("WEZTERM_EXECUTABLE").is_some() {
        return true;
    }
    if let Some(tp) = env("TERM_PROGRAM") {
        let lower = tp.to_ascii_lowercase();
        if matches!(lower.as_str(), "ghostty" | "wezterm") {
            return true;
        }
    }
    if let Some(term) = env("TERM") {
        let lower = term.to_ascii_lowercase();
        if lower.contains("kitty") || lower.starts_with("foot") {
            return true;
        }
    }
    false
}

thread_local! {
    /// `(ascii_glyphs, ambiguous_wide)` for the current thread's frame render.
    static GLYPH_MODE: Cell<(bool, bool)> = const { Cell::new((false, false)) };
    /// Per-client policy for emitting OSC 8 `file://` hyperlinks.
    static FILE_LINK_MODE: RefCell<FileLinkMode> = const { RefCell::new(FileLinkMode::Direct) };
}

pub fn set_file_link_mode(mode: FileLinkMode) {
    FILE_LINK_MODE.with(|cell| *cell.borrow_mut() = mode);
}

/// Sets how glyphs are rendered and measured for the current frame, and says whether that changed.
pub fn set_glyph_mode(ascii: bool, ambiguous_wide: bool) -> bool {
    let next = (ascii, !ascii && ambiguous_wide);
    GLYPH_MODE.with(|mode| mode.replace(next)) != next
}

/// Replaces Unicode UI decoration glyphs with ASCII equivalents when `glyphs: "ascii"` is active.
pub fn to_ascii_glyphs(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '•' | '⏺' | '●' | '○' | '◌' | '◎' | '◉' | '◦' | '◐' | '◜'..='◟' | '■' | '◆' | '◇' | '◈' | '⋄' | '★' | '∴' | '✢'..='✽' | '⬛' => out.push('*'),
            '✓' | '✔' => out.push('v'),
            '✗' | '✘' | '✕' | '×' => out.push('x'),
            '❯' | '›' | '▸' | '▶' | '⏵' => out.push('>'),
            '└' => out.push_str("\\-"),
            '├' => out.push_str("|-"),
            '╭' | '╮' | '╰' | '╯' | '┌' | '┐' | '┘' | '┤' | '┬' | '┴' | '┼' => out.push('+'),
            '⎿' => out.push('\\'),
            '│' | '┃' | '╵' | '╷' | '▏' | '▎' | '▍' | '▌' | '▋' | '▊' | '▉' => out.push('|'),
            '─' | '━' | '═' | '–' | '—' | '−' => out.push('-'),
            '…' => out.push_str("..."),
            '↑' | '↗' | '▲' => out.push('^'),
            '↓' | '▾' | '⬇' => out.push('v'),
            '⏸' => out.push('='),
            '⌕' => out.push('?'),
            'ℹ' => out.push('i'),
            '→' => out.push_str("->"),
            '←' => out.push_str("<-"),
            '·' => out.push('.'),
            '’' => out.push('\''),
            '\u{a0}' => out.push(' '),
            '▁'..='▇' | '░' | '▒' | '▓' | '█' | '▐' | '▗' | '▝' => out.push('#'),
            '\u{2800}'..='\u{28FF}' => out.push('*'),
            _ => out.push(ch),
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum Color {
    #[default]
    Default,
    Ansi(u8),
    Rgb(u32),
    /// A color the theme leaves alone, as a chosen syntax theme's.
    Exact(u32),
}

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Style {
    pub fg: Color,
    pub bg: Option<Color>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    /// Swaps fg and bg, so a block glyph can leave the terminal's own background where it draws.
    pub reverse: bool,
    pub selected: bool,
    /// Behind an open dialog: `sgr` fades the colors this style resolves to.
    pub dimmed: bool,
}

impl Style {
    pub const fn fg(n: u8) -> Style {
        Style { fg: Color::Ansi(n), ..PLAIN }
    }
    pub const fn rgb(rgb: u32) -> Style {
        Style { fg: Color::Rgb(rgb), ..PLAIN }
    }
    pub const fn bold(self) -> Style {
        Style { bold: true, ..self }
    }
    pub const fn italic(self) -> Style {
        Style { italic: true, ..self }
    }
    pub const fn underline(self) -> Style {
        Style { underline: true, ..self }
    }
    pub const fn on(self, bg: u8) -> Style {
        Style { bg: Some(Color::Ansi(bg)), ..self }
    }
    pub const fn on_rgb(self, rgb: u32) -> Style {
        Style { bg: Some(Color::Rgb(rgb)), ..self }
    }

    fn sgr(&self, palette: Palette) -> String {
        let mut codes = vec!["0".to_string()];
        // With 16 colors or none a selection shows reversed.
        let selection_reversed = self.selected && matches!(palette.theme, Theme::NoColor | Theme::Ansi);
        let (fg, bg) = match self.selected {
            _ if selection_reversed => (Color::Default, None),
            true => (Color::Exact(0), Some(Color::Exact(0xffffff))),
            false => (self.fg, self.bg),
        };
        let color_code = if self.dimmed { dimmed_code } else { color_code };
        let bg = bg.and_then(|bg| color_code(bg, true, palette));
        // 16 colors often put green text on a green background: on one, the terminal's own text color.
        if bg.is_none() || palette.theme != Theme::Ansi {
            codes.extend(color_code(fg, false, palette));
        }
        codes.extend(bg);
        if self.bold {
            codes.push("1".into());
        }
        // Without colors the terminal has to fade the text itself.
        if self.dimmed && palette.theme == Theme::NoColor {
            codes.push("2".into());
        }
        if self.italic {
            codes.push("3".into());
        }
        if self.underline {
            codes.push("4".into());
        }
        if self.strikethrough {
            codes.push("9".into());
        }
        if (self.reverse && !self.selected) || selection_reversed {
            codes.push("7".into());
        }
        format!("\x1b[{}m", codes.join(";"))
    }
}

pub const PLAIN: Style = Style { fg: Color::Default, bg: None, bold: false, italic: false, underline: false, strikethrough: false, reverse: false, selected: false, dimmed: false };
pub const BRIGHT: Style = Style::rgb(0xffffff);
pub const MUTED: Style = Style::rgb(0x9e9e9e);
pub const DIM: Style = Style::rgb(0x6e6e6e);
pub const ACTIVE_TAB: Style = Style { reverse: true, ..Style::rgb(0x58a6ff).bold() };

#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub text: String,
    pub style: Style,
    /// The whole URL this text is part of, set by `wrap` so a URL split across rows opens in full.
    pub link: Option<String>,
    /// Shared identity for all spans/rows belonging to the same link occurrence, for hover highlighting.
    pub link_id: Option<u64>,
    /// Set only on the empty span `wrap` puts after the indent of a row that continues the row above: the text the break removed.
    pub run_on: Option<&'static str>,
}

impl Span {
    /// `..self.clone()` would copy the old text too, once per word of it.
    pub fn with_text(&self, text: String) -> Span {
        Span { text, style: self.style, link: self.link.clone(), link_id: self.link_id, run_on: self.run_on }
    }
}

pub type Line = Vec<Span>;

/// Tabs become four spaces and hidden characters their codes here, so `width` measures what `to_ansi` draws.
pub fn span(text: impl Into<String>, style: Style) -> Span {
    let mut text = text.into().replace('\t', "    ");
    // Binary output holds these too, and only `reveal` may mark a code.
    text.retain(|c| !matches!(c, CODE_START | CODE_END));
    let text = reveal(&text).unwrap_or(text);
    let text = if GLYPH_MODE.with(|mode| mode.get().0) { to_ascii_glyphs(&text) } else { text };
    Span { text, style, link: None, link_id: None, run_on: None }
}

/// Columns `text` takes once drawn, so a label measured before it becomes a span counts its hidden characters' codes.
pub fn width(text: &str) -> usize {
    reveal(text).map_or_else(|| drawn_width(text), |shown| drawn_width(&shown))
}

/// Columns of text out of a span. It has its codes already, and a joiner left in it must not count as hidden once cut from its word.
pub fn drawn_width(text: &str) -> usize {
    if text.bytes().all(|b| matches!(b, b' '..=b'~')) {
        return text.len();
    }
    let measure = if GLYPH_MODE.with(|mode| mode.get().1) { UnicodeWidthStr::width_cjk } else { UnicodeWidthStr::width };
    // `to_ansi` drops control characters, which unicode-width counts as one column.
    text.split(char::is_control).map(measure).sum()
}

/// A horizontal line over `cells` columns, in a terminal that draws "─" two columns wide with half as many.
pub fn rule(cells: usize) -> String {
    "─".repeat(cells / drawn_width("─"))
}

pub fn line_width(line: &Line) -> usize {
    line.iter().map(|s| drawn_width(&s.text)).sum()
}

/// Marks where the terminal cursor sits in a rendered line. A control character, so `width` counts nothing for it and wrapping and truncation ignore it.
pub const CURSOR: char = '\u{1}';

/// Removes the first `CURSOR` marker from `lines` and returns its (column, row).
pub fn take_cursor(lines: &mut [Line]) -> Option<(usize, usize)> {
    for (row, line) in lines.iter_mut().enumerate() {
        let mut column = 0;
        for span in line.iter_mut() {
            if let Some(at) = span.text.find(CURSOR) {
                span.text.remove(at);
                return Some((column + drawn_width(&span.text[..at]), row));
            }
            column += drawn_width(&span.text);
        }
    }
    None
}

/// Word-wraps styled spans to `max` columns. Each output line starts with `indent`; long words break mid-word.
pub fn wrap(spans: &[Span], max: usize, indent: &Line) -> Vec<Line> {
    let room = max.saturating_sub(line_width(indent)).max(1);
    let mut rows: Vec<(Option<&'static str>, Line)> = Vec::new();
    let mut run_on = None;
    let mut current: Line = Vec::new();
    let mut used = 0;
    for piece in spans.iter().flat_map(split_words).flat_map(mark_links) {
        if piece.text == "\n" {
            rows.push((run_on.take(), std::mem::take(&mut current)));
            used = 0;
            continue;
        }
        let piece_width = drawn_width(&piece.text);
        let is_space = piece.text.trim().is_empty();
        if used + piece_width > room && used > 0 {
            let ends_in_space = current.last().is_some_and(|s| s.text.ends_with(' '));
            rows.push((run_on, std::mem::take(&mut current)));
            run_on = Some(if is_space || ends_in_space { " " } else { "" });
            used = 0;
            if is_space {
                continue;
            }
        }
        if piece_width <= room {
            used += piece_width;
            push_span(&mut current, piece);
            continue;
        }
        for part in unbroken(&piece.text, room) {
            let w = drawn_width(part);
            if used + w > room {
                rows.push((run_on, std::mem::take(&mut current)));
                run_on = Some("");
                used = 0;
            }
            used += w;
            push_span(&mut current, piece.with_text(part.to_string()));
        }
    }
    if !current.is_empty() || rows.is_empty() {
        rows.push((run_on, current));
    }
    let mut lines = Vec::new();
    for (run_on, line) in rows {
        let mut row = indent.clone();
        if run_on.is_some() {
            row.push(Span { run_on, ..span("", PLAIN) });
        }
        row.extend(line);
        lines.push(row);
    }
    lines
}

fn split_words(s: &Span) -> Vec<Span> {
    let mut out = Vec::new();
    let mut word = String::new();
    for ch in s.text.chars() {
        if ch == ' ' || ch == '\n' {
            if !word.is_empty() {
                out.push(s.with_text(std::mem::take(&mut word)));
            }
            if ch == ' ' && s.link.is_some() {
                out.push(Span { text: " ".into(), style: s.style, link: s.link.clone(), link_id: s.link_id, run_on: None });
            } else {
                out.push(span(ch.to_string(), s.style));
            }
        } else {
            word.push(ch);
        }
    }
    if !word.is_empty() {
        out.push(s.with_text(word));
    }
    out
}

/// `text` in the parts a row may break between: graphemes, and a hidden character's code whole when `room` holds it.
fn unbroken(mut text: &str, room: usize) -> impl Iterator<Item = &str> {
    std::iter::from_fn(move || {
        let code = text.strip_prefix(CODE_START).and_then(|code| code.bytes().take(room + 1).position(|b| b == CODE_END as u8)).map(|end| end + 2);
        let end = code.or_else(|| text.graphemes(true).next().map(str::len))?;
        let (part, rest) = text.split_at(end);
        text = rest;
        Some(part)
    })
}

/// Splits a word so each http(s) URL in it is its own underlined span carrying the URL.
fn mark_links(mut word: Span) -> Vec<Span> {
    // Table rows are wrapped twice; the second pass sees each cell row's piece of a URL alone.
    if word.link.is_some() {
        if word.link_id.is_none() {
            word.link_id = Some(next_link_id());
        }
        return vec![word];
    }
    let plain = |text: &str| Span { text: text.to_string(), style: word.style, link: None, link_id: None, run_on: None };
    let mut out = Vec::new();
    let mut rest = word.text.as_str();
    while let Some((before, url, after)) = split_link(rest) {
        if !before.is_empty() {
            out.push(plain(before));
        }
        out.push(Span { text: url.to_string(), style: word.style.underline(), link: Some(url.to_string()), link_id: Some(next_link_id()), run_on: None });
        rest = after;
    }
    if !rest.is_empty() || out.is_empty() {
        out.push(plain(rest));
    }
    out
}

fn push_span(line: &mut Line, piece: Span) {
    match line.last_mut() {
        Some(last) if last.style == piece.style && last.link == piece.link && last.link_id == piece.link_id => last.text.push_str(&piece.text),
        _ => line.push(piece),
    }
}

/// "…" as this frame draws it, or dots when it does not fit `max` columns.
fn cut_mark(max: usize) -> String {
    let mark = span("…", PLAIN).text;
    if drawn_width(&mark) <= max { mark } else { ".".repeat(max) }
}

/// Cuts a line to `max` columns, ending with "…" when it had to cut.
pub fn truncate(line: &Line, max: usize) -> Line {
    if max == 0 {
        return Line::new();
    }
    if line_width(line) <= max {
        return line.clone();
    }
    let mark = cut_mark(max);
    let room = max - drawn_width(&mark);
    let mut out = Vec::new();
    let mut used = 0;
    for s in line {
        let mut text = String::new();
        for part in unbroken(&s.text, max) {
            let w = drawn_width(part);
            if used + w > room {
                out.push(Span { text, ..s.clone() });
                out.push(Span { text: mark, ..s.clone() });
                return out;
            }
            used += w;
            text.push_str(part);
        }
        out.push(Span { text, ..s.clone() });
    }
    out
}

/// Splits `line` into the parts before, inside and after display columns `from..to`.
fn split_columns(line: &Line, from: usize, to: usize) -> [Line; 3] {
    let mut parts: [Line; 3] = Default::default();
    let mut column = 0;
    for s in line {
        for grapheme in s.text.graphemes(true) {
            let w = drawn_width(grapheme);
            // A wide glyph that crosses `from` goes in the middle, or the part before would end past `from`.
            let part = if column + w <= from {
                0
            } else if column < to {
                1
            } else {
                2
            };
            match parts[part].last_mut() {
                Some(last) if last.style == s.style && last.link == s.link && last.link_id == s.link_id => last.text.push_str(grapheme),
                _ => parts[part].push(Span { text: grapheme.to_string(), style: s.style, link: s.link.clone(), link_id: s.link_id, run_on: None }),
            }
            column += w;
        }
    }
    parts
}

/// `line` with display columns `from..to` drawn as selected (black on white).
pub fn select(line: &Line, from: usize, to: usize) -> Line {
    let [mut out, mut inside, after] = split_columns(line, from, to);
    for s in &mut inside {
        s.style.selected = true;
    }
    out.extend(inside);
    out.extend(after);
    out
}

/// Marks `lines` as behind an open dialog.
pub fn dim(lines: &mut [Line]) {
    for s in lines.iter_mut().flatten() {
        s.style.dimmed = true;
    }
}

/// The plain text in display columns `from..to` of `line`, without the control characters that are not drawn.
pub fn text_in(line: &Line, from: usize, to: usize) -> String {
    let [_, inside, _] = split_columns(line, from, to);
    inside.iter().flat_map(|s| s.text.chars()).filter(|c| !c.is_control()).collect()
}

/// The text of each row's display columns `from..to`, top to bottom; a row `wrap` broke off rejoins the row above, without its indent.
pub fn plain_text(rows: &[(&Line, usize, usize)]) -> String {
    let mut lines: Vec<String> = Vec::new();
    for &(row, from, to) in rows {
        let run_on = row.iter().enumerate().find_map(|(at, s)| Some((at, s.run_on?)));
        match (run_on, lines.last_mut()) {
            (Some((at, joiner)), Some(last)) => {
                let indent = row[..at].iter().map(|s| drawn_width(&s.text)).sum();
                last.push_str(joiner);
                last.push_str(text_in(row, from.max(indent), to).trim_end());
            }
            _ => lines.push(text_in(row, from, to).trim_end().to_string()),
        }
    }
    lines.join("\n")
}

/// `line` with `overlay` drawn over its last columns up to `width`: a longer line is cut with "…", a shorter one padded.
pub fn overlay_right(line: &Line, overlay: Line, width: usize) -> Line {
    let start = width.saturating_sub(line_width(&overlay));
    // Prompt rows fill the terminal with styled spaces. Only mark hidden text.
    let mut left = line.clone();
    let mut overflow = line_width(line).saturating_sub(start);
    for s in left.iter_mut().rev() {
        if overflow == 0 {
            break;
        }
        let padding = s.text.len() - s.text.trim_end_matches(' ').len();
        let cut = padding.min(overflow);
        s.text.truncate(s.text.len() - cut);
        overflow -= cut;
        if !s.text.is_empty() {
            break;
        }
    }
    if overflow > 0 {
        left = truncate(line, start);
    }
    left.push(span(" ".repeat(start.saturating_sub(line_width(&left))), PLAIN));
    left.extend(overlay);
    left
}

/// `line` with `overlay` drawn over its middle columns, padding a line too short to reach them.
pub fn overlay_center(line: &Line, overlay: Line, width: usize) -> Line {
    let start = width.saturating_sub(line_width(&overlay)) / 2;
    let [mut out, _, after] = split_columns(line, start, start + line_width(&overlay));
    out.push(span(" ".repeat(start.saturating_sub(line_width(&out))), PLAIN));
    out.extend(overlay);
    out.extend(after);
    out
}

/// ANSI for `line`; http(s) URLs are underlined wherever they appear and carry an OSC 8 hyperlink, so the terminal
/// opens them on Cmd+click where this computer cannot open a browser, as over ssh.
fn to_ansi(line: &Line, palette: Palette) -> String {
    let mut out = String::new();
    for s in line {
        let text: String = s.text.chars().filter(|c| !c.is_control() || matches!(*c, CODE_START | CODE_END)).collect();
        if let Some(url) = &s.link {
            push_link(&mut out, s.style, &text, url, palette);
            continue;
        }
        let mut rest = text.as_str();
        while let Some((before, url, after)) = split_link(rest) {
            push_styled(&mut out, s.style, before, palette);
            push_link(&mut out, s.style.underline(), url, url, palette);
            rest = after;
        }
        push_styled(&mut out, s.style, rest, palette);
    }
    out.push_str("\x1b[0m");
    out
}

fn push_link(out: &mut String, style: Style, text: &str, url: &str, palette: Palette) {
    // is_osc8_url rejects control characters and spaces, so the URL cannot end the sequence early.
    if text.is_empty() || !super::file_links::is_osc8_url(url) {
        return push_styled(out, style, text, palette);
    }
    let effective = if let Some(rest) = url.strip_prefix("file://") {
        let mode = FILE_LINK_MODE.with(|cell| cell.borrow().clone());
        match mode {
            FileLinkMode::Suppress => return push_styled(out, style, text, palette),
            FileLinkMode::WithHost(host) if rest.starts_with('/') => format!("file://{host}{rest}"),
            _ => url.to_string(),
        }
    } else {
        url.to_string()
    };
    out.push_str(&format!("\x1b]8;;{effective}\x1b\\"));
    push_styled(out, style, text, palette);
    out.push_str("\x1b]8;;\x1b\\");
}

/// Draws `text`, the codes of hidden characters in it in the warning color.
fn push_styled(out: &mut String, style: Style, text: &str, palette: Palette) {
    // A selection or an overlay can cut a code in two; the end mark coming first tells the second half.
    let mut code = text.find([CODE_START, CODE_END]).is_some_and(|at| text[at..].starts_with(CODE_END));
    for part in text.split_inclusive([CODE_START, CODE_END]) {
        let shown = part.trim_end_matches([CODE_START, CODE_END]);
        if !shown.is_empty() {
            let style = if code { Style { fg: super::WARN.fg, ..style } } else { style };
            out.push_str(&style.sgr(palette));
            out.push_str(shown);
        }
        code = part.ends_with(CODE_START);
    }
}

/// `text` split around its first http(s) URL, without trailing punctuation or an unmatched `)`.
/// A hidden character's code ends the URL, so a click opens the address before it and never one with `U+200B` in it.
pub fn split_link(text: &str) -> Option<(&str, &str, &str)> {
    let start = [text.find("https://"), text.find("http://")].into_iter().flatten().min()?;
    let tail = &text[start..];
    let mut url = &tail[..tail.find(|c: char| c.is_whitespace() || c == CODE_START || "<>\"'`".contains(c)).unwrap_or(tail.len())];
    while let Some(last) = url.chars().last() {
        let unmatched_paren = last == ')' && url.matches(')').count() > url.matches('(').count();
        if !".,;:!?".contains(last) && !unmatched_paren {
            break;
        }
        url = &url[..url.len() - 1];
    }
    Some((&text[..start], url, &text[start + url.len()..]))
}

/// `line` with `overlay` drawn starting near display column `col` (clamped inside `0..width`).
pub fn overlay_at(line: &Line, overlay: Line, col: usize, width: usize) -> Line {
    let ow = line_width(&overlay);
    if ow == 0 || width == 0 {
        return line.clone();
    }
    let start = col.min(width.saturating_sub(ow));
    let [mut out, _, after] = split_columns(line, start, start + ow);
    out.push(span(" ".repeat(start.saturating_sub(line_width(&out))), PLAIN));
    out.extend(overlay);
    out.extend(after);
    out
}

/// Highlights every span across `rows` that belongs to the hovered link occurrence `link_id`.
pub fn highlight_link(rows: &mut [Line], link_id: u64) {
    for row in rows {
        for s in row {
            if s.link_id == Some(link_id) {
                s.style = Style { bold: true, underline: true, bg: Some(Color::Rgb(0x264f78)), ..s.style };
            }
        }
    }
}

/// Builds a compact hover tooltip showing the target URL, truncated to fit `max_width`.
pub fn link_tooltip_line(url: &str, max_width: usize) -> Line {
    let style = BRIGHT.on_rgb(0x2d333b);
    truncate(&vec![span(format!(" ↗ {url} "), style)], max_width.max(4))
}

/// The URL and optional occurrence identity covering display column `column` of `line`.
pub fn link_target_at(line: &Line, column: usize) -> Option<(String, Option<u64>)> {
    let mut col = 0;
    for s in line {
        let start = col;
        col += drawn_width(&s.text);
        if !(start..col).contains(&column) {
            continue;
        }
        if let Some(link) = &s.link {
            return Some((link.clone(), s.link_id));
        }
        return url_at(&s.text, column - start).map(|u| (u.to_string(), None));
    }
    None
}

/// The http(s) URL covering display column `column` of `line`, whole even when `wrap` split it across rows.
pub fn link_at(line: &Line, column: usize) -> Option<String> {
    link_target_at(line, column).map(|(url, _)| url)
}

fn url_at(text: &str, column: usize) -> Option<&str> {
    let mut rest = text;
    let mut col = 0;
    while let Some((before, url, after)) = split_link(rest) {
        let start = col + drawn_width(before);
        col = start + drawn_width(url);
        if (start..col).contains(&column) {
            return Some(url);
        }
        rest = after;
    }
    None
}

/// Keeps the last frame and rewrites only the rows that changed.
pub struct Screen {
    /// None: a row to rewrite even when it did not change.
    previous: Vec<Option<String>>,
}

impl Screen {
    pub fn new() -> Screen {
        Screen { previous: Vec::new() }
    }

    pub fn invalidate(&mut self) {
        self.previous.clear();
    }

    pub fn forget_rows(&mut self, rows: &[usize]) {
        for &row in rows {
            if let Some(previous) = self.previous.get_mut(row) {
                *previous = None;
            }
        }
    }

    /// Returns the rows it rewrote.
    pub fn draw(&mut self, out: &mut impl Write, rows: Vec<Line>, cursor: Option<(u16, u16)>, palette: Palette) -> std::io::Result<Vec<usize>> {
        let rows: Vec<Option<String>> = rows.iter().map(|row| Some(to_ansi(row, palette))).collect();
        let mut rewritten = Vec::new();
        let mut buffer = String::from("\x1b[?2026h\x1b[?25l");
        // Full redraw (first frame, resize, Ctrl+L): rows below the frame may hold stale or reflowed text.
        if self.previous.is_empty() || rows.len() < self.previous.len() {
            buffer.push_str(&format!("\x1b[{};1H\x1b[J", rows.len() + 1));
        }
        for (y, row) in rows.iter().enumerate() {
            if self.previous.get(y) == Some(row) {
                continue;
            }
            rewritten.push(y);
            let row = row.as_deref().unwrap_or_default();
            // Erase before writing: EL after a full-width row hits the pending-wrap cell and erases the last glyph.
            buffer.push_str(&format!("\x1b[{};1H\x1b[2K{row}", y + 1));
        }
        if let Some((x, y)) = cursor {
            buffer.push_str(&format!("\x1b[{};{}H\x1b[?25h", y + 1, x + 1));
        }
        buffer.push_str("\x1b[?2026l");
        out.write_all(buffer.as_bytes())?;
        out.flush()?;
        self.previous = rows;
        Ok(rewritten)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ansi_drops_the_text_color_over_a_background() {
        let ansi = Palette { theme: Theme::Ansi, truecolor: true };
        assert_eq!(Style::rgb(0x3fdc6a).on(22).sgr(ansi), "\x1b[0;42m");
        assert_eq!(Style::rgb(0x3fdc6a).sgr(ansi), "\x1b[0;32m");
    }

    #[test]
    fn a_dimmed_row_leaves_nothing_on_the_row_below() {
        let link = Span { link: Some("https://a.dev".into()), ..span("docs", BRIGHT.underline()) };
        let mut rows = vec![select(&vec![span("abc", BRIGHT.on_rgb(0x373737).bold()), link], 0, 1)];
        dim(&mut rows);
        rows.push(vec![span("panel", PLAIN)]);
        let draw = |theme| rows.iter().map(|row| to_ansi(row, Palette { theme, truecolor: true })).collect::<Vec<_>>();
        let dimmed = "\x1b[0;38;2;0;0;0;48;2;128;128;128;1ma\x1b[0;38;2;128;128;128;48;2;28;28;28;1mbc\x1b]8;;https://a.dev\x1b\\\x1b[0;38;2;128;128;128;4mdocs\x1b]8;;\x1b\\\x1b[0m";
        assert_eq!(draw(Theme::Dark), [dimmed, "\x1b[0mpanel\x1b[0m"]);
        let faint = "\x1b[0;1;2;7ma\x1b[0;1;2mbc\x1b]8;;https://a.dev\x1b\\\x1b[0;2;4mdocs\x1b]8;;\x1b\\\x1b[0m";
        assert_eq!(draw(Theme::NoColor), [faint, "\x1b[0mpanel\x1b[0m"]);
    }

    #[test]
    fn redraw_after_invalidate_clears_below_the_frame() {
        let mut screen = Screen::new();
        screen.draw(&mut Vec::new(), vec![vec![span("a", PLAIN)]], None, Palette::default()).unwrap();
        screen.invalidate();
        let mut out = Vec::new();
        screen.draw(&mut out, vec![vec![span("a", PLAIN)]], None, Palette::default()).unwrap();
        let out = String::from_utf8(out).unwrap();
        let clear = out.find("\x1b[2;1H\x1b[J").unwrap();
        // CUP clamps on a full-height frame, so a clear after the rows would erase the last one.
        assert!(clear < out.find('a').unwrap());
    }

    #[test]
    fn overlay_cuts_the_line_before_it_and_pads_a_short_line() {
        let text = |line: Line| line.iter().map(|s| s.text.as_str()).collect::<String>();
        assert_eq!(text(overlay_right(&vec![span("abcdefgh", PLAIN)], vec![span("XY", PLAIN)], 6)), "abc…XY");
        assert_eq!(text(overlay_right(&vec![span("ab", PLAIN)], vec![span("XY", PLAIN)], 6)), "ab  XY");
    }

    #[test]
    fn right_overlay_preserves_prompt_padding_without_an_ellipsis() {
        let bg = PLAIN.on(237);
        let row = vec![span("❯ czesc", bg), span("      ", bg)];
        let line = overlay_right(&row, vec![span(" XY", PLAIN)], 13);
        assert_eq!(line[1], span("   ", bg));
        assert_eq!(text(&[line]), ["❯ czesc    XY"]);
    }

    #[test]
    fn center_overlay_keeps_both_sides_of_the_line_and_pads_a_short_line() {
        let text = |line: Line| line.iter().map(|s| s.text.as_str()).collect::<String>();
        assert_eq!(text(overlay_center(&vec![span("abcdefgh", PLAIN)], vec![span("XY", PLAIN)], 8)), "abcXYfgh");
        assert_eq!(text(overlay_center(&vec![span("a", PLAIN)], vec![span("XY", PLAIN)], 8)), "a  XY");
        assert_eq!(text(overlay_center(&vec![span("ab字defg", PLAIN)], vec![span("XY", PLAIN)], 8)), "ab XYefg");
    }

    #[test]
    fn cursor_marker_becomes_a_column_and_is_removed() {
        let mut lines = vec![vec![span("title", PLAIN)], vec![span("> ", PLAIN), span(format!("日本{CURSOR}x"), PLAIN)]];
        assert_eq!(take_cursor(&mut lines), Some((6, 1)));
        assert_eq!(lines[1][1].text, "日本x");
    }

    #[test]
    fn urls_are_underlined_without_trailing_punctuation() {
        assert_eq!(split_link("see https://x.dev/a_(b)). ok"), Some(("see ", "https://x.dev/a_(b)", "). ok")));
        assert_eq!(split_link("plain text"), None);
        let ansi = to_ansi(&vec![span("go http://a.b, now", PLAIN)], Palette::default());
        assert_eq!(ansi, "\x1b[0mgo \x1b]8;;http://a.b\x1b\\\x1b[0;4mhttp://a.b\x1b]8;;\x1b\\\x1b[0m, now\x1b[0m");
    }

    #[test]
    fn control_characters_never_reach_the_terminal() {
        assert_eq!(to_ansi(&vec![span("a\x1b]52;c;eA==\x07b\r\u{9b}2Jc", PLAIN)], Palette::default()), "\x1b[0ma]52;c;eA==b2Jc\x1b[0m");
    }

    #[test]
    fn a_hidden_character_is_measured_wrapped_and_copied_as_its_code() {
        let line = vec![span("a\u{200B}b", PLAIN)];
        assert_eq!((line_width(&line), width("a\u{200B}b"), text_in(&line, 0, usize::MAX).as_str()), (8, 8, "aU+200Bb"));
        assert_eq!(text_in(&select(&line, 3, 5), 3, 5), "20");
        // A row takes a code whole or not at all, unless no row could hold it.
        let copied = |rows: &[Line]| rows.iter().map(|row| text_in(row, 0, usize::MAX)).collect::<Vec<_>>();
        let rows = wrap(&[span("abcd\u{202E}\u{E0041}👩‍💻\u{FEFF}", PLAIN)], 10, &vec![]);
        assert_eq!(copied(&rows), ["abcdU+202E", "U+E0041👩‍💻", "U+FEFF"]);
        assert!(rows.iter().all(|row| line_width(row) <= 10), "{rows:?}");
        assert_eq!(plain_text(&rows.iter().map(|row| (row, 0, usize::MAX)).collect::<Vec<_>>()), "abcdU+202EU+E0041👩‍💻U+FEFF");
        assert_eq!(copied(&wrap(&[span("\u{200B}", PLAIN)], 4, &vec![])), ["U+20", "0B"]);
        assert_eq!(copied(&[truncate(&vec![span("ab\u{200B}cd", PLAIN)], 7)]), ["ab…"]);
    }

    #[test]
    fn the_code_of_a_hidden_character_stands_out_from_the_same_text_typed() {
        let palette = Palette::default();
        let (plain, code) = (PLAIN.sgr(palette), Style { fg: super::super::WARN.fg, ..PLAIN }.sgr(palette));
        assert_eq!(to_ansi(&vec![span("U+200B\u{200B}!", PLAIN)], palette), format!("{plain}U+200B{code}U+200B{plain}!\x1b[0m"));
        // A selection that ends inside the code leaves its second half in the same color.
        let selected = Style { selected: true, ..PLAIN }.sgr(palette);
        assert_eq!(to_ansi(&select(&vec![span("\u{200B}!", PLAIN)], 0, 3), palette), format!("{selected}U+2{code}00B{plain}!\x1b[0m"));
    }

    #[test]
    fn a_link_ends_before_a_hidden_character() {
        let line = vec![span("https://a.dev/x\u{200B}y https://b.dev/U+200B", PLAIN)];
        assert_eq!(link_at(&line, 0).as_deref(), Some("https://a.dev/x"));
        assert_eq!(link_at(&line, 16), None);
        let rows = wrap(&line, 80, &vec![]);
        let links: Vec<_> = rows[0].iter().filter_map(|s| s.link.as_deref()).collect();
        assert_eq!(links, ["https://a.dev/x", "https://b.dev/U+200B"]);
    }

    #[test]
    fn columns_count_an_emoji_of_several_code_points_as_one_glyph() {
        let line = vec![span("👩‍💻 ok", PLAIN)];
        assert_eq!((text_in(&line, 0, 2).as_str(), text_in(&line, 3, 5).as_str()), ("👩‍💻", "ok"));
        assert_eq!(text(&[truncate(&line, 4)]), ["👩‍💻 …"]);
    }

    #[test]
    fn a_joiner_that_stays_hidden_takes_no_columns_when_its_word_is_cut() {
        // Each needs the letter after it, so on its own it would count as hidden.
        for (word, columns) in [("CPU\u{200C}ها", 5), ("ᠨ\u{180E}ᠠ", 2)] {
            let line = vec![span(format!("{word} ok"), PLAIN)];
            assert_eq!(line_width(&line), columns + 3);
            assert_eq!(text_in(&line, columns + 1, columns + 3), "ok");
            let rows = wrap(&[span(word.repeat(3), PLAIN)], columns, &vec![]);
            assert_eq!(rows.iter().map(line_width).collect::<Vec<_>>(), [columns; 3], "{word}");
        }
    }

    #[test]
    fn control_characters_in_the_text_do_not_pass_for_the_marks_of_a_code() {
        let palette = Palette::default();
        assert_eq!(to_ansi(&vec![span("\u{2}a\u{3}b\u{2}c", PLAIN)], palette), to_ansi(&vec![span("abc", PLAIN)], palette));
        assert_eq!(link_at(&vec![span("https://a.dev/\u{2}x", PLAIN)], 0).as_deref(), Some("https://a.dev/x"));
    }

    #[test]
    fn a_tab_is_measured_as_wide_as_it_is_drawn() {
        let line = vec![span("a\tb", PLAIN)];
        assert_eq!((line_width(&line), to_ansi(&line, Palette::default()).as_str()), (6, "\x1b[0ma    b\x1b[0m"));
    }

    #[test]
    fn link_at_finds_the_url_under_a_column() {
        let line = vec![span("世界 https://a.dev, http://b.dev", PLAIN)];
        assert_eq!(link_at(&line, 5).as_deref(), Some("https://a.dev"));
        assert_eq!(link_at(&line, 18), None);
        assert_eq!(link_at(&line, 20).as_deref(), Some("http://b.dev"));
        assert_eq!(link_at(&line, 2), None);
    }

    #[test]
    fn a_wrapped_url_is_underlined_and_opens_whole_on_every_row() {
        let rows = wrap(&[span("go https://a.dev/long", PLAIN)], 10, &vec![]);
        assert_eq!(text(&rows), ["go ", "https://a.", "dev/long"]);
        assert!(to_ansi(&rows[2], Palette::default()).starts_with("\x1b]8;;https://a.dev/long\x1b\\\x1b[0;4mdev/long\x1b]8;;\x1b\\"));
        assert_eq!(link_at(&rows[2], 0).as_deref(), Some("https://a.dev/long"));
    }

    fn text(lines: &[Line]) -> Vec<String> {
        lines.iter().map(|l| l.iter().map(|s| s.text.as_str()).collect()).collect()
    }

    #[test]
    fn wrap_breaks_on_words_and_drops_the_break_space() {
        let lines = wrap(&[span("aaa bbb ccc", PLAIN)], 7, &vec![]);
        assert_eq!(text(&lines), ["aaa bbb", "ccc"]);
    }

    #[test]
    fn wrap_keeps_indent_and_splits_long_words() {
        let lines = wrap(&[span("abcdefgh", PLAIN)], 5, &vec![span(" ", PLAIN)]);
        assert_eq!(text(&lines), [" abcd", " efgh"]);
    }

    #[test]
    fn plain_text_rejoins_the_rows_wrap_broke() {
        let rows = wrap(&[span("go https://a.dev/long\nwide text\nabcd efg h", PLAIN)], 10, &vec![span("│ ", PLAIN)]);
        let selected: Vec<_> = rows.iter().map(|row| (row, 0, usize::MAX)).collect();
        assert_eq!(plain_text(&selected), "│ go https://a.dev/long\n│ wide text\n│ abcd efg h");
    }

    #[test]
    fn truncate_counts_wide_chars() {
        let line = vec![span("ąę中文abc", PLAIN)];
        assert_eq!(text(&[truncate(&line, 6)]), ["ąę中…"]);
        assert!(truncate(&line, 0).is_empty());
    }

    #[test]
    fn ambiguous_wide_and_ascii_glyph_modes() {
        set_glyph_mode(false, false);
        assert_eq!(width("• ok"), 4);
        set_glyph_mode(false, true);
        assert_eq!(width("• ok"), 5);
        set_glyph_mode(true, false);
        let s = span("• ✓ ✗ ❯ └ … ─", PLAIN);
        assert!(s.text.is_ascii(), "{}", s.text);
        assert_eq!(s.text, "* v x > \\- ... -");
        set_glyph_mode(false, false);
    }

    #[test]
    fn wrapped_link_hover_highlights_only_that_occurrence_and_builds_tooltip() {
        let mut rows = wrap(&[span("first https://a.dev/very-long-path and second https://a.dev/very-long-path", PLAIN)], 20, &vec![]);
        let (url1, id1) = rows.iter().find_map(|row| row.iter().find_map(|s| s.link.clone().map(|u| (u, s.link_id)))).expect("first link");
        let id1 = id1.expect("first link id");
        assert_eq!(url1, "https://a.dev/very-long-path");
        let distinct_ids: std::collections::HashSet<u64> = rows.iter().flat_map(|row| row.iter().filter_map(|s| s.link_id)).collect();
        assert_eq!(distinct_ids.len(), 2, "two identical URLs must have distinct occurrence IDs");

        highlight_link(&mut rows, id1);
        let highlighted_first: usize = rows.iter().flat_map(|r| r.iter()).filter(|s| s.link_id == Some(id1) && s.style.bg == Some(Color::Rgb(0x264f78))).count();
        let highlighted_other: usize = rows.iter().flat_map(|r| r.iter()).filter(|s| s.link_id != Some(id1) && s.style.bg == Some(Color::Rgb(0x264f78))).count();
        assert!(highlighted_first >= 2, "wrapped link spans across rows should all be highlighted");
        assert_eq!(highlighted_other, 0, "other links with same URL must not be highlighted");

        let tip = link_tooltip_line(&url1, 18);
        assert!(line_width(&tip) <= 18);
        let tip_text: String = tip.iter().map(|s| s.text.as_str()).collect();
        assert!(tip_text.contains("https://"));
    }

    #[test]
    fn styled_markdown_link_shares_one_occurrence_id_across_spans_and_wraps() {
        let rows = super::super::markdown::render("[**bold** and *italic* link](https://example.com/docs) vs [second](https://example.com/docs)", 18);
        let ids: std::collections::HashSet<u64> = rows.iter().flat_map(|r| r.iter().filter_map(|s| s.link_id)).collect();
        assert_eq!(ids.len(), 2, "two markdown links to the same URL must have distinct IDs");
        let bold_id = rows.iter().flat_map(|r| r.iter()).find(|s| s.text.contains("bold")).and_then(|s| s.link_id);
        let italic_id = rows.iter().flat_map(|r| r.iter()).find(|s| s.text.contains("italic")).and_then(|s| s.link_id);
        let second_id = rows.iter().flat_map(|r| r.iter()).find(|s| s.text.contains("second")).and_then(|s| s.link_id);
        assert!(bold_id.is_some());
        assert_eq!(bold_id, italic_id, "styled spans inside one markdown link share an occurrence ID");
        assert_ne!(bold_id, second_id);
    }

    #[test]
    fn osc22_pointer_gating_respects_terminals_multiplexers_and_conhost() {
        let env = |pairs: &[(&str, &str)]| {
            let map: Vec<(String, String)> = pairs.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect();
            move |name: &str| map.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone())
        };
        assert!(supports_osc22(env(&[("TERM_PROGRAM", "ghostty")]), false));
        assert!(supports_osc22(env(&[("KITTY_WINDOW_ID", "1")]), false));
        assert!(supports_osc22(env(&[("TERM", "foot-extra")]), false));
        assert!(supports_osc22(env(&[("WEZTERM_EXECUTABLE", "/usr/bin/wezterm")]), true));
        assert!(!supports_osc22(env(&[("TERM_PROGRAM", "ghostty"), ("TMUX", "/tmp/tmux")]), false));
        assert!(!supports_osc22(env(&[("TERM", "dumb")]), false));
        assert!(!supports_osc22(env(&[("TERM_PROGRAM", "iTerm.app")]), false));
        assert!(!supports_osc22(env(&[("TERM_PROGRAM", "Apple_Terminal")]), false));
        assert!(!supports_osc22(env(&[]), true));
    }
}
