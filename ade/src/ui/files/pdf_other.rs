//! `hayro`, for the systems without a PDF reader of their own. It draws a page; where its text stands is read from what
//! it draws, in the order the document writes it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::{Arc, LazyLock};

use hayro::hayro_interpret::font::{FontData, FontQuery, Glyph, GlyphRun};
use hayro::hayro_interpret::hayro_cmap::{BfString, CidFamily, WritingMode};
use hayro::hayro_interpret::{BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps, InterpreterCache, InterpreterSettings, RenderContent, SoftMask, TransformExt as _, interpret_page};
use hayro::hayro_syntax::object::{Array, Dict, MaybeRef, Name, Object, Rect, String as Bytes};
use hayro::hayro_syntax::page::Page;
use hayro::hayro_syntax::{DecryptionError, LoadPdfError};
use hayro::kurbo::{Affine, BezPath, Point, Vec2};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::vello_cpu::{Pixmap, RasterizerSettings, RenderContext, Resources, TargetInit};
use hayro::{RenderCache, RenderSettings};

use super::{Area, Refused, Selection, Target, UNREADABLE, web_link};

/// How many pages keep the places of their text.
const KEPT: usize = 64;
/// The most lines a selection shows, as on macOS.
const LINES: usize = 10_000;

pub struct Document {
    pdf: hayro::hayro_syntax::Pdf,
    read: RefCell<HashMap<usize, Arc<Text>>>,
}

impl Document {
    pub fn open(bytes: &[u8], password: Option<&str>) -> Result<Document, Refused> {
        use hayro::hayro_syntax::Pdf;
        let bytes = Arc::new(bytes.to_vec());
        // A document that needs no password opens with any.
        let pdf = match (Pdf::new(bytes.clone()), password) {
            (Err(LoadPdfError::Decryption(DecryptionError::PasswordProtected)), Some(password)) => Pdf::new_with_password(bytes, password),
            (pdf, _) => pdf,
        };
        let pdf = pdf.map_err(|error| match error {
            LoadPdfError::Decryption(DecryptionError::PasswordProtected) => Refused::Locked { incorrect: password.is_some() },
            _ => UNREADABLE,
        })?;
        Ok(Document { pdf, read: RefCell::default() })
    }

    pub fn pages(&self) -> usize {
        self.pdf.pages().len()
    }

    pub fn size(&self, page: usize) -> Option<(f32, f32)> {
        self.pdf.pages().get(page).map(Page::render_dimensions)
    }

