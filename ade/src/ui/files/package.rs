//! Opens an archive's entry or a document for its viewer, off the main thread (`file-package.ts` with its worker).

use super::documents::{self, Block, Document};
use super::office;
use super::zip::{self, Parts, Refused, Wanted};

/// A document, with the pictures and recordings its pages show.
#[derive(Debug, PartialEq)]
pub struct Package {
    pub document: Document,
    pub assets: Parts,
}

/// The parts of a document of this kind; one opening knows its password, the next has to ask again.
fn parts(kind: &str, bytes: &[u8], password: Option<&str>) -> Result<Parts, Refused> {
    if bytes.len() > 64 << 20 {
        return Err(Refused::Error("This document is over 64 MiB. Open it in another app."));
    }
    if password.is_some_and(|password| password.encode_utf16().count() > 1024) {
        return Err(Refused::Error("This password exceeds the safe preview limit."));
    }
    if matches!(kind, "docx" | "xlsx" | "pptx") && office::is_compound(bytes) {
        return zip::read(&office::open_office(bytes, password)?, Wanted::Document, None);
    }
    let odf = matches!(kind, "odt" | "ods" | "odp");
    let mut parts = zip::read(bytes, if odf { Wanted::All } else { Wanted::Document }, password)?;
    if odf {
        office::open_odf(&mut parts, password)?;
    }
    Ok(parts)
}

pub fn open(kind: &str, bytes: &[u8], password: Option<&str>) -> Result<Package, Refused> {
    let mut parts = parts(kind, bytes, password)?;
    let document = documents::read(kind, &parts).map_err(Refused::Error)?;
    let mut assets = Parts::new();
    if let Document::Pages(_, pages) = &document {
        let shown = pages.iter().flat_map(|page| {
            let media = page.blocks.iter().filter_map(|block| if let Block::Media { part, .. } = block { Some(part) } else { None });
            media.chain(page.cues.iter().map(|cue| &cue.part))
        });
        for name in shown {
            if let Some((name, bytes)) = parts.remove_entry(name) {
                assets.insert(name, bytes);
            }
        }
    }
    Ok(Package { document, assets })
}

pub fn entry(bytes: &[u8], name: &str, password: Option<&str>) -> Result<Vec<u8>, Refused> {
    zip::read(bytes, Wanted::Entry(name), password)?.remove(name).ok_or(Refused::Error("This entry is unavailable."))
}

#[cfg(test)]
mod tests {
    use super::super::zip::tests::stored;
    use super::*;

    #[test]
    fn a_document_brings_only_what_its_pages_show() {
        let page = r#"<html><body><p>Text</p><img src="a.png"/></body></html>"#;
        let files: [(&str, &[u8]); 5] = [
            ("META-INF/container.xml", br#"<container><rootfile full-path="b.opf"/></container>"#),
            ("b.opf", br#"<package><manifest><item id="p" href="p.xhtml"/></manifest><spine><itemref idref="p"/></spine></package>"#),
            ("p.xhtml", page.as_bytes()),
            ("a.png", b"picture"),
            ("other.png", b"not shown"),
        ];
        let package = open("epub", &stored(&files), None).unwrap();
        assert_eq!(package.assets, Parts::from([("a.png".to_string(), b"picture".to_vec())]));
    }

    #[test]
    fn a_protected_opendocument_shows_none_of_its_open_parts() {
        let files: [(&str, &[u8]); 2] = [
            ("META-INF/manifest.xml", br#"<manifest><file-entry full-path="content.xml"><encryption-data/></file-entry></manifest>"#),
            ("content.xml", b"<document><p>Partial cleartext</p></document>"),
        ];
        assert_eq!(open("odt", &stored(&files), None), Err(super::zip::UNSUPPORTED));
    }

    /// The files T3 Code tests with, not in this repository: a folder in `ADE_TEST_DOCUMENTS`.
    #[test]
    fn a_locked_document_asks_at_every_opening() {
        let Some(folder) = std::env::var_os("ADE_TEST_DOCUMENTS").map(|folder| std::path::Path::new(&folder).join("file-passwords")) else { return };
        for (name, kind) in [("locked.docx", "docx"), ("standard.docx", "docx"), ("locked.odt", "odt")] {
            let bytes = std::fs::read(folder.join(name)).unwrap();
            assert_eq!(open(kind, &bytes, None), Err(Refused::Locked { incorrect: false }), "{name}");
            assert_eq!(open(kind, &bytes, Some("incorrect")), Err(Refused::Locked { incorrect: true }), "{name}");
        }
        let bytes = std::fs::read(folder.join("locked.docx")).unwrap();
        assert!(format!("{:?}", open("docx", &bytes, Some("open me")).unwrap()).contains("Unlocked Word"));
    }
}
