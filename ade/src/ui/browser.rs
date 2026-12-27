//! The browser tab: a page in the system WKWebView beside the thread, with a URL row, back and forward, reload, zoom,
//! find, the recent URLs and the worktree's local servers. No page exists until a tab opens one, so a window without
//! a browser tab pays nothing for it.

use std::cell::RefCell;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::base::Disableable as _;
use gpui_kit::component::dock::{BasePanel, DockArea, Panel, PanelEvent, PanelState};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Selectable as _, StyledExt as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::*;
use gpui_webview::WebView;

use crate::ports::Server;
use crate::ui::dock;
use crate::ui::icons::AppIcon;
use crate::ui::term::Terminals;
use crate::ui::{self, EmptyState, Variant};

pub const BROWSER: &str = "Browser";
/// Under the app's root: the URLs opened last, newest first.
const RECENT_FILE: &str = "browser.json";
const RECENT_LIMIT: usize = 12;
const ZOOMS: [f64; 9] = [0.5, 0.67, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 2.0];
/// How long a URL's server gets to accept a connection before the tab shows it as unreachable.
const CONNECT_LIMIT: Duration = Duration::from_secs(2);
const DESIGN_SCRIPT: &str = include_str!("design.js");
/// Local files load through this scheme, not `file://`: wry drops a `window.ipc` message from a page whose URL
/// `http::Uri` cannot parse, `file:///` among them, so design mode would hear nothing from a local page.
const LOCAL_SCHEME: &str = "adefile";

thread_local! {
    /// Every page made and its window, for `sweep_soon`.
    static PAGES: RefCell<Vec<(WeakEntity<WebView>, AnyWindowHandle)>> = RefCell::default();
    /// The windows a sweep is due in.
    static DUE: RefCell<Vec<AnyWindowHandle>> = RefCell::default();
}

/// What a page reports from its own thread of events.
pub enum PageEvent {
    Loaded(String),
    Title(String),
    /// A `window.ipc.postMessage` from the page.
    Message(String),
    /// Design mode's files for a picked element: its note, and its screenshot when the page took one.
    Picked(Vec<PathBuf>),
}

/// What the browser asks of the window.
pub enum BrowserEvent {
    /// Files for the shown session's draft.
    Attach(Vec<PathBuf>),
}

/// The element a click picked in design mode, as `design.js` posts it.
#[derive(serde::Deserialize, Debug)]
struct Pick {
    url: String,
    selector: String,
    html: String,
    styles: std::collections::BTreeMap<String, String>,
    rect: PickedBox,
}

