//! What an archive holds, folder by folder (`file-archive.tsx`): ZIP files, whose directory is read from their end alone,
//! and disk images (`file-disk-view.tsx`). An entry opens over the list, which keeps its place under it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ade_host::file_preview::{PreviewStat, preview_read};
use ade_host::shell::task;
use gpui_kit::base::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, FocusHandle, KeyDownEvent, RenderImage, Role, ScrollHandle, SharedString, Subscription, Task, TextRun, Window, div, px};

use super::binary::{self, Entry, Modified, Row, count, hex_row, preview_size};
use super::hex::HexView;
use super::kind::{FULL_MAX, Kind, extension, kind};
use super::password::{Password, Unlock};
use super::rows::{self, Unseen, View, rows};
use super::view::{Load, Preview, Source, failure, limited, waiting};
use super::{disk, image, package, zip};
use crate::i18n::{day, tr};
use crate::look::{look, mono_family, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::selectable::{selectable, words};
use crate::ui::kit::{focus_ring, focus_visible, tabular, tooltip};

/// The end of a ZIP its directory is read from: the end record and, for most archives, all of the directory.
const TAIL: u64 = 8 << 20;
const ROW: f32 = 33.;
const LINE: f32 = 18.;
/// The most text of an entry that is shown as such.
const TEXT_MAX: usize = 4 << 20;
/// How long one opening may take: a document or an entry, and a disk image.
pub const LIMIT: Duration = Duration::from_secs(15);
const DISK_LIMIT: Duration = Duration::from_secs(20);
pub const LATE: &str = "Could not preview this file within the document limits. Open it in another app.";
const DISK_LATE: &str = "The disk image took too long to open.";

/// The content of an entry.
pub enum Shown {
    Image(Arc<RenderImage>),
    /// What stands in the place of a picture nobody can read.
    Broken(Box<Shown>),
    Text {
        text: Arc<str>,
        lines: Vec<Range<usize>>,
    },
    Bytes(Arc<Vec<u8>>),
}

impl Shown {
    pub fn read(name: &str, bytes: Vec<u8>, svg: gpui_kit::SvgRenderer) -> Shown {
        if kind(name) == Kind::Image {
            return match image::decode(name, bytes.clone(), svg) {
                Ok(image) => Shown::Image(image),
                Err(_) => Shown::Broken(Box::new(Shown::plain(bytes))),
            };
        }
        Shown::plain(bytes)
    }

    fn plain(bytes: Vec<u8>) -> Shown {
        if bytes.len() > TEXT_MAX || bytes.contains(&0) {
            return Shown::Bytes(Arc::new(bytes));
        }
        match String::from_utf8(bytes) {
            Ok(text) => {
                let mut lines = Vec::new();
                let mut at = 0;
                for line in text.split('\n') {
                    lines.push(at..at + line.strip_suffix('\r').unwrap_or(line).len());
                    at += line.len() + 1;
                }
                Shown::Text { text: text.into(), lines }
            }
            Err(error) => Shown::Bytes(Arc::new(error.into_bytes())),
        }
    }

    pub fn view(&self, name: &str, scroll: &ScrollHandle, focus: &FocusHandle, window: &mut Window, cx: &App) -> AnyElement {
        type Line = Rc<dyn Fn(usize) -> String>;
        let (count, line, wide): (usize, Line, String) = match self {
            Shown::Image(image) => return image::picture(name, image, image::density(name), cx),
            Shown::Broken(instead) => {
                let instead = instead.view(name, scroll, focus, window, cx);
                return div().flex().flex_col().flex_1().min_h_0().child(failure(tr(image::BROKEN, cx), cx)).child(instead).into_any_element();
            }
            Shown::Text { text, lines } => {
                let wide = lines.iter().max_by_key(|line| line.len()).map(|line| text[line.clone()].to_string()).unwrap_or_default();
                let (text, lines) = (text.clone(), lines.clone());
                (lines.len(), Rc::new(move |row| text[lines[row].clone()].replace('\t', "        ")), wide)
            }
            Shown::Bytes(bytes) => {
                let bytes = bytes.clone();
                (bytes.len().div_ceil(16), Rc::new(move |row| hex_row(&bytes, row, 0)), "0".repeat(80))
            }
        };
        let font = gpui_kit::font(mono_family(cx));
        let run = TextRun { len: wide.len(), font, color: look(cx).foreground, background_color: None, underline: None, strikethrough: None };
        let letter = f32::from(window.text_system().shape_line("0".into(), px(12.), &[TextRun { len: 1, ..run.clone() }], None).width);
        // The longest line is only looked for by its bytes, so the width of a line of other letters is a guess.
        let wide = if wide.len() > 4000 { letter * wide.chars().count() as f32 } else { f32::from(window.text_system().shape_line(wide.into(), px(12.), &[run], None).width) };
        let shown = line.clone();
        let build =
            move |view: &View, _: &mut Window, _: &mut App| view.rows.clone().map(|row| div().id(row).px(px(12.)).whitespace_nowrap().child(words(shown(row), "").said()).into_any_element()).collect();
        let list = rows("rows", count, LINE, build).wide(wide + 24.).copied(Unseen { text: line, columns: Some((12., letter)) });
        let area = ScrollArea::plain("entry", ScrollbarAxis::Both)
            .role(Role::Document)
            .name(name.to_string())
            .focusable()
            .track_focus(focus)
            .track_scroll(scroll)
            .flex_1()
            .child(div().py(px(12.)).child(selectable("words", list)));
        text(area, 400, 12., LINE).font_family(mono_family(cx)).into_any_element()
    }
}

/// Where the entries come from.
#[derive(Clone)]
enum Origin {
    Zip { encrypted: bool },
    Disk(Arc<disk::Image>),
}

struct Listing {
    entries: Vec<Entry>,
    /// The name of a disk image's volume.
    volume: Option<String>,
    origin: Origin,
}

enum Opened {
    Loading(&'static str),
    Failed(SharedString),
    Locked(Entity<Unlock>, #[allow(dead_code)] Subscription),
    Shown(Shown),
}

type Buttons = Rc<RefCell<HashMap<usize, FocusHandle>>>;

/// The keyboard's place in the row at `index`, which need not be drawn yet.
fn button(buttons: &Buttons, index: usize, cx: &App) -> FocusHandle {
    buttons.borrow_mut().entry(index).or_insert_with(|| cx.focus_handle().tab_stop(true)).clone()
}

pub struct ArchiveView {
    file: Source,
    listing: Load<Listing>,
    folder: String,
    /// What the folder holds.
    shown: Rc<Vec<Row>>,
    /// The row the entry was opened from: `back` returns the keyboard to it.
    row: usize,
    /// The buttons of the rows, those in view and the one that has the keyboard.
    buttons: Buttons,
    scroll: ScrollHandle,
    /// The entry over the list, with its content.
    entry: Option<(String, Opened)>,
    entry_scroll: ScrollHandle,
    entry_focus: FocusHandle,
    back: FocusHandle,
    /// The bytes of the file instead of its entries: asked for, or because it is no archive.
    hex: Option<Entity<HexView>>,
    stop: Arc<AtomicBool>,
    _loading: Task<()>,
    _opening: Task<()>,
}

fn is_disk(file: &Source) -> bool {
    extension(file.path()) == "dmg"
}

impl ArchiveView {
    pub fn new(file: Source, cx: &mut Context<ArchiveView>) -> ArchiveView {
        cx.on_release(|view, cx| {
            view.stop.store(true, Ordering::Relaxed);
            view.forget(cx);
        })
        .detach();
        let mut view = ArchiveView {
            file,
            listing: Load::new(cx),
            folder: String::new(),
            shown: Rc::default(),
            row: 0,
            buttons: Rc::default(),
            scroll: ScrollHandle::new(),
            entry: None,
            entry_scroll: ScrollHandle::new(),
            entry_focus: cx.focus_handle(),
            back: cx.focus_handle(),
            hex: None,
            stop: Arc::default(),
            _loading: Task::ready(()),
            _opening: Task::ready(()),
        };
        view.start(cx);
        view
    }

    fn start(&mut self, cx: &mut Context<ArchiveView>) {
        self.stop.store(true, Ordering::Relaxed);
        self.stop = Arc::default();
        if is_disk(&self.file) { self.start_disk(cx) } else { self.start_zip(cx) }
    }

    fn start_zip(&mut self, cx: &mut Context<ArchiveView>) {
        let (id, path, size) = (self.file.session.clone(), self.file.path().to_string(), self.file.stat.size);
        let at = size.saturating_sub(TAIL);
        let reading = crate::host::call(move |app| async move { preview_read(app.state(), id, path, at, (size - at) as u32).await }, cx);
        self._loading = cx.spawn(async move |this, cx| {
            let read = match reading.await {
                Ok(tail) => Ok(cx.background_spawn(async move { binary::zip_entries(&tail) }).await),
                Err(error) => Err(error),
            };
            let _ = this.update(cx, |view, cx| {
                match read {
                    Ok(Some(entries)) => {
                        let encrypted = entries.iter().any(|entry| entry.encrypted);
                        view.list(Listing { entries, volume: None, origin: Origin::Zip { encrypted } });
                    }
                    Ok(None) => view.show_bytes(cx),
                    Err(error) => view.listing = Load::Failed(error.into()),
                }
                cx.notify();
            });
        });
    }

    fn start_disk(&mut self, cx: &mut Context<ArchiveView>) {
        if !matches!(self.listing, Load::Ready(_)) {
            self.listing = Load::Wait(tr("Opening disk image…", cx));
        }
        let (app, id, path, size) = (crate::host::app(cx), self.file.session.clone(), self.file.path().to_string(), self.file.stat.size);
        let read: disk::Read = Box::new(move |offset, length| task::block_on(preview_read(app.state(), id.clone(), path.clone(), offset, length as u32)));
        let stop = self.stop.clone();
        let place = |view: &mut ArchiveView, opened: Option<Result<disk::Image, &'static str>>, cx: &mut Context<ArchiveView>| match opened {
            Some(Ok(image)) => {
                let image = Arc::new(image);
                view.list(Listing { entries: image.entries.clone(), volume: Some(image.name.clone()), origin: Origin::Disk(image) });
            }
            Some(Err(error)) => view.listing = Load::Failed(tr(error, cx)),
            None => {
                view.stop.store(true, Ordering::Relaxed);
                view.listing = Load::Failed(tr(DISK_LATE, cx));
            }
        };
        self._loading = limited(DISK_LIMIT, move || disk::Image::open(size, read, &stop), place, cx);
    }

    fn list(&mut self, listing: Listing) {
        // A folder that is gone after a change leads back to the top.
        if !self.folder.is_empty() && binary::folder(&listing.entries, &self.folder).is_empty() {
            self.folder.clear();
        }
        self.shown = Rc::new(binary::folder(&listing.entries, &self.folder));
        self.row = self.row.min(self.shown.len().saturating_sub(1));
        self.listing = Load::Ready(listing);
    }

    fn show_bytes(&mut self, cx: &mut Context<ArchiveView>) {
        let file = self.file.clone();
        self.hex = Some(cx.new(|cx| HexView::new(file, cx)));
        cx.notify();
    }

    fn enter(&mut self, folder: String, window: &mut Window, cx: &mut Context<ArchiveView>) {
        let Load::Ready(listing) = &self.listing else { return };
        self.shown = Rc::new(binary::folder(&listing.entries, &folder));
        (self.folder, self.row) = (folder, 0);
        self.buttons = Rc::default();
        self.scroll.set_offset(gpui_kit::point(px(0.), px(0.)));
        if self.folder.is_empty() {
            self.file.focus.focus(window, cx)
        } else {
            self.back.focus(window, cx)
        }
        cx.notify();
    }

    fn ascend(&mut self, window: &mut Window, cx: &mut Context<ArchiveView>) {
        if self.entry.is_none() {
            let folder = self.folder.rsplit_once('/').map_or("", |(folder, _)| folder).to_string();
            return self.enter(folder, window, cx);
        }
        self.forget(cx);
        self._opening = Task::ready(());
        button(&self.buttons, self.row, cx).focus(window, cx);
        cx.notify();
    }

    /// Lets go of the entry over the list.
    fn forget(&mut self, cx: &mut App) {
        if let Some((_, Opened::Shown(Shown::Image(image)))) = self.entry.take() {
            cx.drop_image(image, None);
        }
    }

    fn open(&mut self, row: usize, window: &mut Window, cx: &mut Context<ArchiveView>) {
        let Some(entry) = self.shown.get(row).map(|row| row.entry.clone()).filter(|entry| entry.link.is_none()) else { return };
        self.row = row;
        if entry.folder {
            return self.enter(entry.name, window, cx);
        }
        self.forget(cx);
        self.entry_scroll = ScrollHandle::new();
        self.back.focus(window, cx);
        let origin = match &self.listing {
            Load::Ready(listing) => listing.origin.clone(),
            _ => return,
        };
        let (name, svg) = (entry.name.clone(), cx.svg_renderer());
        self.entry = Some((entry.name, Opened::Loading(if is_disk(&self.file) { "Opening file…" } else { "Loading…" })));
        cx.notify();
        match origin {
            Origin::Disk(image) => {
                self.stop.store(true, Ordering::Relaxed);
                self.stop = Arc::default();
                let stop = self.stop.clone();
                let place = |view: &mut ArchiveView, read: Option<Result<Shown, &'static str>>, cx: &mut Context<ArchiveView>| {
                    view.place(match read {
                        Some(Ok(shown)) => Opened::Shown(shown),
                        Some(Err(error)) => Opened::Failed(tr(error, cx)),
                        None => {
                            view.stop.store(true, Ordering::Relaxed);
                            Opened::Failed(tr(DISK_LATE, cx))
                        }
                    });
                };
                self._opening = limited(DISK_LIMIT, move || image.read(&name, &stop).map(|bytes| Shown::read(&name, bytes, svg)), place, cx);
            }
            Origin::Zip { .. } => {
                let (session, path, size) = (self.file.session.clone(), self.file.path().to_string(), self.file.stat.size);
                self._opening = cx.spawn_in(window, async move |this, cx| {
                    let read = if size > FULL_MAX {
                        let (size, most) = (binary::format_bytes(size), binary::format_bytes(FULL_MAX));
                        Err(format!("{path} is {size}, over the {most} this preview loads. Reveal it or open it in another app."))
                    } else {
                        super::view::read(&session, &path, size, |_, _| (), cx).await
                    };
                    let _ = this.update_in(cx, |view, window, cx| {
                        match read {
                            Ok(bytes) => view.unpack(Arc::new(bytes), None, window, cx),
                            Err(error) => view.place(Opened::Failed(error.into())),
                        }
                        cx.notify();
                    });
                });
            }
        }
    }

    fn place(&mut self, opened: Opened) {
        if let Some((_, now)) = &mut self.entry {
            *now = opened;
        }
    }

    /// Reads the entry that is open out of the archive's `bytes`; with a password when it asked for one.
    fn unpack(&mut self, bytes: Arc<Vec<u8>>, password: Option<String>, window: &mut Window, cx: &mut Context<ArchiveView>) {
        let Some(name) = self.entry.as_ref().map(|(name, _)| name.clone()) else { return };
        let (svg, kept, handle) = (cx.svg_renderer(), bytes.clone(), window.window_handle());
        let work = move || package::entry(&bytes, &name, password.as_deref()).map(|bytes| Shown::read(&name, bytes, svg));
        let place = move |view: &mut ArchiveView, read: Option<Result<Shown, zip::Refused>>, cx: &mut Context<ArchiveView>| match read {
            Some(Ok(shown)) => view.place(Opened::Shown(shown)),
            Some(Err(zip::Refused::Error(error))) => view.place(Opened::Failed(tr(error, cx))),
            Some(Err(zip::Refused::Locked { incorrect })) => {
                let this = cx.weak_entity();
                cx.defer(move |cx| {
                    let _ = handle.update(cx, |_, window, cx| this.update(cx, |view, cx| view.ask(incorrect, kept, window, cx)));
                });
            }
            None => view.place(Opened::Failed(tr(LATE, cx))),
        };
        self._opening = limited(LIMIT, work, place, cx);
    }

    fn ask(&mut self, incorrect: bool, bytes: Arc<Vec<u8>>, window: &mut Window, cx: &mut Context<ArchiveView>) {
        let form = cx.new(|cx| Unlock::new(incorrect, window, cx));
        let entered = cx.subscribe_in(&form, window, move |view: &mut ArchiveView, _, Password(password): &Password, window, cx| {
            view.unpack(bytes.clone(), Some(password.clone()), window, cx);
            view.place(Opened::Loading("Loading…"));
            cx.notify();
        });
        self.place(Opened::Locked(form, entered));
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<ArchiveView>) {
        let keys = &event.keystroke;
        if keys.modifiers.alt || keys.modifiers.platform || keys.modifiers.control || self.entry.is_some() {
            return;
        }
        if keys.key == "backspace" && !self.folder.is_empty() {
            cx.stop_propagation();
            return self.ascend(window, cx);
        }
        let Some(at) = self.buttons.borrow().iter().find(|(_, button)| button.is_focused(window)).map(|(row, _)| *row) else { return };
        let last = self.shown.len().saturating_sub(1);
        let page = ((f32::from(self.scroll.bounds().size.height) / ROW) as usize).max(1);
        let (to, forward) = match keys.key.as_str() {
            "up" => (at.saturating_sub(1), false),
            "down" => ((at + 1).min(last), true),
            "home" => (0, true),
            "end" => (last, false),
            "pageup" => (at.saturating_sub(page), false),
            "pagedown" => ((at + page).min(last), true),
            _ => return,
        };
        cx.stop_propagation();
        if let Some(row) = reach(&self.shown, to, forward) {
            button(&self.buttons, row, cx).focus(window, cx);
            rows::show(&self.scroll, ROW, row);
            cx.notify();
        }
    }

    fn head(&self, listing: &Listing, window: &mut Window, cx: &mut Context<ArchiveView>) -> AnyElement {
        let root = self.entry.is_none();
        let current = match &self.entry {
            Some((name, _)) => name.clone(),
            None if !self.folder.is_empty() => format!("{}/", self.folder),
            None => listing.volume.clone().filter(|name| !name.is_empty()).unwrap_or_else(|| tr("Archive contents", cx).to_string()),
        };
        let encrypted = matches!(listing.origin, Origin::Zip { encrypted: true });
        let entries = listing.entries.len();
        let line = format!("{} {} · {}", count(entries as u64), if entries == 1 { "entry" } else { "entries" }, preview_size(self.file.stat.size));
        let ring = focus_visible(&self.back, window).then(|| focus_ring(radius::MD, 0., 1., cx));
        let look = look(cx);
        let over = look.surface_muted;
        let off = root && self.folder.is_empty();
        text(div(), 400, 12., 16.)
            .flex()
            .flex_none()
            .h(px(40.))
            .items_center()
            .gap(px(8.))
            .border_b_1()
            .border_color(look.border_subtle)
            .px(px(12.))
            .child(
                gpui_kit::base::Button::new("back")
                    .track_focus(&self.back)
                    .accessibility_label(tr(if root { "Parent folder" } else { "Back to archive" }, cx))
                    .disabled(off)
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(24.))
                    .rounded(radius::MD)
                    .when(off, |button| button.opacity(0.4))
                    .when(!off, |button| button.hover(move |style| style.bg(over)))
                    .on_click(cx.listener(|this, _, window, cx| this.ascend(window, cx)))
                    .child(icon("chevron-left", 14.))
                    .children(ring),
            )
            .child(tooltip::title(div().id("current").flex_1().min_w_0().truncate().child(current.clone()), SharedString::from(current)))
            .child(
                div().id("size").aria_label(if encrypted { format!("{line}, {}", tr("Password-protected entries", cx)) } else { line.clone() }).flex_none().text_color(look.text_secondary).child(line),
            )
            .child(bytes_button(cx.listener(|this, _, _, cx| this.show_bytes(cx)), cx))
            .into_any_element()
    }

    fn rows(&self, cx: &mut Context<ArchiveView>) -> AnyElement {
        let look = look(cx);
        let (secondary, border) = (look.text_secondary, look.border_subtle);
        let name = text(div(), 400, 12., 16.).flex().flex_none().h(px(32.)).items_center().bg(look.background).text_color(secondary).child(div().flex_1().px(px(12.)).child(tr("Name", cx)));
        let head = name.child(div().flex_none().w(px(80.)).px(px(12.)).text_right().child(tr("Size", cx))).child(div().flex_none().w(px(112.)).px(px(12.)).text_right().child(tr("Modified", cx)));
        let (shown, buttons, this) = (self.shown.clone(), self.buttons.clone(), cx.weak_entity());
        let build = move |view: &View, window: &mut Window, cx: &mut App| {
            buttons.borrow_mut().retain(|row, button| view.rows.contains(row) || button.is_focused(window));
            view.rows.clone().map(|index| row(&shown[index], index, &button(&buttons, index, cx), this.clone(), (secondary, border), window, cx)).collect()
        };
        let list = rows("rows", self.shown.len(), ROW, build);
        let empty = self.shown.is_empty().then(|| div().p(px(24.)).text_color(secondary).child(tr("This folder is empty.", cx)));
        let area = ScrollArea::plain("entries", ScrollbarAxis::Vertical)
            .name(format!("Entries of {}", self.file.path()))
            .role(Role::Table)
            .track_focus(&self.file.focus)
            .track_scroll(&self.scroll)
            .flex_1()
            .child(list)
            .children(empty);
        div()
            .id("list")
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .on_key_down(cx.listener(|this, event, window, cx| this.key(event, window, cx)))
            .child(head)
            .child(text(area, 400, 12., 16.))
            .into_any_element()
    }
}

