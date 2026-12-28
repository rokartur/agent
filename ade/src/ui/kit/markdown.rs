//! `@rokartur/ui/markdown`, and an answer's own dress over it, T3 Code's `.chat-markdown`: headings, lists, tasks,
//! quotes, alerts, tables, code, images, footnotes, formulas and `<details>`, one text to select across all of it.
//!
//! The parsed blocks are kept and a text that grew reads again only as far as it changed, so an appended word lays out
//! its own block; a block out of view is a box of its last height.

mod flow;
mod math;
mod parse;
mod segment;
mod table;

use std::rc::Rc;
use std::sync::Arc;

use base64::Engine as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, Div, Element, ElementId, Font, FontWeight, GlobalElementId, Hsla, Image, ImageFormat, ImageSource, InspectedPart, InspectorElementId, LayoutId, Pixels,
    SharedString, Style, Window, canvas, div, img, px, relative, size, transparent_black,
};

use flow::{Chip, Content, Part, Side, Type, flow};
pub use flow::{OnLink, Target};
use math::Formula;
use parse::{AlertKind, Align, Block, Kind, Notes};
use segment::{Segment, segments};

use super::code_viewer::{CodeViewer, transcript_mono};
use super::selectable::{self, selectable};
use super::typeset::{Even, above_and_below, baseline, snapped};
use crate::look::elements::{self, Hook};
use crate::look::page::length;
use crate::look::{duration, fade, look, radius, resting, text};
use crate::ui::avif::{self, Avif};
use crate::ui::icons::icon;

/// Plain text of one face in the lines Blink breaks it into: the engine's own wrapping counts no kerning and has no
/// `text-wrap`. Blanks run together, as in a paragraph of a page.
#[derive(IntoElement)]
pub struct Prose {
    text: SharedString,
    size: f32,
    line: f32,
    color: Hsla,
    even: Even,
    ticked: bool,
}

pub fn prose(text: impl Into<SharedString>, size: f32, line: f32, color: Hsla) -> Prose {
    Prose { text: text.into(), size, line, color, even: Even::Auto, ticked: false }
}

impl Prose {
    /// `text-wrap: pretty`.
    pub fn pretty(mut self) -> Prose {
        self.even = Even::Pretty;
        self
    }

    /// The words between backticks are code, only in another face: a `<code>` without a look of its own.
    pub fn ticked(mut self) -> Prose {
        self.ticked = true;
        self
    }
}

impl RenderOnce for Prose {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = ElementId::Name(self.text.clone());
        let content = window.use_keyed_state(id.clone(), cx, |_, _| if self.ticked { Content::ticked(&self.text) } else { Content::plain(&self.text) }).read(cx).clone();
        // The family of what it stands in: a dialog's is not the window's.
        let font = Font { weight: FontWeight::NORMAL, ..window.text_style().font() };
        let mut look = Type { font, size: px(self.size), line: px(self.line), color: self.color, even: self.even, ..Type::plain(cx) };
        if self.ticked {
            look.fixed = true;
            look.chip = Chip { scale: 1., pad: 0., pad_y: 0., back: transparent_black(), ..look.chip };
        }
        div().id(id).min_w_0().child(flow("lines", content, look, ""))
    }
}

/// A fence another area draws: a diagram, a `ui` block. None leaves it to the code block.
pub type DrawFence = Rc<dyn Fn(&Fence, &mut Window, &mut App) -> Option<AnyElement>>;

pub struct Fence {
    pub language: SharedString,
    pub code: SharedString,
    /// More of it may come.
    pub open: bool,
}

/// Where the blocks of a document stood in the last frame, for what scrolls to them or stands beside them.
#[derive(Default)]
pub struct Map {
    /// In the window's coordinates.
    pub boxes: Vec<Bounds<Pixels>>,
    slugs: Vec<Option<SharedString>>,
    /// How many footnotes are named up to the end of each block.
    notes: Vec<usize>,
}

impl Map {
    /// The block a link of the document itself leads to: `#heading`, or a footnote and the way back from it.
    pub fn find(&self, href: &str) -> Option<usize> {
        let name = percent_encoding::percent_decode_str(href.strip_prefix('#')?).decode_utf8().ok()?;
        if name.starts_with("user-content-fn-") {
            return self.boxes.len().checked_sub(1);
        }
        if let Some(note) = name.strip_prefix("user-content-fnref-") {
            let note = note.split('-').next()?.parse().ok()?;
            return self.notes.iter().position(|named| *named >= note);
        }
        self.slugs.iter().position(|slug| slug.as_deref() == Some(&*name))
    }
}

pub type Places = Rc<std::cell::RefCell<Map>>;

/// Draws an image in place of the kit's frame, from its address and its text.
pub type DrawPicture = Rc<dyn Fn(&str, &str, &mut Window, &mut App) -> AnyElement>;

/// Where the picture of an image's address comes from; None for one that must not load.
pub type FindImage = Rc<dyn Fn(&str) -> Option<ImageSource>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Dress {
    /// The kit's own, at 14 px.
    Small,
    /// The same at 16 px, of a document.
    Base,
    Transcript,
}

#[derive(IntoElement)]
pub struct Markdown {
    id: ElementId,
    text: SharedString,
    dress: Dress,
    math: bool,
    wrap: bool,
    anchors: bool,
    streaming: bool,
    in_item: bool,
    on_link: Option<OnLink>,
    on_aux: Option<OnLink>,
    fences: Option<DrawFence>,
    images: Option<FindImage>,
    pictures: Option<DrawPicture>,
    places: Option<Places>,
}

impl Markdown {
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Markdown {
        Markdown {
            id: id.into(),
            text: text.into(),
            dress: Dress::Small,
            math: false,
            wrap: false,
            anchors: false,
            streaming: false,
            in_item: false,
            on_link: None,
            on_aux: None,
            fences: None,
            images: None,
            pictures: None,
            places: None,
        }
    }

