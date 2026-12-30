//! A paragraph's text laid out in lines as Blink lays it out: words of several weights and faces, code in its chip, links,
//! footnote marks and formulas. The kit's own text element has one face size and no room around a word.
//!
//! A layout is kept while its text, type and width stay, so a frame of a long answer shapes only what changed.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, ClickEvent, Corners, Element, ElementId, Entity, Font, FontFeatureTag, FontFeatures, FontStyle, FontWeight, GlobalElementId, Hsla, InspectedPart,
    InspectorElementId, LayoutId, Pixels, ShapedLine, SharedString, Size, Style, StyledText, TextRun, Window, div, fill, line_breaks, point, px, quad, size, transparent_black,
};
use unicode_segmentation::UnicodeSegmentation as _;

use super::math::Formula;
use super::parse::Inline;
use crate::look::{fade, look};
use crate::ui::kit::focus_ring;
use crate::ui::kit::selectable::{self, Instead, Place, paint_marks};
use crate::ui::kit::typeset::{Even, above_and_below, baseline, cut, even, snapped, spaced};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Mark {
    strong: bool,
    italic: bool,
    struck: bool,
    code: bool,
    /// TeX that KaTeX refuses, shown as it is.
    tex: bool,
    /// A footnote's raised number.
    note: bool,
    link: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub href: SharedString,
    pub title: Option<SharedString>,
    /// It leads to a picture that stands in the text.
    pub image: bool,
}

/// A block's text. `\u{FFFC}` stands for a formula, and a line break is a hard one: soft ones are spaces.
#[derive(Default)]
pub struct Content {
    pub text: String,
    marks: Vec<(Range<usize>, Mark)>,
    pub links: Vec<Target>,
    formulas: Vec<(usize, Formula)>,
}

/// A piece of a paragraph: what can stand in a line, or an image, which on the web is a block of its own.
pub enum Part {
    Text(Rc<Content>),
    Image { src: SharedString, alt: SharedString, title: Option<SharedString> },
    Formula(Formula),
}

/// Turns inline nodes into parts; a footnote takes its number from `order`, and a new one joins it.
pub fn parts(nodes: &[Inline], math: bool, order: &mut Vec<String>) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut content = Content::default();
    build(nodes, Mark::default(), math, order, &mut content, &mut parts);
    end(&mut content, &mut parts);
    parts
}

fn end(content: &mut Content, parts: &mut Vec<Part>) {
    let mut content = std::mem::take(content);
    content.text.truncate(content.text.trim_end_matches(' ').len());
    if !content.text.is_empty() {
        parts.push(Part::Text(Rc::new(content)));
    }
}

fn build(nodes: &[Inline], mark: Mark, math: bool, order: &mut Vec<String>, content: &mut Content, parts: &mut Vec<Part>) {
    for node in nodes {
        match node {
            Inline::Text(text) => content.push(text, mark),
            Inline::Code(code) => match super::math::marked(code).filter(|_| math) {
                Some((tex, true)) => {
                    end(content, parts);
                    parts.push(Part::Formula(Formula::new(&tex, true)));
                }
                Some((tex, false)) => {
                    let formula = Formula::new(&tex, false);
                    if formula.set() {
                        content.formulas.push((content.text.len(), formula));
                        content.push("\u{FFFC}", mark);
                    } else {
                        content.push(&tex, Mark { tex: true, ..mark });
                    }
                }
                None => content.push(code, Mark { code: true, ..mark }),
            },
            Inline::Strong(inner) => build(inner, Mark { strong: true, ..mark }, math, order, content, parts),
            Inline::Em(inner) => build(inner, Mark { italic: true, ..mark }, math, order, content, parts),
            Inline::Del(inner) => build(inner, Mark { struck: true, ..mark }, math, order, content, parts),
            Inline::Link { href, title, children } => {
                content.links.push(Target { href: href.into(), title: title.as_ref().map(Into::into), image: false });
                build(children, Mark { link: Some(content.links.len() - 1), ..mark }, math, order, content, parts);
            }
            Inline::Image { src, alt, title } => {
                end(content, parts);
                parts.push(Part::Image { src: src.into(), alt: alt.into(), title: title.as_ref().map(Into::into) });
            }
            Inline::Footnote(label) => {
                let index = order.iter().position(|known| known == label).unwrap_or_else(|| {
                    order.push(label.clone());
                    order.len() - 1
                });
                content.links.push(Target { href: format!("#user-content-fn-{label}").into(), title: None, image: false });
                content.push(&(index + 1).to_string(), Mark { note: true, link: Some(content.links.len() - 1), ..mark });
            }
            Inline::Break => {
                content.text.truncate(content.text.trim_end_matches(' ').len());
                content.text.push('\n');
            }
        }
    }
}

