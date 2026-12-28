//! The rows that stand together, a change or a part of a gap: which line is at each place of either layout, and how it
//! looks now.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Hsla, Pixels, SharedString, WeakEntity, Window, div, px};

use super::model::{Column, File, Ranges, Row, RowKind, Side, occurrences, pairs, partners, positions, without_whitespace, words};
use super::{Decision, DiffReview};
use crate::highlight;
use crate::look::page::length;
use crate::look::{duration, fade, look, text};
use crate::ui::icons::icon;
use crate::ui::kit::code_lines::{Bar, Named, Ring, RowLook, Rows, Sign, SignAt};
use crate::ui::kit::{focus_visible, tabular};

pub struct Block {
    pub id: SharedString,
    pub file: Rc<File>,
    /// The file's place among all.
    pub at: usize,
    /// None in a gap.
    pub hunk: Option<usize>,
    pub first_change: (Column, usize),
    /// None where nothing but blanks changed, and those are hidden.
    pub changes: bool,
    review: WeakEntity<DiffReview>,
    rows: Rc<[Row]>,
    /// The two sides of each line, when they stand beside each other.
    pairs: Option<Vec<[Option<usize>; 2]>>,
    /// The lines of a file whose text is not known are colored as one text; this is where the first one is in it.
    flat: usize,
    /// Each row's place in the change as it was given, where the hidden blanks made rows one.
    given: Option<Vec<usize>>,
    partners: HashMap<usize, usize>,
    words: RefCell<HashMap<usize, Ranges>>,
}

impl Block {
    pub fn of_hunk(review: WeakEntity<DiffReview>, id: SharedString, file: Rc<File>, at: usize, hunk: usize, split: bool, hide_whitespace: bool) -> Block {
        let all = file.hunks[hunk].rows.clone();
        let flat = file.hunks[..hunk].iter().map(|hunk| hunk.rows.len()).sum();
        let (rows, given) = if hide_whitespace {
            let rows = without_whitespace(&all);
            // A line that became an unchanged one is taken by its new form.
            let places: HashMap<_, _> = all.iter().enumerate().map(|(at, row)| ((row.new.is_some(), row.new.or(row.old)), at)).collect();
            let given = rows.iter().map(|row| places[&(row.new.is_some(), row.new.or(row.old))]).collect();
            (rows.into(), Some(given))
        } else {
            (all, None)
        };
        Block { flat, given, ..Block::of_rows(review, id, file, at, Some(hunk), rows, split) }
    }

    pub fn of_gap(review: WeakEntity<DiffReview>, id: SharedString, file: Rc<File>, at: usize, rows: Vec<Row>, split: bool) -> Block {
        Block::of_rows(review, id, file, at, None, rows.into(), split)
    }

    fn of_rows(review: WeakEntity<DiffReview>, id: SharedString, file: Rc<File>, at: usize, hunk: Option<usize>, rows: Rc<[Row]>, split: bool) -> Block {
        let pairs = split.then(|| pairs(&rows));
        let changed = |row: &Row| row.kind != RowKind::Context;
        let first_change = match &pairs {
            Some(pairs) => {
                let first = pairs.iter().position(|pair| pair.iter().any(|row| row.is_none_or(|row| changed(&rows[row])))).unwrap_or(0);
                let new = pairs.get(first).is_some_and(|pair| pair[1].is_some());
                (Column::Of(if new { Side::New } else { Side::Old }), first)
            }
            None => (Column::Unified, rows.iter().position(changed).unwrap_or(0)),
        };
        let (partners, changes) = (partners(&rows), rows.iter().any(changed));
        Block { id, file, at, hunk, first_change, changes, review, rows, pairs, flat: 0, given: None, partners, words: RefCell::default() }
    }

    pub fn len(&self) -> usize {
        self.pairs.as_ref().map_or(self.rows.len(), Vec::len)
    }

    pub fn split(&self) -> bool {
        self.pairs.is_some()
    }

    pub fn column(&self, side: usize) -> Column {
        match (self.split(), side) {
            (false, _) => Column::Unified,
            (true, 0) => Column::Of(Side::Old),
            (true, _) => Column::Of(Side::New),
        }
    }