    /// `size="base"`.
    pub fn base(mut self) -> Markdown {
        self.dress = Dress::Base;
        self
    }

    /// An answer in the transcript, with the person's settings for its code and formulas.
    pub fn transcript(mut self, wrap: bool, math: bool) -> Markdown {
        (self.dress, self.wrap, self.math) = (Dress::Transcript, wrap, math);
        self
    }

    /// A link to itself beside each heading.
    pub fn anchors(mut self) -> Markdown {
        self.anchors = true;
        self
    }

    /// The text still comes: what is not closed yet reads as if it were. No caret and no fade of its own, as in the web's
    /// transcript, where they cost the frame budget with several answers coming at once.
    pub fn streaming(mut self, streaming: bool) -> Markdown {
        self.streaming = streaming;
        self
    }

    /// It stands in an item of a list, where the kit keeps its own lists a little lower.
    pub fn in_item(mut self) -> Markdown {
        self.in_item = true;
        self
    }

    /// A click on a link, a heading's anchor (`#slug`) or a footnote's mark (`#user-content-fn-1`) among them.
    pub fn on_link(mut self, on_link: impl Fn(&Target, &gpui_kit::ClickEvent, &mut Window, &mut App) + 'static) -> Markdown {
        self.on_link = Some(Rc::new(on_link));
        self
    }

    /// A click on a link with another button than the first.
    pub fn on_aux(mut self, on_aux: impl Fn(&Target, &gpui_kit::ClickEvent, &mut Window, &mut App) + 'static) -> Markdown {
        self.on_aux = Some(Rc::new(on_aux));
        self
    }

    pub fn fences(mut self, draw: DrawFence) -> Markdown {
        self.fences = Some(draw);
        self
    }

    pub fn images(mut self, find: FindImage) -> Markdown {
        self.images = Some(find);
        self
    }

    pub fn pictures(mut self, draw: DrawPicture) -> Markdown {
        self.pictures = Some(draw);
        self
    }

    pub fn places(mut self, places: &Places) -> Markdown {
        self.places = Some(places.clone());
        self
    }
}

/// A block ready to draw.
enum Node {
    Heading { depth: usize, parts: Vec<Part>, slug: SharedString, name: SharedString },
    Paragraph(Vec<Part>),
    Code { language: String, meta: String, code: SharedString, open: bool, own: bool },
    Quote(Vec<Node>),
    Alert(AlertKind, Vec<Node>),
    List(List),
    Table(Rc<Table>),
    Rule,
    Formula(Formula),
    Details { summary: SharedString, open: bool, body: Vec<Node> },
    Notes(Vec<Vec<Part>>),
}

impl Node {
    /// What it says, for the tests to know of a block that is not drawn.
    fn said(&self) -> String {
        let one = |parts: &[Part]| {
            let said = parts.iter().map(|part| match part {
                Part::Text(content) => content.text.to_string(),
                Part::Image { alt, .. } => alt.to_string(),
                Part::Formula(_) => String::new(),
            });
            said.collect::<String>()
        };
        let all = |nodes: &[Node]| nodes.iter().map(Node::said).collect::<Vec<_>>().join("\n");
        match self {
            Node::Heading { parts, .. } | Node::Paragraph(parts) => one(parts),
            Node::Code { code, .. } => code.to_string(),
            Node::Quote(nodes) | Node::Alert(_, nodes) => all(nodes),
            Node::List(list) => list.items.iter().map(|(_, nodes)| all(nodes)).collect::<Vec<_>>().join("\n"),
            Node::Table(table) => table.rows.iter().map(|row| row.iter().map(|cell| one(cell)).collect::<Vec<_>>().join("\t")).collect::<Vec<_>>().join("\n"),
            Node::Details { summary, body, .. } => format!("{summary}\n{}", all(body)),
            Node::Notes(notes) => notes.iter().map(|parts| one(parts)).collect::<Vec<_>>().join("\n"),
            Node::Rule | Node::Formula(_) => String::new(),
        }
    }
}

struct List {
    ordered: bool,
    start: usize,
    tight: bool,
    items: Vec<(Option<bool>, Vec<Node>)>,
}

struct Table {
    align: Vec<Option<Align>>,
    /// The head's row first.
    rows: Vec<Vec<Vec<Part>>>,
}

/// What a kept block was read from: when all of it is the same, so is the block.
#[derive(PartialEq)]
struct Origin {
    from: From,
    notes: Rc<Notes>,
    /// The footnotes numbered before it.
    order: Vec<String>,
}

#[derive(PartialEq)]
enum From {
    Block(Block),
    Segment(Segment),
    /// The footnotes under a text.
    Notes,
}

#[derive(Default)]
struct Read {
    source: Option<(SharedString, bool, bool)>,
    /// Each with its origin and the footnotes numbered after it.
    blocks: Vec<(Origin, Vec<String>, Rc<Node>)>,
}

impl Read {
    fn follow(&mut self, text: &SharedString, answer: bool, math: bool) {
        let source = (text.clone(), answer, math);
        if self.source.as_ref() == Some(&source) {
            return;
        }
        self.source = Some(source);
        let mut old = std::mem::take(&mut self.blocks).into_iter();
        let segments = if answer { segments(text, math) } else { vec![Segment::Markdown(text.to_string())] };
        for segment in segments {
            let mut order = Vec::new();
            let Segment::Markdown(prose) = &segment else {
                self.keep(&mut old, Origin { from: From::Segment(segment), notes: Rc::default(), order }, math);
                continue;
            };
            let mut notes = Notes::new();
            let blocks = if math { parse::blocks(&math::mark(prose), &mut notes) } else { parse::blocks(prose, &mut notes) };
            let notes = Rc::new(notes);
            for block in blocks {
                order = self.keep(&mut old, Origin { from: From::Block(block), notes: notes.clone(), order }, math);
            }
            if !order.is_empty() {
                self.keep(&mut old, Origin { from: From::Notes, notes, order }, math);
            }
        }
    }