/// The nearest row from `to` on that can be opened; links cannot.
fn reach(rows: &[Row], to: usize, forward: bool) -> Option<usize> {
    let opens = |row: &usize| rows.get(*row).is_some_and(|row| row.entry.link.is_none());
    if forward { (to..rows.len()).find(opens) } else { (0..=to).rev().find(opens) }
}

/// "01", the button that shows the bytes of the file.
pub fn bytes_button(click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static, cx: &App) -> AnyElement {
    let look = look(cx);
    let over = look.surface_muted;
    let button = gpui_kit::base::Button::new("bytes")
        .accessibility_label(tr("Show bytes", cx))
        .flex_none()
        .rounded(radius::MD)
        .px(px(6.))
        .py(px(2.))
        .font_family(mono_family(cx))
        .text_color(look.text_secondary)
        .hover(move |style| style.bg(over))
        .on_click(click)
        .child("01");
    tooltip::title(button, tr("Show bytes", cx)).into_any_element()
}

fn date(modified: Option<Modified>, cx: &App) -> String {
    let date = match modified {
        Some(Modified::Wall(year, month, day)) => jiff::civil::Date::new(year, month, day).ok(),
        Some(Modified::At(seconds)) => jiff::Timestamp::from_second(seconds).ok().map(|at| at.to_zoned(jiff::tz::TimeZone::system()).date()),
        None => None,
    };
    date.map_or_else(|| "-".to_string(), |date| day(date, cx))
}

