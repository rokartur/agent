//! A specimen of a font file (`FontViewer`). The font gets a name of this app's own: what it calls itself might hide a
//! font of the system.

use std::borrow::Cow;
use std::io::Read as _;
use std::rc::Rc;

use ade_host::file_preview::PreviewStat;
use gpui_kit::base::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Role, SharedString, Task, Window, div, px};

use super::view::{Load, Preview, Source, load};
use crate::look::{fade, look, mono_family};
use crate::ui::files::rows::words;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::selectable::selectable;

const MAX: u64 = 10 << 20;
const SAMPLE: &str = "The quick brown fox jumps over the lazy dog.";
const SIZES: [f32; 5] = [12., 16., 24., 40., 64.];
const BROKEN: &str = "This font cannot be read. It may be damaged or in a format the preview does not know.";

type Tables = Vec<([u8; 4], Vec<u8>)>;

fn short(data: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_be_bytes(*data.get(at..)?.first_chunk()?).into())
}

fn long(data: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_be_bytes(*data.get(at..)?.first_chunk()?) as usize)
}

/// The tables of a font, from an OpenType or a WOFF file.
fn tables(data: &[u8]) -> Option<Tables> {
    let part = |at: usize, length: usize| data.get(at..at.checked_add(length)?);
    let tag = |at: usize| data.get(at..)?.first_chunk::<4>().copied();
    let mut tables = Tables::new();
    match data.get(..4)? {
        b"wOFF" => {
            let mut total = 0;
            for entry in (0..short(data, 12)?).map(|index| 44 + index * 20) {
                let (at, packed, length) = (long(data, entry + 4)?, long(data, entry + 8)?, long(data, entry + 12)?);
                total += length;
                if total > 64 << 20 {
                    return None;
                }
                let packed = part(at, packed)?;
                let table = if packed.len() < length {
                    let mut table = Vec::with_capacity(length);
                    flate2::read::ZlibDecoder::new(packed).take(length as u64).read_to_end(&mut table).ok()?;
                    table
                } else {
                    packed.to_vec()
                };
                tables.push((tag(entry)?, table));
            }
        }
        b"wOF2" => return unpacked(data),
        [0, 1, 0, 0] | b"OTTO" | b"true" => {
            for entry in (0..short(data, 4)?).map(|index| 12 + index * 16) {
                tables.push((tag(entry)?, part(long(data, entry + 8)?, long(data, entry + 12)?)?.to_vec()));
            }
        }
        _ => return None,
    }
    Some(tables)
}

/// WOFF2 keeps its outlines in a form of its own, which macOS reads.
#[cfg(target_os = "macos")]
fn unpacked(data: &[u8]) -> Option<Tables> {
    use objc2_core_foundation::{CFArray, CFData, CFRetained};
    use std::ffi::c_void;
    use std::ptr::NonNull;

    #[link(name = "CoreText", kind = "framework")]
    unsafe extern "C" {
        fn CTFontManagerCreateFontDescriptorFromData(data: &CFData) -> Option<NonNull<c_void>>;
        fn CTFontCreateWithFontDescriptor(descriptor: NonNull<c_void>, size: f64, matrix: *const c_void) -> Option<NonNull<c_void>>;
        fn CTFontCopyAvailableTables(font: NonNull<c_void>, options: u32) -> Option<NonNull<CFArray>>;
        fn CTFontCopyTable(font: NonNull<c_void>, table: u32, options: u32) -> Option<NonNull<CFData>>;
    }
    unsafe extern "C" {
        fn CFRelease(object: NonNull<c_void>);
    }
    // SAFETY: each function gets what its signature in CTFont.h and CTFontManager.h names, and what the ones named
    // Create or Copy give is released once. The array holds numbers in the place of its pointers.
    unsafe {
        let descriptor = CTFontManagerCreateFontDescriptorFromData(&CFData::from_bytes(data))?;
        let font = CTFontCreateWithFontDescriptor(descriptor, 16., std::ptr::null());
        CFRelease(descriptor);
        let font = font?;
        let tags = CTFontCopyAvailableTables(font, 0).map(|tags| CFRetained::from_raw(tags));
        let tables = tags.map(|tags| {
            let tags = (0..tags.count()).map(|index| tags.value_at_index(index) as usize as u32);
            tags.filter_map(|tag| Some((tag.to_be_bytes(), CFRetained::from_raw(CTFontCopyTable(font, tag, 0)?).to_vec()))).collect()
        });
        CFRelease(font);
        tables
    }
}