    /// Adds the block made from `origin`, the one from before when it is the same, and gives the footnotes after it.
    fn keep(&mut self, old: &mut impl Iterator<Item = (Origin, Vec<String>, Rc<Node>)>, origin: Origin, math: bool) -> Vec<String> {
        if let Some((_, after, node)) = old.next().filter(|(kept, ..)| *kept == origin) {
            self.blocks.push((origin, after.clone(), node));
            return after;
        }
        let mut maker = Maker { math, notes: &origin.notes, order: origin.order.clone() };
        let node = match &origin.from {
            From::Block(block) => maker.block(block),
            From::Segment(segment) => maker.segment(segment),
            From::Notes => maker.notes(),
        };
        let after = maker.order;
        self.blocks.push((origin, after.clone(), Rc::new(node)));
        after
    }
}

struct Maker<'a> {
    math: bool,
    notes: &'a Notes,
    order: Vec<String>,
}

impl Maker<'_> {
    fn parts(&mut self, text: &str) -> Vec<Part> {
        flow::parts(&parse::inline(text, self.notes), self.math, &mut self.order)
    }

    fn nodes(&mut self, blocks: &[Block]) -> Vec<Node> {
        blocks.iter().map(|block| self.block(block)).collect()
    }

    fn block(&mut self, block: &Block) -> Node {
        match &block.kind {
            Kind::Heading { depth, text } => {
                let parts = self.parts(text);
                let name: String = parts.iter().filter_map(|part| if let Part::Text(content) = part { Some(content.read()) } else { None }).collect();
                Node::Heading { depth: *depth, parts, slug: slug(&name).into(), name: name.into() }
            }
            Kind::Paragraph(text) => Node::Paragraph(self.parts(text)),
            Kind::Code { language, meta, code, open } => Node::Code { language: language.clone(), meta: meta.clone(), code: code.clone().into(), open: *open, own: false },
            Kind::Quote { alert: Some(kind), children } => Node::Alert(*kind, self.nodes(children)),
            Kind::Quote { alert: None, children } => Node::Quote(self.nodes(children)),
            Kind::List { ordered, start, tight, items } => {
                let items = items.iter().map(|item| (item.checked, self.nodes(&item.children))).collect();
                Node::List(List { ordered: *ordered, start: *start, tight: *tight, items })
            }
            Kind::Table { align, head, rows } => {
                let rows = std::iter::once(head).chain(rows).map(|row| row.iter().map(|cell| self.parts(cell)).collect()).collect();
                Node::Table(Rc::new(Table { align: align.clone(), rows }))
            }
            Kind::Rule => Node::Rule,
        }
    }

    fn segment(&mut self, segment: &Segment) -> Node {
        match segment {
            Segment::Markdown(_) => unreachable!("prose is read as blocks"),
            Segment::Code { language, meta, code, open } => Node::Code { language: language.clone(), meta: meta.clone(), code: code.clone().into(), open: *open, own: true },
            Segment::Math(tex) => Node::Formula(Formula::new(tex, true)),
            Segment::Details { summary, body, open } => {
                let mut read = Read::default();
                read.follow(&body.clone().into(), true, self.math);
                let body = read.blocks.into_iter().filter_map(|(.., node)| Rc::into_inner(node)).collect();
                let summary = if summary.is_empty() { "Details".into() } else { summary.clone().into() };
                Node::Details { summary, open: *open, body }
            }
        }
    }

    fn notes(&mut self) -> Node {
        let labels = self.order.clone();
        let notes = labels.iter().map(|label| self.parts(self.notes.get(label).map_or("", String::as_str))).collect();
        Node::Notes(notes)
    }
}

/// A heading's address: letters and digits in lower case, blanks as dashes, accents left out.
fn slug(text: &str) -> String {
    let kept: String = text.to_lowercase().chars().filter(|char| char.is_alphanumeric() || char.is_whitespace() || *char == '-').collect();
    kept.split_whitespace().collect::<Vec<_>>().join("-")
}

struct Draw {
    dress: Dress,
    body: Type,
    anchors: bool,
    wrap: bool,
    on_link: Option<OnLink>,
    on_aux: Option<OnLink>,
    fences: Option<DrawFence>,
    images: Option<FindImage>,
    pictures: Option<DrawPicture>,
    /// The block may still grow.
    grows: bool,
    /// Numbers the elements of one block.
    next: usize,
}

/// Where a block stands.
#[derive(Clone, Copy, Default)]
struct At {
    item: bool,
    /// Lists around it, and ordered ones of them.
    bullets: usize,
    numbers: usize,
    first: bool,
    tight: bool,
}

impl Draw {
    fn id(&mut self) -> ElementId {
        self.next += 1;
        ElementId::Integer(self.next as u64)
    }

    fn gap(&self) -> Pixels {
        if self.dress == Dress::Transcript { px(10.4) } else { px(12.) }
    }

    /// The margin over a block, which collapses into its list item's.
    fn above(&self, node: &Node, at: At) -> f32 {
        match node {
            Node::Heading { .. } if self.dress == Dress::Transcript && !at.first => 9.6,
            Node::Paragraph(_) if self.dress == Dress::Transcript && at.item && !at.tight => 10.4,
            Node::List(_) if at.item => {
                if self.dress == Dress::Transcript {
                    10.4
                } else {
                    6.
                }
            }
            _ => 0.,
        }
    }

    fn prose(&mut self, parts: &[Part], face: &Type, before: &'static str, side: Side, window: &mut Window, cx: &mut App) -> Div {
        let mut column = div().flex().flex_col().min_w_0();
        for (index, part) in parts.iter().enumerate() {
            let before = if index == 0 { before } else { "\n" };
            column = column.child(match part {
                Part::Text(content) => flow(self.id(), content.clone(), face.clone(), before).side(side).on_link(self.on_link.clone()).on_aux(self.on_aux.clone()).into_any_element(),
                Part::Image { src, alt, title } => self.image(src, alt, title.as_ref(), window, cx),
                Part::Formula(formula) => math::display(self.id(), formula, face.size, window, cx),
            });
        }
        column
    }