fn row(row: &Row, index: usize, button: &FocusHandle, view: gpui_kit::WeakEntity<ArchiveView>, (secondary, border): (gpui_kit::Hsla, gpui_kit::Hsla), window: &Window, cx: &App) -> AnyElement {
    let look = look(cx);
    let (over, primary) = (look.surface_muted, look.accent);
    let entry = &row.entry;
    let glyph = icon(if entry.folder { "folder" } else { "file-text" }, 16.).text_color(secondary);
    let title = match &entry.link {
        Some(link) => format!("{} → {link}", row.label),
        None => entry.name.clone(),
    };
    let label = if entry.link.is_some() { title.clone() } else { row.label.clone() };
    let name = div()
        .id("open")
        .relative()
        .flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .gap(px(8.))
        .px(px(12.))
        .py(px(8.))
        .child(glyph)
        .child(div().truncate().child(label))
        .children(entry.encrypted.then(|| div().flex_none().text_color(secondary).child(tr("Encrypted", cx))))
        .children(focus_visible(button, window).then(|| focus_ring(radius::SM, 0., -2., cx)));
    let name = if entry.link.is_none() {
        name.role(Role::Button).track_focus(button).aria_label(format!("{} {}", tr("Open", cx), entry.name)).cursor_default().hover(move |style| style.text_color(primary)).on_click(
            move |_, window, cx| {
                let _ = view.update(cx, |view, cx| view.open(index, window, cx));
            },
        )
    } else {
        name
    };
    div()
        .id(index)
        .role(Role::Row)
        .aria_row_index(index + 2)
        .flex()
        .w_full()
        .h(px(ROW))
        .items_center()
        .border_b_1()
        .border_color(border)
        .hover(move |style| style.bg(over))
        .child(tooltip::title(name, SharedString::from(title)))
        .child(div().font_features(tabular()).flex_none().w(px(80.)).px(px(12.)).text_right().whitespace_nowrap().text_color(secondary).child(preview_size(entry.size)))
        .child(div().flex_none().w(px(112.)).px(px(12.)).text_right().whitespace_nowrap().text_color(secondary).child(date(entry.modified, cx)))
        .into_any_element()
}