    pub fn columns(&self) -> impl Iterator<Item = Column> + use<> {
        let sides = [self.column(0), self.column(1)];
        sides.into_iter().take(if self.split() { 2 } else { 1 })
    }

    fn index(&self, at: usize, column: Column) -> Option<usize> {
        match (&self.pairs, column) {
            (Some(pairs), _) => pairs.get(at)?[usize::from(column != Column::Of(Side::Old))],
            (None, _) => Some(at).filter(|at| *at < self.rows.len()),
        }
    }

    pub fn row(&self, at: usize, column: Column) -> Option<&Row> {
        self.index(at, column).map(|index| &self.rows[index])
    }

    /// Where a line of a side is shown.
    pub fn find(&self, side: Side, line: usize) -> Option<(Column, usize)> {
        let here = |at: &usize, column| self.row(*at, column).is_some_and(|row| positions(row, column).any(|position| position == (side, line)));
        self.columns().find_map(|column| (0..self.len()).find(|at| here(at, column)).map(|at| (column, at)))
    }

    /// Whether a comment that ends at a line of a side is on this row, and in which column.
    pub fn holds(&self, at: usize, side: Side, line: usize) -> Option<Column> {
        self.columns().find(|column| self.row(at, *column).is_some_and(|row| positions(row, *column).any(|position| position == (side, line))))
    }

    /// Where a row of the change is shown.
    pub fn shown_at(&self, given: usize) -> usize {
        let row = self.given.as_ref().map_or(given, |places| places.iter().position(|place| *place >= given).unwrap_or(0));
        self.pairs.as_ref().map_or(row, |pairs| pairs.iter().position(|pair| pair.contains(&Some(row))).unwrap_or(0))
    }

    /// The colored line of a row, among those of its file.
    fn colored<'a>(&self, row: usize, review: &DiffReview, cx: &'a App) -> Option<&'a highlight::Line> {
        let [old, new] = review.colors.get(&self.file.id)?;
        let own = &self.rows[row];
        if self.file.texts.iter().all(Option::is_none) {
            let given = self.given.as_ref().map_or(row, |places| places[row]);
            // A changed line whose blanks are hidden is a new, unchanged one, which the web finds in no colored text.
            if self.file.hunks[self.hunk?].rows[given].kind != own.kind {
                return None;
            }
            return old.as_ref()?.read(cx).line(self.flat + given);
        }
        let (colors, line) = if own.kind == RowKind::Remove || own.kind == RowKind::Context && new.is_none() { (old, own.old) } else { (new, own.new) };
        colors.as_ref()?.read(cx).line(line? - 1)
    }

    /// The match of the search that is on a row.
    fn current<'a>(&self, at: usize, own: bool, review: &'a DiffReview) -> Option<&'a super::Match> {
        review.marks.current.as_ref().filter(|found| own && found.file == self.file.id && Some(found.hunk) == self.hunk && self.shown_at(found.row) == at)
    }

    fn words(&self, row: usize) -> Ranges {
        let Some(partner) = self.partners.get(&row) else { return Ranges::new() };
        self.words.borrow_mut().entry(row).or_insert_with(|| words(&self.rows, row, *partner)).clone()
    }
}

/// Tabs, and the blanks a line ends with.
fn blanks(text: &str) -> impl Iterator<Item = Range<usize>> {
    let end = text.trim_end_matches([' ', '\t']).len();
    let tabs = text[..end].match_indices('\t').map(|(at, _)| at..at + 1);
    tabs.chain((end < text.len()).then_some(end..text.len()))
}

/// So wide is a line's number, by the digits of the file's highest one.
fn number(digits: Pixels) -> Pixels {
    digits.max(px(24.))
}

/// Where the numbers begin: after the bar and the place of "add a comment", or after the padding.
fn start(commentable: bool) -> Pixels {
    if commentable { px(27.) } else { px(16.) }
}

pub fn gutter(digits: Pixels, split: bool, commentable: bool) -> Pixels {
    let numbers = if split { px(16.) } else { (digits + px(8.)).max(px(32.)) + px(28.) };
    start(commentable) + number(digits) + numbers
}