    fn block(&mut self, node: &Node, at: At, face: &Type, before: &'static str, window: &mut Window, cx: &mut App) -> AnyElement {
        match node {
            Node::Heading { depth, parts, slug, name } => self.heading(*depth, parts, slug, name, at, face, window, cx),
            Node::Paragraph(parts) => {
                // A tight item's text is no paragraph on the web, and only a paragraph ends evenly.
                let even = if self.dress == Dress::Transcript || at.tight { Even::Auto } else { Even::Pretty };
                self.prose(parts, &Type { even, ..face.clone() }, before, Side::Start, window, cx).into_any_element()
            }
            Node::Code { language, meta, code, open, own } => {
                let fence = Fence { language: language.clone().into(), code: code.clone(), open: *open || self.grows };
                if let Some(drawn) = self.fences.clone().filter(|_| *own).and_then(|draw| draw(&fence, window, cx)) {
                    return drawn;
                }
                let viewer = CodeViewer::fence(self.id(), language, meta, code.clone(), *open);
                if *own { viewer.transcript().wrap(self.wrap).into_any_element() } else { viewer.into_any_element() }
            }
            Node::Quote(children) => {
                let look = look(cx);
                let face = Type { color: look.text_secondary, ..face.clone() };
                let frame = div().flex().flex_col().gap(px(12.)).border_l_2().border_color(look.border).pl(px(14.));
                let children: Vec<_> = children.iter().map(|child| self.spaced(child, &face, window, cx)).collect();
                frame.children(children).into_any_element()
            }
            Node::Alert(kind, children) => self.alert(*kind, children, window, cx),
            Node::List(list) => self.list(list, at, face, window, cx),
            Node::Table(table) => table::table(self, table, face, window, cx),
            Node::Rule => div().my(px(8.)).h(px(1.)).bg(look(cx).border).into_any_element(),
            Node::Formula(formula) => math::display(self.id(), formula, face.size, window, cx),
            Node::Details { summary, open, body } => self.details(summary, *open, body, face, window, cx),
            Node::Notes(notes) => self.notes(notes, window, cx),
        }
    }

