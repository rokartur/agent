//! Rows of code as one element, for a code block and for a file of a diff: only the rows in view are shaped and drawn,
//! however long the text is. A row has one side, or two that stand beside each other; on both it wraps where the web
//! wrapped it, or runs on under the gutter, which stays at the left.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, ContentMask, CursorStyle, Element, ElementId, Font, GlobalElementId, Hitbox, HitboxBehavior, Hsla, InspectedPart, InspectorElementId, LayoutId,
    MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, ShapedLine, SharedString, Size, Style, StyledText, TextAlign, TextRun, TextStyleRefinement, WhiteSpace, Window, fill, line_breaks,
    outline, point, px, size,
};
use unicode_segmentation::UnicodeSegmentation as _;

use crate::look::look;
use crate::ui::kit::selectable::{self, Ends, Instead, Place, TAB, paint_marks, untabbed};
use crate::ui::kit::typeset::{above_and_below, baseline, snapped};

/// How one side of a row looks.
#[derive(Default)]
pub struct RowLook {
    pub back: Option<Hsla>,
    /// Over the ground beside the gutter, as on a row that is chosen.
    pub chosen: Option<Hsla>,
    pub bar: Option<Bar>,
    pub ring: Option<Ring>,
    pub color: Hsla,
    /// The colored parts, in order; the rest has `color`.
    pub colors: Vec<(Range<usize>, Hsla)>,
    /// What is drawn behind a part, as a changed word is.
    pub marks: Vec<(Range<usize>, Hsla)>,
    /// The same with square corners, over the marks: what a search found.
    pub finds: Vec<(Range<usize>, Hsla)>,
    pub gutter: Vec<Sign>,
}

/// A line inside the edge of a row, 2 px wide.
#[derive(Clone, Copy)]
pub enum Ring {
    Whole(Hsla),
    /// The gutter covers its start, as it covers the text that runs on under it.
    UnderGutter(Hsla),
}

/// At the gutter's left edge, 3 px wide.
#[derive(Clone, Copy)]
pub enum Bar {
    Solid(Hsla),
    /// Every other pixel, so a removed line is told from an added one without its color.
    Striped(Hsla),
}

/// A number or a mark in the gutter.
pub struct Sign {
    pub text: SharedString,
    pub at: SignAt,
    pub color: Hsla,
}

/// From the gutter's left edge.
pub enum SignAt {
    Left(Pixels),
    Right(Pixels),
}

pub trait Rows {
    fn count(&self) -> usize;
    /// None where this side has nothing beside the other.
    fn text(&self, row: usize, side: usize) -> Option<&str>;
    fn look(&self, row: usize, side: usize, window: &Window, cx: &App) -> RowLook;
    /// What stands in the gutter over its signs, from its left edge and a line high.
    fn addon(&self, _row: usize, _side: usize, _hovered: bool, _cx: &App) -> Option<AnyElement> {
        None
    }
    /// Asked only while the end to end tests look at the window.
    fn named(&self, _row: usize, _side: usize, _window: &Window, _cx: &App) -> Option<Named> {
        None
    }
}

/// What the end to end tests know a row by, with what is marked in its text.
#[derive(Default)]
pub struct Named {
    pub data: Vec<(&'static str, String)>,
    pub focused: bool,
    pub highlights: Vec<(&'static str, Range<usize>)>,
}

/// What the pointer does over the rows: it goes down in the gutter or on the text, or passes over a row while it is
/// down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Down { shift: bool },
    Text,
    Over,
}

type OnPress = Rc<dyn Fn(Press, usize, usize, &mut Window, &mut App)>;
/// Where a row's text stands in the window, None while the row is out of view.
pub type Spot = Rc<Cell<Option<Bounds<Pixels>>>>;

#[derive(Clone, PartialEq)]
pub struct Metrics {
    pub font: Font,
    pub size: Pixels,
    pub line: Pixels,
    pub wrap: bool,
    pub sides: usize,
    pub gutter: Pixels,
    /// Between the gutter and the text, and after the text.
    pub before: Pixels,
    pub after: Pixels,
    /// Over the first row and under the last.
    pub pad: (Pixels, Pixels),
    /// The gutter's ground, which covers the text that runs on under it.
    pub back: Hsla,
    /// The line between two sides, on the first one's edge.
    pub rule: Hsla,
}

/// The widths of single characters in one face: a monospaced one, so a line's width is their sum.
struct Widths {
    ascii: Pixels,
    other: HashMap<char, Pixels>,
}

impl Widths {
    fn of(&mut self, char: char, metrics: &Metrics, window: &Window) -> Pixels {
        if char.is_ascii() {
            return self.ascii;
        }
        *self.other.entry(char).or_insert_with(|| shape(char.to_string().into(), Hsla::default(), &[], metrics, window).width)
    }

