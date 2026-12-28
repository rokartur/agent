//! Text a person selects across paragraphs, table cells, code and formulas as one: what `selectable` wraps is one
//! document, and each text drawn inside adds itself to it in reading order. It is copied as the web copied it: a block
//! starts a line, a cell a tab, and a formula is its TeX.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::base::{TextSelection, TextSelectionCoverage, TextSelectionHandle, TextSelectionRegistration, TextSelectionRun};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId, Hitbox, HitboxBehavior, Hsla, InspectorElementId, LayoutId, Pixels, Point, Role, SharedString, Size, StyledText,
    Subscription, TextLayout, Window, fill, point,
};

use super::typeset::{baseline, snapped};
use crate::look::look;

/// What a copy takes for the selected part of a text.
#[derive(Clone, Default)]
pub enum Instead {
    /// The part as it is.
    #[default]
    Same,
    /// This, whatever part is selected.
    Whole(SharedString),
    /// The part of this line, which was drawn with its tabs as blanks.
    Tabs(SharedString),
}

/// The ends of a selection in the window's coordinates, None where it goes past the document.
pub type Ends = (Option<Point<Pixels>>, Option<Point<Pixels>>);

/// Gives the text between two ends of lines that are not drawn, as they are out of view.
type Unseen = Rc<dyn Fn(Ends) -> String>;

enum Entry {
    Text { run: TextSelectionRun, instead: Instead, range: Option<Range<usize>>, marks: Vec<(Range<usize>, Hsla)> },
    Unseen { text: Unseen, ends: Option<Ends> },
}