    /// A block in a column, under its own margin.
    fn spaced(&mut self, node: &Node, face: &Type, window: &mut Window, cx: &mut App) -> AnyElement {
        let at = At::default();
        let above = self.above(node, at);
        div().min_w_0().when(above > 0., |block| block.pt(px(above))).child(self.block(node, at, face, "\n\n", window, cx)).into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn heading(&mut self, depth: usize, parts: &[Part], slug: &SharedString, name: &SharedString, at: At, face: &Type, window: &mut Window, cx: &mut App) -> AnyElement {
        let look = look(cx);
        let (size, line, weight, tracking, over) = match (self.dress, depth) {
            (Dress::Transcript, 1) => (20., 1.3, 600., 0., 0.),
            (Dress::Transcript, 2) => (18., 1.3, 600., 0., 0.),
            (Dress::Transcript, 3) => (16., 1.3, 600., 0., 0.),
            (Dress::Transcript, _) => (14., 1.3, 600., 0., 0.),
            (_, 1) => (20., 1.1, 500., -0.03, 12.),
            (_, 2) => (18., 1.1, 500., -0.03, 10.),
            (_, 3) => (16., 1.3, 500., 0., 10.),
            _ => (f32::from(face.size), 1.6, 500., 0., 6.),
        };
        let color = match (self.dress, depth) {
            (Dress::Transcript, 6) => look.text_muted,
            (Dress::Transcript, _) => look.foreground,
            (_, 5 | 6) => look.text_secondary,
            _ => face.color,
        };
        let even = if self.dress == Dress::Transcript { Even::Auto } else { Even::Balance };
        // The kit sets its two largest in its own face, whatever the window's is.
        let font = if tracking != 0. { gpui_kit::font("Inter") } else { face.font.clone() };
        let own = Type { font, size: px(size), line: px(size * line), weight, strong: weight.max(face.strong), tracking, color, even, ..face.clone() };
        let anchor = (self.anchors && !slug.is_empty()).then(|| (slug.clone(), name.clone()));
        let muted = look.text_muted;
        let heading = self.prose(parts, &own, "\n\n", Side::Start, window, cx).flex_initial();
        let _ = at;
        div()
            .id(self.id())
            .group("heading")
            .flex()
            .items_end()
            .pt(px(over))
            .role(gpui_kit::Role::Heading)
            .aria_level(depth)
            .aria_label(name.clone())
            .child(heading)
            .children(anchor.map(|(slug, name)| {
                let (target, on_link) = (Target { href: format!("#{slug}").into(), title: None, image: false }, self.on_link.clone());
                let anchor = super::button::Button::new("anchor")
                    .variant(super::button::Variant::Ghost)
                    .name(format!("Link to {name}"))
                    .size(px(16.))
                    .min_h(px(16.))
                    .p_0()
                    .rounded(px(2.))
                    .border_0()
                    .text_color(muted)
                    .hovered(|button| button.bg(gpui_kit::transparent_black()))
                    .icon("link", length(16.))
                    .on_click(move |event, window, cx| {
                        if let Some(on_link) = &on_link {
                            on_link(&target, event, window, cx);
                        }
                    });
                div()
                    .id("anchor-place")
                    .flex_none()
                    .ml(px(8.))
                    .mb(px((size * line - 16.) / 2.))
                    .opacity(0.)
                    .group_hover("heading", |place| place.opacity(1.))
                    .transition_colors(duration::STANDARD)
                    .child(anchor)
            }))
            .into_any_element()
    }

    fn list(&mut self, list: &List, at: At, face: &Type, window: &mut Window, cx: &mut App) -> AnyElement {
        let answer = self.dress == Dress::Transcript;
        let tasks = !list.ordered && list.items.iter().any(|(checked, _)| checked.is_some());
        let inside = At { item: true, bullets: at.bullets + usize::from(!list.ordered), numbers: at.numbers + usize::from(list.ordered), first: false, tight: list.tight };
        // The kit takes a task list's marks and indent away; the transcript's own rules bring them back.
        let indent = if answer {
            px(20.)
        } else if tasks {
            px(0.)
        } else {
            face.size * 1.3
        };
        let color = if answer { face.color } else { look(cx).text_muted };
        let mut column = div().flex().flex_col().min_w_0().pl(indent);
        for (index, (checked, children)) in list.items.iter().enumerate() {
            let over = if index == 0 {
                0.
            } else if answer {
                4.
            } else {
                6.
            };
            let first = children.first().map_or(0., |child| self.above(child, inside));
            let lead = if answer { first.max(over) } else { first + over };
            let mut item = div().relative().min_w_0().flex().flex_col().when(lead > 0., |item| item.pt(px(lead)));
            let marked = !tasks || answer;
            let shift = if checked.is_some() { px(28.) } else { px(0.) };
            let mut body = div().relative().min_w_0().flex().flex_col().when(checked.is_some(), |body| body.pl(shift));
            if marked {
                let sign = if list.ordered { Sign::Text(number(list.start + index, if answer { inside.numbers } else { 1 })) } else { Sign::Bullet(if answer { inside.bullets } else { 1 }) };
                body = body.child(marker(sign, face, color));
            }
            if let Some(checked) = checked {
                body = body.child(div().absolute().left_0().top((face.line - px(16.)) / 2.).child(check(*checked, cx)));
            }
            for (index, child) in children.iter().enumerate() {
                let over = if index == 0 { 0. } else { self.above(child, inside) };
                let drawn = self.block(child, inside, face, "\n", window, cx);
                body = body.child(div().min_w_0().when(over > 0., |child| child.pt(px(over))).child(drawn));
            }
            if children.is_empty() {
                body = body.min_h(face.line);
            }
            item = item.child(body);
            column = column.child(item);
        }
        column.into_any_element()
    }

    fn alert(&mut self, kind: AlertKind, children: &[Node], window: &mut Window, cx: &mut App) -> AnyElement {
        let look = look(cx);
        let (name, glyph, tone) = match kind {
            AlertKind::Note => ("Note", "info", look.accent),
            AlertKind::Tip => ("Tip", "lightbulb", look.success),
            AlertKind::Important => ("Important", "message-square-warning", look.foreground),
            AlertKind::Warning => ("Warning", "triangle-alert", look.warning),
            AlertKind::Caution => ("Caution", "octagon-alert", look.danger),
        };
        let face = Type { size: px(14.), line: px(20.), fixed: true, color: look.text_secondary, ..self.body.clone() };
        let title = Type { weight: 500., color: look.foreground, ..face.clone() };
        let frame = div()
            .id(self.id())
            .role(gpui_kit::Role::Note)
            .aria_label(name)
            .flex()
            .w_full()
            .items_start()
            .gap(px(10.))
            .rounded(radius::CONTROL)
            .border_1()
            .border_color(look.border)
            .bg(look.surface)
            .p(px(12.))
            .shadow(resting())
            .child(icon(glyph, length(18.)).mt(px(1.)).text_color(tone));
        let mut body = div().flex().flex_col().min_w_0();
        for (index, child) in children.iter().enumerate() {
            let under = matches!(child, Node::Paragraph(_)) && index + 1 < children.len();
            let drawn = self.block(child, At::default(), &face, "\n\n", window, cx);
            body = body.child(div().min_w_0().when(under, |child| child.pb(px(8.))).child(drawn));
        }
        frame.child(div().flex().flex_col().min_w_0().flex_1().gap(px(4.)).child(flow(self.id(), Content::plain(name), title, "\n\n")).child(body)).into_any_element()
    }

    fn details(&mut self, summary: &SharedString, open: bool, body: &[Node], face: &Type, window: &mut Window, cx: &mut App) -> AnyElement {
        let id = self.id();
        let state = window.use_keyed_state(ElementId::NamedChild(Arc::new(id.clone()), "open".into()), cx, |_, _| open);
        let open = *state.read(cx);
        let look = look(cx);
        let title = Type { size: px(14.), line: px(20.), weight: 500., ..face.clone() };
        let color = title.color;
        let triangle = canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                // Blink's disclosure triangle, in a square of 0.66 em.
                let mut path = gpui_kit::PathBuilder::fill();
                let at = |x: f32, y: f32| bounds.origin + gpui_kit::point(bounds.size.width * x, bounds.size.height * y);
                let corners = if open { [at(0., 0.0667), at(1., 0.0667), at(0.5, 0.9333)] } else { [at(0.0667, 0.), at(0.9333, 0.5), at(0.0667, 1.)] };
                path.add_polygon(&corners, true);
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            },
        );
        let toggle = state.clone();
        let head = div()
            .id("summary")
            .data("tag", "summary")
            .flex()
            .items_center()
            .gap(px(2.8))
            .cursor_pointer()
            .role(gpui_kit::Role::Button)
            .aria_label(summary.clone())
            .aria_expanded(open)
            .tab_index(0)
            .on_click(move |_, _, cx| {
                toggle.update(cx, |open, cx| {
                    *open = !*open;
                    cx.notify();
                })
            })
            .child(triangle.flex_none().mt(px(1.4)).size(px(9.24)))
            .child(text(div(), 500, 14., 20.).text_color(color).min_w_0().child(summary.clone()));
        let frame = div().id(id).data("tag", "details").rounded(radius::LG).border_1().border_color(look.border).px(px(12.)).py(px(8.)).child(head);
        if !open {
            return frame.into_any_element();
        }
        let gap = self.gap();
        let body: Vec<_> = body.iter().map(|child| self.spaced(child, face, window, cx)).collect();
        frame.child(div().pt(px(8.)).flex().flex_col().min_w_0().gap(gap).children(body)).into_any_element()
    }

    fn notes(&mut self, notes: &[Vec<Part>], window: &mut Window, cx: &mut App) -> AnyElement {
        let look = look(cx);
        let answer = self.dress == Dress::Transcript;
        let face = Type { size: px(12.), line: px(16.), color: look.text_muted, ..self.body.clone() };
        let (indent, border) = (if answer { px(20.) } else { face.size * 1.3 }, look.border);
        let mut column = div().flex().flex_col().pl(indent);
        for (index, parts) in notes.iter().enumerate() {
            let over = match (answer, index) {
                (true, _) => 10.4,
                (false, 0) => 0.,
                _ => 4.,
            };
            let text = self.prose(parts, &face, "\n", Side::Start, window, cx);
            let (target, on_link) = (Target { href: format!("#user-content-fnref-{}", index + 1).into(), title: None, image: false }, self.on_link.clone());
            let back = div()
                .id(("back", index))
                .flex_none()
                .self_end()
                .ml(px(3.4))
                .cursor_pointer()
                .tab_index(0)
                .role(gpui_kit::Role::Link)
                .data("href", target.href.clone())
                .aria_label(format!("Back to reference {}", index + 1))
                .text_size(face.size)
                .line_height(face.line)
                .text_color(face.color)
                // The face Blink takes this sign from.
                .font_family("Lucida Grande")
                .child("↩")
                .on_click(move |event, window, cx| {
                    if let Some(on_link) = &on_link {
                        on_link(&target, event, window, cx);
                    }
                });
            let sign = Sign::Text(number(index + 1, 1));
            column = column.child(div().pt(px(over)).child(div().relative().flex().child(marker(sign, &face, face.color)).child(text).child(back)));
        }
        div().mt(px(8.)).border_t_1().border_color(border).pt(px(16.)).child(column).into_any_element()
    }

    fn image(&mut self, src: &SharedString, alt: &SharedString, title: Option<&SharedString>, window: &mut Window, cx: &mut App) -> AnyElement {
        if let Some(draw) = self.pictures.clone() {
            return draw(src, alt, window, cx);
        }
        let source = self.images.as_ref().map_or_else(|| image_source(src), |find| find(src));
        let caption = title.or(Some(alt)).filter(|caption| !caption.is_empty()).cloned();
        let look = look(cx);
        let (muted, name) = (look.text_muted, if alt.is_empty() { "Open image".into() } else { format!("Open image: {alt}") });
        let failed: SharedString = if alt.is_empty() { "Image unavailable".into() } else { alt.clone() };
        let failure = move || text(div(), 400, 12., 16.).flex().items_center().justify_center().min_h(px(96.)).min_w(px(192.)).px(px(16.)).text_color(muted).child(failed.clone()).into_any_element();
        let (target, on_link) = (Target { href: src.clone(), title: None, image: true }, self.on_link.clone());
        let (other, on_aux) = (target.clone(), self.on_aux.clone());
        let frame = div()
            .id(self.id())
            .flex()
            .max_w_full()
            .overflow_hidden()
            .rounded(radius::PANEL)
            .border_1()
            .border_color(look.border)
            .bg(look.surface_muted)
            .cursor_pointer()
            .tab_index(0)
            .role(gpui_kit::Role::Link)
            .data("href", src.clone())
            .aria_label(name)
            .on_click(move |event, window, cx| {
                if let Some(on_link) = &on_link {
                    on_link(&target, event, window, cx);
                }
            })
            .when_some(on_aux, |frame, on_aux| frame.on_aux_click(move |event, window, cx| on_aux(&other, event, window, cx)))
            .child(match source {
                Some(source) => img(source)
                    .max_h(px(384.))
                    .max_w_full()
                    .object_fit(gpui_kit::ObjectFit::Contain)
                    .with_fallback(failure)
                    .with_loading(|| div().h(px(128.)).w(px(192.)).into_any_element())
                    .into_any_element(),
                None => failure(),
            });
        let caption = caption.map(|caption| flow(self.id(), Content::plain(&caption), Type { size: px(12.), line: px(16.), color: muted, ..self.body.clone() }, "\n"));
        let _ = window;
        div().data("slot", "markdown-image").my(px(4.)).flex().flex_col().items_start().gap(px(6.)).child(frame).children(caption).into_any_element()
    }
}

