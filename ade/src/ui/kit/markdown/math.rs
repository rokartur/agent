//! Formulas: TeX found in an answer as T3 Code finds it, set by KaTeX's rules with its own fonts.
//!
//! `$…$` and `\(…\)` are inline, `$$…$$`, `\[…\]` and a `math` fence display. A pair of dollars is a formula only by
//! Pandoc's rule: the opening one has no blank after it, the closing one no blank before it and no digit after it, so
//! "$5 and $10" stays text.

use std::sync::{Arc, Once};

use gpui_kit::prelude::*;
use gpui_kit::{App, Bounds, Font, Hsla, PathBuilder, Pixels, Point, SharedString, Size, TextRun, Window, canvas, div, fill, point, px, size};
use katex_native::katex::{KatexContext, Settings};
use katex_native::{FONTS, Item, Layout, PathCommand};
use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};

use crate::look::{look, radius};
use crate::ui::kit::selectable;
use crate::ui::kit::typeset::{above_and_below, baseline, snapped};

/// Marks a code span that holds TeX: the parser keeps a code span's text as it is.
const MATH: char = '\u{E000}';
/// Follows it for display math inside a line.
const DISPLAY: char = '\u{E001}';

/// `text` with each formula inside a line as a marked code span, code spans and `\$` left alone.
pub fn mark(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(char) = text[at..].chars().next() {
        let rest = &text[at..];
        if char == '`' {
            // A code span keeps its text: skip to the run of ticks that closes it.
            let run = rest.len() - rest.trim_start_matches('`').len();
            let end = rest[run..].find(&rest[..run]).map_or(run, |close| run + close + run);
            out.push_str(&rest[..end]);
            at += end;
        } else if let Some((tex, display, end)) = formula(text, at) {
            // Percent-encoded, so no tick or line break can end the span.
            out.push('`');
            out.push(MATH);
            out.extend(display.then_some(DISPLAY));
            out.extend(utf8_percent_encode(tex, NON_ALPHANUMERIC));
            out.push('`');
            at = end;
        } else {
            let next = if char == '\\' { rest.chars().nth(1).map_or(0, char::len_utf8) } else { 0 };
            out.push_str(&rest[..char.len_utf8() + next]);
            at += char.len_utf8() + next;
        }
    }
    out
}

/// The formula that starts at `at`, whether it is display math, and where it ends.
fn formula(text: &str, at: usize) -> Option<(&str, bool, usize)> {
    let rest = &text[at..];
    for (open, close, display) in [("\\(", "\\)", false), ("\\[", "\\]", true), ("$$", "$$", true)] {
        if let Some(inner) = rest.strip_prefix(open) {
            let end = inner.find(close)?;
            let tex = &inner[..end];
            let whole = !tex.trim().is_empty() && !tex.contains("\n\n");
            return whole.then(|| (tex.trim(), display, at + open.len() + end + close.len()));
        }
    }
    let inner = rest.strip_prefix('$')?;
    if text[..at].ends_with('\\') || inner.starts_with(char::is_whitespace) {
        return None;
    }
    for (end, char) in inner.char_indices().skip(1) {
        if inner[end..].starts_with("\n\n") {
            return None;
        }
        if char == '$' && !inner[..end].ends_with('\\') {
            // A dollar that cannot close this formula may open the next one: a price is never read together with it.
            let closes = !inner[..end].ends_with(char::is_whitespace) && !inner[end + 1..].starts_with(|next: char| next.is_ascii_digit());
            return closes.then(|| (&inner[..end], false, at + end + 2));
        }
    }
    None
}

/// The formula a marked code span holds.
pub fn marked(code: &str) -> Option<(String, bool)> {
    let tex = code.strip_prefix(MATH)?;
    let display = tex.strip_prefix(DISPLAY);
    Some((percent_decode_str(display.unwrap_or(tex)).decode_utf8().ok()?.into_owned(), display.is_some()))
}

/// Display math on lines of its own from line `at`, which starts with `$$` or `\[`, and the line after it.
pub fn block_at(lines: &[&str], at: usize) -> Option<(String, usize)> {
    let line = lines[at].trim();
    let (rest, close) = line.strip_prefix("$$").map(|rest| (rest, "$$")).or_else(|| Some((line.strip_prefix("\\[")?, "\\]")))?;
    let mut body = String::new();
    for (index, current) in std::iter::once(rest).chain(lines[at + 1..].iter().copied()).enumerate() {
        let shown = if index == 0 { current } else { current.trim() };
        let Some(end) = shown.find(close) else {
            body.push_str(current);
            body.push('\n');
            continue;
        };
        if !shown[end + close.len()..].trim().is_empty() {
            return None;
        }
        body.push_str(&shown[..end]);
        let tex = body.trim();
        return (!tex.is_empty()).then(|| (tex.to_owned(), at + index + 1));
    }
    None
}

