//! Text the engine's own elements cannot set: with letter spacing, `tracking` in the web's classes, and with lines of an
//! even length, `text-wrap: balance`. Its font, size, color and alignment are its parent's.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::{
    App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId, Hsla, InspectedPart, InspectorElementId, LayoutId, LineLayout, Pixels, ShapedLine, SharedString, Style, TextAlign, TextRun,
    TextStyle, WhiteSpace, Window, line_breaks, point, px, size,
};

use super::typeset::{Even, even};

pub struct Label {
    text: SharedString,
    /// In em.
    tracking: f32,
    even: Even,
    anywhere: bool,
    truncate: bool,
    /// The color from this byte on, of a `<span>` that ends the text.
    rest: Option<(usize, Hsla)>,
    /// A stretch in a font of its own, a path, where a line may end between any two characters.
    code: Option<(Range<usize>, SharedString)>,
    lines: Rc<RefCell<Vec<Range<usize>>>>,
}

impl Label {
    pub fn new(text: impl Into<SharedString>) -> Label {
        Label { text: text.into(), tracking: 0., even: Even::Auto, anywhere: false, truncate: false, rest: None, code: None, lines: Rc::default() }
    }

    pub fn tracking(mut self, em: f32) -> Label {
        self.tracking = em;
        self
    }

    /// A line may end between any two characters, `break-all`.
    pub fn anywhere(mut self, anywhere: bool) -> Label {
        self.anywhere = anywhere;
        self
    }

    /// One line that ends in an ellipsis where the room does.
    pub fn truncate(mut self) -> Label {
        self.truncate = true;
        self
    }

    /// Adds `text` in a color of its own, on the same lines.
    pub fn then(mut self, text: &str, color: Hsla) -> Label {
        self.rest = Some((self.text.len(), color));
        self.text = format!("{}{text}", self.text).into();
        self
    }

    /// Sets `range` in `family` and lets a line end anywhere in it, a `<span class="font-mono break-all">`.
    pub fn code(mut self, range: Range<usize>, family: SharedString) -> Label {
        self.code = Some((range, family));
        self
    }

    pub fn balance(mut self) -> Label {
        self.even = Even::Balance;
        self
    }

    /// `text-wrap: pretty`: no word stands alone in the last line.
    pub fn pretty(mut self) -> Label {
        self.even = Even::Pretty;
        self
    }
}

/// One line of `text` in `style`, its glyphs `tracking` em further apart, the last one too, as in CSS.
pub fn shape(text: SharedString, tracking: f32, style: &TextStyle, window: &Window) -> ShapedLine {
    let size = style.font_size.to_pixels(window.rem_size());
    let run = style.to_run(text.len());
    shape_runs(text, tracking, size, &[run], window)
}

fn shape_runs(text: SharedString, tracking: f32, size: Pixels, runs: &[TextRun], window: &Window) -> ShapedLine {
    let mut line = window.text_system().shape_line(text, size, runs, None);
    if tracking != 0. {
        let step = size * tracking;
        let mut runs = line.runs.clone();
        let mut count = 0.;
        for run in &mut runs {
            let mut glyphs = std::mem::take(&mut run.glyphs).into_vec();
            for glyph in &mut glyphs {
                glyph.position.x += step * count;
                count += 1.;
            }
            run.glyphs = glyphs.into_iter().collect();
        }
        *line = Arc::new(LineLayout { font_size: line.font_size, width: line.width + step * count, ascent: line.ascent, descent: line.descent, runs, len: line.len });
    }
    line
}

/// The runs of `range` of a text in `style` with `code` in it.
fn runs(range: &Range<usize>, code: &Option<(Range<usize>, SharedString)>, style: &TextStyle) -> Vec<TextRun> {
    let Some((of, family)) = code else { return vec![style.to_run(range.len())] };
    let within = |at: usize| at.clamp(range.start, range.end);
    let mono = TextStyle { font_family: family.clone(), ..style.clone() };
    let parts = [(range.start..within(of.start), style), (within(of.start)..within(of.end), &mono), (within(of.end)..range.end, style)];
    parts.into_iter().filter(|(part, _)| !part.is_empty()).map(|(part, style)| style.to_run(part.len())).collect()
}

/// The height of a line, in Blink's 1/64 px: the engine's own is in whole px.
fn line_height(style: &TextStyle, window: &Window) -> Pixels {
    px((f32::from(style.line_height.to_pixels(style.font_size, window.rem_size())) * 64.).floor() / 64.)
}

/// How wide `text` is in one line.
pub fn width(text: impl Into<SharedString>, tracking: f32, style: &TextStyle, window: &Window) -> Pixels {
    shape(text.into(), tracking, style, window).width
}

