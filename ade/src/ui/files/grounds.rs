//! What lies under the letters of the file editor: the line of the caret, the selection and the marks of the search, one
//! over the other as CodeMirror has them. The kit paints a selection over the marks, each as high as its line, and none
//! in a window behind others.

use std::ops::Range;

use gpui_kit::base::input::RopeExt as _;
use gpui_kit::component::input::EditorState;
use gpui_kit::{App, Bounds, ContentMask, Entity, Font, Hsla, Pixels, Point, Window, fill, point, px};

use super::columns;
use crate::ui::kit::typeset::{above_and_below, baseline, snapped};

/// A place in the text and the color under it.
pub type Mark = (Range<usize>, Hsla);

pub struct Grounds {
    pub editor: Entity<EditorState>,
    pub marks: Vec<Mark>,
    pub selection: Hsla,
    /// Under the line of a caret, in an editor with the keyboard.
    pub caret: Option<Hsla>,
    pub font: Font,
    pub size: Pixels,
    pub line: Pixels,
    /// Where the text begins from the left of the editor, and ends from its right.
    pub left: Pixels,
    pub right: Pixels,
}

/// Where the ends of a range stand: at the top of their rows.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Ends {
    from: Point<Pixels>,
    to: Point<Pixels>,
    /// The range began above what is laid out, or goes on under it.
    above: bool,
    below: bool,
}

/// How a row's letters stand in it.
#[derive(Clone, Copy)]
struct Row {
    line: Pixels,
    inset: Pixels,
    high: Pixels,
}

/// CodeMirror's `rectanglesForRange`: a selection of several rows goes on to the end of the view.
fn selected(ends: Ends, row: Row, left: Pixels, right: Pixels) -> Vec<Bounds<Pixels>> {
    let Ends { from, to, above, below } = ends;
    let top = if above { from.y } else { from.y + row.inset };
    let bottom = if below { to.y + row.line } else { to.y + row.inset + row.high };
    let area = |x: Pixels, y: Pixels, end: Pixels, bottom: Pixels| Bounds::from_corners(point(x, y), point(end.max(x), bottom));
    if to.y <= from.y {
        return vec![area(from.x, top, if below { right } else { to.x }, bottom)];
    }
    let (first, last) = (from.y + row.inset + row.high, to.y + row.inset);
    let (first, last) = if to.y - from.y > row.line * 1.5 { (first, last) } else { ((first + last) / 2., (first + last) / 2.) };
    let mut areas = vec![area(from.x, top, right, first)];
    if first < last {
        areas.push(area(left, first, right, last));
    }
    areas.push(area(left, last, if below { right } else { to.x }, bottom));
    areas
}

