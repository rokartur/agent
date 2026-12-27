//! Rows of one height, however many: only those in view are built and drawn. The track they scroll in ends at
//! `lines::Track`'s length, so a row stands where the view is and not where a sum of millions of heights would put it.

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, ContentMask, Element, ElementId, GlobalElementId, Hsla, InspectorElementId, LayoutId, Pixels, Point, Role, ScrollHandle, SharedString, Style, StyledText,
    Window, fill, point, px, relative, size,
};

use super::lines::Track;
use crate::look::look;
use crate::ui::kit::selectable::{self, Ends, Instead, Place};

/// What of the rows is in view.
#[derive(Clone, Debug)]
pub struct View {
    pub rows: Range<usize>,
    /// How far the rows are scrolled to the side, and how wide the view is: what stays at the left goes to `left`.
    pub left: f32,
    pub width: f32,
}

type Build = Box<dyn FnOnce(&View, &mut Window, &mut App) -> Vec<AnyElement>>;
type Header = Box<dyn FnOnce(&View, &mut Window, &mut App) -> AnyElement>;

/// The text of rows out of view, for a copy that reaches over them.
#[derive(Clone)]
pub struct Unseen {
    pub text: Rc<dyn Fn(usize) -> String>,
    /// Where a row's text begins and how wide one character is, for a selection that begins inside a row; None copies
    /// whole rows.
    pub columns: Option<(f32, f32)>,
}

pub struct Rows {
    id: ElementId,
    count: usize,
    row: f32,
    width: f32,
    build: Option<Build>,
    header: Option<Header>,
    unseen: Option<Unseen>,
}

/// `build` makes the elements of the rows in view, one for each.
pub fn rows(id: impl Into<ElementId>, count: usize, row: f32, build: impl FnOnce(&View, &mut Window, &mut App) -> Vec<AnyElement> + 'static) -> Rows {
    Rows { id: id.into(), count, row, width: 0., build: Some(Box::new(build)), header: None, unseen: None }
}

impl Rows {
    /// The least width; the view's by default.
    pub fn wide(mut self, width: f32) -> Rows {
        self.width = width;
        self
    }

    /// A row that stays at the top.
    pub fn header(mut self, build: impl FnOnce(&View, &mut Window, &mut App) -> AnyElement + 'static) -> Rows {
        self.header = Some(Box::new(build));
        self
    }

    /// Lets a copy take rows out of view with it; the rows then stand inside a `selectable`.
    pub fn copied(mut self, unseen: Unseen) -> Rows {
        self.unseen = Some(unseen);
        self
    }
}

/// Scrolls so that the row at `index` stands in the middle of the view. `header` is the height of the row that stays.
pub fn reveal(scroll: &ScrollHandle, count: usize, row: f32, header: f32, index: usize) {
    let track = Track { count, row: row.into(), height: f64::from(f32::from(scroll.bounds().size.height) - header).max(0.) };
    let offset = scroll.offset();
    scroll.set_offset(point(offset.x, px(-track.centered(index) as f32)));
}

/// The same with the least movement: nothing when the row is in view.
pub fn show(scroll: &ScrollHandle, row: f32, index: usize) {
    let (top, height, offset) = (index as f32 * row, f32::from(scroll.bounds().size.height), scroll.offset());
    let at = -f32::from(offset.y);
    let to = if top < at { top } else { at.max(top + row - height) };
    scroll.set_offset(point(offset.x, px(-to)));
}

pub struct Shown {
    header: Option<AnyElement>,
    rows: Vec<AnyElement>,
    /// Where the rows may draw: under the header.
    body: Bounds<Pixels>,
}

impl Element for Rows {
    type RequestLayoutState = ();
    type PrepaintState = Shown;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let track = Track { count: self.count, row: self.row.into(), height: 0. };
        let header = if self.header.is_some() { self.row } else { 0. };
        let mut style = Style { flex_shrink: 0., ..Style::default() };
        style.size.height = px(track.size() as f32 + header).into();
        style.min_size.width = relative(1.).into();
        style.size.width = px(self.width).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) -> Shown {
        let mask = window.content_mask().bounds.intersect(&bounds);
        let row = px(self.row);
        let head = if self.header.is_some() { row } else { px(0.) };
        let body = Bounds::from_corners(point(mask.left(), mask.top() + head), mask.bottom_right());
        let track = Track { count: self.count, row: self.row.into(), height: f64::from(f32::from(body.size.height)).max(0.) };
        let (first, above, count) = track.shown(f64::from(f32::from(mask.top() - bounds.top())));
        let view = View { rows: first..first + count, left: f32::from(mask.left() - bounds.left()), width: f32::from(mask.size.width) };
        let top = body.top() - px(above as f32);
        let wide = size(AvailableSpace::Definite(bounds.size.width), AvailableSpace::Definite(row));
        let header = self.header.take().map(|build| {
            let mut header = build(&view, window, cx);
            header.prepaint_as_root(point(bounds.left(), mask.top()), wide, window, cx);
            header
        });
        let unseen = |range: Range<usize>| {
            let Some(own) = self.unseen.clone().filter(|_| !range.is_empty()) else { return };
            selectable::separate("\n");
            let left = bounds.left();
            selectable::add_unseen(move |ends| between(&own, ends, range.clone(), left, top, first, row));
        };
        unseen(0..first);
        let mut rows = (self.build.take().expect("it is drawn once"))(&view, window, cx);
        window.with_content_mask(Some(ContentMask { bounds: body, ..Default::default() }), |window| {
            for (index, element) in rows.iter_mut().enumerate() {
                selectable::separate("\n");
                element.prepaint_as_root(point(bounds.left(), top + row * index as f32), wide, window, cx);
            }
        });
        unseen(first + count..self.count);
        Shown { header, rows, body }
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), shown: &mut Shown, window: &mut Window, cx: &mut App) {
        window.with_content_mask(Some(ContentMask { bounds: shown.body, ..Default::default() }), |window| {
            for row in &mut shown.rows {
                row.paint(window, cx);
            }
        });
        if let Some(header) = &mut shown.header {
            header.paint(window, cx);
        }
    }
}