    fn sum(&mut self, text: &str, metrics: &Metrics, window: &Window) -> Pixels {
        if text.is_ascii() { self.ascii * text.len() as f32 } else { text.chars().fold(px(0.), |sum, char| sum + self.of(char, metrics, window)) }
    }
}

/// How wide a line is that does not wrap.
pub fn width(text: &str, metrics: &Metrics, window: &Window) -> Pixels {
    let ascii = shape("0".into(), Hsla::default(), &[], metrics, window).width;
    Widths { ascii, other: HashMap::new() }.sum(&untabbed(text), metrics, window)
}

fn shape(text: SharedString, color: Hsla, colors: &[(Range<usize>, Hsla)], metrics: &Metrics, window: &Window) -> ShapedLine {
    let runs = runs(text.len(), color, colors, metrics);
    window.text_system().shape_line(text, metrics.size, &runs, None)
}

fn runs(len: usize, color: Hsla, colors: &[(Range<usize>, Hsla)], metrics: &Metrics) -> Vec<TextRun> {
    let run = |len, color| TextRun { len, font: metrics.font.clone(), color, background_color: None, underline: None, strikethrough: None };
    let mut runs = Vec::new();
    let mut at = 0;
    for (range, own) in colors {
        let range = range.start.min(len)..range.end.min(len);
        if range.start > at {
            runs.push(run(range.start - at, color));
        }
        if !range.is_empty() {
            runs.push(run(range.len(), *own));
        }
        at = at.max(range.end);
    }
    if at < len {
        runs.push(run(len - at, color));
    }
    runs
}

/// The rows' places for one text, one width and one type.
struct Laid {
    metrics: Metrics,
    width: Pixels,
    /// Each row's first line, then the count of all; None when each row is one line.
    lines: Option<Vec<u32>>,
}

impl Laid {
    fn first_line(&self, row: usize) -> usize {
        self.lines.as_ref().map_or(row, |lines| lines[row] as usize)
    }

    fn row_of(&self, line: usize, count: usize) -> usize {
        self.lines.as_ref().map_or(line, |lines| lines.partition_point(|first| *first as usize <= line) - 1).min(count.saturating_sub(1))
    }

    fn side(&self) -> Pixels {
        self.width / self.metrics.sides as f32
    }

    /// The room a line of text has when it wraps.
    fn room(&self, side: usize) -> Pixels {
        let rule = if side + 1 < self.metrics.sides { px(1.) } else { px(0.) };
        self.side() - self.metrics.gutter - self.metrics.before - self.metrics.after - rule
    }
}

/// Where the lines of a wrapped text end, in its form without tabs.
fn wrap(text: &str, room: Pixels, widths: &mut Widths, metrics: &Metrics, window: &Window) -> Vec<usize> {
    if text.len() as f32 * widths.ascii <= room && text.is_ascii() || widths.sum(text, metrics, window) <= room {
        return vec![text.len()];
    }
    let mut ends = Vec::new();
    let mut taken = px(0.);
    let mut start = 0;
    for end in line_breaks(text) {
        let word = &text[start..end];
        let width = widths.sum(word, metrics, window);
        // The blanks a line ends with hang past its edge.
        let shown = width - widths.ascii * (word.len() - word.trim_end_matches(' ').len()) as f32;
        if taken + shown > room + px(0.01) {
            if taken > px(0.) {
                ends.push(start);
                taken = px(0.);
            }
            if shown > room {
                // A word longer than the line breaks anywhere.
                for (at, grapheme) in word.trim_end_matches(' ').grapheme_indices(true) {
                    let own = widths.sum(grapheme, metrics, window);
                    if taken + own > room + px(0.01) && taken > px(0.) {
                        ends.push(start + at);
                        taken = px(0.);
                    }
                    taken += own;
                }
                taken += width - shown;
                start = end;
                continue;
            }
        }
        taken += width;
        start = end;
    }
    ends.push(text.len());
    ends
}

#[derive(Default)]
pub struct Kept {
    widths: Option<Widths>,
    rows: Option<Rc<dyn Rows>>,
    laid: Option<Rc<Laid>>,
    /// The widest row's width, for the text that does not wrap.
    widest: Option<Pixels>,
}

impl Kept {
    fn follow(&mut self, rows: &Rc<dyn Rows>, metrics: &Metrics, window: &Window) {
        let same = self.laid.as_ref().is_none_or(|laid| laid.metrics == *metrics);
        if !same || self.widths.is_none() {
            *self = Kept { widths: Some(Widths { ascii: shape("0".into(), Hsla::default(), &[], metrics, window).width, other: HashMap::new() }), ..Default::default() };
        }
        if self.rows.as_ref().is_none_or(|kept| !Rc::ptr_eq(kept, rows)) {
            (self.rows, self.laid, self.widest) = (Some(rows.clone()), None, None);
        }
    }