/// KaTeX's text is this much larger than the text around it, which the web sets at 0.9 em.
const SCALE: f32 = 0.9 * 1.21;

#[derive(Clone)]
pub struct Formula {
    pub tex: SharedString,
    pub display: bool,
    /// None for TeX that KaTeX refuses, which is then shown as it is.
    layout: Option<Arc<Layout>>,
}

impl Formula {
    pub fn new(tex: &str, display: bool) -> Formula {
        thread_local! {
            static CONTEXT: KatexContext = KatexContext::default();
        }
        let settings = Settings::builder().display_mode(display).max_expand(1000).max_size(20.).build();
        let layout = CONTEXT.with(|context| katex_native::layout_with(context, tex, &settings)).ok().map(Arc::new);
        Formula { tex: tex.to_owned().into(), display, layout }
    }

    pub fn set(&self) -> bool {
        self.layout.is_some()
    }

    fn em(size: Pixels) -> Pixels {
        size * SCALE
    }

    pub fn width(&self, text: Pixels) -> Pixels {
        self.layout.as_ref().map_or(px(0.), |layout| Self::em(text) * layout.width as f32)
    }

    /// What it takes above and below the baseline in text of size `text`: no less than a line of its own.
    pub fn extent(&self, text: Pixels, window: &Window) -> (Pixels, Pixels) {
        let em = Self::em(text);
        let line = em * 1.2;
        let up = baseline(above_and_below(&face(&katex_native::Font::default()), em, window), line, window);
        let (height, depth) = self.layout.as_ref().map_or((0., 0.), |layout| (layout.height as f32, layout.depth as f32));
        (up.max(em * height), (line - up).max(em * depth))
    }

    /// What is copied for it.
    pub fn copied(&self) -> SharedString {
        if self.display { format!("$$\n{}\n$$", self.tex) } else { format!("${}$", self.tex) }.into()
    }

    /// Draws it from `origin`, its left end on the baseline.
    pub fn paint(&self, origin: Point<Pixels>, text: Pixels, color: Hsla, window: &mut Window, cx: &mut App) {
        if let Some(layout) = &self.layout {
            load(cx);
            paint(layout, origin, Self::em(text), color, window, cx);
        }
    }
}

fn paint(layout: &Layout, origin: Point<Pixels>, em: Pixels, color: Hsla, window: &mut Window, cx: &mut App) {
    let at = |x: f64, y: f64| origin + point(em * x as f32, em * y as f32);
    let own = |given: &Option<katex_native::Color>| given.map_or(color, |own| gpui_kit::rgba(u32::from_be_bytes([own.r, own.g, own.b, own.a])).into());
    for item in &layout.items {
        match item {
            Item::Text { x, y, text, font, size, color } => {
                let size = em * *size as f32;
                let run = TextRun { len: text.len(), font: face(font), color: own(color), background_color: None, underline: None, strikethrough: None };
                let line = window.text_system().shape_line(text.clone().into(), size, &[run], None);
                // A line is painted from its top, its baseline where its own ascent and descent put it.
                // The engine cuts a glyph's place to a device pixel, so the baseline is a little under the one it is for.
                let on = at(*x, *y);
                let top = point(on.x, snapped(on.y, window) + px(0.02) - line.ascent);
                let _ = line.paint(top, line.ascent + line.descent, gpui_kit::TextAlign::Left, None, window, cx);
            }
            Item::Rect { x, y, width, height, color } => {
                // Blink cuts a border's width to whole device pixels, and never to none.
                let scale = window.scale_factor();
                let on = at(*x, *y);
                let extent = size(em * *width as f32, px((f32::from(em) * *height as f32 * scale).floor().max(1.) / scale));
                window.paint_quad(fill(Bounds::new(point(on.x, snapped(on.y, window)), extent), own(color)));
            }
            Item::Path { commands, clip, color } => {
                let mut path = PathBuilder::fill();
                for command in commands {
                    match *command {
                        PathCommand::MoveTo(x, y) => path.move_to(at(x, y)),
                        PathCommand::LineTo(x, y) => path.line_to(at(x, y)),
                        PathCommand::CubicTo(ax, ay, bx, by, x, y) => path.cubic_bezier_to(at(x, y), at(ax, ay), at(bx, by)),
                        PathCommand::Close => path.close(),
                    }
                }
                let mask = Bounds::new(at(clip.x, clip.y), size(em * clip.width as f32, em * clip.height as f32));
                if let Ok(path) = path.build() {
                    window.with_content_mask(Some(gpui_kit::ContentMask { bounds: mask }), |window| window.paint_path(path, own(color)));
                }
            }
            Item::Line { from, to, thickness, color } => {
                let mut path = PathBuilder::stroke((em * *thickness as f32).max(px(1.)));
                path.move_to(at(from.0, from.1));
                path.line_to(at(to.0, to.1));
                if let Ok(path) = path.build() {
                    window.paint_path(path, own(color));
                }
            }
            _ => {}
        }
    }
}

