//! The matches of a search in a terminal, from the oldest line to the newest.

use libghostty_vt::Terminal as Vt;
use libghostty_vt::point::{Coordinate, Point, Space};
use libghostty_vt::search::{MatchBuffer, Search};
use libghostty_vt::selection::{Order, Selection};
use libghostty_vt::terminal::ScrollViewport;

/// A column and a row counted from the top of the scrollback, in reading order.
pub type At = (u32, u16);

/// The first and the last cell of a match.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found {
    pub start: At,
    pub end: At,
}

pub struct Matches {
    search: Search<'static>,
    buffer: MatchBuffer,
    pub list: Vec<Found>,
    pub active: Option<usize>,
}

/// Both ends of `selection`, the earlier one first.
pub fn ends(vt: &Vt<'static>, selection: &Selection<'_>) -> Option<Found> {
    let selection = selection.to_ordered(Order::Forward).ok()?;
    let at = |cell| vt.point_from_grid_ref(&cell, Space::Screen).ok().flatten().map(|point: Coordinate| (point.y, point.x));
    Some(Found { start: at(selection.start())?, end: at(selection.end())? })
}

impl Matches {
    pub fn new(vt: &Vt<'static>) -> Option<Matches> {
        Some(Matches { search: Search::new(vt).ok()?, buffer: MatchBuffer::new(), list: Vec::new(), active: None })
    }

    /// Looks for `needle` everywhere, for nothing when it is empty.
    pub fn look_for(&mut self, needle: &str, vt: &mut Vt<'static>) {
        let _ = self.search.set_needle(vt, needle.as_bytes());
        self.list.clear();
        self.active = None;
        if !needle.is_empty() {
            self.refresh(vt);
        }
    }

    /// The matches after new output; the active one is where the selection is.
    pub fn refresh(&mut self, vt: &Vt<'static>) {
        let _ = self.search.run(vt);
        self.list = match self.search.matches(vt, &mut self.buffer) {
            Ok(matches) => matches.rev().filter_map(|selection| ends(vt, &selection)).collect(),
            Err(_) => Vec::new(),
        };
        let selected = vt.selection().ok().flatten().and_then(|selection| ends(vt, &selection));
        self.active = selected.and_then(|selected| self.list.iter().position(|found| *found == selected));
    }

    /// Selects the match at the selection for 0, the one after it for 1 and the one before it for -1, around the ends,
    /// and brings it on screen.
    pub fn step(&mut self, by: i32, vt: &mut Vt<'static>) {
        let selected = vt.selection().ok().flatten().and_then(|selection| ends(vt, &selection));
        self.active = pick(&self.list, selected, by);
        let Some(found) = self.active.map(|at| self.list[at]) else {
            let _ = vt.set_selection(None);
            return;
        };
        let cell = |(y, x): At| vt.grid_ref(Point::Screen(Coordinate { x, y }));
        if let (Ok(start), Ok(end)) = (cell(found.start), cell(found.end)) {
            let _ = vt.set_selection(Some(Selection::new(vt, start, end, false)));
        }
        let Ok(bar) = vt.scrollbar() else { return };
        let row = u64::from(found.start.0);
        if row < bar.offset || row >= bar.offset + bar.len {
            let _ = vt.scroll_viewport(ScrollViewport::Row(row.saturating_sub(bar.len / 2) as usize));
        }
    }

    /// What of the matches is on the `rows` rows from `offset` on: row, first column, the column after the last, active.
    pub fn on_screen(&self, offset: u32, rows: u16, cols: u16) -> Vec<(u16, u16, u16, bool)> {
        let (first, end) = (self.list.partition_point(|found| found.end.0 < offset), offset + u32::from(rows));
        let shown = self.list.iter().enumerate().skip(first).take_while(|(_, found)| found.start.0 < end);
        let parts = shown.flat_map(|(at, found)| {
            (found.start.0.max(offset)..=found.end.0.min(end - 1)).map(move |row| {
                let start = if row == found.start.0 { found.start.1 } else { 0 };
                let last = if row == found.end.0 { found.end.1 + 1 } else { cols };
                ((row - offset) as u16, start, last, self.active == Some(at))
            })
        });
        parts.collect()
    }
}

/// The match a step of `by` reaches from the selected cells.
fn pick(list: &[Found], selected: Option<Found>, by: i32) -> Option<usize> {
    let last = list.len().checked_sub(1)?;
    let Some(selected) = selected else { return Some(if by < 0 { last } else { 0 }) };
    let at = match by {
        0 => list.iter().position(|found| found.start >= selected.start).unwrap_or(0),
        1.. => list.iter().position(|found| found.start > selected.end).unwrap_or(0),
        _ => list.iter().rposition(|found| found.end < selected.start).unwrap_or(last),
    };
    Some(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn terminal() -> Vt<'static> {
        let mut vt = Vt::new(20, 3).unwrap();
        vt.set_scrollback_max_lines(Some(500)).unwrap();
        for line in 0..20 {
            vt.vt_write(format!("line {line} needle\r\n").as_bytes());
        }
        vt
    }

    #[test]
    fn a_search_goes_from_the_top_to_the_newest_line_and_around() {
        let mut vt = terminal();
        let mut matches = Matches::new(&vt).unwrap();
        matches.look_for("needle", &mut vt);
        assert_eq!((matches.list.len(), matches.list[0].start, matches.active), (20, (0, 7), None));
        matches.step(0, &mut vt);
        assert_eq!(matches.active, Some(0));
        matches.step(1, &mut vt);
        assert_eq!(matches.active, Some(1));
        matches.step(-1, &mut vt);
        matches.step(-1, &mut vt);
        assert_eq!(matches.active, Some(19));
        matches.step(1, &mut vt);
        assert_eq!(matches.active, Some(0));
        assert_eq!(vt.scrollbar().unwrap().offset, 0, "the match is on screen");
        // Writing on keeps the match that already is selected.
        matches.look_for("needle\u{0}", &mut vt);
        assert_eq!(matches.list, []);
        matches.step(0, &mut vt);
        assert_eq!(matches.active, None);
    }

    #[test]
    fn matches_on_screen_are_cut_into_its_rows() {
        let mut vt = Vt::new(4, 3).unwrap();
        vt.vt_write(b"abcdef");
        let mut matches = Matches::new(&vt).unwrap();
        matches.look_for("cde", &mut vt);
        matches.step(0, &mut vt);
        assert_eq!(matches.on_screen(0, 3, 4), [(0, 2, 4, true), (1, 0, 1, true)]);
        assert_eq!(matches.on_screen(1, 2, 4), [(0, 0, 1, true)]);
    }
}
