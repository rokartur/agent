//! Office, OpenDocument and EPUB files as pages of text and pictures, or as sheets (`file-documents.ts`,
//! `file-document-sheets.ts`). A formula shows its saved result; nothing is computed or fetched.

use std::collections::HashMap;
use std::sync::Arc;

use super::kind::extension;
use super::xml::{COMPLEX, Child, Element, INVALID, Reader, Refusal, positive, resolve};
use super::zip::Parts;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Medium {
    Image,
    Audio,
    Video,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Text { runs: Vec<Run>, heading: Option<u8>, anchor: Option<String> },
    Table(Vec<Vec<String>>),
    Media { medium: Medium, part: String, name: String },
}

/// A piece of a recording read along with the text at `anchor`; times in seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    pub part: String,
    pub start: f64,
    pub end: Option<f64>,
    pub anchor: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub title: String,
    pub blocks: Vec<Block>,
    pub cues: Vec<Cue>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Book,
    Slides,
    Document,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    pub name: String,
    /// Rows that repeat are one.
    pub rows: Vec<Arc<Vec<String>>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Document {
    Pages(Format, Vec<Page>),
    Sheets(Vec<Sheet>),
}

const MAX_PAGES: usize = 2000;
const ROWS: usize = 200_000;
const COLUMNS: usize = 16384;
const SHEETS: usize = 128;
const DRM: Refusal = "This ebook requires a reader that supports its DRM.";

fn inline(root: &Element, reader: &Reader) -> Result<Vec<Run>, Refusal> {
    fn append(text: &str, style: &Run, reader: &Reader, runs: &mut Vec<Run>) -> Result<(), Refusal> {
        if !text.is_empty() {
            reader.count(1, text.len())?;
            runs.push(Run { text: text.into(), ..style.clone() });
        }
        Ok(())
    }
    fn visit(node: &Element, style: &Run, reader: &Reader, runs: &mut Vec<Run>) -> Result<(), Refusal> {
        let tag = node.name.as_str();
        match tag {
            "pPr" | "rPr" | "instrText" | "del" | "delText" | "style" | "script" | "docPr" => return Ok(()),
            "tab" => return append("\t", style, reader, runs),
            "br" | "line-break" | "cr" => return append("\n", style, reader, runs),
            "s" if !node.attribute("c").is_empty() => return append(&" ".repeat(positive(node.attribute("c"), 1, 4096)?), style, reader, runs),
            _ => {}
        }
        let props = node.child("rPr");
        let on = |name: &str| props.and_then(|props| props.child(name)).is_some_and(|value| !matches!(value.attribute("val"), "0" | "false" | "off" | "none"));
        let set = |name: &str| props.is_some_and(|props| props.attribute(name) == "1");
        let style = Run {
            text: String::new(),
            bold: style.bold || matches!(tag, "strong" | "b") || on("b") || set("b"),
            italic: style.italic || matches!(tag, "em" | "i") || on("i") || set("i"),
            underline: style.underline || tag == "u" || on("u"),
        };
        for child in &node.children {
            match child {
                Child::Text(text) => append(text, &style, reader, runs)?,
                Child::Element(element) => visit(element, &style, reader, runs)?,
            }
        }
        Ok(())
    }
    let mut runs = Vec::new();
    visit(root, &Run::default(), reader, &mut runs)?;
    Ok(runs)
}

fn table(reader: &Reader, node: &Element) -> Result<Vec<Vec<String>>, Refusal> {
    if node.first("table-row").is_some() {
        return Ok(odf_table(reader, node)?.iter().map(|row| (**row).clone()).collect());
    }
    let mut rows = Vec::new();
    for row in node.descendants("tr") {
        let cells: Vec<String> = row.elements().filter(|cell| matches!(cell.name.as_str(), "tc" | "td" | "th")).map(Element::text).collect();
        reader.count(cells.len() + 1, cells.iter().map(String::len).sum())?;
        rows.push(cells);
    }
    Ok(rows)
}

fn heading(node: &Element) -> Option<u8> {
    let level = |text: &str| text.parse().ok().filter(|level| (1..=6).contains(level));
    let name = node.name.to_lowercase();
    let style = node.first("pStyle").map(|style| style.attribute("val").to_lowercase()).unwrap_or_default();
    let own = name.strip_prefix('h').and_then(level).or_else(|| style.strip_prefix("heading").map(str::trim_start).and_then(level));
    own.or_else(|| (node.name == "h").then(|| node.attribute("outline-level").parse().unwrap_or(1).clamp(1, 6)))
}

