//! The themes in an extension's archive (`readThemes` of `open-vsx.ts`): its `package.json` and the JSON color files
//! that names, read in memory. No script, style sheet or path of the archive reaches the disk.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read as _;

use ade_host::open_vsx::{Extension, INVALID, LICENSES};
use flate2::{Crc, read::DeflateDecoder};
use serde_json::{Map, Value, json};

use super::themes::{Import, Theme, parse_import, parse_jsonc};

const FILE: u64 = 256 * 1024;

struct Entry {
    packed: bool,
    sum: u32,
    size: u64,
    /// Where its bytes are.
    at: std::ops::Range<usize>,
}

/// The files of a zip archive by name. Whatever another reader could take for something else is refused.
fn entries(zip: &[u8]) -> Option<BTreeMap<String, Entry>> {
    let short = |at: usize| Some(usize::from(u16::from_le_bytes(zip.get(at..at + 2)?.try_into().ok()?)));
    let long = |at: usize| Some(u32::from_le_bytes(zip.get(at..at + 4)?.try_into().ok()?));
    // The end record has a comment of up to 64 KiB behind it, and says how long that is.
    let last = zip.len().checked_sub(22)?;
    let end = (last.saturating_sub(0xffff)..=last).rev().find(|at| zip[*at..].starts_with(b"PK\x05\x06") && short(at + 20) == Some(zip.len() - at - 22))?;
    let (count, mut at) = (short(end + 10)?, long(end + 16)? as usize);
    if short(end + 4)? != 0 || short(end + 8)? != count || count > 5000 || at.checked_add(long(end + 12)? as usize)? != end {
        return None;
    }
    let (mut files, mut total, mut taken) = (BTreeMap::new(), 0u64, BTreeSet::new());
    for _ in 0..count {
        if !zip.get(at..)?.starts_with(b"PK\x01\x02") {
            return None;
        }
        let (flags, method, sum) = (short(at + 8)?, short(at + 10)?, long(at + 16)?);
        let (packed, size) = (long(at + 20)?, long(at + 24)?);
        let (name, extra, comment, start) = (short(at + 28)?, short(at + 30)?, short(at + 32)?, long(at + 42)? as usize);
        let bytes = zip.get(at + 46..at + 46 + name)?;
        at += 46 + name + extra + comment;
        // Its own header says the same name, and its bytes come before the directory.
        let local = zip.get(start..)?;
        if !local.starts_with(b"PK\x03\x04") || local.get(30..30 + name)? != bytes || short(start + 26)? != name {
            return None;
        }
        let from = start + 30 + name + short(start + 28)?;
        let range = from..from.checked_add(packed as usize)?;
        let name = String::from_utf8(bytes.to_vec()).ok()?;
        if range.end > end || !taken.insert(start) {
            return None;
        }
        if name.ends_with('/') {
            continue;
        }
        total += u64::from(size);
        // Encrypted, larger than an extension with themes is, or made to unpack to far more than it weighs.
        if flags & 1 != 0 || total > 100 * 1024 * 1024 || u64::from(size) > 200 * u64::from(packed) || !matches!(method, 0 | 8) {
            return None;
        }
        if files.insert(name, Entry { packed: method == 8, sum, size: size.into(), at: range }).is_some() {
            return None;
        }
    }
    Some(files)
}

fn unpack(zip: &[u8], entry: &Entry) -> Option<Vec<u8>> {
    let bytes = zip.get(entry.at.clone())?;
    let mut out = Vec::new();
    if entry.packed {
        DeflateDecoder::new(bytes).take(entry.size + 1).read_to_end(&mut out).ok()?;
    } else {
        out.extend_from_slice(bytes);
    }
    let mut sum = Crc::new();
    sum.update(&out);
    (out.len() as u64 == entry.size && sum.sum() == entry.sum).then_some(out)
}