impl Rows for Block {
    fn count(&self) -> usize {
        self.len()
    }

    fn text(&self, at: usize, side: usize) -> Option<&str> {
        self.row(at, self.column(side)).map(|row| &*row.text)
    }

    fn look(&self, at: usize, side: usize, window: &Window, cx: &App) -> RowLook {
        let look = look(cx);
        let column = self.column(side);
        let Some(index) = self.index(at, column) else {
            return RowLook { back: Some(fade(look.surface_muted, 0.6)), ..Default::default() };
        };
        let Some(review) = self.review.upgrade() else { return RowLook::default() };
        let review = review.read(cx);
        let row = &self.rows[index];
        let [added, removed] = review.change_colors(cx);
        let (tint, sign, bar) = match row.kind {
            RowKind::Add => (Some(added), "+", Some(Bar::Solid(added))),
            RowKind::Remove => (Some(removed), "−", Some(Bar::Striped(removed))),
            RowKind::Context => (None, "", None),
        };
        let commentable = review.commentable(self);
        let selected = review.draft.as_ref().is_some_and(|draft| draft.block == self.id && draft.column == column && draft.range().contains(&at));
        let focused = commentable && review.line_at(self) == (column, at) && review.line_focus.get(&self.id).is_some_and(|handle| focus_visible(handle, window));
        let quiet = if focused {
            look.foreground
        } else if selected {
            fade(look.foreground, 0.7)
        } else {
            fade(look.text_muted, 0.6)
        };
        let digits = review.digits.get();
        let digits = digits * self.file.digits() as f32;
        let first = start(commentable) + number(digits);
        let signed = |number: Option<usize>, right: Pixels| number.map(|number| Sign { text: number.to_string().into(), at: SignAt::Right(right), color: quiet });
        let mut gutter = Vec::new();
        let mark = if self.split() {
            gutter.extend(signed(if side == 0 { row.old } else { row.new }, first));
            first + px(4.)
        } else {
            let second = first + (digits + px(8.)).max(px(32.));
            gutter.extend(signed(row.old, first));
            gutter.extend(signed(row.new, second));
            second + px(8.)
        };
        gutter.extend(tint.map(|color| Sign { text: sign.into(), at: SignAt::Left(mark), color }));

        let shown = &review.marks;
        let strong = |ranges: Ranges, color: Hsla, share: f32| ranges.into_iter().map(move |range| (range, fade(color, share)));
        let marks = tint.map(|tint| strong(self.words(index), tint, 0.25).collect()).unwrap_or_default();
        let mut finds = Vec::new();
        if shown.whitespace {
            // Chromium paints no mark over a tab, so the web shows those of the other blanks alone.
            let spaces = |range: Range<usize>| row.text[range.clone()].char_indices().filter(|(_, char)| *char == ' ').map(move |(at, _)| range.start + at..range.start + at + 1).collect::<Ranges>();
            finds.extend(strong(blanks(&row.text).flat_map(spaces).collect(), look.danger, 0.25));
        }
        // An unchanged line is found on the new side.
        let own = usize::from(self.split() && row.new.is_some()) == side;
        let current = self.current(at, own, review);
        finds.extend(occurrences(&row.text, &shown.needle).into_iter().map(|range| {
            let here = current.is_some_and(|found| found.range == range);
            // The web marks the current one twice, 60 % over the 25 % of every other.
            (range, fade(look.warning, if here { 0.7 } else { 0.25 }))
        }));
        let ring = if focused { Some(Ring::Whole(look.focus_outline)) } else { current.map(|_| Ring::UnderGutter(look.foreground)) };
        let line = self.colored(index, review, cx);
        RowLook {
            back: tint.map(|tint| fade(tint, 0.1)),
            chosen: (selected || focused).then_some(look.surface_muted),
            bar,
            ring,
            color: line.map_or(look.foreground, |_| highlight::plain(look.dark)),
            colors: line.map(|line| highlight::colors(line, look.dark).collect()).unwrap_or_default(),
            marks,
            finds,
            gutter,
        }
    }