const EMBEDDED: [&str; 5] = ["img", "image", "audio", "video", "blip"];

struct Blocks<'a, 'b> {
    reader: &'a Reader<'b>,
    part: &'a str,
    links: HashMap<String, String>,
    found: Vec<Block>,
}

impl Blocks<'_, '_> {
    fn media(&mut self, node: &Element) {
        let source = node.child("source").map_or("", |source| source.attribute("src"));
        let target = [node.attribute("src"), node.attribute("href"), source].into_iter().find(|target| !target.is_empty()).unwrap_or_default();
        let part = if node.name == "blip" { self.links.get(node.attribute("embed")).cloned() } else { resolve(self.part, target) };
        let Some(part) = part.filter(|part| self.reader.parts.contains_key(part)) else { return };
        let extension = extension(&part);
        let medium = match node.name.as_str() {
            "video" if matches!(extension.as_str(), "mp4" | "webm" | "mov" | "ogv") => Medium::Video,
            "audio" if is_sound(&extension) => Medium::Audio,
            "video" | "audio" => return,
            _ if matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "avif" | "bmp") => Medium::Image,
            _ => return,
        };
        let name = [node.attribute("alt"), node.attribute("title")].into_iter().find(|name| !name.is_empty()).unwrap_or_default().to_string();
        self.found.push(Block::Media { medium, part, name });
    }

    fn visit(&mut self, node: &Element, anchor: Option<&str>) -> Result<(), Refusal> {
        let name = node.name.as_str();
        let anchor = Some(node.attribute("id")).filter(|id| !id.is_empty()).or(anchor);
        if EMBEDDED.contains(&name) {
            self.media(node);
            return Ok(());
        }
        if matches!(name, "table" | "tbl") {
            let rows = table(self.reader, node)?;
            self.found.push(Block::Table(rows));
            return Ok(());
        }
        let titled = name.len() == 2 && name.starts_with('h') && matches!(name.as_bytes()[1], b'1'..=b'6');
        if titled || matches!(name, "p" | "h" | "pre" | "li" | "figcaption" | "blockquote") {
            let runs = inline(node, self.reader)?;
            if !runs.is_empty() {
                self.found.push(Block::Text { runs, heading: heading(node), anchor: anchor.map(Into::into) });
            }
            for tag in EMBEDDED {
                for item in node.descendants(tag) {
                    self.media(item);
                }
            }
            return Ok(());
        }
        for child in &node.children {
            match child {
                Child::Element(element) => self.visit(element, anchor)?,
                Child::Text(text) if !text.trim().is_empty() => {
                    self.found.push(Block::Text { runs: vec![Run { text: text.clone(), ..Run::default() }], heading: None, anchor: anchor.map(Into::into) });
                }
                Child::Text(_) => {}
            }
        }
        Ok(())
    }
}

fn is_sound(extension: &str) -> bool {
    matches!(extension, "mp3" | "wav" | "m4a" | "ogg" | "opus" | "aac" | "flac")
}

fn blocks<'a>(reader: &Reader, part: &str, nodes: impl IntoIterator<Item = &'a Element>) -> Result<Vec<Block>, Refusal> {
    let mut blocks = Blocks { reader, part, links: reader.links(part)?, found: Vec::new() };
    for node in nodes {
        // The text of the body itself is not in an element of its own.
        blocks.visit(node, None)?;
    }
    Ok(blocks.found)
}

fn page(pages: &mut Vec<Page>, title: String, blocks: Vec<Block>) -> Result<(), Refusal> {
    if pages.len() >= MAX_PAGES {
        return Err(COMPLEX);
    }
    pages.push(Page { title, blocks, cues: Vec::new() });
    Ok(())
}