/// Where a line may end, and where the next then begins: after the spaces between them.
fn breaks(text: &str, anywhere: &Range<usize>) -> Vec<(usize, usize)> {
    let mut places = line_breaks(text);
    if !anywhere.is_empty() {
        let within = |at: &usize| anywhere.start < *at && *at < anywhere.end;
        places.retain(|at| !within(at));
        places.extend(text.char_indices().map(|(at, _)| at).filter(|at| within(at) && !text[*at..].starts_with(' ')));
        places.sort_unstable();
    }
    places.pop();
    places.into_iter().map(|at| (text[..at].trim_end_matches(' ').len(), at)).chain([(text.len(), text.len())]).collect()
}

fn wrap(breaks: &[(usize, usize)], line: &LineLayout, room: Pixels) -> Vec<Range<usize>> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut fits: Option<(usize, usize)> = None;
    for &(end, next) in breaks {
        if line.x_for_index(end) - line.x_for_index(start) > room
            && let Some((end, next)) = fits
        {
            lines.push(start..end);
            start = next;
        }
        fits = Some((end, next));
    }
    lines.push(start..breaks.last().map_or(0, |last| last.0));
    lines
}

/// The lines in `room`; as even as Blink makes them.
fn lines(text: &str, line: &LineLayout, room: Pixels, wanted: Even, anywhere: &Range<usize>) -> Vec<Range<usize>> {
    let breaks = breaks(text, anywhere);
    // Widths add up in floats: the text's own width must fit it.
    let mut lines = wrap(&breaks, line, room + px(0.02));
    if wanted == Even::Auto || lines.len() < 2 {
        return lines;
    }
    let shown = |range: &Range<usize>| range.start..range.start + text[range.clone()].trim_end().len();
    let width = |range: Range<usize>, blanks: bool| {
        let range = if blanks { range } else { shown(&range) };
        f32::from(line.x_for_index(range.end) - line.x_for_index(range.start))
    };
    // There a line has the blanks it ends with.
    for at in 1..lines.len() {
        lines[at - 1].end = lines[at].start;
    }
    let places: Vec<usize> = breaks.iter().map(|(_, next)| *next).collect();
    even(&mut lines, &places, f32::from(room), f32::from(line.font_size), wanted, width);
    lines.iter().map(shown).collect()
}

/// The start of `text` that an ellipsis fits after in `room`, or all of it.
fn cut(text: &SharedString, tracking: f32, room: Pixels, style: &TextStyle, window: &Window) -> SharedString {
    // A box laid out as wide as its text may lose half a pixel at the edges of the screen's own.
    if width(text.clone(), tracking, style, window) <= room + px(0.5) {
        return text.clone();
    }
    let starts: Vec<usize> = text.char_indices().map(|(at, _)| at).collect();
    let short = |at: usize| SharedString::from(format!("{}…", &text[..at]));
    let fits = starts.partition_point(|at| width(short(*at), tracking, style, window) <= room);
    short(starts.get(fits.saturating_sub(1)).copied().unwrap_or_default())
}