/// What stands over a formula in a line, which is painted, for those who do not see it.
pub fn spoken(index: usize, formula: &Formula, size: Size<Pixels>) -> gpui_kit::AnyElement {
    let drawn = div().data("class", "katex-html").size_full();
    div().id(("formula", index)).data("tex", &formula.tex).role(gpui_kit::Role::Math).aria_label(formula.tex.clone()).w(size.width).h(size.height).child(drawn).into_any_element()
}

/// Display math on its own lines, in its frame; one wider than the frame scrolls.
pub fn display(id: impl Into<gpui_kit::ElementId>, formula: &Formula, text: Pixels, window: &Window, cx: &App) -> gpui_kit::AnyElement {
    let look = look(cx);
    let frame = div().rounded(radius::LG).bg(look.surface_muted).px(px(12.)).py(px(8.)).text_color(look.foreground);
    if !formula.set() {
        let face = super::flow::Type { font: look.mono.clone(), size: text * 0.9, line: text * 0.9 * 1.6, ..super::flow::Type::plain(cx) };
        return frame
            .id(id)
            .data("tex", &formula.tex)
            .data("display", "")
            .role(gpui_kit::Role::Math)
            .aria_label(formula.tex.clone())
            .child(super::flow::flow("tex", super::flow::Content::plain(&formula.tex), face, "\n\n"))
            .into_any_element();
    }
    let (up, down) = formula.extent(text, window);
    let (own, color, width) = (formula.clone(), look.foreground, formula.width(text));
    let selection = look.selection;
    let line = div()
        .data("class", "katex-display katex-html")
        .h(up + down)
        .w(width)
        .flex_none()
        .mx_auto()
        .child(canvas(move |bounds, window, _| (own, window.exact_bounds(bounds)), move |_, (formula, bounds), window, cx| formula.paint(bounds.origin + point(px(0.), up), text, color, window, cx)).size_full());
    let line = selectable::whole(formula.copied(), "\n\n", selection, line);
    // The web sets it as a paragraph with KaTeX's margin of one em over and under it.
    let frame = frame
        .id(id)
        .data("tex", &formula.tex)
        .data("display", "")
        .overflow_x_scroll()
        .py(px(8.) + text * 0.9)
        .flex()
        .child(line)
        .role(gpui_kit::Role::Math)
        .aria_label(formula.tex.clone());
    crate::ui::kit::sideways::Sideways(frame).into_any_element()
}

/// KaTeX's faces all claim to be regular and upright, so each is a family of its own here. CoreText takes "Bold" and
/// "Italic" out of a family's name, so they are called otherwise.
fn face(font: &katex_native::Font) -> Font {
    gpui_kit::font(name(font))
}

fn name(font: &katex_native::Font) -> String {
    let shipped = |font: &katex_native::Font| FONTS.iter().any(|file| file.font == *font);
    let mut font = *font;
    // A face KaTeX does not ship is drawn in the nearest one it does.
    if !shipped(&font) {
        font.italic = false;
    }
    if !shipped(&font) {
        font.bold = false;
    }
    let file = FONTS.iter().find(|file| file.font == font).or_else(|| FONTS.iter().find(|file| file.font.family == font.family)).unwrap_or(&FONTS[0]);
    let style = [(file.font.bold, " Strong"), (file.font.italic, " Leaning")].into_iter().filter(|(has, _)| *has).map(|(_, name)| name).collect::<String>();
    format!("{}{style}", font.family.name().replace('_', " "))
}

/// Loads the fonts with the first formula: half a megabyte that most sessions never need.
fn load(cx: &App) {
    static LOADED: Once = Once::new();
    LOADED.call_once(|| {
        let fonts = FONTS.iter().map(|file| renamed(file.data, &name(&file.font)).into()).collect();
        cx.text_system().add_fonts(fonts).expect("KaTeX's fonts load");
    });
}