    fn widest(&mut self, rows: &Rc<dyn Rows>, metrics: &Metrics, window: &Window) -> Pixels {
        self.follow(rows, metrics, window);
        let widths = self.widths.as_mut().expect("follow made it");
        *self.widest.get_or_insert_with(|| {
            let texts = (0..rows.count()).flat_map(|row| (0..metrics.sides).map(move |side| (row, side)));
            let widest = texts.filter_map(|(row, side)| rows.text(row, side)).fold(px(0.), |widest, text| {
                let width = if text.contains('\t') { widths.sum(&untabbed(text), metrics, window) } else { widths.sum(text, metrics, window) };
                widest.max(width)
            });
            ((metrics.gutter + metrics.before + widest + metrics.after) * metrics.sides as f32).ceil()
        })
    }

    fn lay(&mut self, rows: &Rc<dyn Rows>, metrics: &Metrics, width: Pixels, window: &Window) -> Rc<Laid> {
        self.follow(rows, metrics, window);
        if let Some(laid) = self.laid.as_ref().filter(|laid| laid.width == width) {
            return laid.clone();
        }
        let mut laid = Laid { metrics: metrics.clone(), width, lines: None };
        if metrics.wrap {
            let widths = self.widths.as_mut().expect("follow made it");
            let mut line = 0u32;
            let mut lines = Vec::with_capacity(rows.count() + 1);
            for row in 0..rows.count() {
                lines.push(line);
                let sides = (0..metrics.sides).filter_map(|side| Some((side, rows.text(row, side)?)));
                line += sides.map(|(side, text)| wrap(&untabbed(text), laid.room(side), widths, metrics, window).len() as u32).max().unwrap_or(1);
            }
            lines.push(line);
            laid.lines = Some(lines);
        }
        let laid = Rc::new(laid);
        self.laid = Some(laid.clone());
        laid
    }
}

pub struct CodeLines {
    id: ElementId,
    rows: Rc<dyn Rows>,
    /// The part of them this element shows.
    range: Range<usize>,
    metrics: Metrics,
    caret: Option<Hsla>,
    press: Option<OnPress>,
    spot: Option<(usize, usize, Spot)>,
}

pub fn code_lines(id: impl Into<ElementId>, rows: Rc<dyn Rows>, metrics: Metrics) -> CodeLines {
    let range = 0..rows.count();
    CodeLines { id: id.into(), rows, range, metrics, caret: None, press: None, spot: None }
}

impl CodeLines {
    /// The mark after the last character, while the text still comes.
    pub fn caret(mut self, color: Option<Hsla>) -> CodeLines {
        self.caret = color;
        self
    }

    /// Only these rows; the others stand in other elements.
    pub fn range(mut self, range: Range<usize>) -> CodeLines {
        self.range = range;
        self
    }

    pub fn on_press(mut self, press: impl Fn(Press, usize, usize, &mut Window, &mut App) + 'static) -> CodeLines {
        self.press = Some(Rc::new(press));
        self
    }

