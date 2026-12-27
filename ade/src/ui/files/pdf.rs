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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_fits_with_a_gap_and_zoom_stays_in_its_range() {
        assert_eq!((page_width(480., 612., None), page_width(480., 612., Some(1.5)), page_width(1., 612., None)), (448., 918., 1.));
        assert_eq!((change_zoom(1., -1.), change_zoom(0.26, -1.), change_zoom(2.99, 1.)), (0.75, 0.25, 3.));
    }

    #[test]
    fn a_picture_of_a_page_stays_in_its_budget() {
        assert_eq!(density(300., 400., 4.), Some(2.));
        let scale = density(5000., 9000., 2.).unwrap();
        assert!((5000. * scale).ceil() * (9000. * scale).ceil() <= (8 * 1024 * 1024) as f32);
        assert!(density(10., 10_000., 2.).unwrap() * 10_000. <= 8192.);
        for width in [0., -1., f32::INFINITY, f32::NAN] {
            assert_eq!(density(width, 10., 1.), None);
        }
    }

    #[test]
    fn finding_reads_across_lines_once_for_each_page() {
        let pages = ["one file\nhere", "file here file here", "other"].map(String::from);
        assert_eq!(matching(&pages, "FILE   HERE"), [0, 1]);
        assert!(matching(&pages, "").is_empty() && matching(&pages, ".+").is_empty());
    }

    #[test]
    fn only_web_pages_without_a_name_in_them_open() {
        assert_eq!(web_link("https://example.invalid/path#title").as_deref(), Some("https://example.invalid/path#title"));
        for link in ["", "/path", "#fragment", "mailto:test@example.invalid", "file:///sample", "https://name@example.invalid/"] {
            assert_eq!(web_link(link), None, "{link}");
        }
    }

    /// A document of `pages` pages with a word each, and one link (`e2e/pdf-fixture.ts`).
    pub fn sample(pages: usize) -> Vec<u8> {
        let kids: Vec<String> = (0..pages).map(|page| format!("{} 0 R", 4 + 2 * page)).collect();
        let mut objects = vec![
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            format!("<< /Type /Pages /Count {pages} /Kids [{}] >>", kids.join(" ")),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
        ];
        for page in 1..=pages {
            let text = if page == 2 { "Needle" } else { "Sample" };
            let draw = format!("0.5 g 30 55 42 39 re f 0 g BT /F1 14 Tf 20 345 Td ({text} page {page}) Tj ET\n");
            let link = if page == 1 { " /Annots [<< /Type /Annot /Subtype /Link /Rect [20 339 120 360] /A << /S /URI /URI (https://example.invalid/synthetic-link) >> >>]" } else { "" };
            objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 310 400] /Resources << /Font << /F1 3 0 R >> >> /Contents {} 0 R{link} >>", 3 + 2 * page));
            objects.push(format!("<< /Length {} >>\nstream\n{draw}endstream", draw.len()));
        }
        written(&objects)
    }

    fn written(objects: &[String]) -> Vec<u8> {
        let (mut pdf, mut offsets) = ("%PDF-1.7\n".to_string(), vec!["0000000000 65535 f ".to_string()]);
        for (at, object) in objects.iter().enumerate() {
            offsets.push(format!("{:010} 00000 n ", pdf.len()));
            pdf += &format!("{} 0 obj\n{object}\nendobj\n", at + 1);
        }
        let start = pdf.len();
        pdf += &format!("xref\n0 {}\n{}\ntrailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n", offsets.len(), offsets.join("\n"), offsets.len());
        pdf.into_bytes()
    }

    #[test]
    fn the_systems_reader_draws_finds_links_and_selects() {
        let pdf = Pdf::open(&sample(3), None).unwrap();
        assert_eq!((pdf.pages, pdf.width, pdf.ratio), (3, 310., 400. / 310.));
        let drawn = pdf.draw(0, 310., 1.).unwrap();
        let size = drawn.image.size(0);
        assert_eq!((size.width.0, size.height.0), (310, 400));
        let pixel = |x: usize, y: usize| &drawn.image.as_bytes(0).unwrap()[(y * 310 + x) * 4..][..4];
        // White paper, and the grey square near its lower left corner.
        assert_eq!(pixel(5, 5), [255; 4]);
        let grey = pixel(50, 400 - 75);
        assert!((110..150).contains(&grey[0]) && grey[0] == grey[2], "{grey:?}");
        let (area, target) = &drawn.links[0];
        assert_eq!(*target, Target::Web("https://example.invalid/synthetic-link".into()));
        assert!((area.x - 20. / 310.).abs() < 0.01 && (area.y - 40. / 310.).abs() < 0.01, "{area:?}");
        assert_eq!(matching(&pdf.text().unwrap(), "needle  page"), [1]);
        assert_eq!(pdf.hits(1, &Pattern::new("needle").unwrap()).len(), 1);
        let selected = pdf.select((0, 0.01, 0.13), (1, 0.9, 0.3));
        assert!(selected.text.contains("Sample page 1") && selected.text.contains("Needle page 2"), "{selected:?}");
        assert_eq!(selected.lines.iter().map(|(page, _)| *page).collect::<Vec<_>>(), [0, 1]);
        // The word under a double click, its line under a third, and nothing on empty paper.
        let line = drawn.lines.iter().find(|(_, words)| words.contains("Sample")).unwrap().0;
        let (x, y) = (line.x + line.width * 0.1, line.y + line.height / 2.);
        assert_eq!((pdf.around((0, x, y), false).text.as_str(), pdf.around((0, x, y), true).text.as_str()), ("Sample", "Sample page 1"));
        assert_eq!(pdf.around((0, 0.9, 1.2), false), Selection::default());
        assert!(matches!(Pdf::open(b"%PDF-1.7 nothing", None), Err(Refused::Error(_))));
    }

    /// One page, locked by qpdf with the password "open": the way of old files, RC4, and that of PDF 2.0, AES of 256
    /// bits.
    #[test]
    fn a_locked_document_opens_with_its_password() {
        for file in [&include_bytes!("../../../tests/fixtures/locked-rc4.pdf")[..], include_bytes!("../../../tests/fixtures/locked-aes.pdf")] {
            assert!(matches!(Pdf::open(file, None), Err(Refused::Locked { incorrect: false })));
            assert!(matches!(Pdf::open(file, Some("shut")), Err(Refused::Locked { incorrect: true })));
            let pdf = Pdf::open(file, Some("open")).unwrap();
            assert_eq!(pdf.text().unwrap().iter().map(|text| text.trim()).collect::<Vec<_>>(), ["Locked page"]);
            assert_eq!(pdf.draw(0, 310., 1.).unwrap().links[0].1, Target::Web("https://example.invalid/locked".into()));
        }
    }

    /// A page that lies on its side, and a link to the other page by a name.
    #[test]
    fn a_turned_page_stands_and_a_named_place_is_found() {
        let font = "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>";
        let link = "/Annots [<< /Type /Annot /Subtype /Link /Rect [20 339 120 360] /Dest /there >>]";
        let page = |more: &str| format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 310 400] /Resources << /Font << /F1 3 0 R >> >> /Contents 6 0 R {more} >>");
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R /Dests << /there [5 0 R /XYZ 0 400 0] >> >>".into(),
            "<< /Type /Pages /Count 2 /Kids [4 0 R 5 0 R] >>".into(),
            font.into(),
            page(&format!("/Rotate 90 {link}")),
            page(""),
            "<< /Length 44 >>\nstream\nBT /F1 14 Tf 20 345 Td (Sample turned) Tj ET\nendstream".into(),
        ];
        let pdf = Pdf::open(&written(&objects), None).unwrap();
        assert_eq!((pdf.pages, pdf.width), (2, 400.));
        let drawn = pdf.draw(0, 400., 1.).unwrap();
        assert_eq!((drawn.image.size(0).width.0, drawn.image.size(0).height.0), (400, 310));
        let (area, target) = &drawn.links[0];
        assert_eq!(*target, Target::Page(1));
        // What was 20 from the left is now 20 from the top, all in parts of the width.
        assert!((area.y - 20. / 400.).abs() < 0.01 && (area.x - 339. / 400.).abs() < 0.01, "{area:?}");
        let hits = pdf.hits(0, &Pattern::new("sample").unwrap());
        assert!(hits.len() == 1 && hits[0].height > hits[0].width, "{hits:?}");
    }
}
