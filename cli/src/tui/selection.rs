use super::hidden::{CODE_END, CODE_START};
use super::render::drawn_width as display_width;
use std::time::{Duration, Instant};
use unicode_segmentation::UnicodeSegmentation;

const DOUBLE_CLICK: Duration = Duration::from_millis(400);

/// A transcript cell; `line` counts up from the last transcript line, so scrolling does not move it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Point {
    pub line: usize,
    pub column: usize,
}

/// pj's mouse selection: drag to select, copy on release, the highlight stays until the next click.
/// A double-click selects a word, a triple-click the line, and a drag that follows grows by whole words or lines.
#[derive(Default)]
pub struct Selection {
    anchor: Option<Point>,
    cursor: Option<Point>,
    pressed: Option<Point>,
    pub dragging: bool,
    unit: Option<(Unit, Point, Point)>,
    last_click: Option<(Instant, Point, u8)>,
}

#[derive(Clone, Copy)]
enum Unit {
    Word,
    Line,
}

impl Unit {
    fn span(self, point: Point, text: &str) -> Option<(Point, Point)> {
        match self {
            Unit::Word => word_at(point, text),
            Unit::Line => Some(line_at(point, text)),
        }
    }
}

impl Selection {
    /// Left button down at `point`, whose line reads `text`.
    pub fn press(&mut self, point: Point, text: &str) {
        let clicks = match self.last_click {
            Some((at, last, clicks)) if last == point && at.elapsed() < DOUBLE_CLICK => clicks % 3 + 1,
            _ => 1,
        };
        let unit = match clicks {
            2 => Some(Unit::Word),
            3 => Some(Unit::Line),
            _ => None,
        };
        let last_click = Some((Instant::now(), point, clicks));
        if let Some(unit) = unit
            && let Some((start, end)) = unit.span(point, text)
        {
            *self = Selection { anchor: Some(start), cursor: Some(end), dragging: true, unit: Some((unit, start, end)), last_click, ..Selection::default() };
            return;
        }
        *self = Selection { last_click, pressed: Some(point), ..Selection::default() };
    }

    /// Selects from `anchor` to `cursor`, both included, as the keys of transcript mode do.
    pub fn set(&mut self, anchor: Point, cursor: Point) {
        *self = Selection { anchor: Some(anchor), cursor: Some(cursor), ..Selection::default() };
    }

    pub fn double_clicked(&self) -> bool {
        matches!(self.last_click, Some((_, _, 2)))
    }

    /// Mouse moved to `point` with the button held.
    pub fn drag(&mut self, point: Point, text: &str) {
        if !self.dragging {
            // Kitty reports pixel motion, so a click with hand jitter sends drags within the pressed cell.
            let Some(pressed) = self.pressed.filter(|pressed| *pressed != point) else { return };
            self.dragging = true;
            self.anchor = Some(pressed);
        }
        let Some((unit, unit_start, unit_end)) = self.unit else {
            self.cursor = Some(point);
            return;
        };
        let (start, end) = unit.span(point, text).unwrap_or((point, point));
        (self.anchor, self.cursor) = if before(point, unit_start) { (Some(unit_end), Some(start)) } else { (Some(unit_start), Some(end)) };
    }

    /// Button released; true when a drag just finished and its text should be copied.
    pub fn release(&mut self) -> bool {
        self.pressed = None;
        self.unit = None;
        std::mem::take(&mut self.dragging)
    }

    /// The transcript below gained `lines` lines (fewer when negative), so every line counted from the bottom moves by that many.
    pub fn shift(&mut self, lines: isize) {
        for point in [&mut self.anchor, &mut self.cursor, &mut self.pressed].into_iter().flatten() {
            point.line = point.line.saturating_add_signed(lines);
        }
        if let Some((_, start, end)) = &mut self.unit {
            start.line = start.line.saturating_add_signed(lines);
            end.line = end.line.saturating_add_signed(lines);
        }
        if let Some((_, point, _)) = &mut self.last_click {
            point.line = point.line.saturating_add_signed(lines);
        }
    }

    /// First and last selected cell, top to bottom.
    pub fn range(&self) -> Option<(Point, Point)> {
        let (anchor, cursor) = (self.anchor?, self.cursor?);
        Some(if before(cursor, anchor) { (cursor, anchor) } else { (anchor, cursor) })
    }

    /// Selected display columns on transcript `line`.
    pub fn columns(&self, line: usize) -> Option<(usize, usize)> {
        let (start, end) = self.range()?;
        if line > start.line || line < end.line {
            return None;
        }
        let from = if line == start.line { start.column } else { 0 };
        let to = if line == end.line { end.column + 1 } else { usize::MAX };
        Some((from, to))
    }
}

fn before(a: Point, b: Point) -> bool {
    a.line > b.line || (a.line == b.line && a.column < b.column)
}