fn word(reader: &Reader) -> Result<Document, Refusal> {
    let path = "word/document.xml";
    let root = reader.read(path)?;
    let (mut pages, mut children) = (Vec::new(), Vec::new());
    let finish = |children: &mut Vec<&Element>, pages: &mut Vec<Page>| {
        let title = format!("Page {}", pages.len() + 1);
        page(pages, title, blocks(reader, path, children.drain(..))?)
    };
    for item in root.first("body").ok_or(INVALID)?.elements() {
        if !children.is_empty() && item.first("pageBreakBefore").is_some() {
            finish(&mut children, &mut pages)?;
        }
        children.push(item);
        if item.first("lastRenderedPageBreak").is_some() || item.descendants("br").iter().any(|br| br.attribute("type") == "page") {
            finish(&mut children, &mut pages)?;
        }
    }
    if !children.is_empty() || pages.is_empty() {
        finish(&mut children, &mut pages)?;
    }
    Ok(Document::Pages(Format::Document, pages))
}

fn slides(pages: Vec<Page>) -> Result<Document, Refusal> {
    if pages.is_empty() { Err(INVALID) } else { Ok(Document::Pages(Format::Slides, pages)) }
}

fn title_or(name: &str, kind: &str, pages: &[Page]) -> String {
    if name.is_empty() { format!("{kind} {}", pages.len() + 1) } else { name.into() }
}

fn powerpoint(reader: &Reader) -> Result<Document, Refusal> {
    let part = "ppt/presentation.xml";
    let (deck, links) = (reader.read(part)?, reader.links(part)?);
    let mut pages = Vec::new();
    for slide in deck.descendants("sldId") {
        // Only the prefixed attribute: the plain `id` is a number of another kind.
        let id = slide.attributes.iter().find(|(name, _)| name == "r:id").map_or("", |(_, id)| id);
        let path = links.get(id).ok_or(INVALID)?;
        let root = reader.read(path)?;
        let content = root.first("cSld").ok_or(INVALID)?;
        let title = title_or(content.attribute("name"), "Slide", &pages);
        page(&mut pages, title, blocks(reader, path, [content])?)?;
    }
    slides(pages)
}

fn open_document(reader: &Reader, kind: &str) -> Result<Document, Refusal> {
    let manifest = "META-INF/manifest.xml";
    if reader.parts.contains_key(manifest) && reader.read(manifest)?.first("encryption-data").is_some() {
        return Err("Open this protected OpenDocument file with its original app.");
    }
    let part = "content.xml";
    let root = reader.read(part)?;
    if kind == "ods" {
        let mut sheets = Vec::new();
        for table in root.first("spreadsheet").ok_or(INVALID)?.descendants("table") {
            if sheets.len() >= SHEETS {
                return Err(COMPLEX);
            }
            let name = Some(table.attribute("name")).filter(|name| !name.is_empty()).map_or_else(|| format!("Sheet {}", sheets.len() + 1), Into::into);
            sheets.push(Sheet { name, rows: odf_table(reader, table)? });
        }
        return if sheets.is_empty() { Err(INVALID) } else { Ok(Document::Sheets(sheets)) };
    }
    if kind == "odt" {
        let blocks = blocks(reader, part, [root.first("text").ok_or(INVALID)?])?;
        return Ok(Document::Pages(Format::Document, vec![Page { title: "Page 1".into(), blocks, cues: Vec::new() }]));
    }
    let mut pages = Vec::new();
    for slide in root.first("presentation").ok_or(INVALID)?.descendants("page") {
        let title = title_or(slide.attribute("name"), "Slide", &pages);
        page(&mut pages, title, blocks(reader, part, [slide])?)?;
    }
    slides(pages)
}

/// A time of SMIL in seconds: `1:02:03.5`, `12s`, `1.5min`.
fn seconds(value: &str) -> Option<f64> {
    let (number, unit) = value.split_at(value.find(|char: char| char.is_ascii_alphabetic()).unwrap_or(value.len()));
    let scale = match unit {
        "" | "s" => 1.,
        "h" => 3600.,
        "min" => 60.,
        "ms" => 0.001,
        _ => return None,
    };
    let parts: Vec<&str> = number.split(':').collect();
    let (last, clock) = parts.split_last()?;
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let (whole, part) = last.split_once('.').unwrap_or((last, "0"));
    if clock.len() > 2 || !digits(whole) || !digits(part) || !clock.iter().all(|part| digits(part)) || clock.last().is_some_and(|minutes| minutes.len() > 2) {
        return None;
    }
    let clock = clock.iter().rev().zip([60., 3600.]).map(|(part, scale)| part.parse().unwrap_or(0.) * scale).sum::<f64>();
    Some(clock + last.parse::<f64>().ok()? * scale)
}