#[derive(serde::Deserialize, Debug, Clone, Copy)]
struct PickedBox {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl Pick {
    /// The attachment's text: where the element is, its selector, box, computed styles and HTML.
    fn note(&self) -> String {
        let PickedBox { x, y, width, height } = self.rect;
        let mut note =
            format!("The user picked this element in the browser preview of {}.\n\nSelector: `{}`\nBox: {width:.0} x {height:.0} at {x:.0}, {y:.0}\n\nComputed styles:\n", self.url, self.selector);
        for (property, value) in &self.styles {
            note.push_str(&format!("  {property}: {value}\n"));
        }
        note.push_str(&format!("\nHTML:\n```html\n{}\n```\n", self.html));
        note
    }
}

/// A page for `builder` in `window`; its events go to `events`. Fails where the window has no native view, as in tests.
pub fn new_page(builder: wry::WebViewBuilder, events: async_channel::Sender<PageEvent>, window: &mut Window, cx: &mut App) -> Result<Entity<WebView>, String> {
    let (loaded, titled) = (events.clone(), events.clone());
    let builder = builder
        .with_on_page_load_handler(move |event, url| {
            if matches!(event, wry::PageLoadEvent::Finished) {
                let _ = loaded.try_send(PageEvent::Loaded(url));
            }
        })
        .with_document_title_changed_handler(move |title| drop(titled.try_send(PageEvent::Title(title))))
        .with_ipc_handler(move |request| drop(events.try_send(PageEvent::Message(request.into_body()))));
    let page = WebView::build(builder, window, cx).map_err(|error| format!("Cannot open a web view: {error}"))?;
    let _ = page.set_theme(if cx.theme().is_dark() { wry::Theme::Dark } else { wry::Theme::Light });
    let page = cx.new(|_| page);
    PAGES.with_borrow_mut(|pages| pages.push((page.downgrade(), window.window_handle())));
    Ok(page)
}

/// A native page stays on screen where it was last placed once its element leaves the frame (a tab behind another, a
/// page drawn over the thread, a row scrolled away), so after the next frame each page of `window` shows only if that
/// frame drew it. Costs nothing in a window without pages.
pub fn sweep_soon(window: &Window) {
    let handle = window.window_handle();
    let has_pages = PAGES.with_borrow(|pages| pages.iter().any(|(_, of)| *of == handle));
    if !has_pages || DUE.with_borrow(|due| due.contains(&handle)) {
        return;
    }
    DUE.with_borrow_mut(|due| due.push(handle));
    window.on_next_frame(move |window, cx| {
        DUE.with_borrow_mut(|due| due.retain(|of| *of != handle));
        sweep(window, cx);
    });
}

fn sweep(window: &mut Window, cx: &mut App) {
    let handle = window.window_handle();
    let pages: Vec<Entity<WebView>> = PAGES.with_borrow_mut(|pages| {
        pages.retain(|(page, _)| page.upgrade().is_some());
        pages.iter().filter(|(_, of)| *of == handle).filter_map(|(page, _)| page.upgrade()).collect()
    });
    for page in pages {
        let drawn = page.read(cx).focus_handle(cx).is_rendered(window);
        if drawn != page.read(cx).visible() {
            // Notified, so a page shown again is placed by its next prepaint.
            page.update(cx, |page, cx| {
                let _ = page.set_visible(drawn);
                cx.notify();
            });
        }
    }
}

/// An HTML render in the thread. Its page is made the first time the row is drawn, so a thread that never shows one
/// makes none.
pub struct HtmlFrame {
    html: String,
    events: async_channel::Sender<PageEvent>,
    page: Option<Result<Entity<WebView>, String>>,
}

impl HtmlFrame {
    /// A frame whose title and messages have no reader: its events go to a closed channel.
    pub fn new(html: String) -> HtmlFrame {
        HtmlFrame::with_events(html, async_channel::bounded(1).0)
    }

    pub fn with_events(html: String, events: async_channel::Sender<PageEvent>) -> HtmlFrame {
        HtmlFrame { html, events, page: None }
    }