#[derive(Default)]
struct Entries(RefCell<Vec<(&'static str, Entry)>>);

pub struct Document {
    handle: TextSelectionHandle,
    entries: Rc<Entries>,
    _refresh: Subscription,
}

thread_local! {
    static OPEN: RefCell<Option<Rc<Entries>>> = const { RefCell::new(None) };
    static BEFORE: Cell<&'static str> = const { Cell::new("") };
    /// A document that is looked through is on its way: it needs all of its texts.
    static ALL: Cell<bool> = const { Cell::new(false) };
}

/// Whether anything in the window is selected, or a search looks through the document: text out of view must then be laid
/// out too, or it could not be copied or found.
pub fn selecting(window: &mut Window, cx: &mut App) -> bool {
    ALL.get() || TextSelection::has_selection(window, cx)
}

/// A text's place in its document, kept from prepaint to paint.
pub struct Place(Rc<Entries>, usize);

impl Place {
    pub fn selected(&self) -> Option<Range<usize>> {
        match &self.0.0.borrow().get(self.1)?.1 {
            Entry::Text { range, .. } => range.clone().filter(|range| !range.is_empty()),
            Entry::Unseen { .. } => None,
        }
    }

    /// What a search or a voice marks in it.
    pub fn marked(&self) -> Vec<(Range<usize>, Hsla)> {
        match self.0.0.borrow().get(self.1) {
            Some((_, Entry::Text { marks, .. })) => marks.clone(),
            _ => Vec::new(),
        }
    }
}

/// Paints what was marked in the text at `place` under its letters, as high as they are.
pub fn paint_marks(place: Option<&Place>, layout: &TextLayout, window: &mut Window) {
    let marks = place.map(Place::marked).unwrap_or_default();
    for (range, color) in marks {
        for bounds in letters(layout, range, window) {
            window.paint_quad(fill(bounds, color));
        }
    }
}

/// The boxes of the letters of a part of a text, one a line, as a page has them behind a highlight.
fn letters(layout: &TextLayout, range: Range<usize>, window: &Window) -> Vec<Bounds<Pixels>> {
    let (height, mut start, mut boxes) = (layout.line_height(), 0, Vec::<Bounds<Pixels>>::new());
    let whole = |length: Pixels| snapped(length, window);
    for line in layout.line_layouts() {
        let line = &line.unwrapped_layout;
        let own = start..start + line.len;
        start = own.end + 1;
        let (from, to) = (range.start.max(own.start), range.end.min(own.end));
        if from >= to {
            continue;
        }
        let (up, down) = (whole(line.ascent), whole(line.descent.abs()));
        let inset = baseline((up, down), height, window) - up;
        let (Some(first), Some(last)) = (layout.position_for_index(from), layout.position_for_index(to)) else { continue };
        let part = |left: Pixels, right: Pixels, top: Pixels| Bounds::from_corners(point(whole(left), whole(top + inset)), point(whole(right), whole(top + inset) + up + down));
        if first.y == last.y {
            boxes.push(part(first.x, last.x, first.y));
            continue;
        }
        // Each of its rows from its first letter there to the end of its last one.
        let mut row: Option<(Pixels, Pixels, Pixels)> = None;
        let places = line.runs.iter().flat_map(|run| run.glyphs.iter()).map(|glyph| glyph.index).filter(|index| (from..to).contains(&(own.start + index)));
        let mut places: Vec<_> = places.chain([from - own.start]).collect();
        places.sort_unstable();
        places.dedup();
        for (nth, index) in places.iter().enumerate() {
            let next = places.get(nth + 1).copied().unwrap_or(to - own.start);
            let Some(at) = layout.position_for_index(own.start + index) else { continue };
            let end = at.x + line.x_for_index(next) - line.x_for_index(*index);
            match &mut row {
                Some((_, right, top)) if *top == at.y => *right = end,
                _ => {
                    boxes.extend(row.map(|(left, right, top)| part(left, right, top)));
                    row = Some((at.x, end, at.y));
                }
            }
        }
        boxes.extend(row.map(|(left, right, top)| part(left, right, top)));
    }
    boxes
}

/// The next text starts a block, a line or a cell: what stands before it in a copy. The widest of several counts.
pub fn separate(with: &'static str) {
    let rank = |text: &str| ["", "\t", "\n", "\n\n"].iter().position(|known| *known == text);
    BEFORE.with(|before| before.set(if rank(with) > rank(before.get()) { with } else { before.get() }));
}

fn enter(entry: Entry) -> Option<Place> {
    let entries = OPEN.with_borrow(Clone::clone)?;
    entries.0.borrow_mut().push((BEFORE.replace(""), entry));
    let index = entries.0.borrow().len() - 1;
    Some(Place(entries, index))
}

/// Adds a text at its place, in prepaint. None when it stands in no document.
pub fn add(text: SharedString, layout: TextLayout, bounds: Bounds<Pixels>, instead: Instead) -> Option<Place> {
    enter(Entry::Text { run: TextSelectionRun::new(text, layout, bounds), instead, range: None, marks: Vec::new() })
}

/// Adds lines that are out of view, whose text is asked for when it is copied.
pub fn add_unseen(text: impl Fn(Ends) -> String + 'static) {
    enter(Entry::Unseen { text: Rc::new(text), ends: None });
}

/// Adds something drawn that is copied as `copied`, whole.
pub fn object(bounds: Bounds<Pixels>, copied: SharedString, window: &mut Window, cx: &mut App) -> Option<Place> {
    // The kit finds what is selected through laid out text, so one character stands in its middle.
    let text = SharedString::new_static("\u{FFFC}");
    let mut element = StyledText::new(text.clone());
    let (id, ()) = element.request_layout(None, None, window, cx);
    window.compute_layout(id, Size { width: AvailableSpace::MaxContent, height: AvailableSpace::MaxContent }, cx);
    let size = window.layout_bounds(id).size;
    let origin = point(bounds.center().x - size.width / 2., bounds.top());
    element.prepaint(None, None, Bounds::new(origin, size), &mut (), window, cx);
    add(text, element.layout().clone(), bounds, Instead::Whole(copied))
}

/// `child` selected and copied as one thing.
pub fn whole(copied: SharedString, before: &'static str, color: Hsla, child: gpui_kit::Div) -> gpui_kit::Div {
    child.relative().child(
        gpui_kit::canvas(
            move |bounds, window, cx| {
                separate(before);
                object(bounds, copied, window, cx)
            },
            move |bounds, place, window, _| {
                if place.is_some_and(|place| place.selected().is_some()) {
                    window.paint_quad(fill(bounds, color));
                }
            },
        )
        .absolute()
        .inset_0(),
    )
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
        separate(self.before);
        add(self.text.clone(), self.drawn.layout().clone(), bounds, Instead::Same)
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), place: &mut Option<Place>, window: &mut Window, cx: &mut App) {
        let layout = self.drawn.layout().clone();
        for (range, color) in &self.marks {
            for part in lines(&layout, bounds, range.clone()) {
                window.paint_quad(fill(part, *color));
            }
        }
        paint_marks(place.as_ref(), &layout, window);
        if let Some(range) = place.as_ref().and_then(Place::selected) {
            for part in lines(&layout, bounds, range) {
                window.paint_quad(fill(part, look(cx).selection));
            }
        }
        self.drawn.paint(None, None, bounds, &mut (), &mut (), window, cx);
    }
}