    fn addon(&self, at: usize, side: usize, hovered: bool, cx: &App) -> Option<AnyElement> {
        let review = self.review.upgrade()?;
        let review = review.read(cx);
        let column = self.column(side);
        let row = self.row(at, column)?;
        let look = look(cx);
        let written = row.new.filter(|_| column != Column::Of(Side::Old)).is_some_and(|line| review.marks.written.get(&self.file.path).is_some_and(|lines| lines.contains(&line)));
        let dot = |size: f32| div().size(px(size)).rounded_full();
        let mut whole = div()
            .id(("addon", at * 2 + side))
            .relative()
            .size_full()
            .when(written, |whole| whole.child(dot(6.).id("written").role(gpui_kit::Role::Image).aria_label("Written by the agent").absolute().left(px(4.)).top(px(10.)).bg(look.accent)));
        if review.commentable(self) {
            let notes = review.comments.iter().filter(|comment| comment.target.path == *self.file.path && self.holds(at, comment.target.side, comment.target.lines.end) == Some(column)).count();
            let unsent = review.texts.iter().any(|((block, of, _, last), text)| *block == self.id && *of == column && *last == at && !text.trim().is_empty());
            let badge = || div().absolute().left(px(7.)).top(px(4.)).size(px(16.)).rounded_full().flex().items_center().justify_center();
            whole = whole
                .when(notes > 0, |whole| {
                    let count = if notes > 9 { "9+".to_owned() } else { notes.to_string() };
                    whole.child(text(badge(), 500, 12., 12.).bg(look.surface_muted).text_color(look.text_muted).font_features(tabular()).child(count))
                })
                .when(notes == 0 && unsent, |whole| whole.child(badge().child(dot(6.).bg(look.text_muted))))
                .child(badge().id("add").bg(look.foreground).text_color(look.background).opacity(if hovered { 1. } else { 0. }).transition_colors(duration::FAST).child(icon("plus", length(12.))));
        }
        Some(whole.into_any_element())
    }

    fn named(&self, at: usize, side: usize, window: &Window, cx: &App) -> Option<Named> {
        let review = self.review.upgrade()?;
        let review = review.read(cx);
        let column = self.column(side);
        let row = self.row(at, column)?;
        let name = match column {
            Column::Unified => "unified",
            Column::Of(Side::Old) => "old",
            Column::Of(Side::New) => "new",
        };
        let mut data = vec![("line", format!("{name}:{at}"))];
        data.extend(row.old.filter(|_| column != Column::Of(Side::New)).map(|line| ("old-line", line.to_string())));
        data.extend(row.new.filter(|_| column != Column::Of(Side::Old)).map(|line| ("new-line", line.to_string())));
        let own = usize::from(self.split() && row.new.is_some()) == side;
        let current = self.current(at, own, review);
        data.extend(current.map(|_| ("search-hit", String::new())));
        let mut highlights: Vec<_> = occurrences(&row.text, &review.marks.needle).into_iter().map(|range| ("diff-find", range)).collect();
        highlights.extend(current.map(|found| ("diff-find-current", found.range.clone())));
        if review.marks.whitespace {
            highlights.extend(blanks(&row.text).map(|range| ("diff-whitespace", range)));
        }
        let focused = review.line_at(self) == (column, at) && review.line_focus.get(&self.id).is_some_and(|handle| handle.is_focused(window));
        Some(Named { data, focused, highlights })
    }
}

impl DiffReview {
    /// Of added and of removed lines.
    pub(super) fn change_colors(&self, cx: &App) -> [Hsla; 2] {
        let look = look(cx);
        match (self.options.blue_orange, look.dark) {
            (false, _) => [look.success, look.danger],
            (true, false) => [gpui_kit::rgb(0x0067bc).into(), gpui_kit::rgb(0xa54100).into()],
            (true, true) => [gpui_kit::rgb(0x78baff).into(), gpui_kit::rgb(0xffad65).into()],
        }
    }

    pub(super) fn decided(&self, block: &Block) -> Option<Decision> {
        self.decisions.get(&block.file.hunks[block.hunk?].id).copied()
    }
}