    #[cfg(test)]
    pub fn opened(&self) -> bool {
        self.page.is_some()
    }
}

impl Render for HtmlFrame {
    fn render(&mut self, window: &mut Window, cx: &mut Context<HtmlFrame>) -> impl IntoElement {
        let page = self.page.get_or_insert_with(|| new_page(wry::WebViewBuilder::new().with_html(&self.html), self.events.clone(), window, cx));
        let body = match page {
            Ok(page) => page.clone().into_any_element(),
            Err(error) => div().p_3().text_color(cx.theme().muted_foreground).child(error.clone()).into_any_element(),
        };
        div().size_full().rounded(cx.theme().radius).overflow_hidden().border_1().border_color(cx.theme().border).child(body)
    }
}

/// What the tab's body shows.
#[derive(Clone, PartialEq, Debug)]
enum Body {
    /// No URL yet: the local servers and the recent URLs.
    Start,
    Checking(String),
    Page,
    Unreachable(String),
}

pub struct Browser {
    focus: FocusHandle,
    address: Entity<InputState>,
    find: Option<Entity<InputState>>,
    page: Option<Entity<WebView>>,
    body: Body,
    title: SharedString,
    zoom: f64,
    /// Design mode is on: the next click in the page picks an element instead.
    design: bool,
    recent: Vec<String>,
    /// The only folder the `adefile` scheme serves from: the opened file's, so a local page cannot read `~/.ssh`.
    local_folder: Arc<Mutex<Option<PathBuf>>>,
    root: PathBuf,
    events: async_channel::Sender<PageEvent>,
    /// The dock its close button takes it out of.
    dock: WeakEntity<DockArea>,
    /// The window's terminals: their worktree's local servers, and the quick commands of the `+` menu.
    pub terminals: WeakEntity<Terminals>,
    _tasks: Vec<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl Browser {
    /// A tab on `url`, or on its start page; `root` holds the recent URLs.
    pub fn new(url: Option<String>, root: &Path, dock: WeakEntity<DockArea>, terminals: WeakEntity<Terminals>, window: &mut Window, cx: &mut Context<Browser>) -> Browser {
        let address = cx.new(|cx| InputState::new(window, cx).placeholder("Search or enter a URL"));
        let typed = cx.subscribe_in(&address, window, |browser: &mut Browser, address, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                let typed = address.read(cx).value().to_string();
                browser.open(&typed, window, cx);
            }
        });
        let (events, received) = async_channel::unbounded();
        let listen = cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = received.recv().await {
                if this.update_in(cx, |browser, window, cx| browser.on_page(event, window, cx)).is_err() {
                    break;
                }
            }
        });
        let recent = crate::store::read_json(&root.join(RECENT_FILE)).unwrap_or_else(|error| {
            eprintln!("ade: {error}");
            None
        });
        let mut browser = Browser {
            focus: cx.focus_handle(),
            address,
            find: None,
            page: None,
            body: Body::Start,
            title: BROWSER.into(),
            zoom: 1.,
            design: false,
            recent: recent.unwrap_or_default(),
            local_folder: Arc::default(),
            root: root.to_path_buf(),
            events,
            dock,
            terminals,
            _tasks: vec![listen],
            _subscriptions: vec![typed],
        };
        match url {
            Some(url) => browser.open(&url, window, cx),
            None => browser.address.update(cx, |address, cx| address.focus(window, cx)),
        }
        if let Some(terminals) = browser.terminals.upgrade() {
            terminals.update(cx, |terminals, cx| terminals.scan_ports(cx));
        }
        browser
    }

    /// Opens what was typed in the URL row: a URL, a host and port, or a path. Checks first that an http server
    /// answers, so a dead one shows as unreachable instead of as a blank page.
    pub fn open(&mut self, typed: &str, window: &mut Window, cx: &mut Context<Browser>) {
        let Some(url) = normalize(typed) else { return };
        if let Some(path) = url.strip_prefix(&format!("{LOCAL_SCHEME}://localhost")) {
            *self.local_folder.lock().expect("not poisoned") = folder_of(path);
        }
        self.address.update(cx, |address, cx| address.set_value(url.clone(), window, cx));
        self.body = Body::Checking(url.clone());
        cx.notify();
        let probe = url.clone();
        let reached = cx.background_spawn(async move { reachable(&probe) });
        let task = cx.spawn_in(window, async move |this, cx| {
            let reached = reached.await;
            let _ = this.update_in(cx, |browser, window, cx| {
                if browser.body != Body::Checking(url.clone()) {
                    return;
                }
                if !reached {
                    browser.body = Body::Unreachable(url);
                    cx.notify();
                    return;
                }
                let Some(page) = browser.page(window, cx) else { return };
                page.update(cx, |page, _| page.load_url(&url));
                browser.body = Body::Page;
                browser.remember(&url);
                cx.notify();
            });
        });
        self._tasks.push(task);
    }

    /// The tab's page, made on first use.
    fn page(&mut self, window: &mut Window, cx: &mut Context<Browser>) -> Option<Entity<WebView>> {
        if self.page.is_none() {
            let folder = self.local_folder.clone();
            let builder = wry::WebViewBuilder::new().with_custom_protocol(LOCAL_SCHEME.into(), move |_, request| serve_local(folder.lock().expect("not poisoned").as_deref(), request.uri().path()));
            match new_page(builder, self.events.clone(), window, cx) {
                Ok(page) => self.page = Some(page),
                Err(error) => window.push_notification(Notification::error(error), cx),
            }
        }
        self.page.clone()
    }

    pub fn on_page(&mut self, event: PageEvent, window: &mut Window, cx: &mut Context<Browser>) {
        match event {
            PageEvent::Loaded(url) => {
                if !self.address.read(cx).focus_handle(cx).is_focused(window) {
                    self.address.update(cx, |address, cx| address.set_value(url.clone(), window, cx));
                }
                self.remember(&url);
                // A new document has none of design mode's listeners.
                self.design = false;
            }
            PageEvent::Title(title) => self.title = if title.trim().is_empty() { BROWSER.into() } else { title.into() },
            PageEvent::Message(message) => {
                #[derive(serde::Deserialize)]
                struct Posted {
                    design: Pick,
                }
                // Any page can post; only a pick the user is making may reach the draft.
                if !self.design {
                    return;
                }
                match serde_json::from_str::<Posted>(&message) {
                    Ok(posted) => self.on_pick(posted.design, window, cx),
                    Err(error) => eprintln!("ade: a message from the page that is no pick: {error}"),
                }
            }
            PageEvent::Picked(paths) => cx.emit(BrowserEvent::Attach(paths)),
        }
        cx.notify();
    }

    #[cfg(test)]
    pub fn set_design(&mut self, on: bool) {
        self.design = on;
    }

    /// Turns design mode on or off in the shown page.
    fn toggle_design(&mut self, cx: &mut Context<Browser>) {
        let Some(page) = &self.page else { return };
        self.design = !self.design;
        let script = if self.design { DESIGN_SCRIPT } else { "window.__adeDesign && window.__adeDesign.stop()" };
        let _ = page.read(cx).evaluate_script(script);
        cx.notify();
    }

    /// Writes the picked element's note to the blobs, then its screenshot, and hands both to the draft.
    fn on_pick(&mut self, pick: Pick, window: &mut Window, cx: &mut Context<Browser>) {
        self.design = false;
        let dir = self.root.join("blobs");
        let stem = format!("design-{}", crate::store::now_ms());
        let note = dir.join(format!("{stem}.md"));
        if let Err(error) = std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&note, pick.note())) {
            return window.push_notification(Notification::error(format!("Cannot save the picked element: {error}")), cx);
        }
        match &self.page {
            #[cfg(target_os = "macos")]
            Some(page) => snapshot(page.read(cx), pick.rect, self.zoom, dir.join(format!("{stem}.png")), note, self.events.clone()),
            _ => cx.emit(BrowserEvent::Attach(vec![note])),
        }
    }

    /// Puts `url` first in the recent URLs and writes them.
    fn remember(&mut self, url: &str) {
        self.recent.retain(|recent| recent != url);
        self.recent.insert(0, url.to_string());
        self.recent.truncate(RECENT_LIMIT);
        if let Err(error) = crate::store::write_json(&self.root.join(RECENT_FILE), &serde_json::json!(self.recent)) {
            eprintln!("ade: {error}");
        }
    }

    fn zoom_by(&mut self, steps: isize, cx: &mut Context<Browser>) {
        let at = ZOOMS.iter().position(|zoom| *zoom >= self.zoom).unwrap_or(ZOOMS.len() - 1) as isize;
        self.zoom = if steps == 0 { 1. } else { ZOOMS[(at + steps).clamp(0, ZOOMS.len() as isize - 1) as usize] };
        if let Some(page) = &self.page {
            let _ = page.read(cx).set_zoom(self.zoom);
        }
        cx.notify();
    }

    fn toggle_find(&mut self, window: &mut Window, cx: &mut Context<Browser>) {
        if self.find.take().is_some() {
            cx.notify();
            return;
        }
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Find in page"));
        let step = cx.subscribe(&find, |browser: &mut Browser, find, event: &InputEvent, cx| {
            if let InputEvent::PressEnter { shift, .. } = event {
                browser.find_next(&find.read(cx).value(), *shift, cx);
            }
        });
        find.update(cx, |find, cx| find.focus(window, cx));
        self.find = Some(find);
        self._subscriptions.push(step);
        cx.notify();
    }

    /// Selects the next match of `text` in the page, or the previous one, wrapping at the end.
    fn find_next(&self, text: &str, backwards: bool, cx: &App) {
        let Some(page) = &self.page else { return };
        let script = format!("window.find({}, false, {backwards}, true)", serde_json::json!(text));
        let _ = page.read(cx).evaluate_script(&script);
    }

    fn reload(&mut self, window: &mut Window, cx: &mut Context<Browser>) {
        match self.body.clone() {
            Body::Unreachable(url) => self.open(&url, window, cx),
            Body::Page => {
                if let Some(page) = &self.page {
                    let _ = page.read(cx).reload();
                }
            }
            Body::Start | Body::Checking(_) => {}
        }
    }

    fn servers(&self, cx: &App) -> Vec<Server> {
        self.terminals.upgrade().map(|terminals| terminals.read(cx).servers.clone()).unwrap_or_default()
    }

    fn render_bar(&self, cx: &mut Context<Browser>) -> impl IntoElement + use<> {
        let page = self.body == Body::Page;
        let back = ui::icon_button("browser-back", Variant::Ghost, IconName::ChevronLeft, "Back").disabled(!page).on_click(cx.listener(|browser, _, _, cx| {
            if let Some(page) = &browser.page {
                page.update(cx, |page, _| drop(page.back()));
            }
        }));
        let forward = ui::icon_button("browser-forward", Variant::Ghost, IconName::ChevronRight, "Forward").disabled(!page).on_click(cx.listener(|browser, _, _, cx| {
            if let Some(page) = &browser.page {
                page.update(cx, |page, _| drop(page.forward()));
            }
        }));
        let reload = ui::icon_button("browser-reload", Variant::Ghost, IconName::RefreshCw, "Reload").on_click(cx.listener(|browser, _, window, cx| browser.reload(window, cx)));
        let zoom = format!("{:.0}%", self.zoom * 100.);
        let recent = self.recent.clone();
        let this = cx.entity().downgrade();
        let history = ui::icon_button("browser-recent", Variant::Ghost, IconName::ChevronDown, "Recent URLs").disabled(recent.is_empty()).dropdown_menu(move |mut menu, _, _| {
            for url in &recent {
                let (this, url) = (this.clone(), url.clone());
                menu = menu.item(PopupMenuItem::new(url.clone()).icon(IconName::Globe).on_click(move |_, window, cx| drop(this.update(cx, |browser, cx| browser.open(&url, window, cx)))));
            }
            menu
        });
        let browser = cx.entity().downgrade();
        h_flex()
            .flex_none()
            .gap_0p5()
            .px_1()
            .py_1()
            .child(back)
            .child(forward)
            .child(reload)
            .child(div().flex_1().min_w_0().child(ui::input(&self.address)))
            .child(history)
            .child(
                ui::icon_button("browser-design", Variant::Ghost, IconName::Inspector, "Design mode: click an element to send it to the agent")
                    .disabled(!page)
                    .selected(self.design)
                    .on_click(cx.listener(|browser, _, _, cx| browser.toggle_design(cx))),
            )
            .child(
                ui::icon_button("browser-find", Variant::Ghost, IconName::Search, "Find in page")
                    .selected(self.find.is_some())
                    .on_click(cx.listener(|browser, _, window, cx| browser.toggle_find(window, cx))),
            )
            .child(ui::button("browser-zoom", Variant::Ghost, zoom).dropdown_menu(move |menu, _, _| {
                let step = |label: &'static str, icon: Icon, steps: isize| {
                    let browser = browser.clone();
                    PopupMenuItem::new(label).icon(icon).on_click(move |_, _, cx| drop(browser.update(cx, |browser, cx| browser.zoom_by(steps, cx))))
                };
                menu.item(step("Zoom in", AppIcon::ZoomIn.into(), 1)).item(step("Zoom out", AppIcon::ZoomOut.into(), -1)).item(step("Actual size", IconName::Search.into(), 0))
            }))
    }

    fn render_start(&self, cx: &mut Context<Browser>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let card = |id: SharedString| h_flex().id(id).test_support().gap_2().px_3().py_2().rounded(theme.radius).border_1().border_color(theme.border).bg(theme.background);
        let servers = self.servers(cx).into_iter().map(|server| {
            let url = server.url();
            let open =
                ui::button(SharedString::from(format!("open-server-{}", server.port)), Variant::Secondary, "Open").on_click(cx.listener(move |browser, _, window, cx| browser.open(&url, window, cx)));
            card(format!("server-{}", server.port).into())
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(div().font_medium().child(format!("localhost:{}", server.port)))
                        .child(div().text_xs().text_color(theme.muted_foreground).child(server.command.clone())),
                )
                .child(open)
        });
        let recent = self.recent.iter().take(6).enumerate().map(|(ix, url)| {
            let open = url.clone();
            ui::button(("recent-url", ix), Variant::Ghost, url.clone()).on_click(cx.listener(move |browser, _, window, cx| browser.open(&open, window, cx)))
        });
        let servers: Vec<_> = servers.collect();
        let description = if servers.is_empty() { "No local server is running in this worktree. Enter a URL above." } else { "Local servers running in this worktree:" };
        v_flex()
            .id("browser-start")
            .test_support()
            .size_full()
            .overflow_y_scroll()
            .items_center()
            .gap_2()
            .p_4()
            .child(EmptyState::new("browser-empty", IconName::Globe, "Preview").description(description))
            .child(v_flex().w_full().max_w(px(420.)).gap_2().children(servers))
            .child(v_flex().w_full().max_w(px(420.)).children(recent))
    }
}