/// `path` as the file `base` names it.
fn resolve(base: &str, path: Option<&Value>) -> Option<String> {
    let path = path?.as_str().filter(|path| !path.is_empty() && path.len() <= 1024 && !path.starts_with('/') && !path.contains(['\\', ':', '\0']))?;
    let mut parts: Vec<&str> = base.split('/').collect();
    parts.pop();
    for part in path.split('/') {
        match part {
            // Never out of the extension's own folder.
            ".." if parts.len() <= 1 => return None,
            ".." => drop(parts.pop()),
            "" | "." => {}
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

struct Archive<'a> {
    zip: &'a [u8],
    files: BTreeMap<String, Entry>,
    read: BTreeMap<String, Map<String, Value>>,
}

struct Colors {
    kind: Option<Value>,
    colors: Map<String, Value>,
    tokens: Vec<Value>,
}

impl Archive<'_> {
    fn file(&mut self, path: &str) -> Option<Map<String, Value>> {
        if let Some(read) = self.read.get(path) {
            return Some(read.clone());
        }
        let entry = self.files.get(path).filter(|entry| entry.size <= FILE)?;
        let lower = path.to_ascii_lowercase();
        if self.read.len() >= 321 || !path.starts_with("extension/") || !(lower.ends_with(".json") || lower.ends_with(".jsonc")) {
            return None;
        }
        let text = String::from_utf8(unpack(self.zip, entry)?).ok()?;
        let fields = match parse_jsonc(&text).ok()? {
            Value::Object(fields) => fields,
            _ => Map::new(),
        };
        self.read.insert(path.into(), fields.clone());
        Some(fields)
    }

    /// The colors of a theme file with those of the files it includes under them.
    fn colors(&mut self, path: &str, parents: &[String]) -> Option<Colors> {
        if parents.iter().any(|parent| parent == path) || parents.len() >= 8 {
            return None;
        }
        let file = self.file(path)?;
        let mut whole = match file.get("include") {
            None => Colors { kind: None, colors: Map::new(), tokens: Vec::new() },
            include => {
                let parents: Vec<String> = parents.iter().cloned().chain([path.to_string()]).collect();
                self.colors(&resolve(path, include)?, &parents)?
            }
        };
        whole.kind = file.get("type").cloned().or(whole.kind);
        whole.colors.extend(file.get("colors").and_then(Value::as_object).cloned().unwrap_or_default());
        whole.tokens.extend(file.get("tokenColors").and_then(Value::as_array).cloned().unwrap_or_default());
        (whole.tokens.len() <= 2000).then_some(whole)
    }
}

/// The themes of `extension`, whose archive `zip` is.
pub fn themes(zip: &[u8], extension: &Extension, existing: &[Theme]) -> Result<Vec<Theme>, String> {
    let mut archive = Archive { zip, files: entries(zip).ok_or(INVALID)?, read: BTreeMap::new() };
    let manifest = archive.file("extension/package.json").ok_or(INVALID)?;
    let same = |key: &str, value: &str| manifest.get(key).and_then(Value::as_str) == Some(value);
    let known = same("name", &extension.name) && same("publisher", &extension.publisher) && same("version", &extension.version) && same("license", &extension.license);
    if !known || !LICENSES.contains(&&*extension.license) {
        return Err(INVALID.into());
    }
    let listed = manifest.get("contributes").and_then(|given| given.get("themes")).and_then(Value::as_array).filter(|themes| !themes.is_empty());
    let listed = listed.ok_or("This extension has no color theme.")?;
    if listed.len() > 40 {
        return Err(INVALID.into());
    }
    let mut result: Vec<Theme> = Vec::new();
    for row in listed {
        let path = resolve("extension/package.json", row.get("path")).ok_or(INVALID)?;
        let Colors { kind, colors, tokens } = archive.colors(&path, &[]).ok_or(INVALID)?;
        let light = matches!(row.get("uiTheme").and_then(Value::as_str), Some("vs" | "hc-light"));
        let kind = if light { json!("light") } else { kind.unwrap_or_else(|| json!("dark")) };
        let name = row.get("label").cloned().unwrap_or_else(|| json!(extension.title));
        let file = json!({ "type": kind, "colors": colors, "tokenColors": tokens, "name": name });
        let known: Vec<Theme> = existing.iter().chain(&result).cloned().collect();
        let Import { theme, .. } = parse_import(&file.to_string(), &known, None)?;
        result.push(theme);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::*;

    /// A zip archive of `files`, packed where `packed`.
    pub(in super::super) fn zip(files: &[(&str, &str)], packed: bool) -> Vec<u8> {
        let (mut out, mut directory) = (Vec::new(), Vec::new());
        for (name, text) in files {
            let mut sum = Crc::new();
            sum.update(text.as_bytes());
            let bytes = if packed {
                let mut encoder = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
                encoder.write_all(text.as_bytes()).unwrap();
                encoder.finish().unwrap()
            } else {
                text.as_bytes().to_vec()
            };
            let start = out.len() as u32;
            // Version, flags, method, time and date, the sum, both sizes, the length of the name and of what is extra.
            let mut head = vec![20, 0, 0, 0, if packed { 8 } else { 0 }, 0, 0, 0, 0, 0];
            head.extend(sum.sum().to_le_bytes());
            head.extend((bytes.len() as u32).to_le_bytes());
            head.extend((text.len() as u32).to_le_bytes());
            head.extend((name.len() as u16).to_le_bytes());
            head.extend([0, 0]);
            out.extend(b"PK\x03\x04");
            out.extend(&head);
            out.extend(name.as_bytes());
            out.extend(bytes);
            directory.extend(b"PK\x01\x02\x14\x00");
            directory.extend(&head);
            directory.extend([0; 10]);
            directory.extend(start.to_le_bytes());
            directory.extend(name.as_bytes());
        }
        let (at, count) = (out.len() as u32, files.len() as u16);
        out.extend(&directory);
        out.extend(b"PK\x05\x06\0\0\0\0");
        out.extend(count.to_le_bytes());
        out.extend(count.to_le_bytes());
        out.extend((directory.len() as u32).to_le_bytes());
        out.extend(at.to_le_bytes());
        out.extend([0, 0]);
        out
    }

    fn night() -> Extension {
        Extension::new("acme", "night", "1.0.0", "Night", "MIT")
    }

    const MANIFEST: &str = r#"{"name":"night","publisher":"acme","version":"1.0.0","license":"MIT","contributes":{"themes":[
        {"label":"Night","uiTheme":"vs-dark","path":"./themes/night.json"},{"label":"Day","uiTheme":"vs","path":"./themes/day.json"}]}}"#;
    const NIGHT: &str = r##"{ // colors
        "include": "./base.json", "colors": {"editor.background":"#101010"}, "tokenColors": []}"##;
    const BASE: &str = r##"{"type":"dark","colors":{"editor.background":"#ffffff","editor.foreground":"#eeeeee"}}"##;
    const DAY: &str = r##"{"colors":{"editor.background":"#fafafa","editor.foreground":"#111111"}}"##;

    fn files() -> Vec<(&'static str, &'static str)> {
        vec![("extension/package.json", MANIFEST), ("extension/themes/night.json", NIGHT), ("extension/themes/base.json", BASE), ("extension/themes/day.json", DAY), ("extension/run.js", "throw 1")]
    }

    #[test]
    fn an_extension_s_themes_come_in_with_what_they_include() {
        for packed in [false, true] {
            let themes = themes(&zip(&files(), packed), &night(), &[]).unwrap();
            assert_eq!(themes.iter().map(|theme| &*theme.name).collect::<Vec<_>>(), ["Night", "Day"]);
            let dark = themes[0].dark.as_ref().unwrap();
            assert_eq!((&*dark["background"], &*dark["foreground"]), ("#101010", "#eeeeee"));
            assert!(themes[1].light.is_some() && themes[1].dark.is_none());
        }
    }

    #[test]
    fn what_another_reader_could_take_differently_is_refused() {
        let good = zip(&files(), true);
        let refused = |zip: &[u8]| assert_eq!(themes(zip, &night(), &[]).unwrap_err(), INVALID);
        refused(b"not a zip");
        refused(&good[..good.len() - 1]);
        // A name in the file's own header that is not the directory's.
        let mut renamed = good.clone();
        renamed[30] = b'X';
        refused(&renamed);
        // A byte of the packed text.
        let mut broken = good.clone();
        broken[30 + "extension/package.json".len() + 9] ^= 0x55;
        refused(&broken);
        let mut twice = files();
        twice.push(("extension/package.json", MANIFEST));
        refused(&zip(&twice, true));
        // The manifest is another extension's than the one that was asked for.
        assert_eq!(themes(&good, &Extension::new("acme", "night", "2.0.0", "Night", "MIT"), &[]).unwrap_err(), INVALID);
    }

    #[test]
    fn a_path_stays_in_the_extension() {
        let from = |path: &str| resolve("extension/themes/a.json", Some(&json!(path)));
        assert_eq!(from("./b.json").as_deref(), Some("extension/themes/b.json"));
        assert_eq!(from("../c/b.json").as_deref(), Some("extension/c/b.json"));
        for path in ["../../b.json", "/etc/x.json", "c:x", "a\\b", ""] {
            assert_eq!(from(path), None, "{path}");
        }
        // A file that includes itself does not run for ever.
        let own = [("extension/package.json", MANIFEST), ("extension/themes/night.json", r#"{"include":"./night.json"}"#)];
        assert_eq!(themes(&zip(&own, false), &night(), &[]).unwrap_err(), INVALID);
    }
}
