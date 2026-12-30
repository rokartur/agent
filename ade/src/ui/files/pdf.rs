//! A PDF's pages, text and links (`pdf-model.ts`, `pdf-open.ts`). The system's reader draws them on macOS; a document's
//! scripts, forms and actions never run.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use gpui_kit::{RenderImage, SharedString};
use unicode_segmentation::UnicodeSegmentation as _;

use super::find::Pattern;
use super::xml::Refusal;
use super::zip::Refused;

#[cfg(target_os = "macos")]
#[path = "pdf_mac.rs"]
mod system;
#[cfg(not(target_os = "macos"))]
#[path = "pdf_other.rs"]
mod system;

pub const MAX_PAGES: usize = 2000;
pub const SEARCH_LIMIT: usize = 4 << 20;
pub const GAP: f32 = 16.;
pub const MIN_ZOOM: f32 = 0.25;
pub const MAX_ZOOM: f32 = 3.;
pub const MAX_HEIGHT: f32 = 15_000.;
/// The most lines of a page a screen reader gets.
const MAX_LINES: usize = 1000;
const UNREADABLE: Refused = Refused::Error("Could not read this PDF. Check the file or open it in another app.");

/// How wide a page is drawn; no `zoom` fits it into the view.
pub fn page_width(view: f32, original: f32, zoom: Option<f32>) -> f32 {
    zoom.map_or(view - 2. * GAP, |zoom| original * zoom).clamp(1., 8192.)
}

pub fn change_zoom(zoom: f32, by: f32) -> f32 {
    (zoom + by * 0.25).clamp(MIN_ZOOM, MAX_ZOOM)
}

/// Device pixels to a pixel of the page, so that no page makes a giant picture; both sides may still round up by one.
pub fn density(width: f32, height: f32, scale: f32) -> Option<f32> {
    let pixels = (8 * 1024 * 1024 - 2 * 8192 - 1) as f32;
    let area = width * height;
    (width > 0. && height > 0. && area.is_finite()).then(|| scale.min(2.).min(8192. / width).min(8192. / height).min((pixels / area).sqrt()))
}

fn normalize(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// The pages `query` is on; finding goes from page to page.
pub fn matching(pages: &[String], query: &str) -> Vec<usize> {
    let query = normalize(query);
    if query.is_empty() {
        return Vec::new();
    }
    pages.iter().enumerate().filter(|(_, page)| normalize(page).contains(&query)).map(|(at, _)| at).collect()
}

/// A link of a document that may be opened: a web page, without a name or password in its address.
pub fn web_link(raw: &str) -> Option<String> {
    let start = raw.get(..8).unwrap_or(raw).to_ascii_lowercase();
    if !start.starts_with("http://") && !start.starts_with("https://") {
        return None;
    }
    let url = url::Url::parse(raw).ok()?;
    (url.username().is_empty() && url.password().is_none()).then(|| url.into())
}

/// A place on a page, from its top left corner, in parts of its width.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Web(String),
    Page(usize),
}

pub struct Drawn {
    pub image: Arc<RenderImage>,
    pub links: Vec<(Area, Target)>,
    /// The lines of its text and where each stands.
    pub lines: Vec<(Area, SharedString)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection {
    pub text: String,
    /// The page of each selected line and where it lies there.
    pub lines: Vec<(usize, Area)>,
}

/// An open document. Its reader works for one caller at a time, away from the main thread.
pub struct Pdf {
    system: Mutex<system::Document>,
    pub pages: usize,
    /// The first page's; the others may differ in height.
    pub width: f32,
    pub ratio: f32,
}

impl Pdf {
    pub fn open(bytes: &[u8], password: Option<&str>) -> Result<Pdf, Refused> {
        let document = system::Document::open(bytes, password)?;
        let pages = document.pages();
        if pages > MAX_PAGES {
            return Err(Refused::Error("This PDF exceeds the preview limit of 2,000 pages. Open it in another app."));
        }
        let (width, height) = document.size(0).filter(|(width, height)| *width > 0. && *height > 0. && (width * height).is_finite()).ok_or(UNREADABLE)?;
        Ok(Pdf { system: Mutex::new(document), pages, width, ratio: height / width })
    }