impl Preview for ArchiveView {
    fn reload(&mut self, stat: Rc<PreviewStat>, window: &mut Window, cx: &mut Context<ArchiveView>) {
        self.file.stat = stat.clone();
        if let Some(hex) = &self.hex {
            hex.update(cx, |hex, cx| hex.reload(stat, window, cx));
        }
        self.start(cx);
    }
}

impl Render for ArchiveView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<ArchiveView>) -> impl IntoElement {
        if let Some(hex) = &self.hex {
            return div().size_full().child(hex.clone()).into_any_element();
        }
        let frame = div().id("archive").key_context("Preview").flex().flex_col().size_full();
        let listing = match &self.listing {
            Load::Ready(listing) => listing,
            Load::Failed(error) if is_disk(&self.file) => {
                return frame.track_focus(&self.file.focus).child(failed(error.clone(), cx.listener(|this, _, _, cx| this.show_bytes(cx)), cx)).into_any_element();
            }
            _ => {
                let note = self.listing.show(cx).err();
                return frame.track_focus(&self.file.focus).children(note).into_any_element();
            }
        };
        let head = self.head(listing, window, cx);
        let list = self.entry.is_none().then(|| self.rows(cx));
        let entry = self.entry.as_ref().map(|(name, opened)| {
            let content = match opened {
                Opened::Loading(line) => waiting(tr(line, cx), cx),
                Opened::Failed(error) => failure(error.clone(), cx),
                Opened::Locked(form, _) => form.clone().into_any_element(),
                Opened::Shown(shown) => shown.view(name, &self.entry_scroll, &self.entry_focus, window, cx),
            };
            div().absolute().inset_0().flex().flex_col().min_h_0().child(content)
        });
        frame.child(head).child(div().relative().flex_1().min_h_0().children(list).children(entry)).into_any_element()
    }
}