    /// Tells `spot` where a row's text is.
    pub fn spot(mut self, row: usize, side: usize, spot: Spot) -> CodeLines {
        self.spot = Some((row, side, spot));
        self
    }
}

pub struct Part {
    text: StyledText,
    bounds: Bounds<Pixels>,
    line: Range<Pixels>,
    marks: Vec<(Bounds<Pixels>, Hsla, Pixels)>,
    place: Option<Place>,
}

pub struct Side {
    row: usize,
    side: usize,
    bounds: Bounds<Pixels>,
    /// What its color covers: its own lines, where the other side of the row has more of them.
    lit: Bounds<Pixels>,
    back: Option<Hsla>,
    chosen: Option<Hsla>,
    bar: Option<Bar>,
    ring: Option<Ring>,
    signs: Vec<(ShapedLine, Point<Pixels>)>,
    addon: Option<AnyElement>,
    parts: Vec<Part>,
}

pub struct Seen {
    sides: Vec<Side>,
    /// Of the whole element, and of the gutters, which take presses.
    hitboxes: Option<(Hitbox, Vec<Hitbox>)>,
}

impl Element for CodeLines {
    type RequestLayoutState = Rc<RefCell<Kept>>;
    type PrepaintState = Seen;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, id: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, _: &mut App) -> (LayoutId, Self::RequestLayoutState) {
        let kept = window.with_element_state(id.expect("it has an id"), |kept: Option<Rc<RefCell<Kept>>>, _| {
            let kept = kept.unwrap_or_default();
            (kept.clone(), kept)
        });
        let (own, rows, metrics, range) = (kept.clone(), self.rows.clone(), self.metrics.clone(), self.range.clone());
        let mut style = Style::default();
        if self.metrics.wrap {
            style.size.width = gpui_kit::relative(1.).into();
        } else {
            style.min_size.width = gpui_kit::relative(1.).into();
            (style.flex_grow, style.flex_shrink) = (1., 0.);
        }
        let layout = window.request_measured_layout(style, move |known, available, window, _| {
            let mut kept = own.borrow_mut();
            let width = known.width.unwrap_or_else(|| match available.width {
                AvailableSpace::Definite(width) if metrics.wrap => width,
                _ => kept.widest(&rows, &metrics, window),
            });
            let laid = kept.lay(&rows, &metrics, width, window);
            size(width, metrics.pad.0 + metrics.pad.1 + metrics.line * (laid.first_line(range.end) - laid.first_line(range.start)) as f32)
        });
        (layout, kept)
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, state: &mut Self::RequestLayoutState, window: &mut Window, cx: &mut App) -> Seen {
        let bounds = window.exact_bounds(bounds);
        let (rows, metrics) = (self.rows.clone(), self.metrics.clone());
        let (count, range) = (rows.count(), self.range.clone());
        let laid = state.borrow_mut().lay(&rows, &metrics, bounds.size.width, window);
        let mask = window.content_mask().bounds.intersect(&bounds);
        // Where the first of all rows would be.
        let top = bounds.top() + metrics.pad.0 - metrics.line * laid.first_line(range.start) as f32;
        let lines = laid.first_line(count);
        let line_at = |y: Pixels| (((y - top) / metrics.line).floor().max(0.) as usize).min(lines);
        let seen = if mask.size.height <= px(0.) || range.is_empty() {
            range.start..range.start
        } else {
            laid.row_of(line_at(mask.top()), count).clamp(range.start, range.end - 1)..(laid.row_of(line_at(mask.bottom()), count) + 1).clamp(range.start + 1, range.end)
        };
        let unseen = |range: Range<usize>, state: &Self::RequestLayoutState| {
            if range.is_empty() {
                return;
            }
            let own = Unseen { rows: rows.clone(), laid: laid.clone(), kept: state.clone(), origin: point(bounds.left(), top), range };
            selectable::separate("\n");
            selectable::add_unseen(move |ends| own.text(ends));
        };
        selectable::separate("\n\n");
        unseen(range.start..seen.start, state);
        let pressed = self.press.is_some();
        let own = pressed.then(|| window.insert_hitbox(bounds, HitboxBehavior::Normal));
        let mut gutters = Vec::new();
        let mouse = window.mouse_position();
        let gutter_left = |left: Pixels| if metrics.sides == 1 { left.max(mask.left()) } else { left };
        let mut sides = Vec::new();
        for row in seen.clone() {
            let first = laid.first_line(row);
            let row_top = top + metrics.line * first as f32;
            let height = metrics.line * (laid.first_line(row + 1) - first) as f32;
            for side in 0..metrics.sides {
                let look = rows.look(row, side, window, cx);
                let own = Bounds::new(point(bounds.left() + laid.side() * side as f32, row_top), size(laid.side(), height));
                let text = rows.text(row, side);
                let named = text.filter(|_| window.is_inspected()).and_then(|_| rows.named(row, side, window, cx));
                let mut lit = own;
                let draw = |window: &mut Window, cx: &mut App| {
                    let signs = look
                        .gutter
                        .into_iter()
                        .map(|sign| {
                            let line = shape(sign.text, sign.color, &[], &metrics, window);
                            let x = match sign.at {
                                SignAt::Left(x) => x,
                                SignAt::Right(x) => x - line.width,
                            };
                            (line, point(x, row_top))
                        })
                        .collect::<Vec<_>>();
                    let mut parts = Vec::new();
                    let left = own.left() + metrics.gutter + metrics.before;
                    if let Some(text) = text {
                        selectable::separate(if side == 0 { "\n" } else { "\t" });
                        let raw: SharedString = text.to_owned().into();
                        let shown = untabbed(text);
                        // Colors come for the text with its tabs.
                        let untab = |range: &Range<usize>| untabbed(&text[..range.start.min(text.len())]).len()..untabbed(&text[..range.end.min(text.len())]).len();
                        let moved = |ranges: Vec<(Range<usize>, Hsla)>| match text.contains('\t') {
                            true => ranges.into_iter().map(|(range, color)| (untab(&range), color)).collect(),
                            false => ranges,
                        };
                        let (colors, marks, finds) = (moved(look.colors), moved(look.marks), moved(look.finds));
                        let mut kept = state.borrow_mut();
                        let widths = kept.widths.as_mut().expect("lay made it");
                        let ends = if metrics.wrap { wrap(&shown, laid.room(side), widths, &metrics, window) } else { vec![shown.len()] };
                        drop(kept);
                        lit.size.height = metrics.line * ends.len() as f32;
                        let line_top = |index: usize| row_top + metrics.line * index as f32;
                        if let Some(named) = &named {
                            let place = |range: Range<usize>| {
                                let index = ends.iter().position(|end| range.start < *end).unwrap_or(0);
                                let start = if index == 0 { 0 } else { ends[index - 1] };
                                let width = |part: &str| shape(part.to_owned().into(), Hsla::default(), &[], &metrics, window).width;
                                let (before, own) = (width(&shown[start..range.start]), width(&shown[range.start..range.end.min(ends[index])]));
                                Bounds::new(point(left + before, line_top(index)), size(own, metrics.line))
                            };
                            let highlights: Vec<_> = named.highlights.iter().map(|(name, range)| (*name, text[range.clone()].to_owned(), place(untab(range)))).collect();
                            let mut data = vec![("slot", String::from("code-line-content"))];
                            data.extend((!colors.is_empty()).then(|| ("colored", String::new())));
                            let content = Bounds::from_corners(point(left, own.top()), lit.bottom_right());
                            window.inspects_part(InspectedPart { data, bounds: content, ..Default::default() }, |window| {
                                window.inspects_part(InspectedPart { text: Some(text.to_owned()), bounds: content, ..Default::default() }, |_| {});
                                for (name, said, bounds) in highlights {
                                    window.inspects_part(InspectedPart { data: vec![("highlight", name.into()), ("said", said)], bounds, ..Default::default() }, |_| {});
                                }
                            });
                        }
                        let mut lines = |window: &mut Window| {
                            let mut start = 0;
                            for (index, end) in ends.iter().enumerate() {
                                let y = line_top(index);
                                let range = std::mem::replace(&mut start, *end)..*end;
                                if y + metrics.line < mask.top() || y > mask.bottom() {
                                    continue;
                                }
                                let instead = if shown.len() == raw.len() { Instead::Same } else { Instead::Tabs(raw.clone()) };
                                let whole = ends.len() == 1;
                                parts.push(part(&shown, range, left, y, look.color, &colors, [&marks, &finds], if whole { instead } else { Instead::Same }, &metrics, window, cx));
                            }
                        };
                        // With names the line is told as it is written, not as its parts are drawn.
                        if named.is_some() { window.inspects_nothing(lines) } else { lines(window) }
                    }
                    if let Some((.., spot)) = self.spot.as_ref().filter(|(at, on, _)| (*at, *on) == (row, side)) {
                        let place = Bounds::from_corners(point(left, own.top()), point(own.right() - metrics.after, own.bottom()));
                        let shown = Bounds::new(point(mask.left(), place.top()), size(mask.size.width, place.size.height)).intersect(&place);
                        spot.set(place.intersects(&mask).then_some(shown));
                    }
                    let mut addon = None;
                    if text.is_some() {
                        let left = gutter_left(own.left());
                        let place = Bounds::new(point(left, own.top()), size(metrics.gutter, height));
                        if pressed {
                            gutters.push(window.insert_hitbox(place, HitboxBehavior::Normal));
                        }
                        let hovered = own.contains(&mouse) && mask.contains(&mouse);
                        addon = rows.addon(row, side, hovered, cx);
                        let mut over = |window: &mut Window| {
                            if let Some(addon) = &mut addon {
                                addon.prepaint_as_root(place.origin, size(AvailableSpace::Definite(metrics.gutter), AvailableSpace::Definite(metrics.line)), window, cx);
                            }
                        };
                        if named.is_some() {
                            window.inspects_part(InspectedPart { data: vec![("slot", "code-line-gutter".into())], bounds: place, ..Default::default() }, |window| {
                                for (line, at) in &signs {
                                    let bounds = Bounds::new(point(left + at.x, at.y), size(line.width, metrics.line));
                                    window.inspects_part(InspectedPart { text: Some(line.text.to_string()), bounds, ..Default::default() }, |_| {});
                                }
                                over(window);
                            });
                        } else {
                            over(window);
                        }
                    }
                    Side { row, side, bounds: own, lit, back: look.back, chosen: look.chosen, bar: look.bar, ring: look.ring, signs, addon, parts }
                };
                sides.push(match &named {
                    Some(named) => window.inspects_part(InspectedPart { data: named.data.clone(), text: None, bounds: own, focused: named.focused }, |window| draw(window, cx)),
                    None => draw(window, cx),
                });
            }
        }
        unseen(seen.end..range.end, state);
        Seen { sides, hitboxes: own.map(|own| (own, gutters)) }
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut Self::RequestLayoutState, seen: &mut Seen, window: &mut Window, cx: &mut App) {
        let selection = look(cx).selection;
        let mask = window.content_mask().bounds;
        self.listen(seen, window);
        let sides = &mut seen.sides;
        let (metrics, last) = (&self.metrics, sides.len().saturating_sub(1));
        for (index, side) in sides.iter_mut().enumerate() {
            let (bounds, lit) = (side.bounds, side.lit);
            if let Some(back) = side.back {
                window.paint_quad(fill(lit, back));
            }
            if let Some(chosen) = side.chosen {
                window.paint_quad(fill(lit, chosen));
            }
            if side.side + 1 < metrics.sides {
                window.paint_quad(fill(Bounds::new(point(bounds.right() - px(1.), bounds.top()), size(px(1.), bounds.size.height)), metrics.rule));
            }
            let clip = (metrics.sides > 1).then_some(ContentMask { bounds });
            window.with_content_mask(clip, |window| {
                for part in &mut side.parts {
                    for (bounds, color, radius) in &part.marks {
                        window.paint_quad(fill(*bounds, *color).corner_radii(*radius));
                    }
                    paint_marks(part.place.as_ref(), part.text.layout(), window);
                    if let Some(range) = part.place.as_ref().and_then(Place::selected) {
                        let layout = part.text.layout();
                        let x = |index| layout.position_for_index(index).map_or(part.bounds.left(), |at| at.x);
                        window.paint_quad(fill(Bounds::from_corners(point(x(range.start), part.line.start), point(x(range.end), part.line.end)), selection));
                    }
                    part.text.paint(None, None, part.bounds, &mut (), &mut (), window, cx);
                }
            });
            if let Some((color, part)) = self.caret.filter(|_| index == last).and_then(|color| Some((color, side.parts.last()?))) {
                let baseline = part.line.start + baseline(above_and_below(&metrics.font, metrics.size, window), metrics.line, window);
                window.paint_quad(fill(Bounds::new(point(part.bounds.right() + px(1.), baseline - px(14.)), size(px(6.), px(16.))), color));
            }
            let ring = |color: Hsla, window: &mut Window| window.paint_quad(outline(bounds, color, Default::default()).border_widths(px(2.)));
            if let Some(Ring::UnderGutter(color)) = side.ring {
                ring(color, window);
            }
            if metrics.gutter > px(0.) {
                // The gutter stays while the text runs on under it.
                let left = if metrics.sides == 1 { bounds.left().max(mask.left()) } else { bounds.left() };
                let gutter = Bounds::new(point(left, lit.top()), size(metrics.gutter, lit.size.height));
                window.paint_quad(fill(gutter, metrics.back));
                if let Some(back) = side.back {
                    window.paint_quad(fill(gutter, back));
                }
                let bar = Bounds::new(point(left, lit.top()), size(px(3.), lit.size.height));
                match side.bar {
                    Some(Bar::Solid(color)) => window.paint_quad(fill(bar, color)),
                    Some(Bar::Striped(color)) => {
                        for stripe in 0..(f32::from(bar.size.height) / 2.).ceil() as usize {
                            window.paint_quad(fill(Bounds::new(point(left, bar.top() + px(stripe as f32 * 2.)), size(px(3.), px(1.))), color));
                        }
                    }
                    None => {}
                }
                for (line, at) in &side.signs {
                    let _ = line.paint(point(left + at.x, at.y), metrics.line, TextAlign::Left, None, window, cx);
                }
                if let Some(addon) = &mut side.addon {
                    addon.paint(window, cx);
                }
            }
            if let Some(Ring::Whole(color)) = side.ring {
                ring(color, window);
            }
        }
    }
}