    /// The page on white, four bytes to a pixel: blue, green, red and one that is always full.
    pub fn draw(&self, page: usize, (width, height): (u32, u32)) -> Option<Vec<u8>> {
        let page = self.pdf.pages().get(page)?;
        let (own_width, own_height) = page.render_dimensions();
        let mut context = RenderContext::new(width.try_into().ok()?, height.try_into().ok()?);
        let scale = Affine::scale_non_uniform(f64::from(width) / f64::from(own_width), f64::from(height) / f64::from(own_height));
        hayro::render_into(page, &RenderCache::new(), &settings(), &RenderSettings::default(), &mut context, scale * page.initial_transform(true).to_kurbo());
        context.flush();
        let mut pixels = Pixmap::new(context.width(), context.height());
        context.render_with(&mut pixels, &mut Resources::default(), RasterizerSettings { target_init: TargetInit::Clear(WHITE), ..Default::default() });
        let mut pixels = pixels.data_as_u8_slice().to_vec();
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
            pixel[3] = 255;
        }
        Some(pixels)
    }

    pub fn links(&self, page: usize, most: usize) -> Vec<(Area, Target)> {
        let Some(page) = self.pdf.pages().get(page) else { return Vec::new() };
        let Some(annotations) = page.raw().get::<Array>("Annots") else { return Vec::new() };
        let (turn, width) = (page.initial_transform(true).to_kurbo(), f64::from(page.render_dimensions().0));
        let links = annotations.filter_iter::<Dict>().take(most).filter_map(|annotation| {
            annotation.get::<Name>("Subtype").filter(|kind| kind.as_str() == "Link")?;
            let rect = annotation.get::<Rect>("Rect")?;
            let corners = [Point::new(rect.x0, rect.y0), Point::new(rect.x1, rect.y1)];
            Some((area(corners.map(|corner| turn * corner), width), self.target(&annotation)?))
        });
        links.collect()
    }

    fn target(&self, annotation: &Dict) -> Option<Target> {
        let action = annotation.get::<Dict>("A");
        let kind = action.as_ref().and_then(|action| action.get::<Name>("S"));
        let place = match (&action, kind.as_ref().map(Name::as_str)) {
            (Some(action), Some("URI")) => return web_link(&String::from_utf8_lossy(action.get::<Bytes>("URI")?.as_bytes())).map(Target::Web),
            (Some(action), Some("GoTo")) => action.get::<Object>("D")?,
            _ => annotation.get::<Object>("Dest")?,
        };
        self.place(place, 0).map(Target::Page)
    }

    /// The page a destination names: by itself, or by a name the document's catalog knows.
    fn place(&self, place: Object, depth: usize) -> Option<usize> {
        let name = match place {
            Object::Array(place) => {
                return match place.raw_iter().next()? {
                    MaybeRef::Ref(page) => self.pdf.pages().iter().position(|own| own.raw().obj_id() == Some(page.into())),
                    // A number is meant for pages of other documents, but some write it for their own.
                    MaybeRef::NotRef(page) => page.into_i32().and_then(|page| usize::try_from(page).ok()).filter(|page| *page < self.pages()),
                };
            }
            Object::Dict(place) if depth < 4 => return self.place(place.get::<Object>("D")?, depth + 1),
            Object::Name(name) => name.as_str().as_bytes().to_vec(),
            Object::String(name) => name.as_bytes().to_vec(),
            _ => return None,
        };
        if depth >= 4 {
            return None;
        }
        let catalog = self.pdf.xref().get::<Dict>(self.pdf.xref().root_id())?;
        let old = catalog.get::<Dict>("Dests").and_then(|names| names.get::<Object>(&name));
        let found = old.or_else(|| named(&catalog.get::<Dict>("Names")?.get::<Dict>("Dests")?, &name, &mut 10_000, 0))?;
        self.place(found, depth + 1)
    }

    fn read(&self, page: usize) -> Option<Arc<Text>> {
        if let Some(text) = self.read.borrow().get(&page) {
            return Some(text.clone());
        }
        let text = Arc::new(Text::of(self.pdf.pages().get(page)?));
        let mut read = self.read.borrow_mut();
        if read.len() >= KEPT {
            read.clear();
        }
        read.insert(page, text.clone());
        Some(text)
    }

    pub fn text(&self, page: usize) -> String {
        self.read(page).map(|text| text.words.clone()).unwrap_or_default()
    }

    /// Where `length` UTF-16 units of the page's text from `start` are.
    pub fn areas(&self, page: usize, start: usize, length: usize) -> Vec<Area> {
        let Some(text) = self.read(page) else { return Vec::new() };
        let mut units = 0;
        let mut bytes = 0..0;
        for letter in text.words.chars() {
            if units < start {
                bytes.start += letter.len_utf8();
            }
            if units < start + length {
                bytes.end += letter.len_utf8();
            }
            units += letter.len_utf16();
        }
        let first = text.glyphs.partition_point(|glyph| glyph.bytes.end <= bytes.start);
        let last = text.glyphs.partition_point(|glyph| glyph.bytes.start < bytes.end);
        text.lines(first..last)
    }

    pub fn select(&self, from: (usize, f32, f32), to: (usize, f32, f32)) -> Selection {
        let (Some(first), Some(last)) = (self.read(from.0), self.read(to.0)) else { return Selection::default() };
        let (start, end) = ((from.0, first.near(from.1, from.2)), (to.0, last.near(to.1, to.2)));
        let (start, end) = if start <= end { (start, end) } else { (end, start) };
        let mut selection = Selection::default();
        for page in start.0..=end.0 {
            let Some(text) = self.read(page) else { continue };
            let part = if page == start.0 { start.1 } else { 0 }..if page == end.0 { end.1 } else { text.glyphs.len() };
            if part.is_empty() {
                continue;
            }
            if !selection.text.is_empty() {
                selection.text.push('\n');
            }
            selection.text += &text.words[text.glyphs[part.start].bytes.start..text.glyphs[part.end - 1].bytes.end];
            let left = LINES - selection.lines.len();
            selection.lines.extend(text.lines(part).into_iter().take(left).map(|area| (page, area)));
        }
        selection
    }
}