/// An error with the way to the bytes of the file under it.
pub fn failed(error: SharedString, click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static, cx: &App) -> AnyElement {
    let danger = look(cx).danger;
    text(div(), 400, 14., 20.)
        .p(px(16.))
        .child(div().id("failure").role(Role::Alert).aria_label(error.clone()).text_color(danger).child(error))
        .child(
            div().mt(px(8.)).flex().child(Button::new("show-bytes").variant(Variant::Ghost).p(px(4.)).min_h_0().font_weight(gpui_kit::FontWeight::NORMAL).label(tr("Show bytes", cx)).on_click(click)),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keyboard_passes_over_links() {
        let row = |link: Option<&str>| Row { label: String::new(), entry: Entry { link: link.map(str::to_string), ..Entry::default() } };
        let rows = [row(Some("a")), row(None), row(Some("b")), row(None), row(Some("c"))];
        assert_eq!([reach(&rows, 0, true), reach(&rows, 2, true), reach(&rows, 2, false), reach(&rows, 4, false)], [Some(1), Some(3), Some(1), Some(3)]);
        assert_eq!([reach(&rows, 4, true), reach(&rows, 0, false), reach(&[], 0, true)], [None; 3]);
    }

    #[gpui_kit::test]
    fn an_entry_is_a_picture_a_text_or_its_bytes(cx: &mut gpui_kit::TestAppContext) {
        let svg = cx.update(|cx| cx.svg_renderer());
        let read = |name: &str, bytes: &[u8]| Shown::read(name, bytes.to_vec(), svg.clone());
        let Shown::Text { text, lines } = read("a.txt", b"one\r\ntwo\n") else { panic!("a text") };
        assert_eq!(lines.iter().map(|line| &text[line.clone()]).collect::<Vec<_>>(), ["one", "two", ""]);
        assert!(matches!(read("a.bin", b"a\0b"), Shown::Bytes(_)));
        assert!(matches!(read("a.txt", b"\xff\xfe"), Shown::Bytes(_)));
        // A picture that does not read shows what it is made of.
        let Shown::Broken(instead) = read("a.png", b"no picture") else { panic!("a picture nobody can read") };
        assert!(matches!(*instead, Shown::Text { .. }));
    }
}