fn narration(reader: &Reader, part: &str, chapter: &str) -> Result<Vec<Cue>, Refusal> {
    let mut cues = Vec::new();
    for par in reader.read(part)?.descendants("par") {
        let Some(audio) = par.child("audio") else { continue };
        let target = par.child("text").map_or("", |text| text.attribute("src"));
        if resolve(part, target).as_deref() != Some(chapter) {
            continue;
        }
        let Some(source) = resolve(part, audio.attribute("src")).filter(|source| reader.parts.contains_key(source) && is_sound(&extension(source))) else { continue };
        let begin = audio.attribute("clipBegin");
        let Some(start) = seconds(if begin.is_empty() { "0" } else { begin }) else { continue };
        let end = seconds(audio.attribute("clipEnd"));
        if end.is_none_or(|end| end > start) {
            cues.push(Cue { part: source, start, end, anchor: target.split('#').nth(1).map(Into::into) });
        }
    }
    Ok(cues)
}

fn epub(reader: &Reader) -> Result<Document, Refusal> {
    if ["META-INF/license.lcpl", "META-INF/rights.xml", "META-INF/encryption.xml"].iter().any(|part| reader.parts.contains_key(*part)) {
        return Err(DRM);
    }
    let container = reader.read("META-INF/container.xml")?;
    let path = container.first("rootfile").and_then(|root| resolve("", root.attribute("full-path"))).ok_or(INVALID)?;
    let book = reader.read(&path)?;
    let manifest: HashMap<&str, &Element> = book.first("manifest").ok_or(INVALID)?.descendants("item").into_iter().map(|item| (item.attribute("id"), item)).collect();
    let mut pages = Vec::new();
    for reference in book.first("spine").ok_or(INVALID)?.elements().filter(|element| element.name == "itemref") {
        let item = manifest.get(reference.attribute("idref")).ok_or(INVALID)?;
        let chapter = resolve(&path, item.attribute("href")).ok_or(INVALID)?;
        let root = reader.read(&chapter)?;
        let body = root.first("body").ok_or(INVALID)?;
        let overlay = manifest.get(item.attribute("media-overlay")).and_then(|overlay| resolve(&path, overlay.attribute("href")));
        let title = body.first("h1").or_else(|| body.first("h2")).map(Element::text).unwrap_or_default();
        let title = title_or(&title, "Chapter", &pages);
        page(&mut pages, title, blocks(reader, &chapter, [body])?)?;
        if let Some(overlay) = overlay {
            pages.last_mut().expect("just added").cues = narration(reader, &overlay, &chapter)?;
        }
    }
    if pages.is_empty() { Err(INVALID) } else { Ok(Document::Pages(Format::Book, pages)) }
}

/// The column of `AB12`, counted from 0.
fn column(address: &str, fallback: usize) -> Result<usize, Refusal> {
    if address.is_empty() {
        return Ok(fallback);
    }
    let (letters, digits) = address.split_at(address.find(|char: char| !char.is_ascii_alphabetic()).unwrap_or(address.len()));
    if letters.is_empty() || digits.is_empty() || !digits.bytes().all(|digit| digit.is_ascii_digit()) {
        return Err(INVALID);
    }
    let mut number = 0;
    for letter in letters.bytes() {
        number = number * 26 + usize::from(letter.to_ascii_uppercase() - b'A') + 1;
        if number > COLUMNS {
            return Err(COMPLEX);
        }
    }
    Ok(number - 1)
}

fn shared_text(item: &Element) -> String {
    item.descendants("t").into_iter().map(Element::text).collect()
}

fn cell_text(cell: &Element, strings: &[String]) -> String {
    let value = cell.child("v").map(Element::text).unwrap_or_default();
    match cell.attribute("t") {
        "s" => value.trim().parse::<usize>().ok().and_then(|at| strings.get(at)).cloned().unwrap_or_default(),
        "inlineStr" => shared_text(cell),
        "b" => if value == "1" { "TRUE" } else { "FALSE" }.into(),
        _ => value,
    }
}

