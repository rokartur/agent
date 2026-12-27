//! XML of a document's part as a tree, within a budget for the whole document (`file-document-xml.ts`).

use std::cell::Cell;

use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader as Xml, XmlVersion};

use super::zip::Parts;

/// What a person reads when a document cannot be shown.
pub type Refusal = &'static str;
pub const COMPLEX: Refusal = "This document is too complex to preview safely. Open it in another app.";
pub const INVALID: Refusal = "Could not read the document. Check the file or open it in another app.";

#[derive(Clone, Debug, PartialEq)]
pub enum Child {
    Text(String),
    Element(Element),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Element {
    /// Without its prefix.
    pub name: String,
    pub attributes: Vec<(String, String)>,
    pub children: Vec<Child>,
}

impl Element {
    pub fn elements(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().filter_map(|child| match child {
            Child::Element(element) => Some(element),
            Child::Text(_) => None,
        })
    }

    pub fn child(&self, name: &str) -> Option<&Element> {
        self.elements().find(|child| child.name == name)
    }

    /// Those named so at any depth, in order; one inside another is part of it.
    pub fn descendants<'a>(&'a self, name: &str) -> Vec<&'a Element> {
        fn visit<'a>(element: &'a Element, name: &str, found: &mut Vec<&'a Element>) {
            for child in element.elements() {
                if child.name == name { found.push(child) } else { visit(child, name, found) }
            }
        }
        let mut found = Vec::new();
        visit(self, name, &mut found);
        found
    }

    pub fn first(&self, name: &str) -> Option<&Element> {
        self.elements().find_map(|child| if child.name == name { Some(child) } else { child.first(name) })
    }

    pub fn text(&self) -> String {
        fn visit(element: &Element, text: &mut String) {
            for child in &element.children {
                match child {
                    Child::Text(part) => text.push_str(part),
                    Child::Element(element) => visit(element, text),
                }
            }
        }
        let mut text = String::new();
        visit(self, &mut text);
        text
    }

    /// The attribute of this name, or with any prefix before it; empty without one.
    pub fn attribute(&self, name: &str) -> &str {
        let exact = self.attributes.iter().find(|(key, _)| key == name);
        let any = || self.attributes.iter().find(|(key, _)| key.strip_suffix(name).is_some_and(|prefix| prefix.ends_with(':')));
        exact.or_else(any).map_or("", |(_, value)| value)
    }
}