impl CodeLines {
    fn listen(&self, seen: &Seen, window: &mut Window) {
        let Some((press, (own, gutters))) = self.press.clone().zip(seen.hitboxes.as_ref()) else { return };
        for gutter in gutters {
            window.set_cursor_style(CursorStyle::PointingHand, gutter);
        }
        let places: Rc<[(Bounds<Pixels>, usize, usize)]> = seen.sides.iter().map(|side| (side.bounds, side.row, side.side)).collect();
        let at = move |places: &[(Bounds<Pixels>, usize, usize)], position: Point<Pixels>| places.iter().find(|(bounds, ..)| bounds.contains(&position)).map(|(_, row, side)| (*row, *side));
        let (places_down, gutters, gutters_text, down) = (places.clone(), gutters.clone(), gutters.clone(), press.clone());
        // Before the text's own handler, which would start to select it.
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase.capture()
                && event.button == MouseButton::Left
                && gutters.iter().any(|gutter| gutter.is_hovered(window))
                && let Some((row, side)) = at(&places_down, event.position)
            {
                down(Press::Down { shift: event.modifiers.shift }, row, side, window, cx);
                window.prevent_default();
                cx.stop_propagation();
            }
        });
        let (places_text, text, on, gutters) = (places.clone(), own.clone(), press.clone(), gutters_text);
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase.bubble()
                && event.button == MouseButton::Left
                && text.is_hovered(window)
                && !gutters.iter().any(|gutter| gutter.is_hovered(window))
                && let Some((row, side)) = at(&places_text, event.position)
            {
                on(Press::Text, row, side, window, cx);
            }
        });
        let own = own.clone();
        let before = at(&places, window.mouse_position()).filter(|_| own.is_hovered(window));
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if !phase.bubble() {
                return;
            }
            let now = at(&places, event.position).filter(|_| own.is_hovered(window));
            if now != before {
                window.refresh();
            }
            if let Some((row, side)) = now.filter(|_| event.pressed_button == Some(MouseButton::Left)) {
                press(Press::Over, row, side, window, cx);
            }
        });
    }
}

