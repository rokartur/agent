//! The cells of a terminal as a picture: `libghostty-vt` says which rows changed, and only those are built again. The
//! sizes and colors are the ones xterm.js drew with in the web interface.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{App, Bounds, Font, FontStyle, FontWeight, Hsla, Pixels, Point, SharedString, Size, TextAlign, TextRun, Window, fill, outline, point, px, size};
use libghostty_vt::Terminal as Vt;
use libghostty_vt::color::Rgb;
use libghostty_vt::render::{CellIterator, Dirty, RenderState, RowIterator};
use libghostty_vt::screen::CellWide;
use libghostty_vt::style::{StyleColor, Underline};
use libghostty_vt::terminal::CursorStyle;

use super::appearance::{Appearance, Colors, blend, hsla};

/// The place on the right that the scrollbar takes from the columns.
pub const SCROLLBAR: f32 = 14.;

/// Where the grid is in the window and how big its cells are, from the last paint.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    pub origin: Point<Pixels>,
    pub cell: Size<Pixels>,
    pub cols: u16,
    pub rows: u16,
}

impl Place {
    /// As many cells as fit into `bounds`, of whole device pixels, like a glyph atlas has them.
    pub fn of(bounds: Bounds<Pixels>, look: &Appearance, window: &mut Window) -> Place {
        let (text, scale) = (window.text_system(), window.scale_factor());
        let font = text.resolve_font(&look.font);
        let width = text.advance(font, look.size, 'W').map_or(look.size * 0.6, |advance| advance.width);
        // A page measures a font in whole pixels.
        let height = text.ascent(font, look.size).round() + text.descent(font, look.size).abs().round();
        let cell = size(px((f32::from(width) * scale).floor().max(1.) / scale), px((f32::from(height) * scale - 0.01).ceil().max(1.) / scale));
        let cells = |length: Pixels, cell: Pixels| (f32::from(length).floor() / f32::from(cell)).floor().max(0.) as u16;
        Place { origin: bounds.origin, cell, cols: cells(bounds.size.width - px(SCROLLBAR), cell.width).max(2), rows: cells(bounds.size.height, cell.height).max(1) }
    }

    /// The cell under a point of the window, the nearest one for a point outside.
    pub fn cell_at(&self, position: Point<Pixels>) -> (u16, u16) {
        let at = |distance: Pixels, cell: Pixels, count: u16| if cell > px(0.) { ((distance / cell).max(0.) as u16).min(count.saturating_sub(1)) } else { 0 };
        (at(position.x - self.origin.x, self.cell.width, self.cols), at(position.y - self.origin.y, self.cell.height, self.rows))
    }

    /// The cells of `row` from `start` on.
    pub fn cells(&self, row: u16, start: u16, count: u16) -> Bounds<Pixels> {
        let origin = point(self.origin.x + self.cell.width * f32::from(start), self.origin.y + self.cell.height * f32::from(row));
        Bounds::new(origin, size(self.cell.width * f32::from(count), self.cell.height))
    }
}

/// A line under, through or over some cells.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Rule {
    Under(Underline),
    Through,
    Over,
}

/// A row: its grounds, its text in runs that each start at a cell, its lines, and where each cell's text is.
#[derive(Default)]
pub struct Row {
    grounds: Vec<(u16, u16, Hsla)>,
    segments: Vec<(u16, SharedString, Vec<TextRun>)>,
    rules: Vec<(u16, u16, Rule, Hsla)>,
    pub text: String,
    /// The byte in `text`, the column and the width of each cell that is not the tail of a wide one.
    pub cells: Vec<(usize, u16, u16)>,
}

impl Row {
    /// The columns that the bytes `start..end` of its text take.
    pub fn columns(&self, start: usize, end: usize) -> (u16, u16) {
        let first = self.cells.iter().find(|cell| cell.0 >= start).map_or(0, |cell| cell.1);
        let last = self.cells.iter().rev().find(|cell| cell.0 < end).map_or(first, |cell| cell.1 + cell.2);
        (first, last)
    }