/// An image on the web, or one written into the text itself.
pub fn image_source(src: &str) -> Option<ImageSource> {
    if src.starts_with("http://") || src.starts_with("https://") {
        return Some(ImageSource::from(SharedString::from(src.to_owned())));
    }
    let (kind, data) = src.strip_prefix("data:")?.split_once(',')?;
    let bytes = if kind.ends_with(";base64") { base64::prelude::BASE64_STANDARD.decode(data).ok()? } else { percent_encoding::percent_decode_str(data).collect() };
    let format = match kind.split(';').next()? {
        avif::MIME => return Some(Avif::Bytes(bytes.into()).into()),
        "image/png" => ImageFormat::Png,
        "image/jpeg" => ImageFormat::Jpeg,
        "image/gif" => ImageFormat::Gif,
        "image/webp" => ImageFormat::Webp,
        "image/bmp" => ImageFormat::Bmp,
        "image/svg+xml" => ImageFormat::Svg,
        _ => return None,
    };
    Some(ImageSource::Image(Arc::new(Image::from_bytes(format, bytes))))
}

enum Sign {
    Text(String),
    /// How deep the list is among lists of bullets.
    Bullet(usize),
}

/// An item's number, a letter or a roman numeral two and three lists deep.
fn number(value: usize, depth: usize) -> String {
    match depth {
        2 if value > 0 => {
            let (mut left, mut letters) = (value, Vec::new());
            while left > 0 {
                letters.push(char::from(b'a' + ((left - 1) % 26) as u8));
                left = (left - 1) / 26;
            }
            letters.iter().rev().collect::<String>() + "."
        }
        3.. if (1..4000).contains(&value) => {
            let signs = [(1000, "m"), (900, "cm"), (500, "d"), (400, "cd"), (100, "c"), (90, "xc"), (50, "l"), (40, "xl"), (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i")];
            let (mut left, mut roman) = (value, String::new());
            for (worth, sign) in signs {
                while left >= worth {
                    roman.push_str(sign);
                    left -= worth;
                }
            }
            roman + "."
        }
        _ => format!("{value}."),
    }
}

/// What stands before an item, on its first line and out of its box, where Blink puts it.
fn marker(sign: Sign, face: &Type, color: Hsla) -> impl IntoElement {
    let mut font = flow::tabular(&face.font);
    font.weight = FontWeight(face.weight);
    let (size_, line) = (face.size, face.line);
    canvas(
        |bounds, window, _| window.exact_bounds(bounds),
        move |_, bounds, window, cx| {
            let left = bounds.left();
            let (above, below) = above_and_below(&font, size_, window);
            let top = snapped(bounds.top() + baseline((above, below), line, window), window) - above;
            match sign {
                Sign::Text(text) => {
                    let text: SharedString = format!("{text} ").into();
                    let run = gpui_kit::TextRun { len: text.len(), font, color, background_color: None, underline: None, strikethrough: None };
                    let shaped = window.text_system().shape_line(text, size_, &[run], None);
                    let _ = shaped.paint(gpui_kit::point(left - shaped.width, top), above + below, gpui_kit::TextAlign::Left, None, window, cx);
                }
                Sign::Bullet(depth) => {
                    // Blink counts the mark in whole device pixels.
                    let scale = window.scale_factor();
                    let ascent = (f32::from(above) * scale).round();
                    let two_thirds = (ascent * 2. / 3.).floor();
                    let side = px(((two_thirds + 1.) / 2.).floor() / scale);
                    let origin = gpui_kit::point(left - px((two_thirds + 7.) / scale), top + px((3. * (ascent - two_thirds) / 2.).floor() / scale));
                    let dot = Bounds::new(origin, size(side, side));
                    match depth {
                        1 => window.paint_quad(gpui_kit::fill(dot, color).corner_radii(side / 2.)),
                        // Its line, one device pixel wide, runs along the mark's edge, between the pixels a quad could take.
                        2 => {
                            let mut ring = gpui_kit::PathBuilder::stroke(px(1. / scale));
                            let (radius, middle) = (side / 2., dot.center().y);
                            let ends = [dot.left(), dot.right()].map(|x| gpui_kit::point(x, middle));
                            ring.move_to(ends[0]);
                            for end in [ends[1], ends[0]] {
                                ring.arc_to(gpui_kit::point(radius, radius), px(0.), false, true, end);
                            }
                            ring.close();
                            if let Ok(ring) = ring.build() {
                                window.paint_path(ring, color);
                            }
                        }
                        _ => window.paint_quad(gpui_kit::fill(dot, color)),
                    }
                }
            }
        },
    )
    .absolute()
    .inset_0()
}

/// A task's box, which only shows its state.
fn check(checked: bool, cx: &App) -> impl IntoElement {
    let look = look(cx);
    let glyph = look.control_glyph;
    let mark = canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let at = |x: f32, y: f32| bounds.origin + gpui_kit::point(px(x * 16. / 18.), px(y * 16. / 18.));
            let mut path = gpui_kit::PathBuilder::stroke(px(1.75 * 16. / 18.));
            path.move_to(at(4.25, 9.25));
            path.line_to(at(7.25, 12.25));
            path.line_to(at(13.75, 5.75));
            if let Ok(path) = path.build() {
                window.paint_path(path, glyph);
            }
        },
    );
    div().size(px(16.)).rounded(px(5.)).bg(if checked { look.control_on } else { fade(look.control_track, 0.9) }).when(checked, |square| square.child(mark.size_full()))
}