/// Stands before what starts a block, a line or a cell in a copy, where the text itself does not say so; it takes no room.
pub fn parted(with: &'static str) -> impl IntoElement {
    gpui_kit::canvas(move |_, _, _| separate(with), |_, _, _, _| ()).absolute().size_0()
}

/// Makes the texts inside `child` one document; inside another one they join it.
pub fn selectable(id: impl Into<ElementId>, child: impl IntoElement) -> Selectable {
    Selectable { id: id.into(), child: child.into_any_element(), look: None }
}

pub struct Selectable {
    id: ElementId,
    child: AnyElement,
    look: Option<Look>,
}

type Look = Box<dyn FnOnce(&Texts, &mut Window, &mut App)>;

impl Selectable {
    /// Looks through the texts once they stand, before they are drawn, and marks in them what a search found, or the word
    /// a voice reads.
    pub fn looked(mut self, look: impl FnOnce(&Texts, &mut Window, &mut App) + 'static) -> Selectable {
        self.look = Some(Box::new(look));
        self
    }
}

/// The texts of a document as they stand in the window.
#[derive(Clone)]
pub struct Texts(Rc<Entries>);

impl Texts {
    /// All of them as one, each after what parts it from the one before.
    pub fn whole(&self) -> String {
        self.each(|whole, text, _, _| whole.push_str(text))
    }

    fn each(&self, mut visit: impl FnMut(&mut String, &str, &TextLayout, Bounds<Pixels>)) -> String {
        let mut whole = String::new();
        for (before, entry) in self.0.0.borrow().iter() {
            let Entry::Text { run, .. } = entry else { continue };
            whole.push_str(before);
            visit(&mut whole, run.text(), run.layout(), run.bounds());
        }
        whole
    }

    /// Puts a color under a part of the whole text.
    pub fn mark(&self, range: Range<usize>, color: Hsla) {
        let mut at = 0;
        for (before, entry) in self.0.0.borrow_mut().iter_mut() {
            let Entry::Text { run, marks, .. } = entry else { continue };
            at += before.len();
            let own = at..at + run.text().len();
            at = own.end;
            if range.start < own.end && range.end > own.start {
                marks.push((range.start.max(own.start) - own.start..range.end.min(own.end) - own.start, color));
            }
        }
    }

    /// Where a part of the whole text stands, one box a line.
    pub fn boxes(&self, range: Range<usize>) -> Vec<Bounds<Pixels>> {
        let mut boxes = Vec::new();
        self.each(|whole, text, layout, bounds| {
            let at = whole.len();
            whole.push_str(text);
            if range.start < whole.len() && range.end > at {
                boxes.extend(lines(layout, bounds, range.start.max(at) - at..range.end.min(whole.len()) - at));
            }
        });
        boxes
    }

    /// The place in the whole text under a point.
    pub fn index_at(&self, point: Point<Pixels>) -> Option<usize> {
        let mut found = None;
        self.each(|whole, text, layout, bounds| {
            if found.is_none()
                && bounds.contains(&point)
                && let Ok(index) = layout.index_for_position(point)
            {
                found = Some(whole.len() + index.min(text.len()));
            }
            whole.push_str(text);
        });
        found
    }
}