#[cfg(not(target_os = "macos"))]
fn unpacked(data: &[u8]) -> Option<Tables> {
    // What comes out is a plain font, so this does not come back here.
    tables(&wuff::decompress_woff2(data).ok()?)
}

/// The `name` table that calls a font `name` in every field a text engine reads.
fn names(name: &str) -> Vec<u8> {
    let text: Vec<u8> = name.encode_utf16().flat_map(u16::to_be_bytes).collect();
    let fields = [(1u16, name.len()), (2, 0), (4, name.len()), (6, name.len())];
    let mut table = Vec::new();
    for value in [0, fields.len() as u16, 6 + 12 * fields.len() as u16] {
        table.extend(value.to_be_bytes());
    }
    let regular: Vec<u8> = "Regular".encode_utf16().flat_map(u16::to_be_bytes).collect();
    for (id, length) in fields {
        let (length, at) = if length == 0 { (regular.len(), text.len()) } else { (text.len(), 0) };
        // For Windows, in Unicode, in American English: every system reads that.
        for value in [3, 1, 0x409, id, length as u16, at as u16] {
            table.extend(value.to_be_bytes());
        }
    }
    table.extend(text);
    table.extend(regular);
    table
}

fn sum(data: &[u8]) -> u32 {
    data.chunks(4).fold(0u32, |sum, chunk| {
        let mut word = [0; 4];
        word[..chunk.len()].copy_from_slice(chunk);
        sum.wrapping_add(u32::from_be_bytes(word))
    })
}

/// An OpenType file with the outlines of `data`, called `name`.
fn renamed(data: &[u8], name: &str) -> Option<Vec<u8>> {
    let mut tables = tables(data)?;
    tables.retain(|(tag, _)| !matches!(tag, b"name" | b"DSIG"));
    tables.push((*b"name", names(name)));
    tables.sort_by_key(|(tag, _)| *tag);
    let has = |tag: &[u8; 4]| tables.iter().any(|(own, _)| own == tag);
    if !has(b"head") || !has(b"cmap") || !has(b"hmtx") {
        return None;
    }
    let count = tables.len() as u16;
    let power = 1u16 << (15 - count.leading_zeros() as u16);
    let mut file = if has(b"CFF ") || has(b"CFF2") { b"OTTO".to_vec() } else { vec![0, 1, 0, 0] };
    for value in [count, power * 16, power.trailing_zeros() as u16, (count - power) * 16] {
        file.extend(value.to_be_bytes());
    }
    let mut at = 12 + 16 * tables.len();
    let mut head = 0;
    for (tag, table) in &mut tables {
        if tag == b"head" {
            head = at;
            table.get_mut(8..12)?.fill(0);
        }
        file.extend(*tag);
        for value in [sum(table), at as u32, table.len() as u32] {
            file.extend(value.to_be_bytes());
        }
        at += table.len().next_multiple_of(4);
    }
    for (_, table) in &tables {
        file.extend(table);
        file.resize(file.len().next_multiple_of(4), 0);
    }
    let whole = 0xb1b0_afbau32.wrapping_sub(sum(&file));
    file[head + 8..head + 12].copy_from_slice(&whole.to_be_bytes());
    Some(file)
}

pub struct FontView {
    file: Source,
    /// The name the engine knows the font by.
    family: Load<SharedString>,
    _loading: Task<()>,
}

/// The names of the fonts the engine has got: it never gives one back, so each is added once.
#[derive(Default)]
struct Added(std::collections::HashSet<String>);

impl gpui_kit::Global for Added {}

impl FontView {
    pub fn new(file: Source, cx: &mut Context<FontView>) -> FontView {
        let mut view = FontView { file, family: Load::new(cx), _loading: Task::ready(()) };
        view.start(cx);
        view
    }

    fn start(&mut self, cx: &mut Context<FontView>) {
        let make = |bytes: Vec<u8>| {
            let name = format!("ade-preview-{:08x}", crc32fast::hash(&bytes));
            let font = renamed(&bytes, &name).ok_or(BROKEN)?;
            Ok((name, font))
        };
        let place = |view: &mut FontView, made: Load<(String, Vec<u8>)>, cx: &mut Context<FontView>| {
            view.family = match made {
                Load::Wait(line) => Load::Wait(line),
                Load::Failed(error) => Load::Failed(error),
                Load::Ready((name, font)) => {
                    let known = cx.default_global::<Added>().0.contains(&name);
                    if known || cx.text_system().add_fonts(vec![Cow::Owned(font)]).is_ok() {
                        cx.default_global::<Added>().0.insert(name.clone());
                        Load::Ready(name.into())
                    } else {
                        Load::Failed(BROKEN.into())
                    }
                }
            };
        };
        self._loading = load(&self.file, MAX, make, place, cx);
    }
}