impl RenderOnce for Markdown {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let answer = self.dress == Dress::Transcript;
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| Read::default());
        let source = if self.streaming { SharedString::from(parse::complete(&self.text)) } else { self.text.clone() };
        let blocks: Vec<Rc<Node>> = state.update(cx, |read, _| {
            read.follow(&source, answer, self.math);
            if let Some(places) = &self.places {
                let mut map = places.borrow_mut();
                map.boxes.resize(read.blocks.len(), Bounds::default());
                map.slugs = read.blocks.iter().map(|(.., node)| if let Node::Heading { slug, .. } = &**node { Some(slug.clone()) } else { None }).collect();
                map.notes = read.blocks.iter().map(|(_, after, _)| after.len()).collect();
            }
            read.blocks.iter().map(|(.., node)| node.clone()).collect()
        });
        let look = look(cx);
        let plain = Type::plain(cx);
        let body = match self.dress {
            Dress::Small => plain,
            Dress::Base => Type { size: px(16.), line: px(25.6), ..plain },
            Dress::Transcript => Type {
                line: px(22.75),
                strong: 700.,
                color: fade(look.foreground, 0.9),
                chip: Chip {
                    scale: 0.85,
                    pad: 0.35,
                    border: 1.,
                    radius: px(4.),
                    back: fade(look.foreground, 0.1),
                    color: Some(look.foreground),
                    font: transcript_mono(),
                    whole: true,
                    ..plain.chip.clone()
                },
                anywhere: true,
                ..plain
            },
        };
        let own = if answer { elements::words(Hook::Markdown, cx) } else { Default::default() };
        let size = own.font_size.map_or(body.size, |size| size.to_pixels(px(16.)));
        let body = Type {
            size,
            line: own.line_height.map_or(body.line, |line| line.to_pixels(size.into(), px(16.))),
            weight: own.font_weight.map_or(body.weight, |weight| weight.0),
            color: own.color.unwrap_or(body.color),
            font: Font {
                style: own.font_style.unwrap_or(body.font.style),
                fallbacks: if own.font_family.is_some() { own.font_fallbacks } else { body.font.fallbacks.clone() },
                family: own.font_family.unwrap_or(body.font.family.clone()),
                ..body.font.clone()
            },
            ..body
        };
        let draw = Rc::new((self.anchors, self.wrap, self.on_link, self.on_aux, self.fences, self.images, self.pictures));
        let gap = if answer { px(10.4) } else { px(12.) };
        let (dress, in_item, last) = (self.dress, self.in_item, blocks.len().checked_sub(1).filter(|_| self.streaming));
        let places = self.places;
        let blocks = blocks.into_iter().enumerate().map(|(index, node)| {
            let (draw, body) = (draw.clone(), body.clone());
            Lazy {
                node: Some(node.clone()),
                id: ("block", index).into(),
                place: places.clone().map(|places| (places, index)),
                build: Some(Box::new(move |window, cx| {
                    let (anchors, wrap, on_link, on_aux, fences, images, pictures) = (*draw).clone();
                    let mut draw = Draw { dress, body: body.clone(), anchors, wrap, on_link, on_aux, fences, images, pictures, grows: last == Some(index), next: 0 };
                    let at = At { first: index == 0, item: in_item, ..At::default() };
                    let above = draw.above(&node, at);
                    div().min_w_0().w_full().when(above > 0., |block| block.pt(px(above))).child(draw.block(&node, at, &body, "\n\n", window, cx)).into_any_element()
                })),
            }
        });
        let column = div().flex().flex_col().min_w_0().w_full().gap(gap).children(blocks);
        selectable(self.id, if answer { elements::hook(column, Hook::Markdown, cx) } else { column })
    }
}