/// The value of `name` in a tree of names; `left` bounds the nodes that are read.
fn named<'a>(node: &Dict<'a>, name: &[u8], left: &mut usize, depth: usize) -> Option<Object<'a>> {
    *left = left.checked_sub(1)?;
    if let Some(limits) = node.get::<Array>("Limits") {
        let mut limits = limits.iter::<Bytes>();
        if let (Some(first), Some(last)) = (limits.next(), limits.next())
            && (name < first.as_bytes() || name > last.as_bytes())
        {
            return None;
        }
    }
    if let Some(names) = node.get::<Array>("Names") {
        let mut names = names.iter::<Object>();
        while let (Some(key), Some(value)) = (names.next(), names.next()) {
            if key.into_string().is_some_and(|key| key.as_bytes() == name) {
                return Some(value);
            }
        }
    }
    if depth > 32 {
        return None;
    }
    node.get::<Array>("Kids")?.iter::<Dict>().find_map(|kid| named(&kid, name, left, depth + 1))
}

/// The box around points of a page `width` wide.
fn area(points: impl IntoIterator<Item = Point>, width: f64) -> Area {
    let (mut least, mut most) = (Point::new(f64::MAX, f64::MAX), Point::new(f64::MIN, f64::MIN));
    for point in points {
        (least.x, least.y) = (least.x.min(point.x), least.y.min(point.y));
        (most.x, most.y) = (most.x.max(point.x), most.y.max(point.y));
    }
    let part = |value: f64| (value / width) as f32;
    Area { x: part(least.x), y: part(least.y), width: part(most.x - least.x), height: part(most.y - least.y) }
}

fn around(one: Area, other: Area) -> Area {
    let (x, y) = (one.x.min(other.x), one.y.min(other.y));
    Area { x, y, width: (one.x + one.width).max(other.x + other.width) - x, height: (one.y + one.height).max(other.y + other.height) - y }
}

/// Annotations are not drawn, as on macOS. A font the document names without holding it comes from this computer.
fn settings() -> InterpreterSettings {
    let own = InterpreterSettings::default().font_resolver;
    InterpreterSettings { font_resolver: Arc::new(move |query| installed(query).or_else(|| own(query))), render_content: RenderContent::PAGE, ..Default::default() }
}

fn installed(query: &FontQuery) -> Option<(FontData, u32)> {
    use fontdb::{Database, Family, Query, Source, Stretch, Style, Weight};
    // Read once, and only for a document that needs one: it opens every font there is.
    static FONTS: LazyLock<Database> = LazyLock::new(|| {
        let mut fonts = Database::new();
        fonts.load_system_fonts();
        fonts
    });
    let FontQuery::Fallback(query) = query else { return None };
    let name = query.post_script_name.as_deref().or(query.font_name.as_deref());
    // "Arial,Bold" and "Arial-BoldMT" are Arial.
    let family = name.map(|name| name.split([',', '-']).next().unwrap_or(name));
    // The scripts whose letters the standard fonts lack, with fonts of Windows and Linux that have them.
    let script: &[&str] = match query.character_collection.as_ref().map(|collection| &collection.family) {
        Some(CidFamily::AdobeJapan1) => &["Noto Sans CJK JP", "Noto Sans JP", "Yu Gothic", "MS Gothic", "IPAGothic", "TakaoGothic"],
        Some(CidFamily::AdobeGB1) => &["Noto Sans CJK SC", "Noto Sans SC", "Microsoft YaHei", "SimSun", "WenQuanYi Micro Hei"],
        Some(CidFamily::AdobeCNS1) => &["Noto Sans CJK TC", "Noto Sans TC", "Microsoft JhengHei", "PMingLiU"],
        Some(CidFamily::AdobeKorea1) => &["Noto Sans CJK KR", "Noto Sans KR", "Malgun Gothic", "NanumGothic"],
        _ => &[],
    };
    let families: Vec<Family> = [query.font_family.as_deref(), family].into_iter().flatten().chain(script.iter().copied()).map(Family::Name).collect();
    if families.is_empty() {
        return None;
    }
    let weight = if query.is_bold { Weight::BOLD } else { Weight(query.font_weight.clamp(1, 1000) as u16) };
    let found = FONTS.query(&Query { families: &families, weight, stretch: Stretch::Normal, style: if query.is_italic { Style::Italic } else { Style::Normal } })?;
    let (source, index) = FONTS.face_source(found)?;
    let data: FontData = match source {
        Source::Binary(data) | Source::SharedFile(_, data) => Arc::new(Shared(data)),
        Source::File(path) => Arc::new(std::fs::read(path).ok()?),
    };
    Some((data, index))
}

