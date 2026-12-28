//! Word, slide and OpenDocument files, books and workbooks (`file-package-view.tsx`, `file-package-pages.tsx`,
//! `file-package-grid.tsx`): their text page by page, or their cells.

use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::Arc;

use ade_host::file_preview::PreviewStat;
use gpui_kit::base::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, FontStyle, FontWeight, HighlightStyle, RenderImage, Role, ScrollHandle, SharedString, Subscription, Task, UnderlineStyle, Window, div, img, px};

use super::archive::{LATE, LIMIT};
use super::binary::format_bytes;
use super::columns::{self, Cells};
use super::documents::{Block, Document, Format, Medium, Page, Sheet, column_name};
use super::image;
use super::kind::{FULL_MAX, extension, mime};
use super::package::{self, Package};
use super::page::{Narration, Player};
use super::password::{Password, Unlock};
use super::rows::{View, rows};
use super::view::{Load, Preview, Source, failure, limited, load, waiting};
use super::zip::{Parts, Refused};
use crate::i18n::tr;
use crate::look::{fade, look, radius, text};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::markdown::lazy;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::selectable::{selectable, words};
use crate::ui::kit::tabular;

const ROW: f32 = 28.;
const COLUMN: f32 = 148.;
const GUTTER: f32 = 60.;