/// The text of those of `range` between the ends of a selection. `top` is where the row `first` stands.
fn between(own: &Unseen, ends: Ends, range: Range<usize>, left: Pixels, top: Pixels, first: usize, row: Pixels) -> String {
    let at = |end: Point<Pixels>| (first as f64 + f64::from((end.y - top) / row)).floor();
    let column = |end: Point<Pixels>, columns: (f32, f32)| ((f32::from(end.x - left) - columns.0) / columns.1).round().max(0.) as usize;
    let from = ends.0.map_or(range.start as f64, at);
    let to = ends.1.map_or(range.end as f64, at);
    let mut lines = Vec::new();
    for index in range.start.max(from.max(0.) as usize)..range.end.min(to.max(-1.) as usize + 1) {
        let mut line = (own.text)(index);
        if let Some(columns) = own.columns {
            let cut = |line: &str, column: usize| line.char_indices().nth(column).map_or(line.len(), |(at, _)| at);
            if let Some(end) = ends.1.filter(|_| index as f64 == to) {
                line.truncate(cut(&line, column(end, columns)));
            }
            if let Some(start) = ends.0.filter(|_| index as f64 == from) {
                line = line.split_off(cut(&line, column(start, columns)));
            }
        }
        lines.push(line);
    }
    lines.join("\n")
}

/// A text a person can select, with marks behind parts of it.
pub struct Words {
    text: SharedString,
    drawn: StyledText,
    before: &'static str,
    marks: Vec<(Range<usize>, Hsla)>,
    said: bool,
}

/// `before` is what parts it from the text before it in a copy.
pub fn words(text: impl Into<SharedString>, before: &'static str) -> Words {
    let text = text.into();
    Words { drawn: StyledText::new(text.clone()), text, before, marks: Vec::new(), said: false }
}

impl Words {
    pub fn marked(mut self, marks: Vec<(Range<usize>, Hsla)>) -> Words {
        self.marks = marks;
        self
    }

    /// A screen reader reads it. Nothing around it says the same, and what holds it has an id among its neighbors.
    pub fn said(mut self) -> Words {
        self.said = true;
        self
    }

    pub fn styled(mut self, style: impl FnOnce(StyledText) -> StyledText) -> Words {
        self.drawn = style(self.drawn);
        self
    }
}

impl Element for Words {
    type RequestLayoutState = ();
    type PrepaintState = Option<Place>;

    fn id(&self) -> Option<ElementId> {
        self.said.then(|| "said".into())
    }

    fn a11y_role(&self) -> Option<Role> {
        self.said.then_some(Role::Label)
    }

    fn write_a11y_info(&self, node: &mut gpui_kit::accesskit::Node) {
        node.set_value(self.text.to_string());
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        self.drawn.request_layout(None, None, window, cx)
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) -> Option<Place> {
        self.drawn.prepaint(None, None, bounds, &mut (), window, cx);
        selectable::separate(self.before);
        selectable::add(self.text.clone(), self.drawn.layout().clone(), bounds, Instead::Same)
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), place: &mut Option<Place>, window: &mut Window, cx: &mut App) {
        let layout = self.drawn.layout().clone();
        for (range, color) in &self.marks {
            for part in selectable::lines(&layout, bounds, range.clone()) {
                window.paint_quad(fill(part, *color));
            }
        }
        if let Some(range) = place.as_ref().and_then(Place::selected) {
            for part in selectable::lines(&layout, bounds, range) {
                window.paint_quad(fill(part, look(cx).selection));
            }
        }
        self.drawn.paint(None, None, bounds, &mut (), &mut (), window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_over_rows_out_of_view_cuts_its_first_and_last() {
        let own = Unseen { text: Rc::new(|row| format!("row {row}")), columns: Some((10., 8.)) };
        let copy = |from: Option<(f32, f32)>, to: Option<(f32, f32)>, range| {
            let at = |(x, y): (f32, f32)| point(px(x), px(y));
            // The row 10 stands at the top.
            between(&own, (from.map(at), to.map(at)), range, px(0.), px(0.), 10, px(20.))
        };
        assert_eq!(copy(None, None, 0..3), "row 0\nrow 1\nrow 2");
        assert_eq!(copy(Some((10. + 8. * 4., -60. + 5.)), Some((0., 100.)), 0..10), "7\nrow 8\nrow 9");
        assert_eq!(copy(Some((0., 0.)), Some((10. + 8. * 3., 85.)), 12..40), "row 12\nrow 13\nrow");
        assert_eq!(copy(Some((0., 0.)), Some((0., 50.)), 20..40), "");
    }
}