impl BasePanel for Browser {
    fn panel_name(&self) -> &'static str {
        BROWSER
    }

    /// The tab's own close button closes it; the dock's would sit in an ellipsis menu.
    fn closable(&self, _: &App) -> bool {
        false
    }

    fn set_active(&mut self, _: bool, window: &mut Window, _: &mut Context<Browser>) {
        sweep_soon(window);
    }

    /// The page goes with the tab: a closed browser leaves no web view behind.
    fn on_removed(&mut self, window: &mut Window, _: &mut Context<Browser>) {
        self.page = None;
        sweep_soon(window);
    }

    fn dump(&self, _: &App) -> PanelState {
        PanelState::new(BROWSER)
    }
}

impl Panel for Browser {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Browser>) -> impl IntoElement {
        let (dock, browser) = (self.dock.clone(), cx.entity().downgrade());
        let id = cx.entity_id();
        h_flex().id(("browser-title", id)).test_support().gap_1().child(div().max_w(px(200.)).truncate().child(self.title.clone())).child(
            ui::icon_button(("close-browser", id), Variant::Ghost, IconName::Close, "Close browser").on_click(move |_, window, cx| {
                cx.stop_propagation();
                if let (Some(dock), Some(browser)) = (dock.upgrade(), browser.upgrade()) {
                    dock.update(cx, |dock, cx| dock.remove_panel(browser, window, cx));
                }
            }),
        )
    }

    fn title_suffix(&mut self, _: &mut Window, cx: &mut Context<Browser>) -> Option<impl IntoElement> {
        Some(dock::new_tab_button(&format!("browser-{}", cx.entity_id()), self.terminals.clone(), &self.focus))
    }
}