/// Where `href` in the part `base` leads inside the document; None when it leaves it.
pub fn resolve(base: &str, href: &str) -> Option<String> {
    let path = href.trim().split(['?', '#']).next().unwrap_or_default();
    let decoded = percent_encoding::percent_decode_str(path).decode_utf8().ok()?;
    if decoded.is_empty() || decoded.starts_with("//") || decoded.contains([':', '\\', '\0']) {
        return None;
    }
    let folder = if decoded.starts_with('/') { "" } else { base.rsplit_once('/').map_or("", |(folder, _)| folder) };
    let mut parts: Vec<&str> = folder.split('/').filter(|part| !part.is_empty()).collect();
    for part in decoded.split('/') {
        match part {
            "" | "." => {}
            ".." => drop(parts.pop()?),
            part => parts.push(part),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// A number from 1 to `most`, `fallback` for none.
pub fn positive(text: &str, fallback: usize, most: usize) -> Result<usize, Refusal> {
    let value = if text.is_empty() { Some(fallback) } else { text.trim().parse().ok() };
    value.filter(|value| (1..=most).contains(value)).ok_or(COMPLEX)
}

/// Reads the parts. One budget covers all of them, also links and shared texts used many times.
pub struct Reader<'a> {
    pub parts: &'a Parts,
    nodes: Cell<usize>,
    characters: Cell<usize>,
    cells: Cell<usize>,
}

const NODES: usize = 850_000;
/// They draw nothing here.
const SKIPPED: [&str; 7] = ["script", "style", "iframe", "embed", "object", "head", "noscript"];

fn decoded(bytes: &[u8]) -> Option<String> {
    let wide = |bytes: &[u8], read: fn([u8; 2]) -> u16| {
        let (units, rest) = bytes.as_chunks();
        rest.is_empty().then(|| String::from_utf16(&units.iter().map(|unit| read(*unit)).collect::<Vec<_>>()).ok())?
    };
    match bytes {
        [0xff, 0xfe, rest @ ..] => wide(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => wide(rest, u16::from_be_bytes),
        [0xef, 0xbb, 0xbf, rest @ ..] => std::str::from_utf8(rest).ok().map(Into::into),
        bytes => std::str::from_utf8(bytes).ok().map(Into::into),
    }
}

impl<'a> Reader<'a> {
    pub fn new(parts: &'a Parts) -> Reader<'a> {
        Reader { parts, nodes: Cell::default(), characters: Cell::default(), cells: Cell::default() }
    }

    pub fn count(&self, cells: usize, characters: usize) -> Result<(), Refusal> {
        self.cells.set(self.cells.get().saturating_add(cells));
        self.characters.set(self.characters.get().saturating_add(characters));
        if self.cells.get() > 1_000_000 || self.characters.get() > 24 << 20 { Err(COMPLEX) } else { Ok(()) }
    }

    fn node(&self) -> Result<(), Refusal> {
        self.nodes.set(self.nodes.get() + 1);
        if self.nodes.get() > NODES { Err(COMPLEX) } else { Ok(()) }
    }

    fn opened(&self, tag: &BytesStart) -> Result<Element, Refusal> {
        self.node()?;
        let mut element = Element { name: String::from_utf8_lossy(tag.local_name().as_ref()).into_owned(), ..Element::default() };
        for attribute in tag.attributes() {
            let attribute = attribute.map_err(|_| INVALID)?;
            if element.attributes.len() == 128 {
                return Err(COMPLEX);
            }
            let value = attribute.normalized_value(XmlVersion::Implicit1_0).map_err(|_| INVALID)?;
            element.attributes.push((String::from_utf8_lossy(attribute.key.as_ref()).into_owned(), value.into_owned()));
        }
        Ok(element)
    }

    /// The root of a part.
    pub fn read(&self, path: &str) -> Result<Element, Refusal> {
        self.read_each(path, None, |_| Ok(()))
    }

    /// The root of a part, without the elements named `tag`, which go to `taken` one after another.
    pub fn read_each(&self, path: &str, tag: Option<&str>, mut taken: impl FnMut(Element) -> Result<(), Refusal>) -> Result<Element, Refusal> {
        let source = decoded(self.parts.get(path).ok_or(INVALID)?).ok_or(INVALID)?;
        self.count(0, source.encode_utf16().count())?;
        let mut xml = Xml::from_str(&source);
        xml.config_mut().expand_empty_elements = true;
        let mut stack = vec![Element::default()];
        fn add(stack: &mut [Element], text: &str) {
            let children = &mut stack.last_mut().expect("the root stays").children;
            // An entity splits a text in the parser; it is one text here, as it is one to a person.
            match children.last_mut() {
                Some(Child::Text(before)) => before.push_str(text),
                _ => children.push(Child::Text(text.into())),
            }
        }
        loop {
            match xml.read_event().map_err(|_| INVALID)? {
                Event::Start(tag) => {
                    if stack.len() > 100 {
                        return Err(COMPLEX);
                    }
                    stack.push(self.opened(&tag)?);
                }
                Event::End(_) => {
                    let element = stack.pop().expect("the parser matches the ends");
                    let above = stack.last_mut().ok_or(INVALID)?;
                    if tag == Some(&element.name) {
                        taken(element)?;
                    } else if !SKIPPED.contains(&element.name.to_lowercase().as_str()) {
                        above.children.push(Child::Element(element));
                    }
                }
                Event::Text(text) => {
                    self.node()?;
                    add(&mut stack, &text.xml10_content().map_err(|_| INVALID)?);
                }
                Event::CData(text) => {
                    self.node()?;
                    add(&mut stack, &text.xml10_content().map_err(|_| INVALID)?);
                }
                Event::GeneralRef(entity) => {
                    self.node()?;
                    if let Some(char) = entity.resolve_char_ref().map_err(|_| INVALID)? {
                        add(&mut stack, char.encode_utf8(&mut [0; 4]));
                    } else {
                        let name = entity.decode().map_err(|_| INVALID)?;
                        add(&mut stack, resolve_predefined_entity(&name).ok_or(INVALID)?);
                    }
                }
                // No other declaration: it could name files or entities.
                Event::DocType(kind) if !kind.trim_ascii().eq_ignore_ascii_case(b"html") => return Err(INVALID),
                Event::Eof => break,
                Event::DocType(_) | Event::Empty(_) | Event::Comment(_) | Event::Decl(_) | Event::PI(_) => {}
            }
        }
        let root = stack.pop().filter(|_| stack.is_empty()).ok_or(INVALID)?;
        root.children.into_iter().find_map(|child| if let Child::Element(element) = child { Some(element) } else { None }).ok_or(INVALID)
    }

    /// Where the relations of `part` lead, by their id; those out of the document are left out.
    pub fn links(&self, part: &str) -> Result<std::collections::HashMap<String, String>, Refusal> {
        let (folder, file) = part.rsplit_once('/').map_or(("", part), |(folder, file)| (folder, file));
        let path = format!("{folder}{}_rels/{file}.rels", if folder.is_empty() { "" } else { "/" });
        if !self.parts.contains_key(&path) {
            return Ok(Default::default());
        }
        let root = self.read(&path)?;
        let inside = root.descendants("Relationship").into_iter().filter(|link| !link.attribute("TargetMode").eq_ignore_ascii_case("external"));
        Ok(inside.filter_map(|link| Some((link.attribute("Id").to_string(), resolve(part, link.attribute("Target"))?))).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_stays_in_the_document() {
        assert_eq!(resolve("Book/ch/section.xhtml", "../photos/front%20cover.png#start").as_deref(), Some("Book/photos/front cover.png"));
        assert_eq!(resolve("Book/page.xhtml", "/assets/audio.mp3").as_deref(), Some("assets/audio.mp3"));
        for href in ["https://example.invalid/", "file:///tmp/x", "//remote", "../../outside", "%2e%2e/%2e%2e/x", "..\\..\\file"] {
            assert_eq!(resolve("Book/page.xhtml", href), None, "{href}");
        }
    }

    fn read(text: &str) -> Result<Element, Refusal> {
        let parts = Parts::from([("a.xml".to_string(), text.as_bytes().to_vec())]);
        Reader::new(&parts).read("a.xml")
    }

    #[test]
    fn texts_attributes_and_entities_are_read_and_foreign_ones_refused() {
        let root = read("<!DOCTYPE html><a:r x:id='1 &amp; 2'>A &lt;&#66;<b/><![CDATA[<c>]]><script>no</script></a:r>").unwrap();
        assert_eq!((root.name.as_str(), root.attribute("id"), root.text().as_str()), ("r", "1 & 2", "A <B<c>"));
        for bad in ["<!DOCTYPE a SYSTEM 'x'><a/>", "<a>&other;</a>", "<a><b></a></b>", "<a>", ""] {
            assert!(read(bad).is_err(), "{bad}");
        }
        assert_eq!(read(&"<a>".repeat(200)), Err(COMPLEX));
    }
}