/// The font file with `family` as its name.
fn renamed(data: &[u8], family: &str) -> Vec<u8> {
    let short = |at: usize| u16::from_be_bytes([data[at], data[at + 1]]);
    let long = |at: usize| u32::from_be_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]) as usize;
    let text: Vec<u8> = family.encode_utf16().flat_map(u16::to_be_bytes).collect();
    let post: Vec<u8> = family.replace(' ', "-").encode_utf16().flat_map(u16::to_be_bytes).collect();
    // Family, style, full and PostScript name, for Windows in Unicode, which every reader takes.
    let regular: Vec<u8> = "Regular".encode_utf16().flat_map(u16::to_be_bytes).collect();
    let records = [(1u16, &text), (2, &regular), (4, &text), (6, &post)];
    let mut table: Vec<u8> = [0, records.len() as u16, 6 + 12 * records.len() as u16].into_iter().flat_map(u16::to_be_bytes).collect();
    let mut strings: Vec<u8> = Vec::new();
    for (id, value) in records {
        table.extend([3, 1, 0x409, id, value.len() as u16, strings.len() as u16].into_iter().flat_map(u16::to_be_bytes));
        strings.extend(value);
    }
    table.extend(strings);
    let count = usize::from(short(4));
    let mut head = data[..12].to_vec();
    let mut body = Vec::with_capacity(data.len());
    for record in 0..count {
        let at = 12 + 16 * record;
        let tag = &data[at..at + 4];
        let own = if tag == b"name" { table.as_slice() } else { &data[long(at + 8)..long(at + 8) + long(at + 12)] };
        let offset = 12 + 16 * count + body.len();
        body.extend(own);
        body.resize(body.len().next_multiple_of(4), 0);
        let sum = body[offset - 12 - 16 * count..].chunks(4).fold(0u32, |sum, word| sum.wrapping_add(u32::from_be_bytes([word[0], word[1], word[2], word[3]])));
        head.extend(tag);
        head.extend([sum, offset as u32, own.len() as u32].into_iter().flat_map(u32::to_be_bytes));
    }
    head.extend(body);
    head
}

impl Formula {
    pub fn size(&self, text: Pixels, window: &Window) -> Size<Pixels> {
        let (up, down) = self.extent(text, window);
        size(self.width(text), up + down)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn formulas(text: &str) -> Vec<(String, bool)> {
        mark(text).split('`').filter_map(marked).collect()
    }

    fn found(tex: &str, display: bool) -> (String, bool) {
        (tex.into(), display)
    }

    #[test]
    fn dollars_and_brackets_within_a_line_are_formulas() {
        let text = "Area $\\pi r^2$ and \\(e^{i\\pi}\\) or $$\\sum_i x_i$$.";
        assert_eq!(formulas(text), [found("\\pi r^2", false), found("e^{i\\pi}", false), found("\\sum_i x_i", true)]);
        assert_eq!(formulas("Costs $5 and $10. Area $\\pi r^2$ or $x+1$."), [found("\\pi r^2", false), found("x+1", false)]);
    }

    #[test]
    fn amounts_escapes_and_code_stay_as_written() {
        for text in ["It costs $5 i $10.", "Between $5 and $10 a month", "$20,000 and $30,000", "$ x $", "Pay \\$5 or `$x$` here", "``a ` $x$ ``"] {
            assert_eq!(mark(text), text);
        }
    }

    #[test]
    fn a_formula_with_ticks_or_a_line_break_comes_back_whole() {
        let text = "Then $a`b\nc$ holds";
        assert!(!mark(text).contains('\n'));
        assert_eq!(formulas(text), [found("a`b\nc", false)]);
        assert_eq!(marked("plain code"), None);
    }

    #[test]
    fn a_block_ends_at_its_close() {
        let block = |lines: &[&str]| block_at(lines, 0);
        assert_eq!(block(&["$$", "x^2", "$$", "after"]), Some(("x^2".into(), 3)));
        assert_eq!(block(&["$$ a + b $$"]), Some(("a + b".into(), 1)));
        assert_eq!(block(&["\\[", "\\int f", "\\]"]), Some(("\\int f".into(), 3)));
        assert_eq!((block(&["$$", "x^2"]), block(&["$$$$"]), block(&["$$ a $$ and more"])), (None, None, None));
    }

    #[test]
    fn every_face_has_a_name_of_its_own() {
        let names: std::collections::HashSet<_> = FONTS.iter().map(|file| name(&file.font)).collect();
        assert_eq!(names.len(), FONTS.len());
    }
}