impl EventEmitter<PanelEvent> for Browser {}

impl EventEmitter<BrowserEvent> for Browser {}

impl Focusable for Browser {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Browser {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Browser>) -> impl IntoElement {
        sweep_soon(window);
        let (border, muted) = (cx.theme().border, cx.theme().muted_foreground);
        let find = self.find.clone().map(|find| {
            h_flex()
                .flex_none()
                .gap_0p5()
                .px_1()
                .pb_1()
                .child(div().flex_1().child(ui::input(&find)))
                .child(ui::icon_button("browser-find-close", Variant::Ghost, IconName::Close, "Close find").on_click(cx.listener(|browser, _, window, cx| browser.toggle_find(window, cx))))
        });
        let body = match (&self.body, &self.page) {
            (Body::Page, Some(page)) => div().size_full().child(page.clone()).into_any_element(),
            (Body::Checking(url), _) => div().id("browser-checking").test_support().p_4().text_color(muted).child(format!("Opening {url}")).into_any_element(),
            (Body::Unreachable(url), _) => EmptyState::new("browser-unreachable", IconName::TriangleAlert, "Cannot reach this page")
                .description(format!("Nothing answers at {url}. Start its server, then retry."))
                .child(ui::button("browser-retry", Variant::Secondary, "Retry").on_click(cx.listener(|browser, _, window, cx| browser.reload(window, cx))))
                .into_any_element(),
            _ => self.render_start(cx).into_any_element(),
        };
        v_flex()
            .id(("browser", cx.entity_id()))
            .test_support()
            .track_focus(&self.focus)
            .size_full()
            .child(self.render_bar(cx))
            .children(find)
            .child(div().flex_1().min_h_0().border_t_1().border_color(border).child(body))
    }
}