enum Opened {
    Loading,
    Failed(SharedString),
    Locked(Entity<Unlock>, #[allow(dead_code)] Subscription),
    Pages(Pages),
    Sheets { sheets: Rc<Vec<Sheet>>, sheet: usize, scroll: ScrollHandle },
}

enum Media {
    Image(Arc<RenderImage>, f32),
    Player(Entity<Player>),
}

struct Pages {
    format: Format,
    pages: Rc<Vec<Page>>,
    assets: HashMap<String, Arc<Vec<u8>>>,
    page: usize,
    zoom: f32,
    scroll: ScrollHandle,
    /// What the page in view shows, by its part; None while a picture is read, or when it cannot be.
    media: HashMap<String, Option<Media>>,
    narration: Option<Entity<Narration>>,
}

impl Pages {
    fn size(&self) -> f32 {
        self.zoom * if self.format == Format::Slides { 19. } else { 15. }
    }
}

fn scale(heading: Option<u8>) -> f32 {
    heading.map_or(1., |level| (1.9 - 0.18 * f32::from(level)).max(1.05))
}

/// The room over and under a block on a page with letters of `size`.
fn margin(block: &Block, size: f32) -> f32 {
    match block {
        Block::Text { heading, .. } => size * scale(*heading) * 0.55,
        Block::Table(_) => 12.,
        Block::Media { .. } => 8.,
    }
}

pub struct DocumentView {
    file: Source,
    bytes: Load<Arc<Vec<u8>>>,
    opened: Opened,
    /// The width a page gives its tables.
    room: Entity<f32>,
    _loading: Task<()>,
    _opening: Task<()>,
    _reading: Task<()>,
    _room: Subscription,
}

impl DocumentView {
    pub fn new(file: Source, window: &mut Window, cx: &mut Context<DocumentView>) -> DocumentView {
        let room = cx.new(|_| 0f32);
        let changed = cx.observe(&room, |_, _, cx| cx.notify());
        cx.on_release(|view, cx| view.forget(cx)).detach();
        let mut view = DocumentView { file, bytes: Load::new(cx), opened: Opened::Loading, room, _loading: Task::ready(()), _opening: Task::ready(()), _reading: Task::ready(()), _room: changed };
        view.start(window, cx);
        view
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<DocumentView>) {
        let handle = window.window_handle();
        let place = move |view: &mut DocumentView, read: Load<Vec<u8>>, cx: &mut Context<DocumentView>| {
            view.bytes = match read {
                Load::Ready(bytes) => Load::Ready(Arc::new(bytes)),
                Load::Failed(error) => Load::Failed(error),
                Load::Wait(line) => Load::Wait(line),
            };
            let this = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, cx| this.update(cx, |view, cx| view.open(None, window, cx)));
            });
        };
        self._loading = load(&self.file, FULL_MAX, Ok, place, cx);
    }

    fn open(&mut self, password: Option<String>, window: &mut Window, cx: &mut Context<DocumentView>) {
        let Load::Ready(bytes) = &self.bytes else { return };
        let (bytes, kind, handle) = (bytes.clone(), extension(self.file.path()), window.window_handle());
        let place = move |view: &mut DocumentView, read: Option<Result<Package, Refused>>, cx: &mut Context<DocumentView>| {
            view.forget(cx);
            view.opened = match read {
                Some(Ok(package)) => return view.show(package, cx),
                Some(Err(Refused::Error(error))) => Opened::Failed(tr(error, cx)),
                None => Opened::Failed(tr(LATE, cx)),
                Some(Err(Refused::Locked { incorrect })) => {
                    let this = cx.weak_entity();
                    cx.defer(move |cx| {
                        let _ = handle.update(cx, |_, window, cx| this.update(cx, |view, cx| view.ask(incorrect, window, cx)));
                    });
                    return;
                }
            };
        };
        self._opening = limited(LIMIT, move || package::open(&kind, &bytes, password.as_deref()), place, cx);
    }

    fn ask(&mut self, incorrect: bool, window: &mut Window, cx: &mut Context<DocumentView>) {
        let form = cx.new(|cx| Unlock::new(incorrect, window, cx));
        let entered = cx.subscribe_in(&form, window, |view: &mut DocumentView, _, Password(password): &Password, window, cx| {
            view.opened = Opened::Loading;
            view.open(Some(password.clone()), window, cx);
            cx.notify();
        });
        self.opened = Opened::Locked(form, entered);
        cx.notify();
    }

    fn show(&mut self, Package { document, assets }: Package, cx: &mut Context<DocumentView>) {
        self.opened = match document {
            Document::Sheets(sheets) => Opened::Sheets { sheets: Rc::new(sheets), sheet: 0, scroll: ScrollHandle::new() },
            Document::Pages(format, pages) => {
                Opened::Pages(Pages { format, pages: Rc::new(pages), assets: hold(assets), page: 0, zoom: 1., scroll: ScrollHandle::new(), media: HashMap::new(), narration: None })
            }
        };
        self.turn(0, cx);
    }

    /// Lets go of what the page in view shows.
    fn forget(&mut self, cx: &mut App) {
        if let Opened::Pages(pages) = &mut self.opened {
            for (_, media) in pages.media.drain() {
                if let Some(Media::Image(image, _)) = media {
                    cx.drop_image(image, None);
                }
            }
        }
    }

    /// Shows the page or the sheet at `to`, from its top.
    fn turn(&mut self, to: usize, cx: &mut Context<DocumentView>) {
        self.forget(cx);
        cx.notify();
        let pages = match &mut self.opened {
            Opened::Sheets { sheet, scroll, .. } => {
                (*sheet, *scroll) = (to, ScrollHandle::new());
                return;
            }
            Opened::Pages(pages) => pages,
            _ => return,
        };
        (pages.page, pages.scroll, pages.narration) = (to, ScrollHandle::new(), None);
        let Some(page) = pages.pages.get(to) else { return };
        let mut wanted = Vec::new();
        for block in &page.blocks {
            let Block::Media { medium, part, name } = block else { continue };
            let Some(bytes) = pages.assets.get(part).filter(|_| !pages.media.contains_key(part)) else { continue };
            if *medium == Medium::Image {
                pages.media.insert(part.clone(), None);
                wanted.push((part.clone(), bytes.clone()));
                continue;
            }
            let video = *medium == Medium::Video;
            let label = if name.is_empty() { tr(if video { "Embedded video" } else { "Embedded audio" }, cx) } else { name.clone().into() };
            let player = cx.new(|cx| Player::new(&label, mime(part), bytes.clone(), video, cx));
            cx.observe(&player, |_, _, cx| cx.notify()).detach();
            pages.media.insert(part.clone(), Some(Media::Player(player)));
        }
        let parts: Vec<&String> = page.cues.iter().map(|cue| &cue.part).collect::<BTreeSet<_>>().into_iter().collect();
        let recordings: Vec<_> = parts.iter().filter_map(|part| Some((mime(part), pages.assets.get(*part)?.clone()))).collect();
        if !parts.is_empty() && recordings.len() == parts.len() {
            let cues: Vec<_> = page.cues.iter().map(|cue| (parts.partition_point(|part| **part < cue.part), cue.start, cue.end)).collect();
            let narration = cx.new(|cx| Narration::new(recordings, &cues, cx));
            cx.observe(&narration, |_, _, cx| cx.notify()).detach();
            pages.narration = Some(narration);
        }
        let svg = cx.svg_renderer();
        let read = cx.background_spawn(async move {
            let decode = |(part, bytes): (String, Arc<Vec<u8>>)| {
                let image = image::decode(&part, bytes.to_vec(), svg.clone()).ok();
                (image::density(&part), part, image)
            };
            wanted.into_iter().map(decode).collect::<Vec<_>>()
        });
        self._reading = cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |view, cx| {
                let Opened::Pages(pages) = &mut view.opened else { return };
                for (scale, part, image) in read {
                    pages.media.insert(part, image.map(|image| Media::Image(image, scale)));
                }
                cx.notify();
            });
        });
    }

    fn zoom(&mut self, zoom: f32, cx: &mut Context<DocumentView>) {
        if let Opened::Pages(pages) = &mut self.opened {
            pages.zoom = zoom;
            cx.notify();
        }
    }

    /// The row that turns pages; `titles` are what a list offers.
    fn navigation(&self, name: &'static str, index: usize, titles: Option<Vec<String>>, total: usize, cx: &mut Context<DocumentView>) -> AnyElement {
        let lower = name.to_lowercase();
        let previous = tool("previous", "chevron-left", tr(&format!("Previous {lower}"), cx), index == 0).on_click(cx.listener(move |this, _, _, cx| this.turn(index.saturating_sub(1), cx)));
        let next = tool("next", "chevron-right", tr(&format!("Next {lower}"), cx), index + 1 >= total).on_click(cx.listener(move |this, _, _, cx| this.turn(index + 1, cx)));
        let border = fade(look(cx).border, 0.6);
        let middle = match titles {
            Some(titles) => {
                let view = cx.weak_entity();
                let select = Select::new("page", tr(name, cx), index.to_string())
                    .native()
                    .options(titles.into_iter().enumerate().map(|(index, title)| Choice::new(index.to_string(), title)))
                    .on_change(move |value, _, cx| {
                        if let Ok(to) = value.parse() {
                            let _ = view.update(cx, |view, cx| view.turn(to, cx));
                        }
                    })
                    .h(px(28.))
                    .min_h(px(28.))
                    .w_full()
                    .rounded(radius::MD)
                    .border_color(look(cx).border)
                    .bg(look(cx).surface)
                    .px(px(12.))
                    .text_size(px(12.));
                div().flex_1().min_w_0().child(select).into_any_element()
            }
            None => div().font_features(tabular()).flex_1().text_center().child(format!("{} {} of {total}", tr(name, cx), index + 1)).into_any_element(),
        };
        text(div(), 400, 12., 16.)
            .flex()
            .flex_none()
            .min_h(px(40.))
            .items_center()
            .gap(px(8.))
            .border_b_1()
            .border_color(border)
            .px(px(12.))
            .child(previous)
            .child(middle)
            .child(next)
            .into_any_element()
    }

    fn pages(&self, pages: &Pages, cx: &mut Context<DocumentView>) -> AnyElement {
        let book = pages.format == Format::Book;
        let (total, zoom) = (pages.pages.len(), pages.zoom);
        let name = match pages.format {
            Format::Book => "Chapter",
            Format::Slides => "Slide",
            Format::Document => "Page",
        };
        let titles = book.then(|| pages.pages.iter().map(|page| page.title.clone()).collect());
        let turning = (!book || total > 1).then(|| self.navigation(name, pages.page, titles, total, cx));
        let size = match &self.bytes {
            Load::Ready(bytes) => format_bytes(bytes.len() as u64),
            _ => String::new(),
        };
        let status = if book { format!("Chapter {} of {total} · {size}", pages.page + 1) } else { size };
        let border = fade(look(cx).border, 0.6);
        let label = |book_label: &'static str, other: &'static str| tr(if book { book_label } else { other }, cx);
        let (out, into, reset) = (label("Decrease reading size", "Zoom out"), label("Increase reading size", "Zoom in"), label("Reset reading size", "Reset zoom"));
        let bar = text(div(), 400, 12., 16.)
            .flex()
            .flex_none()
            .flex_wrap()
            .min_h(px(40.))
            .items_center()
            .gap(px(4.))
            .border_b_1()
            .border_color(border)
            .px(px(12.))
            .py(px(4.))
            .text_color(look(cx).text_secondary)
            .child(div().font_features(tabular()).id("status").role(Role::Status).aria_label(status.clone()).flex_1().min_w_0().child(status))
            .child(tool("out", "minus", out, zoom <= 0.5).on_click(cx.listener(move |this, _, _, cx| this.zoom(zoom - 0.25, cx))))
            .child(div().font_features(tabular()).min_w(px(40.)).text_center().child(format!("{}%", (zoom * 100.).round())))
            .child(tool("in", "plus", into, zoom >= 2.).on_click(cx.listener(move |this, _, _, cx| this.zoom(zoom + 0.25, cx))))
            .child(tool("reset", "refresh-cw", reset, zoom == 1.).on_click(cx.listener(|this, _, _, cx| this.zoom(1., cx))));
        let reading = pages.narration.as_ref().map(|narration| {
            let (playing, failed) = (narration.read(cx).playing, narration.read(cx).failed);
            let own = narration.clone();
            div()
                .flex()
                .flex_none()
                .flex_wrap()
                .min_h(px(44.))
                .items_center()
                .gap(px(8.))
                .border_b_1()
                .border_color(border)
                .px(px(12.))
                .py(px(4.))
                .child(
                    Button::new("narrate")
                        .size_of(Size::Sm)
                        .variant(Variant::Secondary)
                        .label(tr(if playing { "Pause narration" } else { "Read aloud" }, cx))
                        .on_click(move |_, _, cx| own.update(cx, |narration, cx| narration.toggle(cx))),
                )
                .children(failed.then(|| {
                    let line = tr("Could not play narration.", cx);
                    text(div(), 400, 12., 16.).id("narration-failed").role(Role::Status).aria_label(line.clone()).child(line)
                }))
                .child(narration.clone())
        });
        let content = pages.pages.get(pages.page).map(|page| self.page(pages, page, cx));
        div().id("pages").flex().flex_col().flex_1().min_h_0().min_w_0().children(turning).child(bar).children(reading).children(content).into_any_element()
    }

    fn page(&self, pages: &Pages, page: &Page, cx: &mut Context<DocumentView>) -> AnyElement {
        let slides = pages.format == Format::Slides;
        let (size, room) = (pages.size(), *self.room.read(cx));
        let ground = look(cx).surface;
        // Margins that meet are one, the larger of the two.
        let mut below = 0f32;
        let blocks: Vec<_> = page
            .blocks
            .iter()
            .enumerate()
            .map(|(index, block)| {
                let own = margin(block, size);
                let above = own.max(std::mem::replace(&mut below, own));
                let view = cx.weak_entity();
                let last = index + 1 == page.blocks.len();
                div()
                    .pt(px(above))
                    .when(last, |place| place.pb(px(own)))
                    .child(lazy(("block", index), move |window, cx| view.update(cx, |view, cx| view.block(index, window, cx)).unwrap_or_else(|_| div().into_any_element())))
            })
            .collect();
        let empty = page.blocks.is_empty().then(|| text(div(), 400, 12., 16.).text_color(look(cx).text_secondary).child(tr("No readable content on this page.", cx)));
        let view = f32::from(pages.scroll.bounds().size.height) - 24.;
        let sheet = div()
            .relative()
            .w_full()
            .max_w(px(768.))
            .mx_auto()
            .overflow_hidden()
            .rounded(radius::SM)
            .bg(ground)
            .p(px(size * 1.4))
            .text_size(px(size))
            .line_height(px(size * 1.625))
            .map(|sheet| if slides { sheet.h(px((room + size * 2.8) * 9. / 16.)) } else { sheet.min_h(px(view.max(0.))) })
            .child(columns::measured(&self.room, cx))
            .children(blocks)
            .children(empty);
        ScrollArea::plain(("page-content", pages.page), ScrollbarAxis::Vertical)
            .role(Role::Document)
            .name(page.title.clone())
            .focusable()
            .track_focus(&self.file.focus)
            .track_scroll(&pages.scroll)
            .flex_1()
            .bg(look(cx).surface_muted)
            .child(div().p(px(12.)).child(selectable("texts", sheet)))
            .into_any_element()
    }

    fn block(&self, index: usize, window: &mut Window, cx: &mut Context<DocumentView>) -> AnyElement {
        let Opened::Pages(pages) = &self.opened else { return div().into_any_element() };
        let Some((page, block)) = pages.pages.get(pages.page).and_then(|page| Some((page, page.blocks.get(index)?))) else { return div().into_any_element() };
        let (size, room) = (pages.size(), *self.room.read(cx));
        let high = f32::from(window.viewport_size().height) * 0.75;
        let read = pages.narration.as_ref().and_then(|narration| narration.read(cx).cue).and_then(|cue| page.cues.get(cue)).and_then(|cue| cue.anchor.clone());
        match block {
            Block::Text { runs, heading, anchor } => {
                let whole: String = runs.iter().map(|run| run.text.as_str()).collect();
                let mut at = 0;
                let marks: Vec<_> = runs
                    .iter()
                    .map(|run| {
                        let style = HighlightStyle {
                            font_weight: run.bold.then_some(FontWeight::BOLD),
                            font_style: run.italic.then_some(FontStyle::Italic),
                            underline: run.underline.then(|| UnderlineStyle { thickness: px(1.), color: None, wavy: false }),
                            ..HighlightStyle::default()
                        };
                        let range = at..at + run.text.len();
                        at = range.end;
                        (range, style)
                    })
                    .filter(|(range, style)| !range.is_empty() && *style != HighlightStyle::default())
                    .collect();
                let own = size * scale(*heading);
                let spoken = read.is_some() && read == *anchor;
                let lit = fade(look(cx).accent, 0.2);
                div()
                    .id(("text", index))
                    .relative()
                    .when(heading.is_some(), |line| {
                        line.role(Role::Heading).aria_level(heading.unwrap_or(1) as usize).aria_label(whole.clone()).font_weight(FontWeight(650.)).text_size(px(own)).line_height(px(own * 1.28))
                    })
                    .when(spoken, |line| line.bg(lit).data("narrating", true).child(in_view(&pages.scroll)))
                    .child(words(whole, "\n\n").styled(|text| text.with_highlights(marks)).map(|words| if heading.is_some() { words } else { words.said() }))
                    .into_any_element()
            }
            Block::Table(table) => {
                let look =
                    Cells { size: size * 0.9, line: size * 0.9 * 1.625, least: 17., most: f32::INFINITY, pad: (8., 4.), head_pad: 4., boxed: true, border: look(cx).border, head: None, stripe: None };
                let table = columns::table(Rc::new(table.clone()), None, look, room, window);
                ScrollArea::plain(("table", index), ScrollbarAxis::Horizontal).child(table).into_any_element()
            }
            Block::Media { part, name, .. } => match pages.media.get(part) {
                Some(Some(Media::Image(image, scale))) => {
                    let natural = image.size(0);
                    let (wide, tall) = (natural.width.0 as f32 / scale, natural.height.0 as f32 / scale);
                    let fit = (room / wide).min(high / tall).min(1.);
                    div().id(("image", index)).role(Role::Image).aria_label(name.clone()).w(px(wide * fit)).h(px(tall * fit)).child(img(image.clone()).size_full()).into_any_element()
                }
                Some(Some(Media::Player(player))) => {
                    let (wide, tall) = player.read(cx).room(room, high);
                    div().id(("player", index)).w(px(wide)).h(px(tall)).child(player.clone()).into_any_element()
                }
                _ => div().into_any_element(),
            },
        }
    }

    fn sheets(&self, sheets: &Rc<Vec<Sheet>>, sheet: usize, scroll: &ScrollHandle, cx: &mut Context<DocumentView>) -> AnyElement {
        let titles = sheets.iter().map(|sheet| sheet.name.clone()).collect();
        let turning = self.navigation("Sheet", sheet, Some(titles), sheets.len(), cx);
        let Some(own) = sheets.get(sheet) else { return turning };
        let count = own.rows.len().max(1);
        let columns = own.rows.iter().map(|row| row.len()).max().unwrap_or_default().max(1);
        let look = look(cx);
        let (raised, border, line, secondary, over) = (look.surface_raised, look.border, look.border_subtle, look.text_secondary, look.surface_muted);
        // The columns in view, with three beside them as the web keeps.
        let seen = move |view: &View| {
            let first = ((view.left / COLUMN) as usize).saturating_sub(3).min(columns - 1);
            let last = (((view.left + view.width - GUTTER) / COLUMN).ceil().max(0.) as usize + 3).min(columns);
            first..last.max(first + 1)
        };
        let label = move |view: &View, words: Option<String>| {
            div()
                .id("number")
                .role(if words.is_some() { Role::RowHeader } else { Role::ColumnHeader })
                .font_features(tabular())
                .absolute()
                .top_0()
                .left(px(view.left))
                .flex()
                .items_center()
                .justify_center()
                .w(px(GUTTER))
                .h(px(ROW))
                .border_r_1()
                .border_b_1()
                .border_color(border)
                .bg(raised)
                .text_color(secondary)
                .children(words)
        };
        let header = move |view: &View, _: &mut Window, _: &mut App| {
            let names = seen(view).map(|column| {
                div()
                    .id(("head", column))
                    .role(Role::ColumnHeader)
                    .absolute()
                    .top_0()
                    .left(px(GUTTER + column as f32 * COLUMN))
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(COLUMN))
                    .h(px(ROW))
                    .border_r_1()
                    .border_b_1()
                    .border_color(border)
                    .child(column_name(column))
            });
            div().id("head").role(Role::Row).aria_row_index(1).relative().size_full().bg(raised).text_color(secondary).children(names).child(label(view, None)).into_any_element()
        };
        let sheets = sheets.clone();
        let build = move |view: &View, _: &mut Window, _: &mut App| {
            let rows = &sheets[sheet].rows;
            view.rows
                .clone()
                .map(|index| {
                    let columns = seen(view);
                    let first = columns.start;
                    let cells = columns.map(|column| {
                        let value = rows.get(index).and_then(|row| row.get(column)).cloned().unwrap_or_default();
                        let cell = div()
                            .id(("cell", column))
                            .role(Role::Cell)
                            .aria_column_index(column + 2)
                            .aria_label(value.clone())
                            .absolute()
                            .top_0()
                            .left(px(GUTTER + column as f32 * COLUMN))
                            .w(px(COLUMN))
                            .h(px(ROW))
                            .border_r_1()
                            .border_b_1()
                            .border_color(line)
                            .px(px(8.))
                            .truncate()
                            .line_height(px(28.))
                            .child(words(value.replace('\n', " "), if column == first { "" } else { "\t" }));
                        if value.is_empty() { cell.into_any_element() } else { crate::ui::kit::tooltip::title(cell, SharedString::from(value)).into_any_element() }
                    });
                    div()
                        .id(("row", index))
                        .role(Role::Row)
                        .aria_row_index(index + 2)
                        .relative()
                        .size_full()
                        .hover(move |style| style.bg(over))
                        .children(cells)
                        .child(label(view, Some((index + 1).to_string())))
                        .into_any_element()
                })
                .collect()
        };
        let list = rows("rows", count, ROW, build).wide(GUTTER + columns as f32 * COLUMN).header(header);
        let area = ScrollArea::plain("sheet", ScrollbarAxis::Both)
            .role(Role::Table)
            .name(own.name.clone())
            .cells(count + 1, columns + 1)
            .focusable()
            .track_focus(&self.file.focus)
            .track_scroll(scroll)
            .flex_1()
            .child(selectable("texts", list));
        div().id("sheets").flex().flex_col().flex_1().min_h_0().min_w_0().child(turning).child(text(area, 400, 12., 16.)).into_any_element()
    }
}