impl Content {
    /// Runs of blanks are one space, across marks too, and none starts a line.
    fn push(&mut self, text: &str, mark: Mark) {
        let start = self.text.len();
        for char in text.chars() {
            if !matches!(char, ' ' | '\n' | '\t' | '\r') {
                self.text.push(char);
            } else if !self.text.is_empty() && !self.text.ends_with([' ', '\n']) {
                self.text.push(' ');
            }
        }
        if self.text.len() > start {
            self.marks.push((start..self.text.len(), mark));
        }
    }

    pub fn plain(text: &str) -> Rc<Content> {
        let mut content = Content::default();
        content.push(text, Mark::default());
        Rc::new(content)
    }

    /// A sentence whose words between backticks are code.
    pub fn ticked(text: &str) -> Rc<Content> {
        let mut content = Content::default();
        for (at, part) in text.split('`').enumerate() {
            content.push(part, Mark { code: at % 2 == 1, ..Mark::default() });
        }
        Rc::new(content)
    }

    /// The text as a person reads and copies it, formulas as TeX.
    pub fn read(&self) -> String {
        let mut text = self.text.clone();
        for (at, formula) in self.formulas.iter().rev() {
            text.replace_range(at..&(at + '\u{FFFC}'.len_utf8()), &formula.tex);
        }
        text
    }
}

/// The chip of inline code: sizes in em of the code's own.
#[derive(Clone, PartialEq)]
pub struct Chip {
    pub scale: f32,
    pub pad: f32,
    pub pad_y: f32,
    pub border: f32,
    pub radius: Pixels,
    pub font: Font,
    pub back: Hsla,
    pub color: Option<Hsla>,
    /// Each line's part has all its edges, as `box-decoration-break: clone` gives them.
    pub whole: bool,
}

#[derive(Clone, PartialEq)]
pub struct Type {
    pub font: Font,
    pub size: Pixels,
    pub line: Pixels,
    pub weight: f32,
    pub strong: f32,
    /// In em, as the web's headings are set closer.
    pub tracking: f32,
    pub color: Hsla,
    pub even: Even,
    /// The line height is a length and not a ratio, so smaller code in the line has it too.
    pub fixed: bool,
    /// A word may break anywhere, and a table's column then needs no more than a letter.
    pub anywhere: bool,
    pub chip: Chip,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Side {
    #[default]
    Start,
    Center,
    End,
}

/// A stretch of one face size on a hard line, shaped whole so that a kerning pair is one wherever the line then breaks.
struct Segment {
    range: Range<usize>,
    kind: PieceKind,
    shape: Shape,
    /// Empty room at both its ends; `whole` has it again on each line it goes on.
    pad: Pixels,
    whole: bool,
    before: Pixels,
}

enum Shape {
    Line(Box<ShapedLine>),
    Formula(Pixels),
}

impl Segment {
    fn x(&self, index: usize, tracking: Pixels) -> Pixels {
        let at = index.clamp(self.range.start, self.range.end) - self.range.start;
        match &self.shape {
            Shape::Line(line) if tracking != px(0.) => line.x_for_index(at) + tracking * line.text[..at].chars().count() as f32,
            Shape::Line(line) => line.x_for_index(at),
            Shape::Formula(width) if at > 0 => *width,
            Shape::Formula(_) => px(0.),
        }
    }

    fn width(&self, range: &Range<usize>, tracking: Pixels) -> Pixels {
        let (left, right) = self.pads(range);
        self.x(range.end, tracking) - self.x(range.start, tracking) + left + right + if range.start <= self.range.start { self.before } else { px(0.) }
    }

