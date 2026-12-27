//! Agent's change: words painted over. While `App::cover_text` has a finder, a box stands over each part of a line it
//! finds, in every window and whoever paints the line. The text itself stays: what is copied, selected or read aloud.

use std::cell::Cell;
use std::ops::Range;

use super::line::{DecorationRun, paint_line_background};
use crate::{App, Hsla, LineLayout, Pixels, Point, TextAlign, Window, WrapBoundary, black};

/// The parts of a line of text to cover, in order, in bytes.
pub type FindCovered = fn(&str) -> Vec<Range<usize>>;

thread_local! {
    static COVERED: Cell<Option<(FindCovered, Hsla)>> = const { Cell::new(None) };
}

impl App {
    /// Covers what `find` finds in every line of text with `color`; `None` shows all of it again.
    pub fn cover_text(&mut self, find: Option<(FindCovered, Hsla)>) {
        COVERED.set(find);
        self.refresh_windows();
    }
}

/// Paints the boxes over a line that was just painted.
#[inline]
pub(super) fn paint_covers(
    text: &str,
    origin: Point<Pixels>,
    layout: &LineLayout,
    line_height: Pixels,
    align: TextAlign,
    align_width: Option<Pixels>,
    wrap_boundaries: &[WrapBoundary],
    window: &mut Window,
) {
    if let Some((find, color)) = COVERED.get() {
        let runs = runs(text, find, color);
        if !runs.is_empty() {
            #[cfg(any(test, all(debug_assertions, feature = "test-support")))]
            window.inspects_covers(text, &runs);
            let _ = paint_line_background(origin, text, layout, line_height, align, align_width, &runs, wrap_boundaries, window);
        }
    }
}

/// Nothing covered is an empty list.
fn runs(text: &str, find: FindCovered, color: Hsla) -> Vec<DecorationRun> {
    let run = |len: usize, background_color| DecorationRun { len: len as u32, color: black(), background_color, underline: None, strikethrough: None };
    let mut runs = Vec::new();
    let mut end = 0;
    for part in find(text) {
        if part.start > end {
            runs.push(run(part.start - end, None));
        }
        runs.push(run(part.len(), Some(color)));
        end = part.end;
    }
    if end > 0 && end < text.len() {
        runs.push(run(text.len() - end, None));
    }
    runs
}