/// So many bytes of a line that does not wrap are shaped whole; of a longer one, as in a minified file, what is in view.
const LONG: usize = 2000;

#[allow(clippy::too_many_arguments)]
fn part(
    shown: &str,
    mut range: Range<usize>,
    mut left: Pixels,
    y: Pixels,
    color: Hsla,
    colors: &[(Range<usize>, Hsla)],
    [marks, finds]: [&[(Range<usize>, Hsla)]; 2],
    mut instead: Instead,
    metrics: &Metrics,
    window: &mut Window,
    cx: &mut App,
) -> Part {
    if range.len() > LONG && shown.is_ascii() {
        let advance = shape("0".into(), color, &[], metrics, window).width;
        let mask = window.content_mask().bounds;
        let column = |x: Pixels| (((x - left) / advance).floor().max(0.) as usize).min(range.len());
        let (from, to) = (column(mask.left()), (column(mask.right()) + 1).min(range.len()));
        left += advance * from as f32;
        range = range.start + from..range.start + to;
        instead = Instead::Same;
    }
    let within = |ranges: &[(Range<usize>, Hsla)]| -> Vec<(Range<usize>, Hsla)> {
        let own = ranges.iter().filter(|(own, _)| own.start < range.end && own.end > range.start);
        own.map(|(own, color)| (own.start.max(range.start) - range.start..own.end.min(range.end) - range.start, *color)).collect()
    };
    let text: SharedString = shown[range.clone()].to_owned().into();
    let mut element = StyledText::new(text.clone()).with_runs(runs(text.len(), color, &within(colors), metrics));
    let (up, down) = above_and_below(&metrics.font, metrics.size, window);
    let top = snapped(y + baseline((up, down), metrics.line, window), window) - up;
    let style = TextStyleRefinement { font_size: Some(metrics.size.into()), line_height: Some((up + down).into()), white_space: Some(WhiteSpace::Nowrap), ..Default::default() };
    let bounds = window.with_text_style(Some(style), |window| {
        let (id, ()) = element.request_layout(None, None, window, cx);
        window.compute_layout(id, Size { width: AvailableSpace::MaxContent, height: AvailableSpace::MaxContent }, cx);
        let bounds = Bounds::new(point(left, top), window.layout_bounds(id).size);
        element.prepaint(None, None, bounds, &mut (), window, cx);
        bounds
    });
    let layout = element.layout().clone();
    let x = |index| layout.position_for_index(index).map_or(left, |at| at.x);
    let place = |own: Range<usize>| Bounds::from_corners(point(x(own.start), top), point(x(own.end), top + up + down));
    let marks = within(marks).into_iter().map(|(own, color)| (place(own), color, px(2.))).chain(within(finds).into_iter().map(|(own, color)| (place(own), color, px(0.)))).collect();
    let line = Bounds::new(point(left, y), size(bounds.size.width, metrics.line));
    let place = selectable::add(text, layout, line, instead);
    Part { text: element, bounds, line: y..y + metrics.line, marks, place }
}