    fn pads(&self, range: &Range<usize>) -> (Pixels, Pixels) {
        let pad = |there: bool| if there || self.whole { self.pad } else { px(0.) };
        (pad(range.start <= self.range.start), pad(range.end >= self.range.end))
    }
}

struct Piece {
    range: Range<usize>,
    x: Pixels,
    width: Pixels,
    pads: (Pixels, Pixels),
    kind: PieceKind,
}

#[derive(Clone, Copy, PartialEq)]
enum PieceKind {
    Words,
    Chip,
    Tex,
    Note,
    Formula(usize),
}

/// The face with digits of one width.
pub fn tabular(font: &Font) -> Font {
    let digits = (FontFeatureTag::expect_valid(*b"tnum"), 1);
    Font { features: FontFeatures::new(font.features.tag_value_list().iter().copied().chain([digits])), ..font.clone() }
}

impl Type {
    /// The paragraph type of the window's own text.
    pub fn plain(cx: &App) -> Type {
        let look = look(cx);
        let chip = Chip { scale: 0.86, pad: 0.38, pad_y: 0.1, border: 0., radius: px(6.), font: look.mono.clone(), back: fade(look.foreground, 0.065), color: None, whole: false };
        Type { font: look.sans.clone(), size: px(14.), line: px(22.4), weight: 400., strong: 500., tracking: 0., color: look.foreground, even: Even::Auto, fixed: false, anywhere: false, chip }
    }