    /// The text of the cell in `column` and how wide it is.
    fn cell(&self, column: u16) -> Option<(&str, u16)> {
        let at = self.cells.iter().position(|cell| (cell.1..cell.1 + cell.2).contains(&column))?;
        let end = self.cells.get(at + 1).map_or(self.text.len(), |next| next.0);
        Some((&self.text[self.cells[at].0..end], self.cells[at].2))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cursor {
    pub column: u16,
    pub row: u16,
    pub style: CursorStyle,
    pub blinking: bool,
}

/// What of a terminal is drawn, kept between its frames.
pub struct Grid {
    state: RenderState<'static>,
    row_iterator: RowIterator<'static>,
    cell_iterator: CellIterator<'static>,
    pub rows: Vec<Rc<Row>>,
    pub cursor: Option<Cursor>,
    pub place: Rc<Cell<Place>>,
    drawn: Option<(Appearance, u64)>,
}

impl Grid {
    pub fn new() -> Grid {
        Grid {
            state: RenderState::new().expect("a render state"),
            row_iterator: RowIterator::new().expect("a row iterator"),
            cell_iterator: CellIterator::new().expect("a cell iterator"),
            rows: Vec::new(),
            cursor: None,
            place: Rc::default(),
            drawn: None,
        }
    }

    /// Draws every row again next time.
    pub fn forget(&mut self) {
        self.drawn = None;
    }

    /// Takes the terminal's changes since the last frame.
    pub fn sync(&mut self, vt: &Vt<'static>, look: &Appearance, generation: u64) {
        let Ok(snapshot) = self.state.update(vt) else { return };
        let count = usize::from(snapshot.rows().unwrap_or(0));
        let same = self.drawn.as_ref().is_some_and(|(drawn, of)| drawn == look && *of == generation);
        let all = !same || matches!(snapshot.dirty(), Ok(Dirty::Full)) || self.rows.len() != count;
        if all {
            self.rows = (0..count).map(|_| Rc::default()).collect();
            self.drawn = Some((look.clone(), generation));
        }
        let mut colors = look.colors;
        if let Ok(current) = snapshot.colors() {
            (colors.foreground, colors.background, colors.palette) = (current.foreground, current.background, current.palette);
        }
        self.cursor = snapshot.cursor().ok().filter(|cursor| cursor.visible).and_then(|cursor| {
            let at = cursor.viewport?;
            Some(Cursor { column: if at.at_wide_tail { at.x.saturating_sub(1) } else { at.x }, row: at.y, style: cursor.visual_style, blinking: cursor.blinking })
        });
        if let Ok(mut rows) = self.row_iterator.update(&snapshot) {
            let mut at = 0;
            while let Some(row) = rows.next() {
                if at < count && (all || row.dirty().unwrap_or(true)) {
                    if let Ok(cells) = self.cell_iterator.update(row) {
                        self.rows[at] = Rc::new(build(cells, &colors, &look.font));
                    }
                    let _ = row.set_dirty(false);
                }
                at += 1;
            }
        }
        let _ = snapshot.clean();
    }
}

/// A color of a cell: xterm.js draws bold text of the first eight colors in their bright ones.
fn color(color: StyleColor, bold: bool, colors: &Colors) -> Option<Rgb> {
    match color {
        StyleColor::None => None,
        StyleColor::Rgb(rgb) => Some(rgb),
        StyleColor::Palette(mut index) => {
            if bold && index.0 < 8 {
                index.0 += 8;
            }
            Some(colors.indexed(index))
        }
    }
}

fn build(mut cells: libghostty_vt::render::CellIteration<'_, '_>, colors: &Colors, family: &Font) -> Row {
    let mut row = Row::default();
    let mut segment = (0u16, String::new(), Vec::<TextRun>::new());
    let mut column = 0u16;
    let mut text = String::new();
    while let Some(cell) = cells.next() {
        let wide = cell.raw_cell().and_then(|raw| raw.wide()).unwrap_or(CellWide::Narrow);
        if matches!(wide, CellWide::SpacerTail | CellWide::SpacerHead) {
            if wide == CellWide::SpacerHead {
                row.cells.push((row.text.len(), column, 1));
                row.text.push(' ');
                flush(&mut row, &mut segment, column + 1);
            }
            column += 1;
            continue;
        }
        let style = cell.style().unwrap_or_default();
        let mut front = color(style.fg_color, style.bold, colors).unwrap_or(colors.foreground);
        // A cell without text can have a color alone, which its style does not say.
        let mut ground = color(style.bg_color, false, colors).or_else(|| cell.bg_color().ok().flatten());
        if style.inverse {
            (front, ground) = (ground.unwrap_or(colors.background), Some(front));
        }
        if cell.is_selected().unwrap_or(false) {
            let selection = hsla(colors.selection);
            ground = Some(ground.map_or(colors.selection, |ground| blend(ground, Hsla { a: 0.5, ..selection })));
            front = colors.selection_foreground.unwrap_or(front);
        }
        let width = if wide == CellWide::Wide { 2 } else { 1 };
        if let Some(ground) = ground {
            let color = hsla(ground);
            match row.grounds.last_mut() {
                Some((_, end, last)) if *end == column && *last == color => *end += width,
                _ => row.grounds.push((column, column + width, color)),
            }
        }
        text.clear();
        if cell.graphemes_len().unwrap_or(0) == 0 || style.invisible || cell.graphemes_utf8(&mut text).is_err() {
            text.clear();
            text.push(' ');
        }
        row.cells.push((row.text.len(), column, width));
        row.text.push_str(&text);
        let front = Hsla { a: if style.faint { 0.5 } else { 1. }, ..hsla(front) };
        let line = color(style.underline_color, style.bold, colors).map_or(front, hsla);
        let rules = [
            (style.underline != Underline::None).then_some((Rule::Under(style.underline), line)),
            style.strikethrough.then_some((Rule::Through, front)),
            style.overline.then_some((Rule::Over, front)),
        ];
        for (rule, color) in rules.into_iter().flatten() {
            match row.rules.iter_mut().rev().find(|(_, end, kind, _)| *end == column && *kind == rule) {
                Some((_, end, _, last)) if *last == color => *end += width,
                _ => row.rules.push((column, column + width, rule, color)),
            }
        }
        // A box is drawn, not typed: its lines meet those of the cells around it, whatever the font has.
        let drawn = text.chars().next().is_some_and(super::glyphs::is_drawn);
        // A wide glyph stands alone, so the width of a cell does not squeeze it.
        if width == 2 || drawn {
            flush(&mut row, &mut segment, column);
        }
        let font = Font { weight: if style.bold { FontWeight::BOLD } else { family.weight }, style: if style.italic { FontStyle::Italic } else { family.style }, ..family.clone() };
        let run = TextRun { len: text.len(), font, color: front, background_color: None, underline: None, strikethrough: None };
        match segment.2.last_mut() {
            Some(last) if TextRun { len: last.len, ..run.clone() } == *last => last.len += run.len,
            _ => segment.2.push(run),
        }
        segment.1.push_str(&text);
        column += width;
        if width == 2 || drawn {
            flush(&mut row, &mut segment, column);
        }
    }
    flush(&mut row, &mut segment, column);
    row
}

/// Ends the run of text being built and starts the next one in the column `next`. Blanks draw nothing.
fn flush(row: &mut Row, segment: &mut (u16, String, Vec<TextRun>), next: u16) {
    let (start, text, runs) = std::mem::replace(segment, (next, String::new(), Vec::new()));
    if !text.trim().is_empty() {
        row.segments.push((start, text.into(), runs));
    }
}

/// What is drawn over the text of a terminal besides its cursor.
#[derive(Clone, Default)]
pub struct Marks {
    /// The matches of a search in the rows on screen, by row, first column and the one after the last; the active one
    /// is true.
    pub found: Vec<(u16, u16, u16, bool)>,
    /// The link under the pointer.
    pub link: Option<(u16, u16, u16)>,
    /// What an input method composes, at the cursor.
    pub composing: Option<SharedString>,
}

/// A picture of the grid as it is now, for the paint of one frame.
pub struct Picture {
    pub rows: Vec<Rc<Row>>,
    pub cursor: Option<Cursor>,
    pub focused: bool,
    pub marks: Marks,
    pub look: Appearance,
}

const MATCH: Rgb = Rgb { r: 0xf5, g: 0xc5, b: 0x42 };
const ACTIVE_MATCH: Rgb = Rgb { r: 0xf5, g: 0xa5, b: 0x24 };

impl Picture {
    pub fn paint(&self, place: Place, window: &mut Window, cx: &mut App) {
        let scale = window.scale_factor();
        let device = |count: f32| px(count / scale);
        // xterm.js's own thickness of a line, in device pixels.
        let thin = (f32::from(self.look.size) * scale / 15.).floor().max(1.);
        for (at, row) in self.rows.iter().enumerate().map(|(at, row)| (at as u16, row)) {
            for (start, end, color) in &row.grounds {
                window.paint_quad(fill(place.cells(at, *start, end - start), *color));
            }
        }
        for (row, start, end, active) in &self.marks.found {
            let color = if *active { ACTIVE_MATCH } else { MATCH };
            window.paint_quad(fill(place.cells(*row, *start, end.saturating_sub(*start)), hsla(color)));
        }
        for (at, row) in self.rows.iter().enumerate().map(|(at, row)| (at as u16, row)) {
            for (start, text, runs) in &row.segments {
                self.text(place, at, *start, text.clone(), runs, window, cx);
            }
            for (start, end, rule, color) in &row.rules {
                let cells = place.cells(at, *start, end - start);
                let line = |y: Pixels, thickness: f32| Bounds::new(point(cells.origin.x, y), size(cells.size.width, device(thickness)));
                match rule {
                    Rule::Under(style) => under(*style, cells, thin, *color, place, window),
                    Rule::Through => {
                        let middle = (f32::from(cells.size.height) * scale / 2.).floor();
                        window.paint_quad(fill(line(cells.origin.y + device(middle - 1.), (f32::from(self.look.size) * scale / 10.).floor().max(1.)), *color));
                    }
                    Rule::Over => window.paint_quad(fill(line(cells.origin.y, thin), *color)),
                }
            }
        }
        if let Some((row, start, end)) = self.marks.link {
            let cells = place.cells(row, start, end - start);
            let color = hsla(self.look.colors.foreground);
            window.paint_quad(fill(Bounds::new(point(cells.origin.x, cells.bottom() - device(scale.floor().max(1.))), size(cells.size.width, device(scale.floor().max(1.)))), color));
        }
        let Some(cursor) = self.cursor else { return };
        self.cursor(cursor, place, window, cx);
        if let Some(text) = self.marks.composing.clone() {
            let run = TextRun {
                len: text.len(),
                font: self.look.font.clone(),
                color: hsla(self.look.colors.foreground),
                background_color: Some(hsla(self.look.colors.background)),
                underline: None,
                strikethrough: None,
            };
            let line = window.text_system().shape_line(text, self.look.size, &[run], None);
            let origin = place.cells(cursor.row, cursor.column, 1).origin;
            let bounds = Bounds::new(origin, size(line.width(), place.cell.height));
            window.paint_quad(fill(bounds, hsla(self.look.colors.background)));
            let _ = line.paint(origin, place.cell.height, TextAlign::Left, None, window, cx);
            window.paint_quad(fill(Bounds::new(point(origin.x, bounds.bottom() - px(1.)), size(bounds.size.width, px(1.))), hsla(self.look.colors.foreground)));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn text(&self, place: Place, row: u16, column: u16, text: SharedString, runs: &[TextRun], window: &mut Window, cx: &mut App) {
        let origin = place.cells(row, column, 1).origin;
        if let (Some(c), Some(run)) = (text.chars().next().filter(|c| super::glyphs::is_drawn(*c)), runs.first()) {
            return super::glyphs::paint(c, Bounds::new(origin, place.cell), run.color, self.look.size, window);
        }
        let line = window.text_system().shape_line(text, self.look.size, runs, Some(place.cell.width));
        let _ = line.paint(origin, place.cell.height, TextAlign::Left, None, window, cx);
    }

    /// A block has the letter under it in the terminal's ground; a terminal without the keyboard shows an outline.
    fn cursor(&self, cursor: Cursor, place: Place, window: &mut Window, cx: &mut App) {
        let row = self.rows.get(usize::from(cursor.row));
        let (text, width) = row.and_then(|row| row.cell(cursor.column)).unwrap_or((" ", 1));
        let cell = place.cells(cursor.row, cursor.column, width);
        let color = hsla(self.look.colors.cursor);
        let line = px(window.scale_factor().floor().max(1.) / window.scale_factor());
        if !self.focused || cursor.style == CursorStyle::BlockHollow {
            return window.paint_quad(outline(cell, color, Default::default()));
        }
        match cursor.style {
            CursorStyle::Bar => window.paint_quad(fill(Bounds::new(cell.origin, size(line, cell.size.height)), color)),
            CursorStyle::Underline => window.paint_quad(fill(Bounds::new(point(cell.origin.x, cell.bottom() - line), size(cell.size.width, line)), color)),
            _ => {
                window.paint_quad(fill(cell, color));
                if !text.trim().is_empty() {
                    let run = TextRun { len: text.len(), font: self.look.font.clone(), color: hsla(self.look.colors.cursor_accent), background_color: None, underline: None, strikethrough: None };
                    self.text(place, cursor.row, cursor.column, text.to_string().into(), &[run], window, cx);
                }
            }
        }
    }
}

/// The line under some cells: it starts where the cell's letters end, as xterm.js has it.
fn under(style: Underline, cells: Bounds<Pixels>, thin: f32, color: Hsla, place: Place, window: &mut Window) {
    let scale = window.scale_factor();
    let device = |count: f32| px(count / scale);
    let top = cells.bottom() - device(thin);
    let mut dash = |x: Pixels, y: Pixels, width: Pixels| window.paint_quad(fill(Bounds::new(point(x, y), size(width, device(thin))), color));
    match style {
        Underline::Double => {
            dash(cells.origin.x, top, cells.size.width);
            dash(cells.origin.x, top - device(thin * 2.), cells.size.width);
        }
        Underline::Dotted => {
            let count = (f32::from(cells.size.width) * scale / (thin * 2.)).ceil() as usize;
            (0..count).for_each(|at| dash(cells.origin.x + device(at as f32 * thin * 2.), top, device(thin)));
        }
        Underline::Dashed => {
            let cell = f32::from(place.cell.width) * scale;
            let count = (cells.size.width / place.cell.width).round() as usize;
            (0..count).for_each(|at| dash(cells.origin.x + place.cell.width * at as f32, top, device((cell * 0.6).floor())));
        }
        Underline::Curly => {
            // One device pixel a step, up and down twice a cell.
            let wave = f32::from(place.cell.width) * scale;
            let count = (f32::from(cells.size.width) * scale) as usize;
            for at in 0..count {
                let lift = ((at as f32 / wave * std::f32::consts::TAU).sin() * thin / 2.).round();
                window.paint_quad(fill(Bounds::new(point(cells.origin.x + device(at as f32), top - device(lift + thin / 2.)), size(device(1.), device(thin))), color));
            }
        }
        _ => dash(cells.origin.x, top, cells.size.width),
    }
}
