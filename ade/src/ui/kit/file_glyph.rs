//! The mark of a file by its name, `file-glyph.tsx`: letters for code, an icon for the rest. The kinds and their colors
//! follow T3 Code (MIT, `web/public/licenses/t3-code-MIT.txt`).

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Hsla, div, px, rgb};

use crate::look::{fade, look, text};
use crate::ui::icons::icon;

const BLUE: [u32; 2] = [0x1a85d4, 0x69b1ff];
const GREEN: [u32; 2] = [0x199f43, 0x5ecc71];
const ORANGE: [u32; 2] = [0xd47628, 0xffa359];
const YELLOW: [u32; 2] = [0xd4a20c, 0xe1b645];

pub fn file_glyph(name: &str, cx: &App) -> AnyElement {
    let look = look(cx);
    let color = |[light, dark]: [u32; 2]| Hsla::from(rgb(if look.dark { dark } else { light }));
    let extension = name.rsplit('.').next().unwrap_or(name).to_lowercase();
    let letters = |letters: &'static str, tone: [u32; 2], size: f32, ground: bool| {
        let tone = color(tone);
        // The web asks for bold, a weight its theme does not have.
        text(div(), 400, size, size)
            .flex()
            .flex_none()
            .size(px(14.))
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .text_color(tone)
            .when(ground, |mark| mark.bg(fade(tone, 0.2)))
            .child(letters)
            .into_any_element()
    };
    let (glyph, tone) = match extension.as_str() {
        "ts" | "tsx" => return letters("TS", BLUE, 9., true),
        "js" | "jsx" => return letters("JS", YELLOW, 9., true),
        "md" | "mdx" => return letters("M↓", GREEN, 9., false),
        "html" | "htm" => return letters("#", ORANGE, 13., true),
        "svg" => {
            let tone = color(ORANGE);
            let circle = div().absolute().left_0().top_0().size(px(10.)).rounded_full().bg(fade(tone, 0.5));
            // The square has a line of the ground around it.
            let line = div().absolute().left(px(3.)).top(px(3.)).size(px(12.)).rounded(px(3.)).bg(look.background);
            let square = div().absolute().right_0().bottom_0().size(px(10.)).rounded(px(2.)).bg(tone);
            return div().relative().flex_none().size(px(14.)).child(circle).child(line).child(square).into_any_element();
        }
        "pdf" => ("file-type", Some([0xd52c36, 0xff6762])),
        "doc" | "docx" | "odt" | "rtf" => ("file-text", Some(BLUE)),
        "xls" | "xlsx" | "ods" | "csv" | "tsv" => ("file-spreadsheet", Some(GREEN)),
        "ppt" | "pptx" | "odp" => ("presentation", Some(ORANGE)),
        "epub" => ("book-open", Some([0x693acf, 0x9d6afb])),
        "xml" => ("code-xml", Some(ORANGE)),
        "diff" | "patch" => ("diff", Some(GREEN)),
        "mp4" | "m4v" | "webm" | "mov" | "ogv" | "avi" | "mkv" => ("film", Some([0xa631be; 2])),
        _ => ("file-text", None),
    };
    icon(glyph, 14.).flex_none().text_color(tone.map_or(look.text_secondary, color)).into_any_element()
}