/// Rows out of view, for a copy that reaches over them.
struct Unseen {
    rows: Rc<dyn Rows>,
    laid: Rc<Laid>,
    kept: Rc<RefCell<Kept>>,
    /// Of the first row's first line, when it was drawn.
    origin: Point<Pixels>,
    range: Range<usize>,
}

impl Unseen {
    /// The row and the byte a point is over.
    fn at(&self, point: Point<Pixels>) -> (usize, usize) {
        let line = ((point.y - self.origin.y) / self.laid.metrics.line).floor();
        if line < 0. {
            return (0, 0);
        }
        let count = self.rows.count();
        if line as usize >= self.laid.first_line(count) {
            return (count, 0);
        }
        let row = self.laid.row_of(line as usize, count);
        let mut x = point.x - self.origin.x - self.laid.metrics.gutter - self.laid.metrics.before;
        let kept = self.kept.borrow();
        let Some((text, widths)) = self.rows.text(row, 0).zip(kept.widths.as_ref()) else { return (row, 0) };
        // A row that wraps is taken by its lines' share of the text: which one it is matters more than the letter in it.
        x += self.laid.room(0) * (line as usize - self.laid.first_line(row)) as f32;
        let mut width = px(0.);
        let mut column = 0;
        for (at, char) in text.char_indices() {
            let taken = if char == '\t' { TAB - column % TAB } else { 1 };
            column += taken;
            let own = widths.other.get(&char).copied().unwrap_or(widths.ascii) * taken as f32;
            if width + own / 2. > x {
                return (row, at);
            }
            width += own;
        }
        (row, text.len())
    }