    fn system(&self) -> MutexGuard<'_, system::Document> {
        self.system.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The height of a page to its width.
    pub fn ratio(&self, page: usize) -> f32 {
        self.system().size(page).filter(|(width, height)| *width > 0. && *height > 0.).map_or(self.ratio, |(width, height)| height / width)
    }

    /// The page `width` pixels wide on a screen of `scale`; None when it cannot be drawn.
    pub fn draw(&self, page: usize, width: f32, scale: f32) -> Option<Drawn> {
        let system = self.system();
        let (own, height) = system.size(page)?;
        let height = width * height / own;
        if height > MAX_HEIGHT {
            return None;
        }
        let density = density(width, height, scale)?;
        let size = ((width * density).ceil() as u32, (height * density).ceil() as u32);
        let pixels = system.draw(page, size)?;
        let image = image::RgbaImage::from_raw(size.0, size.1, pixels)?;
        let links = system.links(page, 512);
        let mut at = 0;
        let text = system.text(page);
        let lines = text.split('\n').take(MAX_LINES).filter_map(|line| {
            let (start, length) = (at, line.encode_utf16().count());
            at += length + 1;
            let area = system.areas(page, start, length).into_iter().next().filter(|_| !line.trim().is_empty())?;
            Some((area, SharedString::from(line.trim().to_string())))
        });
        let lines = lines.collect();
        Some(Drawn { image: Arc::new(RenderImage::new(vec![image::Frame::new(image)])), links, lines })
    }

    /// The text of every page, for finding; an error when it is too much.
    pub fn text(&self) -> Result<Vec<String>, Refusal> {
        let mut size = 0;
        (0..self.pages)
            .map(|page| {
                // Taken for each page, so drawing gets its turn between them.
                let text = self.system().text(page);
                size += text.len();
                if size > SEARCH_LIMIT { Err("Could not search this PDF. Search supports up to 4 MiB of text.") } else { Ok(text) }
            })
            .collect()
    }

    /// Where `pattern` stands on a page.
    pub fn hits(&self, page: usize, pattern: &Pattern) -> Vec<Area> {
        let system = self.system();
        let text = system.text(page);
        let units = |bytes: &str| bytes.encode_utf16().count();
        pattern.matches(&text).take(1000).flat_map(|found| system.areas(page, units(&text[..found.start]), units(&text[found]))).collect()
    }

    /// The text between two places, each a page and a point in parts of its width.
    pub fn select(&self, from: (usize, f32, f32), to: (usize, f32, f32)) -> Selection {
        self.system().select(from, to)
    }

    /// The word at a place, or all of its line.
    pub fn around(&self, (page, x, y): (usize, f32, f32), line: bool) -> Selection {
        let system = self.system();
        let text = system.text(page);
        let holds = |area: &Area| (area.x..=area.x + area.width).contains(&x) && (area.y..=area.y + area.height).contains(&y);
        // A part of the text and where it stands, if that is at the place.
        let at = |start: usize, part: &str| system.areas(page, start, part.encode_utf16().count()).into_iter().find(holds);
        let mut start = 0;
        for whole in text.split('\n') {
            if let Some(area) = at(start, whole).filter(|_| !whole.trim().is_empty()) {
                let selected = |text: &str, area| Selection { text: text.trim().into(), lines: vec![(page, area)] };
                if line {
                    return selected(whole, area);
                }
                let units = |bytes: usize| start + whole[..bytes].encode_utf16().count();
                let word = whole.split_word_bound_indices().find_map(|(from, word)| Some((word, at(units(from), word)?)));
                return word.map_or_else(Selection::default, |(word, area)| selected(word, area));
            }
            start += whole.encode_utf16().count() + 1;
        }
        Selection::default()
    }
}