/// Takes the page's own picture of `rect`, a box in CSS pixels at page `zoom`, into `shot`, then sends the pick's
/// files back through `events`; without a picture, the note goes alone.
#[cfg(target_os = "macos")]
fn snapshot(page: &WebView, rect: PickedBox, zoom: f64, shot: PathBuf, note: PathBuf, events: async_channel::Sender<PageEvent>) {
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSImage};
    use objc2_core_foundation::{CGPoint, CGRect, CGSize};
    use objc2_foundation::{NSDictionary, NSError};
    use wry::WebViewExtMacOS as _;

    let png = |image: &NSImage| {
        let tiff = image.TIFFRepresentation()?;
        let bitmap = NSBitmapImageRep::imageRepWithData(&tiff)?;
        // SAFETY: an empty properties dictionary is valid for every file type.
        let png = unsafe { bitmap.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }?;
        Some(png.to_vec())
    };
    let handler = block2::RcBlock::new(move |image: *mut NSImage, _: *mut NSError| {
        // SAFETY: WebKit passes a valid image or null.
        let picture = unsafe { image.as_ref() }.and_then(png);
        let mut paths = vec![note.clone()];
        if let Some(picture) = picture {
            match std::fs::write(&shot, picture) {
                Ok(()) => paths.push(shot.clone()),
                Err(error) => eprintln!("ade: cannot save the screenshot of the picked element: {error}"),
            }
        }
        let _ = events.try_send(PageEvent::Picked(paths));
    });
    let mtm = objc2::MainThreadMarker::new().expect("pages run on the main thread");
    let rect = CGRect::new(CGPoint::new(rect.x * zoom, rect.y * zoom), CGSize::new(rect.width * zoom, rect.height * zoom));
    // SAFETY: on the main thread, with a configuration and a handler that outlive the call.
    unsafe {
        let configuration = objc2_web_kit::WKSnapshotConfiguration::new(mtm);
        configuration.setRect(rect);
        page.raw().webview().takeSnapshotWithConfiguration_completionHandler(Some(&configuration), &handler);
    }
}