    fn text(&self, (from, to): Ends) -> String {
        let mut from = from.map_or((0, 0), |point| self.at(point));
        let mut to = to.map_or((self.rows.count(), 0), |point| self.at(point));
        if to < from {
            std::mem::swap(&mut from, &mut to);
        }
        let mut lines = Vec::new();
        for row in self.range.start.max(from.0)..self.range.end.min(to.0 + 1) {
            let sides: Vec<&str> = (0..self.laid.metrics.sides).filter_map(|side| self.rows.text(row, side)).collect();
            let end = if row == to.0 { to.1 } else { usize::MAX };
            let start = if row == from.0 { from.1 } else { 0 };
            if let [text] = sides[..] {
                lines.push(text[start.min(text.len())..end.min(text.len())].to_owned());
            } else {
                lines.push(sides.join("\t"));
            }
        }
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::prelude::*;
    use gpui_kit::{Context, TestAppContext, div};

    use super::*;
    use crate::look::{self, Choice};

    struct Long(Cell<usize>);

    impl Rows for Long {
        fn count(&self) -> usize {
            100_000
        }

        fn text(&self, _: usize, _: usize) -> Option<&str> {
            Some("let one = two + three;")
        }

        fn look(&self, _: usize, _: usize, _: &Window, _: &App) -> RowLook {
            self.0.set(self.0.get() + 1);
            RowLook::default()
        }
    }

    struct Page(Rc<Long>, bool);

    impl Render for Page {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Page>) -> impl IntoElement {
            let look = crate::look::look(cx);
            let (font, back) = (look.mono.clone(), look.background);
            let metrics = Metrics { font, size: px(14.), line: px(24.), wrap: self.1, sides: 1, gutter: px(80.), before: px(0.), after: px(0.), pad: (px(0.), px(0.)), back, rule: back };
            div().size_full().overflow_hidden().child(code_lines("code", self.0.clone(), metrics))
        }
    }

    #[gpui_kit::test]
    fn a_long_text_draws_only_the_rows_in_view(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        for wrap in [false, true] {
            let rows = Rc::new(Long(Cell::new(0)));
            let own = rows.clone();
            let window = cx.open_window(size(px(700.), px(600.)), |window, cx| {
                look::install(Choice::default(), window, cx);
                Page(own, wrap)
            });
            cx.run_until_parked();
            rows.0.set(0);
            window
                .update(cx, |_, window, cx| {
                    cx.notify();
                    window.refresh();
                })
                .unwrap();
            cx.run_until_parked();
            let asked = rows.0.get();
            assert!((25..=60).contains(&asked), "{asked} rows for a window 25 rows high");
        }
    }
}