impl Grounds {
    /// Paints them for the lines as they were just laid out.
    pub fn paint(&self, area: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let editor = self.editor.read(cx);
        let text = editor.text();
        let mut quads = Vec::new();
        let selections = editor.selections();
        if let Some(color) = self.caret {
            let mut rows: Vec<_> = selections.iter().map(|(range, reversed)| text.offset_to_point(if *reversed { range.start } else { range.end }).row).collect();
            rows.sort_unstable();
            rows.dedup();
            quads.extend(rows.into_iter().filter_map(|row| Some((editor.row_bounds(row)?, color))));
        }
        let lines = quads.len();
        let Some(seen) = self.seen(editor) else { return };
        let letters = above_and_below(&self.font, self.size, window);
        let row = Row { line: self.line, inset: baseline(letters, self.line, window) - letters.0, high: letters.0 + letters.1 };
        let (left, right) = (area.left() + self.left, area.right() - self.right);
        let at = |offset: usize| editor.range_to_bounds(&(offset..offset)).map(|bounds| bounds.origin);
        // The end of a letter: where a row wraps, the place after its last one is on the next row.
        let end_of = |offset: usize| {
            let letter = text.char_at(offset)?;
            let from = at(offset)?;
            let wide = if letter == '\n' { px(0.) } else { columns::shaped(&letter.to_string(), self.size, self.font.clone(), window) };
            let next = at(offset + letter.len_utf8()).filter(|next| next.y == from.y).map_or(from.x + wide, |next| next.x);
            Some(point(next, from.y))
        };
        for (range, _) in &selections {
            let (from, to) = (range.start.max(seen.start), range.end.min(seen.end));
            if range.is_empty() || from > to {
                continue;
            }
            // An end within folded lines stands at the next line that shows, or the last.
            let rows = text.offset_to_point(from).row..text.offset_to_point(to).row + 1;
            let from_at = at(from).or_else(|| rows.clone().find_map(|row| at(text.line_start_offset(row))));
            let to_at = at(to).or_else(|| rows.rev().find_map(|row| at(text.line_end_offset(row))));
            let (Some(from_at), Some(to_at)) = (from_at, to_at) else { continue };
            let ends = Ends { from: from_at, to: to_at, above: from > range.start, below: to < range.end };
            quads.extend(selected(ends, row, left, right).into_iter().map(|bounds| (bounds, self.selection)));
        }
        for (range, color) in &self.marks {
            let (from, to) = (range.start.max(seen.start), range.end.min(seen.end));
            if from >= to {
                continue;
            }
            let (Some(from_at), Some(to_at)) = (at(from), at(to)) else { continue };
            let mut parts = vec![(from_at, to_at)];
            if to_at.y != from_at.y {
                // Of a place on several rows, each has its own part.
                parts.clear();
                let mut offset = from;
                while offset < to {
                    let (Some(letter), Some(start), Some(end)) = (text.char_at(offset), at(offset), end_of(offset)) else { break };
                    match parts.last_mut() {
                        Some((first, last)) if first.y == start.y => *last = end,
                        _ => parts.push((start, end)),
                    }
                    offset += letter.len_utf8();
                }
            }
            quads.extend(parts.into_iter().map(|(start, end)| (Bounds::from_corners(point(start.x, start.y + row.inset), point(end.x, start.y + row.inset + row.high)), *color)));
        }
        // The numbers stay over a text that is scrolled aside.
        let view = ContentMask { bounds: Bounds::from_corners(point(left - px(2.), area.top()), area.bottom_right()) };
        for (at, (bounds, color)) in quads.into_iter().enumerate() {
            let place = |x: Pixels| snapped(x, window);
            let bounds = Bounds::from_corners(point(place(bounds.left()), place(bounds.top())), point(place(bounds.right()), place(bounds.bottom())));
            window.with_content_mask((at >= lines).then(|| view.clone()), |window| window.paint_quad(fill(bounds, color)));
        }
    }

    /// The text of the lines that are laid out.
    fn seen(&self, editor: &EditorState) -> Option<Range<usize>> {
        let rows = editor.visible_row_range()?;
        let shown = |row: &usize| editor.row_bounds(*row).is_some();
        let (first, last) = (rows.clone().find(shown)?, rows.rev().find(shown)?);
        Some(editor.text().line_start_offset(first)..editor.text().line_end_offset(last))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROW: Row = Row { line: px(20.), inset: px(1.), high: px(17.5) };

    fn areas(from: (f32, f32), to: (f32, f32), above: bool, below: bool) -> Vec<(f32, f32, f32, f32)> {
        let ends = Ends { from: point(px(from.0), px(from.1)), to: point(px(to.0), px(to.1)), above, below };
        let sides = |bounds: Bounds<Pixels>| (bounds.left().into(), bounds.top().into(), bounds.right().into(), bounds.bottom().into());
        selected(ends, ROW, px(10.), px(100.)).into_iter().map(sides).collect()
    }

    #[test]
    fn a_selection_is_as_high_as_its_letters_and_goes_on_to_the_end_of_the_view() {
        assert_eq!(areas((20., 0.), (50., 0.), false, false), [(20., 1., 50., 18.5)]);
        assert_eq!(areas((20., 0.), (50., 20.), false, false), [(20., 1., 100., 19.75), (10., 19.75, 50., 38.5)]);
        assert_eq!(areas((20., 0.), (50., 60.), false, false), [(20., 1., 100., 18.5), (10., 18.5, 100., 61.), (10., 61., 50., 78.5)]);
        assert_eq!(areas((10., 0.), (50., 20.), true, true), [(10., 0., 100., 19.75), (10., 19.75, 100., 40.)]);
    }
}
