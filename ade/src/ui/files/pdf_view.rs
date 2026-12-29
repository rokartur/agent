//! A PDF, page under page (`pdf-view.tsx`, `pdf-page.tsx`). Only the pages near the view are drawn; its links need a
//! click each, and nothing in the document runs.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use ade_host::file_preview::PreviewStat;
use gpui_kit::base::ScrollbarAxis;
use gpui_kit::component::input as kit;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClipboardItem, Context, CursorStyle, DispatchPhase, Entity, Focusable as _, Hsla, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit, PinchEvent,
    Pixels, Point, Role, ScrollEvent, ScrollHandle, SharedString, Subscription, Task, Window, base, canvas, div, fill, hsla, img, point, px, relative, rgba, white,
};

use super::download::Download;
use super::find::{Pattern, step};
use super::kind::FULL_MAX;
use super::password::{Password, Unlock};
use super::pdf::{Area, Drawn, GAP, MAX_HEIGHT, MAX_ZOOM, MIN_ZOOM, Pdf, Selection, Target, change_zoom, matching, page_width, web_link};
use super::view::{Load, Preview, Source, failure, load, waiting};
use super::zip::Refused;
use crate::i18n::{tr, tr_with};
use crate::look::{fade, look, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::input::InputState;
use crate::ui::kit::placeholder::{faint, tinted};
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::tabular;
use crate::ui::kit::tooltip::{Keys, Tooltip};

const HIT: u32 = 0xffd50066;
const SELECTED: u32 = 0x368bfa55;
/// How long the find field waits for the next letter.
const TYPED: Duration = Duration::from_millis(250);
/// The most documents whose place is remembered.
const REMEMBERED: usize = 50;

thread_local! {
    /// The page and the zoom each document was left at, the last one used at the end.
    static PLACES: RefCell<Vec<(String, usize, Option<f32>)>> = const { RefCell::new(Vec::new()) };
}

fn place_of(key: &str) -> Option<(usize, Option<f32>)> {
    PLACES.with_borrow(|places| places.iter().find(|(of, ..)| of == key).map(|(_, page, zoom)| (*page, *zoom)))
}

fn remember(key: &str, page: usize, zoom: Option<f32>) {
    PLACES.with_borrow_mut(|places| {
        places.retain(|(of, ..)| of != key);
        places.push((key.to_string(), page, zoom));
        if places.len() > REMEMBERED {
            places.remove(0);
        }
    });
}

/// Where pages of these heights start when they are `width` wide, and where the last one ends.
fn starts(ratios: &[f32], width: f32) -> Vec<f32> {
    let mut at = GAP;
    let mut starts = Vec::with_capacity(ratios.len() + 1);
    for ratio in ratios {
        starts.push(at);
        at += height(*ratio, width) + GAP;
    }
    starts.push(at);
    starts
}

/// A page too tall to draw is as tall as the tallest that is; it holds its message.
fn height(ratio: f32, width: f32) -> f32 {
    (width * ratio).clamp(32., MAX_HEIGHT)
}

/// The page at `at` px from the top.
fn page_at(starts: &[f32], at: f32) -> usize {
    starts[..starts.len() - 1].partition_point(|start| *start <= at).saturating_sub(1)
}

enum Opened {
    Loading,
    Failed(SharedString),
    Locked(Entity<Unlock>, #[allow(dead_code)] Subscription),
    Ready(Box<Reader>),
}

/// A page near the view.
#[derive(Default)]
struct Sheet {
    drawn: Option<Drawn>,
    /// The width it was drawn for, or is being drawn for.
    width: f32,
    error: Option<SharedString>,
    hits: Vec<Area>,
    drawing: Option<Task<()>>,
    finding: Option<Task<()>>,
}

/// A place on a page that stays under the pointer while the pages grow, in parts of their width.
struct Anchor {
    page: usize,
    x: f32,
    y: f32,
    screen: Point<Pixels>,
}

struct Reader {
    pdf: Arc<Pdf>,
    ratios: Rc<Vec<f32>>,
    zoom: Option<f32>,
    sheets: HashMap<usize, Sheet>,
    /// The view and the page width of the last frame: another one puts the page back where it was.
    laid: (f32, f32),
    current: usize,
    anchor: Option<Anchor>,
    /// Where a selection began, a page and a place on it, while the button is down.
    from: Option<(usize, f32, f32)>,
    /// Where the last press was, which shift selects from.
    pressed: Option<(usize, f32, f32)>,
    selection: Selection,
    text: Option<Arc<Vec<String>>>,
    query: String,
    results: Vec<usize>,
    at: Option<usize>,
    status: &'static str,
}

pub struct PdfView {
    file: Source,
    bytes: Load<Arc<Vec<u8>>>,
    opened: Opened,
    scroll: ScrollHandle,
    find: Entity<InputState>,
    finding: bool,
    download: Entity<Download>,
    _loading: Task<()>,
    _opening: Task<()>,
    _searching: Task<()>,
    _selecting: Task<()>,
    _typed: Subscription,
}

impl PdfView {
    pub fn new(file: Source, window: &mut Window, cx: &mut Context<PdfView>) -> PdfView {
        let placeholder = tr("Find in PDF", cx);
        let find = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let typed = cx.subscribe(&find, |view, find, event: &kit::InputEvent, cx| {
            if matches!(event, kit::InputEvent::Change) {
                let query = find.read(cx).value().to_string();
                view.search(query, cx);
            }
        });
        let download = cx.new(|_| Download::new(file.session.clone()));
        cx.observe(&download, |_, _, cx| cx.notify()).detach();
        cx.on_release(|view, cx| view.forget(cx)).detach();
        let mut view = PdfView {
            file,
            bytes: Load::new(cx),
            opened: Opened::Loading,
            scroll: ScrollHandle::new(),
            find,
            finding: false,
            download,
            _loading: Task::ready(()),
            _opening: Task::ready(()),
            _searching: Task::ready(()),
            _selecting: Task::ready(()),
            _typed: typed,
        };
        view.start(window, cx);
        view
    }

    fn key(&self) -> String {
        format!("{}\n{}", self.file.session, self.file.path())
    }

    fn reader(&mut self) -> Option<&mut Reader> {
        match &mut self.opened {
            Opened::Ready(reader) => Some(reader),
            _ => None,
        }
    }

    fn forget(&mut self, cx: &mut App) {
        if let Some(reader) = self.reader() {
            for (_, sheet) in reader.sheets.drain() {
                if let Some(drawn) = sheet.drawn {
                    cx.drop_image(drawn.image, None);
                }
            }
        }
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<PdfView>) {
        let handle = window.window_handle();
        let place = move |view: &mut PdfView, read: Load<Arc<Vec<u8>>>, cx: &mut Context<PdfView>| {
            view.bytes = read;
            let this = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, cx| this.update(cx, |view, cx| view.open(None, window, cx)));
            });
        };
        self._loading = load(&self.file, FULL_MAX, |bytes| Ok(Arc::new(bytes)), place, cx);
    }

    fn open(&mut self, password: Option<String>, window: &mut Window, cx: &mut Context<PdfView>) {
        let Load::Ready(bytes) = &self.bytes else { return };
        let bytes = bytes.clone();
        let opening = cx.background_spawn(async move {
            let pdf = Pdf::open(&bytes, password.as_deref())?;
            let ratios: Vec<f32> = (0..pdf.pages).map(|page| pdf.ratio(page)).collect();
            Ok((pdf, ratios))
        });
        self._opening = cx.spawn_in(window, async move |this, cx| {
            let opened = opening.await;
            let _ = this.update_in(cx, |view, window, cx| {
                view.forget(cx);
                cx.notify();
                match opened {
                    Ok((pdf, ratios)) => view.show(pdf, ratios, cx),
                    Err(Refused::Error(error)) => view.opened = Opened::Failed(tr(error, cx)),
                    Err(Refused::Locked { incorrect }) => view.ask(incorrect, window, cx),
                }
            });
        });
    }

    fn ask(&mut self, incorrect: bool, window: &mut Window, cx: &mut Context<PdfView>) {
        let form = cx.new(|cx| Unlock::new(incorrect, window, cx));
        let entered = cx.subscribe_in(&form, window, |view: &mut PdfView, _, Password(password): &Password, window, cx| {
            view.opened = Opened::Loading;
            view.open(Some(password.clone()), window, cx);
            cx.notify();
        });
        self.opened = Opened::Locked(form, entered);
    }

    fn show(&mut self, pdf: Pdf, ratios: Vec<f32>, cx: &mut Context<PdfView>) {
        let (page, zoom) = place_of(&self.key()).unwrap_or_default();
        self.opened = Opened::Ready(Box::new(Reader {
            current: page.min(pdf.pages.saturating_sub(1)),
            pdf: Arc::new(pdf),
            ratios: Rc::new(ratios),
            zoom,
            sheets: HashMap::new(),
            laid: (0., 0.),
            anchor: None,
            from: None,
            pressed: None,
            selection: Selection::default(),
            text: None,
            query: String::new(),
            results: Vec::new(),
            at: None,
            status: "",
        }));
        let query = self.find.read(cx).value().to_string();
        if self.finding && !query.is_empty() {
            self.search(query, cx);
        }
    }

    fn jump(&mut self, page: usize, cx: &mut Context<PdfView>) {
        let scroll = self.scroll.clone();
        let Some(reader) = self.reader() else { return };
        let page = page.min(reader.ratios.len().saturating_sub(1));
        let y = starts(&reader.ratios, reader.laid.1)[page] - GAP;
        scroll.set_offset(point(scroll.offset().x, px(-y)));
        cx.notify();
    }

    fn zoom(&mut self, zoom: Option<f32>, cx: &mut Context<PdfView>) {
        let scroll = self.scroll.clone();
        if let Some(reader) = self.reader() {
            reader.zoom = zoom;
            if zoom.is_none() {
                scroll.set_offset(point(px(0.), scroll.offset().y));
            }
            cx.notify();
        }
    }

    /// Zooms by `factor` around a place of the window: two fingers on the trackpad.
    fn pinch(&mut self, factor: f32, at: Point<Pixels>, cx: &mut Context<PdfView>) {
        let (offset, bounds) = (self.scroll.offset(), self.scroll.bounds());
        let Some(reader) = self.reader() else { return };
        let (view, width) = reader.laid;
        let now = reader.zoom.unwrap_or(width / reader.pdf.width);
        let next = (now * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        if width <= 0. || !next.is_finite() || page_width(view, reader.pdf.width, Some(next)) == page_width(view, reader.pdf.width, reader.zoom) {
            return;
        }
        // Several steps before a frame keep the place of the first.
        if reader.anchor.is_none() {
            let screen = at - bounds.origin;
            let starts = starts(&reader.ratios, width);
            let y = f32::from(screen.y - offset.y);
            let page = page_at(&starts, y);
            let x = f32::from(screen.x - offset.x) - ((view - width) / 2.).max(GAP);
            reader.anchor = Some(Anchor { page, x: x / width, y: (y - starts[page]) / width, screen });
        }
        reader.zoom = Some(next);
        cx.notify();
    }

    /// Looks for `query` once nothing was typed for a moment.
    fn search(&mut self, query: String, cx: &mut Context<PdfView>) {
        let Some(reader) = self.reader() else { return };
        if query == reader.query {
            return;
        }
        (reader.results, reader.at) = (Vec::new(), None);
        reader.status = if query.trim().is_empty() { "" } else { "Searching…" };
        reader.query = query.clone();
        for sheet in reader.sheets.values_mut() {
            (sheet.hits, sheet.finding) = (Vec::new(), None);
        }
        let (pdf, known) = (reader.pdf.clone(), reader.text.clone());
        let pages: Vec<usize> = reader.sheets.keys().copied().collect();
        for page in pages {
            self.mark(page, cx);
        }
        cx.notify();
        if query.trim().is_empty() {
            self._searching = Task::ready(());
            return;
        }
        self._searching = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TYPED).await;
            let found = cx
                .background_spawn(async move {
                    let text = match known {
                        Some(text) => text,
                        None => Arc::new(pdf.text()?),
                    };
                    let results = matching(&text, &query);
                    Ok::<_, &'static str>((text, results))
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                let Some(reader) = view.reader() else { return };
                cx.notify();
                match found {
                    Ok((text, results)) => {
                        let first = results.first().copied();
                        (reader.text, reader.results, reader.status, reader.at) = (Some(text), results, "", first.map(|_| 0));
                        if let Some(first) = first {
                            view.jump(first, cx);
                        }
                    }
                    Err(error) => reader.status = error,
                }
            });
        });
    }

    fn step(&mut self, forward: bool, cx: &mut Context<PdfView>) {
        let Some(reader) = self.reader() else { return };
        let Some(next) = step(reader.at, forward, reader.results.len()) else { return };
        reader.at = Some(next);
        let page = reader.results[next];
        self.jump(page, cx);
    }

    fn show_find(&mut self, window: &mut Window, cx: &mut Context<PdfView>) {
        self.finding = true;
        self.find.update(cx, |find, cx| {
            find.focus(window, cx);
            find.select_all(window, cx);
        });
        cx.notify();
    }

    fn close_find(&mut self, window: &mut Window, cx: &mut Context<PdfView>) {
        self.finding = false;
        self.find.update(cx, |find, cx| find.set_value("", window, cx));
        self.search(String::new(), cx);
        self.file.focus.focus(window, cx);
        cx.notify();
    }

    /// Finds the places of the query on a page near the view.
    fn mark(&mut self, page: usize, cx: &mut Context<PdfView>) {
        let Some(reader) = self.reader() else { return };
        let Some(pattern) = Pattern::new(&reader.query) else { return };
        let pdf = reader.pdf.clone();
        let Some(sheet) = reader.sheets.get_mut(&page) else { return };
        let hits = cx.background_spawn(async move { pdf.hits(page, &pattern) });
        sheet.finding = Some(cx.spawn(async move |this, cx| {
            let hits = hits.await;
            let _ = this.update(cx, |view, cx| {
                if let Some(sheet) = view.reader().and_then(|reader| reader.sheets.get_mut(&page)) {
                    sheet.hits = hits;
                    cx.notify();
                }
            });
        }));
    }

    fn draw(&mut self, page: usize, width: f32, scale: f32, cx: &mut Context<PdfView>) {
        let Some(reader) = self.reader() else { return };
        let pdf = reader.pdf.clone();
        let sheet = reader.sheets.entry(page).or_default();
        sheet.width = width;
        // A zoom in progress draws once it rests; the page in view meanwhile is the old one, stretched.
        let wait = sheet.drawn.is_some();
        sheet.drawing = Some(cx.spawn(async move |this, cx| {
            if wait {
                cx.background_executor().timer(Duration::from_millis(80)).await;
            }
            let drawn = cx.background_spawn(async move { pdf.draw(page, width, scale) }).await;
            let _ = this.update(cx, |view, cx| {
                let error = tr_with("Could not display page {page}. Open it in another app.", &[("page", &(page + 1))], cx);
                let Some(sheet) = view.reader().and_then(|reader| reader.sheets.get_mut(&page)) else { return };
                sheet.error = drawn.is_none().then_some(error);
                if let Some(old) = std::mem::replace(&mut sheet.drawn, drawn) {
                    cx.drop_image(old.image, None);
                }
                cx.notify();
            });
        }));
    }

    /// The page and the place on it under the pointer, the nearest one between pages.
    fn point(&self, at: Point<Pixels>) -> Option<(usize, f32, f32)> {
        let Opened::Ready(reader) = &self.opened else { return None };
        let (view, width) = reader.laid;
        let place = at - self.scroll.bounds().origin - self.scroll.offset();
        let starts = starts(&reader.ratios, width);
        let page = page_at(&starts, place.y.into());
        let y = (f32::from(place.y) - starts[page]).clamp(0., height(reader.ratios[page], width));
        Some((page, (f32::from(place.x) - ((view - width) / 2.).max(GAP)) / width, y / width))
    }

    fn select_to(&mut self, at: Point<Pixels>, cx: &mut Context<PdfView>) {
        let Some(to) = self.point(at) else { return };
        // Past an edge the pages come along.
        let (bounds, scroll) = (self.scroll.bounds(), self.scroll.clone());
        let past = (at.y - bounds.bottom()).max(px(0.)) + (at.y - bounds.top()).min(px(0.));
        if past != px(0.) {
            let offset = scroll.offset();
            scroll.set_offset(point(offset.x, (offset.y - past.clamp(px(-40.), px(40.))).clamp(-scroll.max_offset().y, px(0.))));
        }
        let Some(reader) = self.reader() else { return };
        let Some(from) = reader.from else { return };
        let pdf = reader.pdf.clone();
        self.select(move || pdf.select(from, to), cx);
        cx.notify();
    }

    /// Selects what `work` finds, away from the main thread.
    fn select(&mut self, work: impl FnOnce() -> Selection + Send + 'static, cx: &mut Context<PdfView>) {
        let selecting = cx.background_spawn(async move { work() });
        self._selecting = cx.spawn(async move |this, cx| {
            let selection = selecting.await;
            let _ = this.update(cx, |view, cx| {
                if let Some(reader) = view.reader() {
                    reader.selection = selection;
                    cx.notify();
                }
            });
        });
    }

    fn select_all(&mut self, cx: &mut Context<PdfView>) {
        let Some(reader) = self.reader() else { return };
        let (pdf, last) = (reader.pdf.clone(), reader.ratios.len() - 1);
        let end = reader.ratios[last];
        self.select(move || pdf.select((0, 0., 0.), (last, 1., end)), cx);
    }

    fn pressed(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<PdfView>) {
        let keys = &event.keystroke;
        let command = keys.modifiers.secondary(cx) && !keys.modifiers.alt && !keys.modifiers.shift;
        let own = self.file.focus.is_focused(window);
        match keys.key.as_str() {
            "f" if command => self.show_find(window, cx),
            "escape" if self.finding => self.close_find(window, cx),
            "enter" if self.finding && !command && self.find.focus_handle(cx).is_focused(window) => self.step(!keys.modifiers.shift, cx),
            "c" if command && own => {
                let Some(reader) = self.reader().filter(|reader| !reader.selection.text.is_empty()) else { return };
                let copied = reader.selection.text.clone();
                cx.write_to_clipboard(ClipboardItem::new_string(copied));
            }
            "a" if command && own => self.select_all(cx),
            _ => return,
        }
        cx.stop_propagation();
        window.prevent_default();
    }

    /// Puts the pages where they belong and sees to it that those near the view are drawn: before each frame.
    fn arrange(&mut self, view: f32, window: &mut Window, cx: &mut Context<PdfView>) -> Vec<f32> {
        let (scroll, key) = (self.scroll.clone(), self.key());
        let Some(reader) = self.reader() else { return Vec::new() };
        let width = page_width(view, reader.pdf.width, reader.zoom);
        let starts = starts(&reader.ratios, width);
        if reader.laid != (view, width) {
            let offset = match reader.anchor.take() {
                Some(anchor) => point(px(((view - width) / 2.).max(GAP) + anchor.x * width) - anchor.screen.x, px(starts[anchor.page] + anchor.y * width) - anchor.screen.y),
                None => point(-scroll.offset().x, px(starts[reader.current] - GAP)),
            };
            let most = (px((width + 2. * GAP - view).max(0.)), px(starts[starts.len() - 1]));
            scroll.set_offset(point(-offset.x.clamp(px(0.), most.0), -offset.y.clamp(px(0.), most.1)));
            reader.laid = (view, width);
        }
        let top = -f32::from(scroll.offset().y);
        reader.current = page_at(&starts, top + GAP + 0.5);
        remember(&key, reader.current, reader.zoom);
        let high = f32::from(scroll.bounds().size.height).max(f32::from(window.viewport_size().height) / 2.);
        let near = page_at(&starts, top).saturating_sub(1)..=(page_at(&starts, top + high) + 1).min(reader.ratios.len() - 1);
        let gone: Vec<usize> = reader.sheets.keys().copied().filter(|page| !near.contains(page)).collect();
        for page in gone {
            if let Some(drawn) = reader.sheets.remove(&page).and_then(|sheet| sheet.drawn) {
                cx.drop_image(drawn.image, Some(window));
            }
        }
        let scale = window.scale_factor();
        for page in near {
            let known = self.reader().and_then(|reader| reader.sheets.get(&page)).map(|sheet| sheet.width);
            if known != Some(width) {
                self.draw(page, width, scale, cx);
            }
            if known.is_none() {
                self.mark(page, cx);
            }
        }
        starts
    }

    fn sheet(&self, reader: &Reader, page: usize, top: f32, cx: &mut Context<PdfView>) -> AnyElement {
        let width = reader.laid.1;
        let high = height(reader.ratios[page], width);
        let sheet = reader.sheets.get(&page);
        let selected: Vec<Area> = reader.selection.lines.iter().filter(|(on, _)| *on == page).map(|(_, area)| *area).collect();
        let hits = sheet.map(|sheet| sheet.hits.clone()).unwrap_or_default();
        let marks = canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                for (areas, color) in [(&hits, HIT), (&selected, SELECTED)] {
                    for area in areas {
                        let corner = bounds.origin + point(px(area.x * width), px(area.y * width));
                        window.paint_quad(fill(gpui_kit::Bounds::new(corner, gpui_kit::size(px(area.width * width), px(area.height * width))), rgba(color)));
                    }
                }
            },
        )
        .absolute()
        .inset_0();
        let over: Hsla = hsla(217. / 360., 0.91, 0.6, 0.1);
        let links = sheet.and_then(|sheet| sheet.drawn.as_ref()).map(|drawn| drawn.links.as_slice()).unwrap_or_default();
        let links: Vec<_> = links
            .iter()
            .enumerate()
            .filter_map(|(index, (area, target))| {
                let (role, name, target) = match target {
                    Target::Web(raw) => {
                        let href = web_link(raw)?;
                        (Role::Link, SharedString::from(href.clone()), Target::Web(href))
                    }
                    Target::Page(to) => (Role::Button, tr_with("Go to page {page}", &[("page", &(to + 1))], cx), Target::Page(*to)),
                };
                let link = base::Button::new(("link", index))
                    .role(role)
                    .accessibility_label(name)
                    .absolute()
                    .left(px(area.x * width))
                    .top(px(area.y * width))
                    .w(px(area.width * width))
                    .h(px(area.height * width))
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |style| style.bg(over))
                    .on_click(cx.listener(move |this, _, _, cx| match &target {
                        Target::Web(href) => cx.open_url(href),
                        Target::Page(to) => this.jump(*to, cx),
                    }));
                Some(link)
            })
            .collect();
        // Nothing to see: the picture has the letters, this has the words a screen reader says.
        let lines = sheet.and_then(|sheet| sheet.drawn.as_ref()).map(|drawn| drawn.lines.as_slice()).unwrap_or_default();
        let words: Vec<_> = lines
            .iter()
            .enumerate()
            .map(|(index, (area, line))| {
                let high = (area.height * width).max(1.);
                text(div(), 400, high * 0.8, high)
                    .id(("line", index))
                    .role(Role::Label)
                    .absolute()
                    .left(px(area.x * width))
                    .top(px(area.y * width))
                    .w(px(area.width * width))
                    .h(px(high))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_color(gpui_kit::transparent_black())
                    .child(line.clone())
            })
            .collect();
        let name = SharedString::from(format!("{} {}", tr("Page", cx), page + 1));
        let error = sheet.and_then(|sheet| sheet.error.clone()).map(|error| {
            text(div(), 400, 14., 20.)
                .id("failure")
                .role(Role::Alert)
                .aria_label(error.clone())
                .absolute()
                .left_0()
                .right_0()
                .top_0()
                .bg(look(cx).surface)
                .p(px(12.))
                .text_color(look(cx).danger)
                .child(error)
        });
        div()
            .id(("page", page))
            .absolute()
            .top(px(top))
            .left(px(GAP))
            .w(px(width))
            .h(px(high))
            .overflow_hidden()
            .bg(white())
            .cursor(CursorStyle::IBeam)
            .children(
                sheet
                    .and_then(|sheet| sheet.drawn.as_ref())
                    .map(|drawn| div().id("paper").role(Role::Image).aria_label(name).absolute().inset_0().child(img(drawn.image.clone()).size_full().object_fit(ObjectFit::Fill))),
            )
            .child(marks)
            .children(words)
            .children(links)
            .children(error)
            .into_any_element()
    }

    fn bar(&self, reader: &Reader, cx: &mut Context<PdfView>) -> AnyElement {
        let (current, total, scale) = (reader.current, reader.ratios.len(), reader.laid.1 / reader.pdf.width);
        let tool = |id: &'static str, glyph: &'static str, name: &'static str, off: bool, act: Box<dyn Fn(&mut PdfView, &mut Context<PdfView>)>, cx: &mut Context<PdfView>| {
            super::document_view::tool(id, glyph, tr(name, cx), off).on_click(cx.listener(move |this, _, _, cx| act(this, cx)))
        };
        let pages = format!("{} / {total} {}", current + 1, tr(if total == 1 { "page" } else { "pages" }, cx));
        let fit = if reader.zoom.is_none() { tr("Fit width", cx) } else { format!("{}%", (scale * 100.).round()).into() };
        let path = self.file.path().to_string();
        let (saving, download) = (self.download.read(cx).saving, self.download.clone());
        let save = super::document_view::tool("save-file", "arrow-down", tr(if saving { "Preparing file…" } else { "Save file" }, cx), saving)
            .rounded(radius::CONTROL)
            .on_click(move |_, _, cx| download.update(cx, |download, cx| download.save(path.clone(), cx)));
        text(div(), 400, 12., 16.)
            .flex()
            .flex_none()
            .flex_wrap()
            .min_h(px(40.))
            .items_center()
            .gap_y(px(4.))
            .border_b_1()
            .border_color(look(cx).border)
            .p(px(4.))
            .child(div().font_features(tabular()).id("pages").role(Role::Status).aria_label(pages.clone()).mr_auto().px(px(4.)).whitespace_nowrap().child(pages))
            .child(tool("previous", "chevron-up", "Previous page", current == 0, Box::new(move |this, cx| this.jump(current.saturating_sub(1), cx)), cx))
            .child(tool("next", "chevron-down", "Next page", current + 1 >= total, Box::new(move |this, cx| this.jump(current + 1, cx)), cx))
            .child(tool("out", "minus", "Zoom out", scale <= MIN_ZOOM, Box::new(move |this, cx| this.zoom(Some(change_zoom(scale, -1.)), cx)), cx))
            .child(
                Button::new("fit")
                    .size_of(Size::Sm)
                    .variant(Variant::Ghost)
                    .h(px(24.))
                    .min_h_0()
                    .flex_none()
                    .rounded(radius::LG)
                    .px(px(7.))
                    .text_size(px(12.))
                    // The name comes after the label, which would name the button too.
                    .label(fit)
                    .name(tr("Fit width", cx))
                    .on_click(cx.listener(|this, _, _, cx| this.zoom(None, cx))),
            )
            .child(tool("in", "plus", "Zoom in", scale >= MAX_ZOOM, Box::new(move |this, cx| this.zoom(Some(change_zoom(scale, 1.)), cx)), cx))
            .child(save)
            .into_any_element()
    }

    fn field(&self, reader: &Reader, cx: &mut Context<PdfView>) -> AnyElement {
        let label = tr("Find in PDF", cx);
        let look = look(cx).clone();
        let over = look.surface_muted;
        let round = move |id: &'static str, glyph: &'static str, name: SharedString, keys: &'static str, off: bool| {
            let button = base::Button::new(id)
                .accessibility_label(name.clone())
                .disabled(off)
                .ml(px(2.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(24.))
                .rounded_full()
                .when(off, |button| button.opacity(0.5))
                .hover(move |style| style.bg(over))
                .child(icon(glyph, 16.));
            Tooltip::text(name).keys(Keys::Pressed(keys.into())).on(button)
        };
        let wrong = !matches!(reader.status, "" | "Searching…");
        let asked = !reader.query.is_empty();
        let count = if reader.status.is_empty() { SharedString::from(format!("{}/{}", reader.at.map_or(0, |at| at + 1), reader.results.len())) } else { tr(reader.status, cx) };
        let count = (asked && !wrong)
            .then(|| text(div(), 400, 12., 16.).font_features(tabular()).id("count").role(Role::Status).aria_label(count.clone()).pr(px(4.)).text_color(look.text_secondary).child(count));
        let next = asked.then(|| round("next-match", "chevron-down", tr("Next matching page", cx), "enter", reader.results.is_empty()).on_click(cx.listener(|this, _, _, cx| this.step(true, cx))));
        let input = kit::Input::new(&self.find)
            .appearance(false)
            .bordered(false)
            .focus_bordered(false)
            .role(Role::SearchInput)
            .aria_label(label.clone())
            .h(px(26.))
            .py_0()
            .pl(px(15.))
            .pr(px(6.))
            .text_size(px(14.));
        let input = tinted(input, &self.find, Some(faint(cx)));
        let field = text(div(), 400, 14., 20.)
            .id("find")
            .role(Role::Search)
            .aria_label(label)
            .flex()
            .h(px(36.))
            .min_w_0()
            .items_center()
            .rounded(radius::XL2)
            .border_1()
            .border_color(fade(look.foreground, 0.18))
            .bg(fade(look.surface_raised, 0.84))
            .pr(px(4.))
            .child(div().flex_1().min_w_0().child(input))
            .children(count)
            .children(next)
            .child(round("close-find", "close", tr("Close find", cx), "escape", false).on_click(cx.listener(|this, _, window, cx| this.close_find(window, cx))));
        let error = wrong.then(|| {
            let line = tr(reader.status, cx);
            text(div(), 400, 12., 16.).id("find-error").role(Role::Alert).aria_label(line.clone()).mt(px(4.)).rounded(radius::MD).bg(look.surface).p(px(8.)).text_color(look.danger).child(line)
        });
        div().absolute().right(px(12.)).top(px(8.)).w(px(288.)).max_w(relative(0.95)).occlude().child(field).children(error).into_any_element()
    }

    fn pages(&mut self, window: &mut Window, cx: &mut Context<PdfView>) -> AnyElement {
        let view = f32::from(self.scroll.bounds().size.width);
        let starts = if view > 0. { self.arrange(view, window, cx) } else { Vec::new() };
        if view <= 0. {
            // The first frame only measures the view.
            let this = cx.weak_entity();
            window.on_next_frame(move |_, cx| {
                let _ = this.update(cx, |_, cx| cx.notify());
            });
        }
        let Opened::Ready(reader) = &self.opened else { return div().into_any_element() };
        let content = (!starts.is_empty()).then(|| {
            let last = starts.len() - 2;
            // The last page can go to the top as well.
            let least = f32::from(self.scroll.bounds().size.height) + starts[last] - GAP;
            let mut pages: Vec<usize> = reader.sheets.keys().copied().collect();
            pages.sort_unstable();
            div()
                .relative()
                .flex_none()
                .mx_auto()
                .w(px(reader.laid.1 + 2. * GAP))
                .h(px(starts[last + 1].max(least)))
                .children(pages.into_iter().map(|page| self.sheet(reader, page, starts[page], cx)).collect::<Vec<_>>())
        });
        let down = cx.listener(|this, event: &MouseDownEvent, window, cx| {
            this.file.focus.focus(window, cx);
            let Some(at) = this.point(event.position) else { return };
            let Some(reader) = this.reader() else { return };
            // The second click takes the word, the third its line, and shift the text from the last place to here.
            if event.click_count > 1 {
                let (pdf, line) = (reader.pdf.clone(), event.click_count > 2);
                reader.from = None;
                this.select(move || pdf.around(at, line), cx);
            } else if let Some(from) = reader.pressed.filter(|_| event.modifiers.shift) {
                reader.from = Some(from);
                this.select_to(event.position, cx);
            } else {
                (reader.from, reader.pressed) = (Some(at), Some(at));
                reader.selection = Selection::default();
                this._selecting = Task::ready(());
                cx.notify();
            }
        });
        let moved = cx.listener(|this, event: &MouseMoveEvent, _, cx| {
            let holds = this.reader().is_some_and(|reader| reader.from.is_some());
            if holds && event.pressed_button == Some(MouseButton::Left) {
                this.select_to(event.position, cx);
            }
        });
        let up = |this: &mut PdfView, _: &MouseUpEvent, _: &mut Window, _: &mut Context<PdfView>| {
            if let Some(reader) = this.reader() {
                reader.from = None;
            }
        };
        // Before the area itself scrolls: with ctrl a mouse wheel zooms.
        let this = cx.weak_entity();
        let wheel = canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture && event.modifiers.control && bounds.contains(&event.position) {
                        let by = f32::from(event.delta.pixel_delta(window.line_height()).y).clamp(-25., 25.);
                        let _ = this.update(cx, |view, cx| view.pinch((by / 100.).exp(), event.position, cx));
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .inset_0();
        let area = ScrollArea::plain("pages", ScrollbarAxis::Both)
            .name(self.file.path().to_string())
            .focusable()
            .track_focus(&self.file.focus)
            .track_scroll(&self.scroll)
            .size_full()
            .bg(fade(look(cx).foreground, 0.012))
            .children(content);
        div()
            .id("reader")
            .flex_1()
            .min_h_0()
            .min_w_0()
            .on_mouse_down(MouseButton::Left, down)
            .on_mouse_move(moved)
            .on_mouse_up(MouseButton::Left, cx.listener(up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(up))
            .on_pinch(cx.listener(|this, event: &PinchEvent, _, cx| this.pinch(1. + event.delta, event.position, cx)))
            .relative()
            .child(area)
            .child(wheel)
            .into_any_element()
    }
}

impl Preview for PdfView {
    fn reload(&mut self, stat: Rc<PreviewStat>, window: &mut Window, cx: &mut Context<PdfView>) {
        self.file.stat = stat;
        self.start(window, cx);
    }
}

impl Render for PdfView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<PdfView>) -> impl IntoElement {
        let note = match (self.bytes.show(cx), &self.opened) {
            (Err(note), _) => Some(note),
            (_, Opened::Loading) => Some(waiting(tr("Opening PDF…", cx), cx)),
            (_, Opened::Failed(error)) => Some(failure(error.clone(), cx)),
            (_, Opened::Locked(form, _)) => Some(div().flex().flex_1().min_h_0().flex_col().bg(fade(look(cx).foreground, 0.012)).pr(px(6.)).child(form.clone()).into_any_element()),
            (_, Opened::Ready(_)) => None,
        };
        let frame = div().id("pdf").key_context("Preview").relative().flex().flex_col().size_full().capture_key_down(cx.listener(PdfView::pressed));
        if let Some(note) = note {
            return frame.track_focus(&self.file.focus).child(note);
        }
        let pages = self.pages(window, cx);
        let Opened::Ready(reader) = &self.opened else { return frame };
        let bar = self.bar(reader, cx);
        let field = self.finding.then(|| self.field(reader, cx));
        frame.child(bar).child(div().relative().flex().flex_1().min_h_0().min_w_0().child(pages).children(field)).child(self.download.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_lie_under_each_other_with_a_gap() {
        let starts = starts(&[1., 2., 0.001], 100.);
        assert_eq!(starts, [16., 132., 348., 396.]);
        assert_eq!([0., 16., 131., 132., 390., 5000.].map(|at| page_at(&starts, at)), [0, 0, 0, 1, 2, 2]);
    }

    #[test]
    fn a_document_opens_where_it_was_left() {
        for n in 0..=REMEMBERED {
            remember(&format!("file {n}"), n, None);
        }
        remember("file 1", 7, Some(1.5));
        assert_eq!((place_of("file 0"), place_of("file 1"), place_of("file 2")), (None, Some((7, Some(1.5))), Some((2, None))));
    }
}