/// First and last cell of the word under `point`; none on whitespace or past the line end.
fn word_at(point: Point, text: &str) -> Option<(Point, Point)> {
    let (start, end) = word_bounds(text, point.column)?;
    Some((Point { column: start, ..point }, Point { column: end - 1, ..point }))
}

/// First and last cell of the line under `point`.
fn line_at(point: Point, text: &str) -> (Point, Point) {
    (Point { column: 0, ..point }, Point { column: display_width(text).saturating_sub(1), ..point })
}

#[derive(Clone, Copy, PartialEq)]
enum Class {
    Word,
    Space,
    Other,
}

fn class(ch: char) -> Class {
    if ch.is_alphanumeric() || ch == '_' {
        Class::Word
    } else if ch.is_whitespace() {
        Class::Space
    } else {
        Class::Other
    }
}

/// Display columns `start..end` of the run of same-class characters under `column`.
fn word_bounds(text: &str, column: usize) -> Option<(usize, usize)> {
    let mut cells: Vec<(usize, usize, Class)> = Vec::new();
    let mut col = 0;
    // The code of a hidden character belongs to the word around it, `+` included.
    let mut code = false;
    for grapheme in text.graphemes(true) {
        let width = display_width(grapheme);
        let first = grapheme.chars().next().expect("a grapheme has a character");
        code = first == CODE_START || (code && first != CODE_END);
        let class = match cells.last() {
            Some(&(_, _, previous)) if width == 0 => previous,
            _ if code => Class::Word,
            _ => class(first),
        };
        cells.push((col, col + width, class));
        col += width;
    }
    let hit = cells.iter().position(|&(start, end, _)| start <= column && column < end)?;
    let class = cells[hit].2;
    if class == Class::Space {
        return None;
    }
    let mut lo = hit;
    while lo > 0 && cells[lo - 1].2 == class {
        lo -= 1;
    }
    let mut hi = hit;
    while hi + 1 < cells.len() && cells[hi + 1].2 == class {
        hi += 1;
    }
    Some((cells[lo].0, cells[hi].1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(line: usize, column: usize) -> Point {
        Point { line, column }
    }

    #[test]
    fn drag_up_selects_from_the_upper_cell_through_the_pressed_one() {
        let mut selection = Selection::default();
        selection.press(at(0, 4), "");
        selection.drag(at(2, 6), "");
        assert!(selection.release());
        assert_eq!(selection.columns(2), Some((6, usize::MAX)));
        assert_eq!(selection.columns(1), Some((0, usize::MAX)));
        assert_eq!(selection.columns(0), Some((0, 5)));
        assert_eq!(selection.columns(3), None);
    }

    #[test]
    fn a_click_with_jitter_selects_nothing() {
        let mut selection = Selection::default();
        selection.press(at(0, 4), "");
        selection.drag(at(0, 4), "");
        assert!(!selection.release());
        assert_eq!(selection.range(), None);
    }

    #[test]
    fn double_click_selects_the_word_and_drags_grow_by_words() {
        let text = "let foo_bar = 世界;";
        let mut selection = Selection::default();
        selection.press(at(0, 6), text);
        selection.release();
        selection.press(at(0, 6), text);
        assert_eq!(selection.columns(0), Some((4, 11)));
        selection.drag(at(0, 15), text);
        assert!(selection.release());
        assert_eq!(selection.columns(0), Some((4, 18)));
        assert_eq!(word_bounds(text, 3), None);
    }

    #[test]
    fn double_click_takes_the_code_of_a_hidden_character_with_its_word() {
        let line = super::super::render::span("(admin\u{200B}istrator) \u{202E}", super::super::render::PLAIN);
        let text = &line.text;
        assert_eq!(word_bounds(text, 3), Some((1, 20)));
        assert_eq!(word_bounds(text, 8), Some((1, 20)));
        assert_eq!(word_bounds(text, 24), Some((22, 28)));
    }

    #[test]
    fn triple_click_selects_the_line_and_drags_grow_by_lines() {
        let mut selection = Selection::default();
        for _ in 0..3 {
            selection.release();
            selection.press(at(1, 6), "let foo = 1;");
        }
        assert_eq!(selection.columns(1), Some((0, 12)));
        selection.drag(at(0, 2), "bar");
        assert!(selection.release());
        assert_eq!(selection.columns(1), Some((0, usize::MAX)));
        assert_eq!(selection.columns(0), Some((0, 3)));
    }

    #[test]
    fn a_shift_mid_drag_keeps_the_selection_on_the_same_text() {
        let mut selection = Selection::default();
        selection.press(at(1, 4), "");
        selection.drag(at(0, 6), "");
        selection.shift(2);
        selection.drag(at(1, 2), "");
        assert!(selection.release());
        assert_eq!(selection.columns(3), Some((4, usize::MAX)));
        assert_eq!(selection.columns(2), Some((0, usize::MAX)));
        assert_eq!(selection.columns(1), Some((0, 3)));
    }
}