/// The boxes of a part of a text that may take several lines: to the end of each but the last.
pub fn lines(layout: &TextLayout, bounds: Bounds<Pixels>, range: Range<usize>) -> Vec<Bounds<Pixels>> {
    let (Some(from), Some(to)) = (layout.position_for_index(range.start), layout.position_for_index(range.end)) else { return Vec::new() };
    let height = layout.line_height();
    if to.y - from.y < height / 2. {
        return vec![Bounds::from_corners(from, point(to.x, from.y + height))];
    }
    let mut boxes = vec![Bounds::from_corners(from, point(bounds.right(), from.y + height))];
    if to.y - from.y > height * 1.5 {
        boxes.push(Bounds::from_corners(point(bounds.left(), from.y + height), point(bounds.right(), to.y)));
    }
    if to.x > bounds.left() {
        boxes.push(Bounds::from_corners(point(bounds.left(), to.y), point(to.x, to.y + height)));
    }
    boxes
}

impl Element for Selectable {
    type RequestLayoutState = ();
    type PrepaintState = Option<(Rc<Document>, Hitbox)>;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let before = ALL.replace(ALL.get() || self.look.is_some());
        let layout = self.child.request_layout(window, cx);
        ALL.set(before);
        (layout, ())
    }

    fn prepaint(&mut self, id: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) -> Self::PrepaintState {
        if OPEN.with_borrow(Option::is_some) {
            self.child.prepaint(window, cx);
            return None;
        }
        let document = window.with_element_state(id.expect("it has an id"), |kept: Option<Rc<Document>>, window| {
            let document = kept.unwrap_or_else(|| {
                let handle = TextSelectionHandle::new("", cx);
                let entries = Rc::<Entries>::default();
                let copied = entries.clone();
                handle.copy_with(move |_| copied.copy(), cx);
                let refresh = handle.refresh_window_on_change(window, cx);
                Rc::new(Document { handle, entries, _refresh: refresh })
            });
            (document.clone(), document)
        });
        document.entries.0.borrow_mut().clear();
        // Under what stands in the text: a link or a button in it keeps its own cursor and clicks.
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        OPEN.set(Some(document.entries.clone()));
        BEFORE.set("");
        self.child.prepaint(window, cx);
        OPEN.set(None);
        Some((document, hitbox))
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), state: &mut Self::PrepaintState, window: &mut Window, cx: &mut App) {
        if let Some((document, hitbox)) = state {
            document.select(hitbox, bounds, window, cx);
        }
        if let (Some((document, _)), Some(look)) = (state, self.look.take()) {
            look(&Texts(document.entries.clone()), window, cx);
        }
        self.child.paint(window, cx);
    }
}

impl Document {
    /// Reads what is selected before anything is drawn, as a text draws its selection under itself.
    fn select(&self, hitbox: &Hitbox, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let mut entries = self.entries.0.borrow_mut();
        let runs: Vec<_> = entries
            .iter()
            .filter_map(|(_, entry)| if let Entry::Text { run, .. } = entry { Some(run.clone()) } else { None })
            .enumerate()
            .map(|(order, run)| run.with_document_order(order as u64))
            .collect();
        // A line is as wide as the document, as on a page: a quick drag from before the first letter to behind the last
        // may never stand on a letter.
        let wide = |text: Bounds<Pixels>| Bounds::from_corners(point(bounds.left().min(text.left()), text.top()), point(bounds.right().max(text.right()), text.bottom()));
        let texts = runs.iter().map(|run| wide(run.bounds())).collect();
        let registration = TextSelectionRegistration::new(hitbox.clone(), bounds).with_text_bounds(texts).with_rendered_element(&self.handle, window, cx).in_paint_order();
        self.handle.register(registration, window, cx);
        let projection = self.handle.update_runs(&runs, cx);
        let ends = self.ends(cx);
        let mut ranges = projection.ranges().iter();
        for (_, entry) in entries.iter_mut() {
            match entry {
                Entry::Text { range, .. } => *range = ranges.next().cloned().flatten(),
                Entry::Unseen { ends: own, .. } => *own = ends,
            }
        }
    }