/// The canonical folder of the file at a typed or percent-encoded path.
fn folder_of(path: &str) -> Option<PathBuf> {
    let path = percent_encoding::percent_decode_str(path).decode_utf8_lossy().into_owned();
    ade_core::workspace::canonicalize(Path::new(&path).parent()?).ok()
}

/// The file at the percent-encoded `path` of an `adefile://localhost` URL, with a content type the page needs. A
/// 404 outside `folder`, symlinks and `..` resolved first.
fn serve_local(folder: Option<&Path>, path: &str) -> wry::http::Response<std::borrow::Cow<'static, [u8]>> {
    let path = percent_encoding::percent_decode_str(path).decode_utf8_lossy().into_owned();
    let inside = folder.is_some_and(|folder| ade_core::workspace::canonicalize(&path).is_ok_and(|file| file.starts_with(folder)));
    let Some(bytes) = inside.then(|| std::fs::read(&path).ok()).flatten() else {
        return wry::http::Response::builder().status(404).body(format!("Cannot read {path}").into_bytes().into()).expect("a static response");
    };
    let mime = match Path::new(&path).extension().and_then(|extension| extension.to_str()).unwrap_or_default().to_ascii_lowercase().as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css",
        "js" | "mjs" => "text/javascript",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        _ => "application/octet-stream",
    };
    wry::http::Response::builder().header("Content-Type", mime).body(bytes.into()).expect("a static response")
}

/// The URL for what was typed: kept when it has a scheme, `http://` for a local host, `adefile://localhost` for a
/// path or a `file://` URL, else `https://`. None for blank input.
pub fn normalize(typed: &str) -> Option<String> {
    let typed = typed.trim();
    if typed.is_empty() {
        return None;
    }
    if let Some(path) = typed.strip_prefix("file://").or(typed.starts_with('/').then_some(typed)) {
        return Some(format!("{LOCAL_SCHEME}://localhost{path}"));
    }
    if typed.contains("://") || typed.starts_with("about:") || typed.starts_with("data:") {
        return Some(typed.to_string());
    }
    let host = typed.split(['/', ':']).next().unwrap_or_default();
    let local = host == "localhost" || host.ends_with(".localhost") || host.starts_with("127.") || host == "0.0.0.0" || typed.starts_with('[');
    let numbers = !host.is_empty() && host.chars().all(|char| char.is_ascii_digit() || char == '.');
    Some(if local || numbers { format!("http://{typed}") } else { format!("https://{typed}") })
}

