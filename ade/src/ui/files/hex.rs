//! Any other binary as a hex dump, sixteen bytes a row, read a page at a time as it scrolls into view (`HexViewer`).

use std::ops::Range;
use std::rc::Rc;

use ade_host::file_preview::{PreviewStat, preview_read};
use gpui_kit::base::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{Context, ScrollHandle, SharedString, Task, Window, div, px};

use super::binary::{format_bytes, hex_row};
use super::rows::{View, rows, words};
use super::view::{Preview, Source, failure, strip};
use crate::look::{mono_family, text};
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::selectable::selectable;

const PAGE: u64 = 64 << 10;
const ROW: f32 = 18.;
/// The web's longest track over the height of a row.
const MOST: u64 = 30_000_000 / 18;

pub struct HexView {
    file: Source,
    /// The pages asked for, and their bytes once they are there.
    pages: Range<u64>,
    bytes: Option<Rc<Vec<u8>>>,
    error: Option<SharedString>,
    scroll: ScrollHandle,
    _reading: Task<()>,
}

impl HexView {
    pub fn new(file: Source, _: &mut Context<HexView>) -> HexView {
        HexView { file, pages: 0..0, bytes: None, error: None, scroll: ScrollHandle::new(), _reading: Task::ready(()) }
    }

    /// Reads the pages of the rows in view, unless they are here. What another read brings later is dropped with it.
    fn want(&mut self, seen: Range<usize>, cx: &mut Context<HexView>) {
        let pages = seen.start as u64 * 16 / PAGE..(seen.end.saturating_sub(1)) as u64 * 16 / PAGE + 1;
        if pages == self.pages {
            return;
        }
        (self.pages, self.bytes, self.error) = (pages.clone(), None, None);
        let (id, path) = (self.file.session.clone(), self.file.path().to_string());
        let reading = crate::host::call(move |app| async move { preview_read(app.state(), id, path, pages.start * PAGE, ((pages.end - pages.start) * PAGE) as u32).await }, cx);
        self._reading = cx.spawn(async move |this, cx| {
            let read = reading.await;
            let _ = this.update(cx, |view, cx| {
                match read {
                    Ok(bytes) => view.bytes = Some(Rc::new(bytes)),
                    Err(error) => view.error = Some(error.into()),
                }
                cx.notify();
            });
        });
        cx.notify();
    }
}

impl Preview for HexView {
    fn reload(&mut self, stat: Rc<PreviewStat>, _: &mut Window, cx: &mut Context<HexView>) {
        self.file.stat = stat;
        self.pages = 0..0;
        cx.notify();
    }
}

impl Render for HexView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<HexView>) -> impl IntoElement {
        let size = self.file.stat.size;
        let count = size.div_ceil(16).min(MOST);
        let cut = if count * 16 < size { format!(" · showing the first {}", format_bytes(count * 16)) } else { String::new() };
        let (bytes, base, this) = (self.bytes.clone(), self.pages.start * PAGE, cx.weak_entity());
        let build = move |view: &View, window: &mut Window, _: &mut gpui_kit::App| {
            let seen = view.rows.clone();
            // A view may not change while it draws.
            window.on_next_frame(move |_, cx| {
                let _ = this.update(cx, |view, cx| view.want(seen, cx));
            });
            let line = |row: usize| {
                let bytes = bytes.as_ref()?;
                let row = (row as u64 * 16).checked_sub(base)? as usize / 16;
                (row * 16 < bytes.len()).then(|| hex_row(bytes, row, base))
            };
            view.rows.clone().map(|row| div().id(row).data("row", row).px(px(12.)).whitespace_nowrap().child(words(line(row).unwrap_or_default(), "").said()).into_any_element()).collect()
        };
        let list = ScrollArea::plain("bytes", ScrollbarAxis::Both)
            .role(gpui_kit::Role::Document)
            .name(format!("Bytes of {}", self.file.path()))
            .focusable()
            .track_focus(&self.file.focus)
            .track_scroll(&self.scroll)
            .flex_1()
            .child(selectable("words", rows("rows", count as usize, ROW, build).wide(620.)));
        div()
            .id("hex")
            .data("file-preview", "hex")
            .key_context("Preview")
            .flex()
            .flex_col()
            .size_full()
            .child(strip(format!("Binary file · {}{cut}", format_bytes(size)), false, cx))
            .children(self.error.clone().map(|error| failure(error, cx)))
            .child(text(list, 400, 12., ROW).font_family(mono_family(cx)))
    }
}