    /// The face, the size and the empty room at both ends of a piece.
    fn face(&self, kind: PieceKind) -> (&Font, Pixels, Pixels) {
        let chip = self.size * self.chip.scale;
        match kind {
            PieceKind::Words | PieceKind::Formula(_) => (&self.font, self.size, px(0.)),
            PieceKind::Chip => (&self.chip.font, chip, chip * self.chip.pad + px(self.chip.border)),
            PieceKind::Tex => (&self.chip.font, self.size * 0.9, px(0.)),
            PieceKind::Note => (&self.font, self.size * (12. / 14.), px(0.)),
        }
    }
}

struct Line {
    top: Pixels,
    height: Pixels,
    /// From the line's top.
    baseline: Pixels,
    width: Pixels,
    pieces: Vec<Piece>,
}

pub struct Laid {
    lines: Vec<Line>,
    pub size: Size<Pixels>,
}

fn run(content: &Content, look: &Type, range: Range<usize>, mark: Mark) -> TextRun {
    let mut font = if mark.code || mark.tex { look.chip.font.clone() } else { look.font.clone() };
    font.weight = FontWeight(if mark.strong { look.strong } else { look.weight });
    if mark.italic {
        font.style = FontStyle::Italic;
    }
    debug_assert!(content.text.is_char_boundary(range.end));
    TextRun { len: range.len(), font, color: look.color, background_color: None, underline: None, strikethrough: None }
}

fn segments(content: &Content, look: &Type, range: Range<usize>, window: &mut Window) -> Vec<Segment> {
    let mut segments: Vec<Segment> = Vec::new();
    let marks: Vec<(Range<usize>, Mark)> = content
        .marks
        .iter()
        .filter(|(marked, _)| marked.start < range.end && marked.end > range.start)
        .map(|(marked, mark)| (marked.start.max(range.start)..marked.end.min(range.end), *mark))
        .collect();
    let mut at = 0;
    while at < marks.len() {
        let (first, mark) = &marks[at];
        let mut end = at + 1;
        let formula = content.formulas.iter().position(|(place, _)| *place == first.start);
        if formula.is_none() && !mark.note {
            // A strong word inside code is one chip with it, as it is one element.
            while end < marks.len() && (marks[end].1.code, marks[end].1.tex) == (mark.code, mark.tex) && !marks[end].1.note && !content.formulas.iter().any(|(place, _)| *place == marks[end].0.start) {
                end += 1;
            }
        }
        let range = first.start..marks[end - 1].0.end;
        let runs: Vec<TextRun> = marks[at..end].iter().map(|(range, mark)| run(content, look, range.clone(), *mark)).collect();
        let text: SharedString = content.text[range.clone()].to_string().into();
        let kind = match formula {
            Some(index) => PieceKind::Formula(index),
            None if mark.note => PieceKind::Note,
            None if mark.tex => PieceKind::Tex,
            None if mark.code => PieceKind::Chip,
            None => PieceKind::Words,
        };
        let (_, size, pad) = look.face(kind);
        let shape = match formula {
            Some(index) => Shape::Formula(content.formulas[index].1.width(look.size)),
            None => Shape::Line(Box::new(window.text_system().shape_line(text, size, &runs, None))),
        };
        segments.push(Segment { range, before: if mark.note { px(2.) } else { px(0.) }, kind, shape, pad, whole: look.chip.whole });
        at = end;
    }
    segments
}

pub fn lay(content: &Content, look: &Type, width: AvailableSpace, window: &mut Window) -> Laid {
    let tracking = look.size * look.tracking;
    let (limit, narrow) = match width {
        AvailableSpace::Definite(width) => (width, false),
        AvailableSpace::MinContent => (px(0.), true),
        AvailableSpace::MaxContent => (Pixels::MAX, false),
    };
    let full = cut(look.line, window);
    let strut = baseline(above_and_below(&look.font, look.size, window), full, window);
    let mut lines = Vec::new();
    let mut top = px(0.);
    let mut start = 0;
    for hard in content.text.split('\n') {
        let range = start..start + hard.len();
        start = range.end + 1;
        let segments = segments(content, look, range.clone(), window);
        let whole = |line: Range<usize>| -> Pixels {
            segments
                .iter()
                .filter(|segment| segment.range.start < line.end && segment.range.end > line.start)
                .fold(px(0.), |width, segment| width + segment.width(&(line.start.max(segment.range.start)..line.end.min(segment.range.end)), tracking))
        };
        // The blanks a line ends with hang past its edge.
        let measure = |line: Range<usize>| whole(line.start..line.start + content.text[line].trim_end_matches(' ').len());
        // A hair over is no overflow: widths come from the same shaping, summed in another order.
        let fits = |line: Range<usize>| measure(line) <= limit + px(0.01);
        let places: Vec<usize> = line_breaks(hard).into_iter().map(|at| range.start + at).collect();
        let mut breaks = places.iter().copied().peekable();
        let mut line = range.start;
        let mut rows = Vec::new();
        loop {
            let mut end = None;
            if narrow && look.anywhere {
                end = content.text[line..range.end].graphemes(true).next().map(|first| line + first.len());
            }
            while let Some(at) = breaks.peek().copied() {
                if at <= line {
                    breaks.next();
                } else if narrow && end.is_some() || !narrow && !fits(line..at) {
                    break;
                } else {
                    end = Some(at);
                    breaks.next();
                }
            }
            // A word longer than the line breaks anywhere.
            let end = end.unwrap_or_else(|| {
                let next = breaks.peek().copied().unwrap_or(range.end);
                let cuts = content.text[line..next].grapheme_indices(true).skip(1).map(|(at, _)| line + at).take_while(|at| fits(line..*at));
                cuts.last().or_else(|| content.text[line..next].graphemes(true).next().map(|first| line + first.len())).unwrap_or(next)
            });
            rows.push(line..end);
            line = end;
            if line >= range.end {
                break;
            }
        }
        if !narrow && limit != Pixels::MAX {
            even(&mut rows, &places, limit.into(), look.size.into(), look.even, |line, blanks| if blanks { whole(line) } else { measure(line) }.into());
        }
        for Range { start: line, end } in rows {
            let (mut ascent, mut descent) = (strut, full - strut);
            let mut pieces = Vec::new();
            let mut x = px(0.);
            for segment in segments.iter().filter(|segment| segment.range.start < end && segment.range.end > line) {
                let own = line.max(segment.range.start)..end.min(segment.range.end);
                // The blanks a line ends with take no room in a chip's box either.
                let last = own.end == end;
                let shown = own.start..if last { own.start + content.text[own.clone()].trim_end_matches(' ').len() } else { own.end };
                let width = segment.width(&shown, tracking);
                let before = if own.start == segment.range.start { segment.before } else { px(0.) };
                match segment.kind {
                    PieceKind::Words | PieceKind::Note => {}
                    PieceKind::Chip | PieceKind::Tex => {
                        let (font, size, _) = look.face(segment.kind);
                        let line = if look.fixed { full } else { cut(look.line / look.size * size, window) };
                        let up = baseline(above_and_below(font, size, window), line, window);
                        (ascent, descent) = (ascent.max(up), descent.max(line - up));
                    }
                    PieceKind::Formula(index) => {
                        let (up, down) = content.formulas[index].1.extent(look.size, window);
                        (ascent, descent) = (ascent.max(up), descent.max(down));
                    }
                }
                let pads = segment.pads(&shown);
                if tracking != px(0.) && segment.kind == PieceKind::Words {
                    // Each word is a piece, so that the engine's own idea of its letters is never far from where they are.
                    let mut from = own.start;
                    for word in content.text[own].split_inclusive(' ') {
                        let range = from..from + word.len();
                        from = range.end;
                        let left = segment.x(range.start, tracking) - segment.x(shown.start, tracking);
                        pieces.push(Piece { x: x + left, width: segment.width(&range, tracking), pads, kind: segment.kind, range });
                    }
                } else {
                    pieces.push(Piece { range: own, x: x + before, width: width - before, pads, kind: segment.kind });
                }
                x += width;
            }
            let height = ascent + descent;
            lines.push(Line { top, height, baseline: ascent, width: measure(line..end), pieces });
            top += height;
        }
    }
    let width = lines.iter().fold(px(0.), |width, line| width.max(line.width));
    Laid { size: size(width, top), lines }
}

/// What a flow keeps between frames.
#[derive(Default)]
pub struct Kept {
    content: Option<Rc<Content>>,
    look: Option<Type>,
    laid: Vec<(AvailableSpace, Rc<Laid>)>,
}

impl Kept {
    fn lay(&mut self, content: &Rc<Content>, look: &Type, width: AvailableSpace, window: &mut Window) -> Rc<Laid> {
        if self.look.as_ref() != Some(look) || self.content.as_ref().is_none_or(|kept| !Rc::ptr_eq(kept, content)) {
            *self = Kept { content: Some(content.clone()), look: Some(look.clone()), laid: Vec::new() };
        }
        if let Some((_, laid)) = self.laid.iter().find(|(known, _)| *known == width) {
            return laid.clone();
        }
        let laid = Rc::new(lay(content, look, width, window));
        // One frame asks for its widest and narrowest form and the width it then gets.
        if self.laid.len() == 4 {
            self.laid.remove(0);
        }
        self.laid.push((width, laid.clone()));
        laid
    }
}

pub type OnLink = Rc<dyn Fn(&Target, &ClickEvent, &mut Window, &mut App)>;

pub struct Flow {
    id: ElementId,
    content: Rc<Content>,
    look: Type,
    side: Side,
    before: &'static str,
    on_link: Option<OnLink>,
    on_aux: Option<OnLink>,
}

/// `before` is what parts it from the text above it in a copy.
pub fn flow(id: impl Into<ElementId>, content: Rc<Content>, look: Type, before: &'static str) -> Flow {
    Flow { id: id.into(), content, look, side: Side::Start, before, on_link: None, on_aux: None }
}

impl Flow {
    pub fn side(mut self, side: Side) -> Flow {
        self.side = side;
        self
    }