struct Shared(Arc<dyn AsRef<[u8]> + Send + Sync>);

impl AsRef<[u8]> for Shared {
    fn as_ref(&self) -> &[u8] {
        (*self.0).as_ref()
    }
}

/// A letter, or several drawn as one.
struct Letter {
    /// Its place in the text.
    bytes: Range<usize>,
    line: usize,
    area: Area,
}

/// The text of a page and where it stands.
#[derive(Default)]
struct Text {
    words: String,
    glyphs: Vec<Letter>,
}

impl Text {
    fn of(page: &Page) -> Text {
        let (width, height) = page.render_dimensions();
        let bounds = hayro::kurbo::Rect::new(0., 0., f64::from(width), f64::from(height));
        let mut reader = Reader { text: Text::default(), bounds, line: 0, end: None, last: None };
        let cache = InterpreterCache::new();
        let mut context = Context::new(page.initial_transform(true).to_kurbo(), bounds, &cache, page.xref(), settings());
        interpret_page(page, &mut context, &mut reader);
        reader.text
    }

    /// The box of each line `glyphs` have a part in.
    fn lines(&self, glyphs: Range<usize>) -> Vec<Area> {
        let mut lines: Vec<(usize, Area)> = Vec::new();
        for glyph in self.glyphs.get(glyphs).unwrap_or_default() {
            match lines.last_mut() {
                Some((line, area)) if *line == glyph.line => *area = around(*area, glyph.area),
                _ => lines.push((glyph.line, glyph.area)),
            }
        }
        lines.into_iter().map(|(_, area)| area).collect()
    }

    /// The letter a selection that starts or ends at a point starts with or ends before.
    fn near(&self, x: f32, y: f32) -> usize {
        let away = |from: f32, length: f32, at: f32| (from - at).max(at - from - length).max(0.);
        let mut nearest: Option<((f32, f32), Range<usize>)> = None;
        let mut start = 0;
        for line in self.glyphs.chunk_by(|one, other| one.line == other.line) {
            let glyphs = start..start + line.len();
            start = glyphs.end;
            let area = line.iter().map(|glyph| glyph.area).reduce(around).unwrap_or_default();
            let distance = (away(area.y, area.height, y), away(area.x, area.width, x));
            if nearest.as_ref().is_none_or(|(least, _)| distance < *least) {
                nearest = Some((distance, glyphs));
            }
        }
        let Some((_, line)) = nearest else { return 0 };
        // The start of the letter whose first half the point is on or before, by the middle nearest to it.
        let middle = |at: &usize| (self.glyphs[*at].area.x + self.glyphs[*at].area.width / 2. - x).abs();
        let closest = line.clone().min_by(|one, other| middle(one).total_cmp(&middle(other))).unwrap_or(line.start);
        let area = self.glyphs[closest].area;
        if x > area.x + area.width / 2. { closest + 1 } else { closest }
    }
}