fn office_sheets(reader: &Reader) -> Result<Document, Refusal> {
    let (mut sheets, mut strings) = (Vec::new(), Vec::new());
    if reader.parts.contains_key("xl/sharedStrings.xml") {
        reader.read_each("xl/sharedStrings.xml", Some("si"), |entry| {
            strings.push(shared_text(&entry));
            Ok(())
        })?;
    }
    let part = "xl/workbook.xml";
    let (book, links) = (reader.read(part)?, reader.links(part)?);
    for sheet in book.descendants("sheet") {
        if sheets.len() >= SHEETS {
            return Err(COMPLEX);
        }
        let path = links.get(sheet.attribute("id")).ok_or(INVALID)?;
        let mut rows: Vec<Arc<Vec<String>>> = Vec::new();
        let blank = Arc::new(Vec::new());
        reader.read_each(path, Some("row"), |entry| {
            let number = positive(entry.attribute("r"), rows.len() + 1, ROWS)?;
            if number <= rows.len() {
                return Err(INVALID);
            }
            reader.count(number - rows.len(), 0)?;
            rows.resize(number - 1, blank.clone());
            let mut row: Vec<String> = Vec::new();
            for cell in entry.elements().filter(|cell| cell.name == "c") {
                let at = column(cell.attribute("r"), row.len())?;
                if at < row.len() {
                    return Err(INVALID);
                }
                if at >= COLUMNS {
                    return Err(COMPLEX);
                }
                let value = cell_text(cell, &strings);
                reader.count(at + 1 - row.len(), value.len())?;
                row.resize(at, String::new());
                row.push(value);
            }
            rows.push(Arc::new(row));
            Ok(())
        })?;
        let name = Some(sheet.attribute("name")).filter(|name| !name.is_empty()).map_or_else(|| format!("Sheet {}", sheets.len() + 1), Into::into);
        sheets.push(Sheet { name, rows });
    }
    if sheets.is_empty() { Err(INVALID) } else { Ok(Document::Sheets(sheets)) }
}

fn odf_value(cell: &Element) -> String {
    if cell.name == "covered-table-cell" {
        return String::new();
    }
    let text = cell.descendants("p").into_iter().map(Element::text).collect::<Vec<_>>().join("\n");
    let saved = ["value", "string-value", "date-value", "boolean-value"].map(|name| cell.attribute(name));
    std::iter::once(text.as_str()).chain(saved).find(|text| !text.is_empty()).unwrap_or_default().to_string()
}

fn odf_table(reader: &Reader, table: &Element) -> Result<Vec<Arc<Vec<String>>>, Refusal> {
    let mut rows = Vec::new();
    for source in table.descendants("table-row") {
        let repeat = positive(source.attribute("number-rows-repeated"), 1, ROWS)?;
        let mut row = Vec::new();
        for cell in source.elements().filter(|cell| matches!(cell.name.as_str(), "table-cell" | "covered-table-cell")) {
            let count = positive(cell.attribute("number-columns-repeated"), 1, COLUMNS)?;
            let value = odf_value(cell);
            if row.len() + count > COLUMNS {
                return Err(COMPLEX);
            }
            reader.count(count * repeat, value.len().saturating_mul(count * repeat))?;
            row.resize(row.len() + count, value);
        }
        reader.count(repeat, 0)?;
        if rows.len() + repeat > ROWS {
            return Err(COMPLEX);
        }
        rows.resize(rows.len() + repeat, Arc::new(row));
    }
    Ok(rows)
}

pub fn read(kind: &str, parts: &Parts) -> Result<Document, Refusal> {
    let reader = Reader::new(parts);
    match kind {
        "docx" => word(&reader),
        "pptx" => powerpoint(&reader),
        "xlsx" => office_sheets(&reader),
        "odt" | "ods" | "odp" => open_document(&reader, kind),
        "epub" => epub(&reader),
        _ => Err(INVALID),
    }
}