impl Element for Label {
    type RequestLayoutState = TextStyle;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, _: &mut App) -> (LayoutId, TextStyle) {
        let style = window.text_style();
        let (text, tracking, wanted, state, of) = (self.text.clone(), self.tracking, self.even, self.lines.clone(), style.clone());
        let (code, truncate) = (self.code.clone(), self.truncate);
        let anywhere = if self.anywhere { 0..text.len() } else { code.as_ref().map_or(0..0, |(range, _)| range.clone()) };
        let layout = window.request_measured_layout(Style::default(), move |known, available, window, _| {
            let whole = shape_runs(text.clone(), tracking, of.font_size.to_pixels(window.rem_size()), &runs(&(0..text.len()), &code, &of), window);
            let room = match (of.white_space, known.width, available.width) {
                _ if truncate => px(f32::MAX),
                (WhiteSpace::Nowrap, ..) | (_, None, AvailableSpace::MaxContent) => px(f32::MAX),
                (_, Some(width), _) | (_, None, AvailableSpace::Definite(width)) => width,
                (_, None, AvailableSpace::MinContent) => px(0.),
            };
            let lines = lines(&text, &whole, room, wanted, &anywhere);
            let width = lines.iter().map(|range| whole.x_for_index(range.end) - whole.x_for_index(range.start)).max().unwrap_or_default();
            let height = line_height(&of, window) * lines.len() as f32;
            *state.borrow_mut() = lines;
            let width = match available.width {
                AvailableSpace::MinContent if truncate => px(0.),
                AvailableSpace::Definite(room) if truncate => width.min(room),
                _ => width,
            };
            // Blink lays out in 1/64 px.
            size(known.width.unwrap_or(px((f32::from(width) * 64.).ceil() / 64.)), known.height.unwrap_or(height))
        });
        (layout, style)
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut TextStyle, window: &mut Window, _: &mut App) {
        // The end to end tests read the engine's own text; this one tells them itself.
        if window.is_inspected() {
            window.inspects_part(InspectedPart { text: Some(self.text.to_string()), bounds, ..Default::default() }, |_| {});
        }
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, style: &mut TextStyle, _: &mut (), window: &mut Window, cx: &mut App) {
        // The color may have moved since the layout, with a hover or on its way to a new one.
        style.color = window.text_style().color;
        let height = line_height(style, window);
        if self.truncate {
            let line = shape(cut(&self.text, self.tracking, bounds.size.width, style, window), self.tracking, style, window);
            let _ = line.paint(bounds.origin, height, style.text_align, Some(bounds.size.width), window, cx);
            return;
        }
        let size = style.font_size.to_pixels(window.rem_size());
        // Every line of a text with code in it stands as one with both fonts does.
        let both = self.code.as_ref().map(|_| shape_runs(self.text.clone(), 0., size, &runs(&(0..self.text.len()), &self.code, style), window));
        for (index, range) in self.lines.borrow().iter().enumerate() {
            let mut origin = bounds.origin + point(px(0.), height * index as f32);
            if let Some(both) = &both {
                let mut line = shape_runs(SharedString::from(self.text[range.clone()].to_owned()), self.tracking, size, &runs(range, &self.code, style), window);
                *line = Arc::new(LineLayout { font_size: line.font_size, width: line.width, ascent: both.ascent, descent: both.descent, runs: line.runs.clone(), len: line.len });
                let _ = line.paint(origin, height, style.text_align, Some(bounds.size.width), window, cx);
                continue;
            }
            let shape = |range: Range<usize>, style: &TextStyle, window: &Window| shape(SharedString::from(self.text[range].to_owned()), self.tracking, style, window);
            let Some((from, color)) = self.rest.filter(|(from, _)| *from < range.end) else {
                let _ = shape(range.clone(), style, window).paint(origin, height, style.text_align, Some(bounds.size.width), window, cx);
                continue;
            };
            let from = from.max(range.start);
            let head = shape(range.start..from, style, window);
            let _ = head.paint(origin, height, TextAlign::Left, None, window, cx);
            origin.x += head.width;
            let _ = shape(from..range.end, &TextStyle { color, ..style.clone() }, window).paint(origin, height, TextAlign::Left, None, window, cx);
        }
    }
}

/// `text` in the style of `element`'s parent, for a width that must be known before the layout.
pub fn styled(window: &Window, font: gpui_kit::Font, weight: u16, size: f32, color: Hsla) -> TextStyle {
    TextStyle {
        font_family: font.family,
        font_features: font.features,
        font_fallbacks: font.fallbacks,
        font_weight: gpui_kit::FontWeight(weight.into()),
        font_size: px(size).into(),
        color,
        ..window.text_style()
    }
}

/// How far under the top of its line the baseline of a text in `style` is, for texts of two sizes that share one.
pub fn baseline(style: &TextStyle, line: f32, window: &Window) -> f32 {
    let system = window.text_system();
    let (font, size) = (system.resolve_font(&style.font()), style.font_size.to_pixels(window.rem_size()));
    let (ascent, descent) = (f32::from(system.ascent(font, size)), f32::from(system.descent(font, size)).abs());
    (line - ascent - descent) / 2. + ascent
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<&str> {
        let mut start = 0;
        breaks(text, &(0..0))
            .into_iter()
            .map(|(end, next)| {
                let word = &text[start..end];
                start = next;
                word
            })
            .collect()
    }

    #[gpui_kit::test]
    fn a_cut_label_ends_in_an_ellipsis_within_its_room(cx: &mut gpui_kit::TestAppContext) {
        cx.add_empty_window().update(|window, _| {
            let (style, text) = (window.text_style(), SharedString::from("CHILD PROCESSES"));
            let whole = width(text.clone(), 0.1, &style, window);
            assert_eq!(cut(&text, 0.1, whole, &style, window), text);
            assert_eq!(cut(&text, 0.1, whole - px(0.5), &style, window), text);
            let short = cut(&text, 0.1, whole * 0.6, &style, window);
            assert!(short.ends_with('…') && text.starts_with(short.trim_end_matches('…')) && short.chars().count() > 2, "{short}");
            assert!(width(short, 0.1, &style, window) <= whole * 0.6);
            assert_eq!(cut(&text, 0.1, px(0.), &style, window).as_ref(), "…");
        });
    }

    #[test]
    fn breaks_between_words() {
        assert_eq!(words("No activity  yet"), ["No", "activity", "yet"]);
        assert_eq!(breaks("a/b", &(0..3)), [(1, 1), (2, 2), (3, 3)]);
        assert_eq!(breaks("in ab cd", &(3..5)), [(2, 3), (4, 4), (5, 6), (8, 8)], "anywhere only in the code");
        assert_eq!(words("a well-known 1-2"), ["a", "well-", "known", "1-", "2"]);
        assert_eq!(words("没有活动。好"), ["没", "有", "活", "动。", "好"]);
    }
}