/// Reads the text of a page instead of drawing it.
struct Reader {
    text: Text,
    bounds: hayro::kurbo::Rect,
    line: usize,
    /// Where the last letter ended, the way its line runs, and its size.
    end: Option<(Point, Vec2, f64)>,
    /// The last run's start and length: a run drawn twice in one place, as an outline or to look bold, is one text.
    last: Option<(Affine, u32, usize)>,
}

impl Reader {
    fn letter(&mut self, words: &str, corners: [Point; 4], start: Point, end: Point, size: f64) {
        let (step, page) = (end - start, self.bounds);
        let way = if step.hypot() > 1e-6 { step / step.hypot() } else { Vec2::new(1., 0.) };
        let blank = words.chars().all(char::is_whitespace);
        if let Some((before, ran, large)) = self.end {
            let (gap, size) = (start - before, size.max(large));
            let (along, across) = (gap.dot(way), gap.cross(way).abs());
            let ends = self.text.words.chars().next_back().is_none_or(char::is_whitespace);
            if across > size * 0.5 || along < -size || ran.dot(way) < 0.9 {
                self.line += 1;
                if self.text.words.ends_with(' ') {
                    self.text.words.pop();
                    // The space that ended the line gives its place to the line's end.
                    self.text.glyphs.pop_if(|glyph| glyph.bytes.end > self.text.words.len());
                }
                if !self.text.words.is_empty() && !self.text.words.ends_with('\n') {
                    self.text.words.push('\n');
                }
            } else if along > size * 0.15 && !ends && !blank {
                self.text.words.push(' ');
            }
        }
        self.end = Some((end, way, size));
        if blank && self.text.words.chars().next_back().is_none_or(char::is_whitespace) {
            return;
        }
        let from = self.text.words.len();
        self.text.words += if blank { " " } else { words };
        self.text.glyphs.push(Letter { bytes: from..self.text.words.len(), line: self.line, area: area(corners, page.width()) });
    }
}

impl<'a> Device<'a> for Reader {
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, _: &DrawMode) {
        let Some(first) = run.glyphs().first() else { return };
        let drawn = (props.transform * first.transform(), first.char_code(), run.glyphs().len());
        if self.last.replace(drawn) == Some(drawn) {
            return;
        }
        let across = run.writing_mode() == WritingMode::Horizontal;
        let places: Vec<Affine> = run.glyphs().iter().map(|glyph| props.transform * glyph.transform()).collect();
        for (at, (glyph, place)) in run.glyphs().iter().zip(&places).enumerate() {
            let words = match glyph.as_unicode() {
                Some(BfString::Char(letter)) => letter.to_string(),
                Some(BfString::String(letters)) => letters,
                None => continue,
            };
            let words: String = words.chars().filter(|letter| !letter.is_control() || letter.is_whitespace()).collect();
            // In thousandths of the font's size, as wide as the document says or up to the next letter.
            let own = match &**glyph {
                Glyph::Outline(glyph) => glyph.advance_width(),
                Glyph::Type3(glyph) => glyph.advance_width(),
            };
            let own = own.map(f64::from).filter(|own| *own > 0.);
            let next = places.get(at + 1).filter(|_| across).map(|next| (place.inverse() * (*next * Point::ZERO)).x).filter(|next| *next > 0.);
            let advance = match (own, next) {
                (Some(own), Some(next)) => own.min(next),
                (own, next) => own.or(next).unwrap_or(500.),
            };
            let size = (*place * Point::new(0., 1000.) - *place * Point::ZERO).hypot();
            let (left, right, start, end) =
                if across { (0., advance, Point::ZERO, Point::new(advance, 0.)) } else { (0., 1000., Point::new(500., 880.), Point::new(500., -120.)) };
            let corners = [(left, -220.), (right, -220.), (left, 880.), (right, 880.)].map(|corner| *place * Point::from(corner));
            let seen = corners.iter().any(|corner| self.bounds.contains(*corner)) || self.bounds.contains(*place * Point::new((left + right) / 2., 330.));
            if !words.is_empty() && seen && size.is_finite() && size > 0. {
                self.letter(&words, corners, *place * start, *place * end, size);
            }
        }
    }

    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode, _: bool, _: bool) {}
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}