/// `A`, `Z`, `AA`.
pub fn column_name(index: usize) -> String {
    let (mut name, mut number) = (Vec::new(), index + 1);
    while number > 0 {
        name.push(char::from(b'A' + ((number - 1) % 26) as u8));
        number = (number - 1) / 26;
    }
    name.iter().rev().collect()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn read(kind: &str, files: &[(&str, &str)]) -> Result<Document, Refusal> {
        super::read(kind, &files.iter().map(|(name, text)| (name.to_string(), text.as_bytes().to_vec())).collect())
    }

    pub const LETTER: &str = r#"<w:document xmlns:w="urn:test-word"><w:body><w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Agenda</w:t></w:r></w:p><w:p><w:r><w:t xml:space="preserve">Bring </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>notes</w:t></w:r></w:p></w:body></w:document>"#;
    const SLIDE: &str = r#"<p:sld xmlns:p="urn:p" xmlns:a="urn:a"><p:cSld><p:spTree><p:sp><p:txBody><a:p><a:r><a:t>TEXT</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;
    const ODS: &str = r#"<office:document-content xmlns:office="urn:o" xmlns:text="urn:t" xmlns:table="urn:b"><office:body><office:spreadsheet><table:table table:name="Grades"><table:table-row table:number-rows-repeated="2"><table:table-cell table:number-columns-repeated="2"><text:p>Result</text:p></table:table-cell><table:table-cell office:value="42"/></table:table-row></table:table></office:spreadsheet></office:body></office:document-content>"#;
    const CONTAINER: (&str, &str) = ("META-INF/container.xml", r#"<container><rootfiles><rootfile full-path="Book/contents.opf"/></rootfiles></container>"#);
    const BOOK: [(&str, &str); 6] = [
        CONTAINER,
        (
            "Book/contents.opf",
            r#"<package><metadata><title>Sample book</title></metadata><manifest><item id="first" href="chapters/first.xhtml" media-overlay="read"/><item id="last" href="chapters/last.xhtml"/><item id="read" href="read.smil"/></manifest><spine><itemref idref="first"/><itemref idref="last"/></spine></package>"#,
        ),
        (
            "Book/chapters/first.xhtml",
            r#"<html><body><h1>Introduction</h1><p id="one">Chapter one</p><img src="../media/dot.png" alt="Dot"/><script>Do not display</script><img src="https://example.invalid/from-book"/></body></html>"#,
        ),
        ("Book/chapters/last.xhtml", "<html><body><h2>Appendix</h2><p>Chapter two</p></body></html>"),
        ("Book/media/dot.png", "png"),
        ("Book/read.smil", r##"<smil><body><par><text src="chapters/first.xhtml#one"/><audio src="media/a.mp3" clipBegin="0:01.5" clipEnd="2.5s"/></par></body></smil>"##),
    ];

    fn pages(document: Document) -> Vec<Page> {
        let Document::Pages(_, pages) = document else { panic!("no pages") };
        pages
    }

    #[test]
    fn a_letter_keeps_its_headings_and_weights() {
        let run = |text: &str, bold| Run { text: text.into(), bold, ..Run::default() };
        assert_eq!(
            pages(read("docx", &[("word/document.xml", LETTER)]).unwrap())[0].blocks,
            [Block::Text { runs: vec![run("Agenda", false)], heading: Some(1), anchor: None }, Block::Text { runs: vec![run("Bring ", false), run("notes", true)], heading: None, anchor: None },]
        );
    }

    #[test]
    fn slides_follow_the_deck_and_not_their_names() {
        let (first, second) = (SLIDE.replace("TEXT", "First steps"), SLIDE.replace("TEXT", "Summary"));
        let found = pages(
            read(
                "pptx",
                &[
                    ("ppt/presentation.xml", r#"<p:presentation xmlns:p="urn:p" xmlns:r="urn:r"><p:sldIdLst><p:sldId id="3" r:id="r1"/><p:sldId id="1" r:id="r2"/></p:sldIdLst></p:presentation>"#),
                    ("ppt/_rels/presentation.xml.rels", r#"<Relationships><Relationship Id="r1" Target="slides/slide2.xml"/><Relationship Id="r2" Target="slides/slide1.xml"/></Relationships>"#),
                    ("ppt/slides/slide2.xml", &first),
                    ("ppt/slides/slide1.xml", &second),
                ],
            )
            .unwrap(),
        );
        let text = |page: &Page| format!("{:?}", page.blocks);
        assert_eq!(found.len(), 2);
        assert!(text(&found[0]).contains("First steps") && text(&found[1]).contains("Summary"));
        assert_eq!(found[1].title, "Slide 2");
    }

    #[test]
    fn a_book_follows_its_spine_without_scripts_and_foreign_pictures() {
        let mut files = BOOK.to_vec();
        files.push(("Book/media/a.mp3", "sound"));
        let found = pages(read("epub", &files).unwrap());
        assert_eq!(found.iter().map(|page| page.title.as_str()).collect::<Vec<_>>(), ["Introduction", "Appendix"]);
        assert_eq!(found[0].blocks.last(), Some(&Block::Media { medium: Medium::Image, part: "Book/media/dot.png".into(), name: "Dot".into() }));
        let all = format!("{found:?}");
        assert!(!all.contains("Do not display") && !all.contains("example.invalid"));
        assert_eq!(found[0].cues, [Cue { part: "Book/media/a.mp3".into(), start: 1.5, end: Some(2.5), anchor: Some("one".into()) }]);
    }

    #[test]
    fn workbooks_keep_shared_texts_saved_results_gaps_and_repeats() {
        let rows: String = (2..4002).map(|row| format!(r#"<row r="{row}"><c r="A{row}"><v>{}</v></c><c r="C{row}" t="inlineStr"><is><t>Row {}</t></is></c></row>"#, row - 1, row - 1)).collect();
        let items = format!(r#"<worksheet><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="C1" t="s"><v>1</v></c></row>{rows}</sheetData></worksheet>"#);
        let found = read(
            "xlsx",
            &[
                ("xl/workbook.xml", r#"<workbook xmlns:r="urn:r"><sheets><sheet name="Items" r:id="main"/><sheet name="Totals" r:id="total"/></sheets></workbook>"#),
                (
                    "xl/_rels/workbook.xml.rels",
                    r#"<Relationships><Relationship Id="main" Target="worksheets/sheet3.xml"/><Relationship Id="total" Target="/xl/worksheets/sheet1.xml"/></Relationships>"#,
                ),
                ("xl/sharedStrings.xml", "<sst><si><t>Number</t></si><si><r><t>Row </t></r><r><t>label</t></r></si></sst>"),
                ("xl/worksheets/sheet3.xml", &items),
                ("xl/worksheets/sheet1.xml", r#"<worksheet><sheetData><row r="1"><c r="A1"><f>SUM(1,2)</f><v>3</v></c><c r="B1" t="b"><v>1</v></c></row></sheetData></worksheet>"#),
            ],
        );
        let Ok(Document::Sheets(sheets)) = found else { panic!("{found:?}") };
        assert_eq!((sheets[0].name.as_str(), sheets[1].name.as_str()), ("Items", "Totals"));
        assert_eq!((&*sheets[0].rows[0], &*sheets[0].rows[4000]), (&vec!["Number".to_string(), "".into(), "Row label".into()], &vec!["4000".to_string(), "".into(), "Row 4000".into()]));
        assert_eq!(*sheets[1].rows[0], ["3", "TRUE"]);
        let Ok(Document::Sheets(sheets)) = read("ods", &[("content.xml", ODS)]) else { panic!("no sheets") };
        assert_eq!(sheets[0].rows.iter().map(|row| row.join("|")).collect::<Vec<_>>(), ["Result|Result|42"; 2]);
    }

    #[test]
    fn what_grows_too_far_is_declared_elsewhere_or_protected_is_refused() {
        let huge = ODS.replace("rows-repeated=\"2\"", "rows-repeated=\"10000001\"");
        assert_eq!(read("ods", &[("content.xml", &huge)]), Err(COMPLEX));
        assert!(read("docx", &[("word/document.xml", "<!DOCTYPE document SYSTEM 'example.invalid'><document/>")]).is_err());
        for part in [("META-INF/rights.xml", "<rights/>"), ("META-INF/license.lcpl", "{}")] {
            assert_eq!(read("epub", &[&BOOK[..], &[part]].concat()), Err(DRM));
        }
        assert!(read("epub", &[CONTAINER]).is_err());
    }

    #[test]
    fn times_and_columns_are_read_as_written() {
        assert_eq!(["1:02:03", "12s", "1.5min", "250ms", "2:3.25", "x", ""].map(seconds), [Some(3723.), Some(12.), Some(90.), Some(0.25), Some(123.25), None, None]);
        assert_eq!([0, 25, 26, 701, 702].map(column_name), ["A", "Z", "AA", "ZZ", "AAA"]);
        assert_eq!((column("AAA1", 0), column("", 4), column("1", 0)), (Ok(702), Ok(4), Err(INVALID)));
    }
}