    fn ends(&self, cx: &App) -> Option<Ends> {
        let snapshot = self.handle.snapshot(cx)?;
        if snapshot.coverage() == TextSelectionCoverage::Full {
            return Some((None, None));
        }
        let points = snapshot.window_points()?;
        let (first, last) = if points.anchor().y <= points.cursor().y { (points.anchor(), points.cursor()) } else { (points.cursor(), points.anchor()) };
        Some(match snapshot.coverage() {
            TextSelectionCoverage::FromStart => (None, Some(last)),
            TextSelectionCoverage::ToEnd => (Some(first), None),
            _ => (Some(first), Some(last)),
        })
    }
}

impl Entries {
    fn copy(&self) -> String {
        let entries = self.0.borrow();
        let parts = entries.iter().filter_map(|(before, entry)| {
            let text = match entry {
                Entry::Text { instead: Instead::Whole(text), range: Some(_), .. } => text.to_string(),
                Entry::Text { run, instead: Instead::Tabs(line), range: Some(range), .. } => {
                    let at = |shown: usize| tab_index(line, run.text(), shown);
                    line[at(range.start)..at(range.end)].to_owned()
                }
                Entry::Text { run, range: Some(range), .. } => run.text()[range.clone()].to_owned(),
                Entry::Text { range: None, .. } => return None,
                Entry::Unseen { text, ends } => text((*ends)?),
            };
            (!text.is_empty() || matches!(entry, Entry::Text { .. })).then_some((*before, text))
        });
        joined(parts)
    }
}

fn joined(parts: impl Iterator<Item = (&'static str, String)>) -> String {
    let mut whole = String::new();
    for (before, text) in parts {
        if !whole.is_empty() {
            if before.contains('\n') {
                whole.truncate(whole.trim_end_matches([' ', '\t']).len());
            }
            whole.push_str(before);
        }
        whole.push_str(&text);
    }
    whole.trim_matches('\n').into()
}

/// A tab goes to the next of these columns, as a `pre` has it.
pub const TAB: usize = 4;

/// `line` with its tabs as blanks, for a text layout that knows no tab stops.
pub fn untabbed(line: &str) -> String {
    let mut shown = String::with_capacity(line.len() + TAB);
    let mut column = 0;
    for char in line.chars() {
        if char == '\t' {
            let blanks = TAB - column % TAB;
            shown.extend(std::iter::repeat_n(' ', blanks));
            column += blanks;
        } else {
            shown.push(char);
            column += 1;
        }
    }
    shown
}

/// Where a byte of `untabbed(line)` stands in `line`. `shown` may be the start of it alone.
fn tab_index(line: &str, shown: &str, index: usize) -> usize {
    let before = &shown[..index.min(shown.len())];
    let mut left = before.len();
    let mut column = 0;
    for (at, char) in line.char_indices() {
        if left == 0 {
            return at;
        }
        let taken = if char == '\t' { TAB - column % TAB } else { char.len_utf8() };
        column += if char == '\t' { taken } else { 1 };
        left = left.saturating_sub(taken);
    }
    line.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_keeps_lines_cells_and_formulas() {
        let parts = [("\n\n", "e "), ("", "line"), ("\n\n", "a"), ("\t", "b"), ("\n", "$x^2$"), ("", " end ")];
        assert_eq!(joined(parts.map(|(before, text)| (before, text.to_owned())).into_iter()), "e line\n\na\tb\n$x^2$ end ");
    }

    #[test]
    fn a_place_among_blanks_is_a_place_in_the_line_with_tabs() {
        let line = "\tif é\tx";
        let shown = untabbed(line);
        assert_eq!(shown, "    if é    x");
        let at = |text: &str| tab_index(line, &shown, shown.find(text).unwrap());
        assert_eq!((at("if"), at("x"), tab_index(line, &shown, 3), tab_index(line, &shown, shown.len())), (1, line.len() - 1, 1, line.len()));
    }
}