type Build = Box<dyn FnOnce(&mut Window, &mut App) -> AnyElement>;

/// A block of a long document that is built only near the view, in the place of its last height until then.
pub fn lazy(id: impl Into<ElementId>, build: impl FnOnce(&mut Window, &mut App) -> AnyElement + 'static) -> impl IntoElement {
    Lazy { id: id.into(), node: None, place: None, build: Some(Box::new(build)) }
}

/// A block that is built only in view; out of it, a box of the height it had.
struct Lazy {
    id: ElementId,
    node: Option<Rc<Node>>,
    place: Option<(Places, usize)>,
    build: Option<Build>,
}

#[derive(Clone, Copy, Default)]
struct Seen {
    width: Pixels,
    height: Pixels,
    out: bool,
}

/// So far out of view a block is still laid out, so that a scroll shows no block without its measure.
const NEAR: Pixels = px(400.);

impl Element for Lazy {
    type RequestLayoutState = Option<AnyElement>;
    type PrepaintState = Option<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, id: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, Option<AnyElement>) {
        let seen = window.with_element_state(id.expect("it has an id"), |seen: Option<Seen>, _| (seen.unwrap_or_default(), seen.unwrap_or_default()));
        if seen.out && !selectable::selecting(window, cx) {
            let style = Style { size: size(relative(1.).into(), seen.height.into()), flex_shrink: 0., ..Style::default() };
            return (window.request_layout(style, [], cx), None);
        }
        let mut block = (self.build.take().expect("it is built once"))(window, cx);
        (block.request_layout(window, cx), Some(block))
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        block: &mut Option<AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        // The height that stands for the block must be its exact one, or the text under it moves when it comes into view.
        let bounds = window.exact_bounds(bounds);
        if let Some((places, index)) = &self.place {
            places.borrow_mut().boxes[*index] = bounds;
        }
        let mut near = window.content_mask().bounds;
        near.origin.y -= NEAR;
        near.size.height += NEAR * 2.;
        let out = !near.intersects(&bounds);
        let mut height = bounds.size.height;
        let mut block = block.take();
        if let Some(block) = &mut block {
            block.prepaint(window, cx);
        } else if let Some(build) = self.build.take() {
            let kept = window.with_element_state(id.expect("it has an id"), |seen: Option<Seen>, _| (seen.unwrap_or_default(), seen.unwrap_or_default()));
            // It came into view, or its width changed and with it the height the box stands for.
            if !out || kept.width != bounds.size.width {
                let mut built = build(window, cx);
                height = built.layout_as_root(size(AvailableSpace::Definite(bounds.size.width), AvailableSpace::MinContent), window, cx).height;
                if !out {
                    built.prepaint_at(bounds.origin, window, cx);
                    block = Some(built);
                }
            }
            if height != bounds.size.height || !out {
                window.request_animation_frame();
            }
        }
        window.with_element_state(id.expect("it has an id"), |_: Option<Seen>, _| ((), Seen { width: bounds.size.width, height, out }));
        if let Some(node) = self.node.as_ref().filter(|_| block.is_none() && window.is_inspected()) {
            window.inspects_part(InspectedPart { text: Some(node.said()), bounds, ..Default::default() }, |_| {});
        }
        block
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut Option<AnyElement>, block: &mut Option<AnyElement>, window: &mut Window, cx: &mut App) {
        if let Some(block) = block {
            block.paint(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_that_grows_keeps_the_blocks_before_its_end() {
        let whole = "# Plan\n\nOne [^a].\n\n```rust\nfn a() {}\n```\n\n| a | b |\n| - | - |\n| 1 | 2 |\n\nLast";
        let mut read = Read::default();
        read.follow(&whole.into(), true, true);
        let before: Vec<_> = read.blocks.iter().map(|(.., node)| node.clone()).collect();
        read.follow(&format!("{whole} words\n\nand more").into(), true, true);
        let same: Vec<_> = before.iter().zip(&read.blocks).map(|(old, (.., new))| Rc::ptr_eq(old, new)).collect();
        assert_eq!((same, read.blocks.len()), (vec![true, true, true, true, false], 6));
    }
}