    pub fn on_link(mut self, on_link: Option<OnLink>) -> Flow {
        self.on_link = on_link;
        self
    }

    pub fn on_aux(mut self, on_aux: Option<OnLink>) -> Flow {
        self.on_aux = on_aux;
        self
    }
}

struct Shown {
    bounds: Bounds<Pixels>,
    line: Range<Pixels>,
    baseline: Pixels,
    kind: PieceKind,
    text: Option<(StyledText, Bounds<Pixels>)>,
    /// The same text where its letters are set closer than the font has them.
    spaced: Option<ShapedLine>,
    pads: (Pixels, Pixels),
    place: Option<Place>,
    links: Vec<(usize, Bounds<Pixels>, bool)>,
    struck: Vec<Bounds<Pixels>>,
}

pub struct Prepaint {
    shown: Vec<Shown>,
    links: Vec<AnyElement>,
    formulas: Vec<AnyElement>,
    hovered: Entity<Option<usize>>,
}

impl Element for Flow {
    type RequestLayoutState = Rc<RefCell<Kept>>;
    type PrepaintState = Prepaint;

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
        let (own, content, look) = (kept.clone(), self.content.clone(), self.look.clone());
        let layout = window.request_measured_layout(Style::default(), move |known, available, window, _| {
            let width = known.width.map_or(available.width, AvailableSpace::Definite);
            let laid = own.borrow_mut().lay(&content, &look, width, window);
            size(known.width.unwrap_or(laid.size.width.ceil()), laid.size.height)
        });
        (layout, kept)
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, kept: &mut Self::RequestLayoutState, window: &mut Window, cx: &mut App) -> Prepaint {
        let bounds = window.exact_bounds(bounds);
        let laid = kept.borrow_mut().lay(&self.content, &self.look, AvailableSpace::Definite(bounds.size.width), window);
        let hovered = window.use_keyed_state("hovered", cx, |_, _| None);
        let muted = look(cx).text_muted;
        let scale = window.scale_factor();
        selectable::separate(self.before);
        let mut shown = Vec::new();
        let mut links = Vec::new();
        let mut formulas = Vec::new();
        for line in &laid.lines {
            let shift = match self.side {
                Side::Start => px(0.),
                Side::Center => (bounds.size.width - line.width) / 2.,
                Side::End => bounds.size.width - line.width,
            };
            let top = bounds.top() + line.top;
            for piece in &line.pieces {
                let left = bounds.left() + shift + piece.x;
                let baseline = top + line.baseline;
                let area = Bounds::new(point(left, top), size(piece.width, line.height));
                let (face, font_size, _) = self.look.face(piece.kind);
                let (pad, end) = piece.pads;
                let raised = if piece.kind == PieceKind::Note { self.look.size / 2. } else { px(0.) };
                let mut own = Vec::new();
                let mut runs = Vec::new();
                for (range, mark) in self.content.marks.iter().filter(|(range, _)| range.start < piece.range.end && range.end > piece.range.start) {
                    let range = range.start.max(piece.range.start)..range.end.min(piece.range.end);
                    let mut run = run(&self.content, &self.look, range.clone(), *mark);
                    if mark.struck || mark.note {
                        run.color = muted;
                    } else if mark.code {
                        run.color = self.look.chip.color.unwrap_or(run.color);
                    }
                    runs.push(run);
                    own.push((range, *mark));
                }
                let text: SharedString = self.content.text[piece.range.clone()].to_string().into();
                let formula = if let PieceKind::Formula(index) = piece.kind { Some(&self.content.formulas[index].1) } else { None };
                // The engine puts the baseline into a line's height; a line as high as the face leaves it where it is meant.
                let (up, down) = above_and_below(face, font_size, window);
                let line_height = up + down;
                let origin = point(left + pad, snapped(baseline - raised, window) - up);
                if let Some(formula) = formula {
                    let place = selectable::object(area, formula.copied(), window, cx);
                    let mut spoken = super::math::spoken(formulas.len(), formula, area.size);
                    spoken.prepaint_as_root(area.origin, area.size.map(AvailableSpace::Definite), window, cx);
                    formulas.push(spoken);
                    shown.push(Shown { bounds: area, line: top..area.bottom(), baseline, kind: piece.kind, text: None, spaced: None, pads: piece.pads, place, links: Vec::new(), struck: Vec::new() });
                    continue;
                }
                let closer = (self.look.tracking != 0. && piece.kind == PieceKind::Words).then(|| window.text_system().shape_line(text.clone(), font_size, &runs, None));
                let mut element = StyledText::new(text.clone()).with_runs(runs);
                let layout = element.layout().clone();
                let style =
                    gpui_kit::TextStyleRefinement { font_size: Some(font_size.into()), line_height: Some(line_height.into()), white_space: Some(gpui_kit::WhiteSpace::Nowrap), ..Default::default() };
                let text_bounds = window.with_text_style(Some(style), |window| {
                    let (id, ()) = element.request_layout(None, None, window, cx);
                    window.compute_layout(id, Size { width: AvailableSpace::MaxContent, height: AvailableSpace::MaxContent }, cx);
                    let size = window.layout_bounds(id).size;
                    let bounds = Bounds::new(origin, size);
                    // What is no formula KaTeX can set is still told as one.
                    let data = if piece.kind == PieceKind::Tex && window.is_inspected() { vec![("tex", text.to_string())] } else { Vec::new() };
                    let mut draw = |window: &mut Window| element.prepaint(None, None, bounds, &mut (), window, cx);
                    if data.is_empty() {
                        draw(window)
                    } else {
                        window.inspects_part(InspectedPart { data, bounds, ..Default::default() }, draw)
                    }
                    bounds
                });
                for (range, mark) in &own {
                    let Some(link) = mark.link else { continue };
                    let x = |index: usize| layout.position_for_index(index - piece.range.start).map_or(origin.x, |position| position.x);
                    // As high as its own letters, whatever the line's height and what else is in it.
                    let (above, below) = if mark.note { (up, down) } else { above_and_below(&self.look.font, self.look.size, window) };
                    let level = origin.y + up;
                    let part = Bounds::from_corners(point(x(range.start) - pad, level - above), point(x(range.end) + end, level + below));
                    // The parts of one link on a line are one link: its focus ring and its cursor cover them together.
                    if let Some((last, wide, _)) = links.last_mut().filter(|(last, wide, _): &&mut (usize, Bounds<Pixels>, bool)| *last == link && wide.top() == part.top()) {
                        let _ = last;
                        *wide = wide.union(&part);
                    } else {
                        links.push((link, part, mark.note));
                    }
                }
                let place = selectable::add(text, layout, area, Instead::Same);
                let marked = own.iter().filter_map(|(range, mark)| Some((mark.link.filter(|_| !mark.note)?, range))).map(|(link, range)| {
                    let layout = element.layout();
                    let x = |index: usize| layout.position_for_index(index - piece.range.start).map_or(origin.x, |position| position.x);
                    (link, Bounds::from_corners(point(x(range.start) - pad, baseline + px(3.)), point(x(range.end) + end, baseline + px(4.))), true)
                });
                let marked = marked.collect();
                // As Blink places it: two thirds down the ascent, a tenth of the font's size thick.
                let struck = own.iter().filter(|(_, mark)| mark.struck).map(|(range, _)| {
                    let layout = element.layout();
                    let x = |index: usize| layout.position_for_index(index - piece.range.start).map_or(origin.x, |position| position.x);
                    let thick = px((f32::from(font_size) / 10. * scale).floor().max(1.) / scale);
                    let y = snapped(origin.y + up * 2. / 3. - thick / 2., window);
                    Bounds::from_corners(point(x(range.start), y), point(x(range.end), y + thick))
                });
                let struck = struck.collect();
                shown.push(Shown {
                    bounds: area,
                    line: top..area.bottom(),
                    baseline,
                    kind: piece.kind,
                    text: Some((element, text_bounds)),
                    spaced: closer,
                    pads: piece.pads,
                    place,
                    links: marked,
                    struck,
                });
            }
        }
        let links = links.into_iter().enumerate().map(|(index, (link, bounds, _))| self.link(index, link, bounds, &hovered, window, cx)).collect();
        Prepaint { shown, links, formulas, hovered }
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut Self::RequestLayoutState, state: &mut Prepaint, window: &mut Window, cx: &mut App) {
        let (selection, strong, muted) = (look(cx).selection, look(cx).border_strong, look(cx).text_muted);
        let hovered = *state.hovered.read(cx);
        for piece in &mut state.shown {
            if piece.kind == PieceKind::Chip {
                let chip = &self.look.chip;
                let size = self.look.size * chip.scale;
                let (up, down) = above_and_below(&chip.font, size, window);
                let pad = size * chip.pad_y + px(chip.border);
                let back = Bounds::from_corners(point(piece.bounds.left(), piece.baseline - up - pad), point(piece.bounds.right(), piece.baseline + down + pad));
                let round = |there: bool| if there { chip.radius } else { px(0.) };
                let (left, right) = (round(piece.pads.0 > px(0.)), round(piece.pads.1 > px(0.)));
                let corners = Corners { top_left: left, bottom_left: left, top_right: right, bottom_right: right };
                window.paint_quad(quad(back, corners, chip.back, px(0.), transparent_black(), Default::default()));
            }
            match &piece.text {
                Some((text, _)) => paint_marks(piece.place.as_ref(), text.layout(), window),
                None => piece.place.iter().flat_map(Place::marked).for_each(|(_, color)| window.paint_quad(fill(piece.bounds, color))),
            }
            if let Some(range) = piece.place.as_ref().and_then(Place::selected) {
                let ends = piece.text.as_ref().and_then(|(text, _)| Some((text.layout().position_for_index(range.start)?.x, text.layout().position_for_index(range.end)?.x)));
                let (from, to) = ends.unwrap_or((piece.bounds.left(), piece.bounds.right()));
                window.paint_quad(fill(Bounds::from_corners(point(from, piece.line.start), point(to, piece.line.end)), selection));
            }
            if let (Some(line), Some((_, bounds))) = (&piece.spaced, &piece.text) {
                let (up, _) = above_and_below(&self.look.font, self.look.size, window);
                spaced(line, bounds.origin + point(px(0.), up), self.look.size * self.look.tracking, self.look.color, window);
            } else if let Some((text, bounds)) = &mut piece.text {
                text.paint(None, None, *bounds, &mut (), &mut (), window, cx);
            }
            for line in &piece.struck {
                window.paint_quad(fill(*line, muted));
            }
            for (link, line, _) in &piece.links {
                window.paint_quad(fill(*line, if hovered == Some(*link) { self.look.color } else { strong }));
            }
            if let PieceKind::Formula(index) = piece.kind {
                self.content.formulas[index].1.paint(point(piece.bounds.left(), piece.baseline), self.look.size, self.look.color, window, cx);
            }
        }
        for link in state.links.iter_mut().chain(&mut state.formulas) {
            link.paint(window, cx);
        }
    }
}