fn hold(assets: Parts) -> HashMap<String, Arc<Vec<u8>>> {
    assets.into_iter().map(|(name, bytes)| (name, Arc::new(bytes))).collect()
}

/// Scrolls so that the element it stands in is in view, once for each time it appears.
fn in_view(scroll: &ScrollHandle) -> impl IntoElement + use<> {
    let scroll = scroll.clone();
    gpui_kit::canvas(
        move |bounds, window, cx| {
            let first = window.use_keyed_state("in-view", cx, |_, _| true);
            if !first.update(cx, |first, _| std::mem::take(first)) {
                return;
            }
            let (view, mut offset) = (scroll.bounds(), scroll.offset());
            let off = if bounds.top() < view.top() { bounds.top() - view.top() } else { (bounds.bottom() - view.bottom()).max(px(0.)) };
            if off != px(0.) {
                offset.y -= off;
                window.on_next_frame(move |window, _| {
                    scroll.set_offset(offset);
                    window.refresh();
                });
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0()
}

/// A button of the rows over a document, 28 px wide.
pub fn tool(id: &'static str, glyph: &'static str, label: SharedString, disabled: bool) -> Button {
    Button::new(id).size_of(Size::Sm).variant(Variant::Ghost).size(px(28.)).min_h(px(28.)).flex_none().rounded(radius::LG).p_0().name(label.clone()).title(label).disabled(disabled).icon(glyph, 14.)
}

impl Preview for DocumentView {
    fn reload(&mut self, stat: Rc<PreviewStat>, window: &mut Window, cx: &mut Context<DocumentView>) {
        self.file.stat = stat;
        self.start(window, cx);
    }
}

impl Render for DocumentView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<DocumentView>) -> impl IntoElement {
        let shows = matches!((&self.bytes, &self.opened), (Load::Ready(_), Opened::Pages(_) | Opened::Sheets { .. }));
        let content = match (self.bytes.show(cx), &self.opened) {
            (Err(note), _) => note,
            (_, Opened::Loading) => waiting(tr("Opening document…", cx), cx),
            (_, Opened::Failed(error)) => failure(error.clone(), cx),
            (_, Opened::Locked(form, _)) => form.clone().into_any_element(),
            (_, Opened::Pages(pages)) => self.pages(pages, cx),
            (_, Opened::Sheets { sheets, sheet, scroll }) => self.sheets(sheets, *sheet, scroll, cx),
        };
        div().id("document").key_context("Preview").when(!shows, |frame| frame.track_focus(&self.file.focus)).flex().flex_col().size_full().child(content)
    }
}