impl Preview for FontView {
    fn reload(&mut self, stat: Rc<PreviewStat>, _: &mut Window, cx: &mut Context<FontView>) {
        self.file.stat = stat;
        self.start(cx);
    }
}

impl Render for FontView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<FontView>) -> impl IntoElement {
        let family = match self.family.show(cx) {
            Ok(family) => family.clone(),
            Err(note) => return note,
        };
        let quiet = fade(look(cx).foreground, 0.6);
        let mono = mono_family(cx);
        let line = |text: &'static str| words(text, "\n");
        // The margins are the page's: an em of the size each part has.
        let samples = SIZES.map(|size| {
            div()
                .my(px(size))
                .child(div().mb(px(8.)).font_family(mono.clone()).text_size(px(12.)).line_height(px(15.)).text_color(quiet).child(words(format!("{size} px"), "\n\n")))
                .child(div().id("sample").data("size", size).text_size(px(size)).line_height(px(size * 1.4)).child(line(SAMPLE)))
        });
        let alphabet = ["ABCDEFGHIJKLMNOPQRSTUVWXYZ", "abcdefghijklmnopqrstuvwxyz", "0123456789 !?&@#%(){}[]"];
        let page = div()
            .p(px(32.))
            .font_family(family)
            .child(div().id("title").role(Role::Heading).aria_level(1).aria_label("Font preview").my(px(26.8)).text_size(px(40.)).child(line("Font preview")))
            .child(div().id("alphabet").data("size", 24).my(px(24.)).text_size(px(24.)).line_height(px(33.6)).children(alphabet.map(line)))
            .children(samples);
        ScrollArea::plain("font", ScrollbarAxis::Vertical)
            .name(self.file.path().to_string())
            .focusable()
            .track_focus(&self.file.focus)
            .size_full()
            .child(selectable("specimen", page))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INTER: &[u8] = include_bytes!("../../../assets/fonts/inter/Inter-Regular.ttf");

    #[test]
    fn a_font_gets_our_name_and_keeps_its_outlines() {
        let file = renamed(INTER, "ade-preview-1").unwrap();
        // The checksum of a sound font as a whole.
        assert_eq!(sum(&file), 0xb1b0_afba);
        let (old, new) = (tables(INTER).unwrap(), tables(&file).unwrap());
        let find = |tables: &Tables, tag: &[u8; 4]| tables.iter().find(|(own, _)| own == tag).map(|(_, table)| table.clone());
        assert_eq!(find(&old, b"glyf"), find(&new, b"glyf"));
        assert_eq!(find(&new, b"name").unwrap(), names("ade-preview-1"));
        assert!(renamed(b"OTTO", "x").is_none() && renamed(&INTER[..600], "x").is_none() && renamed(b"plain text", "x").is_none());
    }

    #[test]
    fn a_woff_is_unpacked() {
        use std::io::Write as _;
        let old = tables(INTER).unwrap();
        let mut file = b"wOFF\0\x01\0\0\0\0\0\0".to_vec();
        file.extend((old.len() as u16).to_be_bytes());
        file.resize(44, 0);
        let mut body: Vec<u8> = Vec::new();
        for (tag, table) in &old {
            let mut packed = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
            packed.write_all(table).unwrap();
            let packed = packed.finish().unwrap();
            let packed = if packed.len() < table.len() { &packed[..] } else { &table[..] };
            file.extend(tag);
            for value in [44 + 20 * old.len() + body.len(), packed.len(), table.len(), 0] {
                file.extend((value as u32).to_be_bytes());
            }
            body.extend(packed);
        }
        file.extend(body);
        assert!(tables(&file).unwrap() == old);
    }

    /// Four letters of Inter, packed by fontTools.
    #[test]
    fn a_woff2_is_unpacked() {
        let file = include_bytes!("../../../tests/fixtures/letters.woff2");
        let file = renamed(file, "ade-preview-1").unwrap();
        let tables = tables(&file).unwrap();
        assert!([b"glyf", b"loca", b"cmap", b"hmtx"].iter().all(|tag| tables.iter().any(|(own, table)| own == *tag && !table.is_empty())));
        assert!(renamed(b"wOF2 and nothing more", "x").is_none());
    }
}