impl Flow {
    /// What takes a link's clicks and focus, over its text.
    fn link(&self, index: usize, link: usize, bounds: Bounds<Pixels>, hovered: &Entity<Option<usize>>, window: &mut Window, cx: &mut App) -> AnyElement {
        let target = self.content.links[link].clone();
        let (hovered, on_link, on_aux, other) = (hovered.clone(), self.on_link.clone(), self.on_aux.clone(), target.clone());
        let focus = window.use_keyed_state(("link", index), cx, |_, cx| cx.focus_handle().tab_stop(true)).read(cx).clone();
        let ring = crate::ui::kit::focus_visible(&focus, window).then(|| focus_ring(px(2.), 0., 1., cx));
        let name: SharedString = self.content.marks.iter().filter(|(_, mark)| mark.link == Some(link)).map(|(range, _)| &self.content.text[range.clone()]).collect::<String>().into();
        let mut element = div()
            .id(("link", index))
            .relative()
            .w(bounds.size.width)
            .h(bounds.size.height)
            .track_focus(&focus)
            .role(gpui_kit::Role::Link)
            .data("href", target.href.clone())
            .aria_label(name)
            .cursor_pointer()
            .on_hover(move |over, _, cx| {
                hovered.update(cx, |hovered, cx| {
                    let now = over.then_some(link);
                    if *over || *hovered == Some(link) {
                        *hovered = now;
                        cx.notify();
                    }
                });
            })
            .when_some(target.title.clone(), crate::ui::kit::tooltip::tip)
            .when_some(on_link, |element, on_link| element.on_click(move |event, window, cx| on_link(&target, event, window, cx)))
            .when_some(on_aux, |element, on_aux| element.on_aux_click(move |event, window, cx| on_aux(&other, event, window, cx)))
            .children(ring)
            .into_any_element();
        element.prepaint_as_root(bounds.origin, bounds.size.map(AvailableSpace::Definite), window, cx);
        element
    }
}