/// Whether the server of an http or https `url` accepts a connection; any other scheme counts as reachable.
fn reachable(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once("://") else { return true };
    let port = match scheme {
        "http" => 80,
        "https" => 443,
        _ => return true,
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let authority = authority.rsplit('@').next().unwrap_or_default();
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, number)) if !number.contains(']') => (host, number.parse().unwrap_or(port)),
        _ => (authority, port),
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let Ok(addresses) = (host, port).to_socket_addrs() else { return false };
    addresses.into_iter().any(|address| TcpStream::connect_timeout(&address, CONNECT_LIMIT).is_ok())
}

#[cfg(test)]
mod tests {
    use super::{Pick, normalize, reachable};

    #[test]
    fn typed_addresses_become_urls() {
        assert_eq!(normalize("  "), None);
        assert_eq!(normalize("localhost:3000").as_deref(), Some("http://localhost:3000"));
        assert_eq!(normalize("127.0.0.1:8000/a").as_deref(), Some("http://127.0.0.1:8000/a"));
        assert_eq!(normalize("example.com").as_deref(), Some("https://example.com"));
        assert_eq!(normalize("http://x.test/").as_deref(), Some("http://x.test/"));
        assert_eq!(normalize("/tmp/a.html").as_deref(), Some("adefile://localhost/tmp/a.html"));
        assert_eq!(normalize("file:///tmp/a.html").as_deref(), Some("adefile://localhost/tmp/a.html"));
    }

    #[test]
    fn a_local_url_serves_only_files_in_the_opened_folder_with_their_type() {
        let outer = std::env::temp_dir().join(format!("ade-local {}", std::process::id()));
        let dir = outer.join("site");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a b.html"), "<p>hi</p>").unwrap();
        std::fs::write(outer.join("secret"), "key").unwrap();
        let path = format!("{}/a b.html", dir.display()).replace(' ', "%20");
        let folder = super::folder_of(&path);
        let served = super::serve_local(folder.as_deref(), &path);
        assert_eq!((served.status().as_u16(), served.headers()["Content-Type"].to_str().unwrap()), (200, "text/html; charset=utf-8"));
        assert_eq!(served.body().as_ref(), b"<p>hi</p>");
        assert_eq!(super::serve_local(None, &path).status().as_u16(), 404);
        for outside in [format!("{}/secret", outer.display()), format!("{}/../secret", dir.display()), "/nonexistent/x.html".into()] {
            assert_eq!(super::serve_local(folder.as_deref(), &outside.replace(' ', "%20")).status().as_u16(), 404, "{outside}");
        }
        // `http::Uri` takes the scheme, so wry passes the page's `window.ipc` messages on.
        assert!(wry::http::Request::builder().uri(normalize("/tmp/a b.html").unwrap().replace(' ', "%20")).body(()).is_ok());
        assert!(wry::http::Request::builder().uri("file:///tmp/a.html").body(()).is_err());
    }

    #[test]
    fn a_picked_elements_note_holds_its_selector_computed_styles_and_html() {
        let posted = r#"{"url":"file:///fixture.html","selector":"main > button:nth-of-type(2)","html":"<button>Buy</button>","styles":{"color":"rgb(255, 0, 0)","display":"inline-block"},"rect":{"x":10,"y":20.5,"width":80,"height":32}}"#;
        let note = serde_json::from_str::<Pick>(posted).unwrap().note();
        assert!(note.contains("Selector: `main > button:nth-of-type(2)`"), "{note}");
        assert!(note.contains("  color: rgb(255, 0, 0)\n  display: inline-block\n"), "{note}");
        assert!(note.contains("Box: 80 x 32 at 10, 20"), "{note}");
        assert!(note.contains("```html\n<button>Buy</button>\n```"), "{note}");
    }

    #[test]
    fn a_listening_port_is_reachable_and_a_closed_one_is_not() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(reachable(&format!("http://127.0.0.1:{port}/path?q")));
        assert!(reachable(&format!("http://localhost:{port}")));
        // Port 1 needs root to listen on: a freed ephemeral port can be taken by a parallel test before the check.
        assert!(!reachable("http://127.0.0.1:1"));
        assert!(reachable("file:///tmp/a.html"));
    }
}
