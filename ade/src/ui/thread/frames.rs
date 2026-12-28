//! The web pages inside a transcript, each in the system's web view: the HTML an agent answered with (`visual-reply.tsx`),
//! which can do nothing but show itself, and MCP apps (`mcp-app-frame.tsx`, `mcp-app-link.ts`).
//!
//! An app runs in a frame of a small page of ours, both served from 127.0.0.1: sandboxed without same-origin, popups or
//! any permission, so it reaches neither the user's data nor the page around it. That page binds the bridge to the one
//! document that proves it is the served one and passes its messages on with a token the app never learns, because a
//! system web view offers its message channel to every frame. A link opens only from a click in the app, a message
//! reaches the thread only once the user accepts it, and full screen only follows a click. When the agent connects apps
//! to their server, a tool that is not read-only runs, and a file is saved, only once the user accepts that too.

use std::cell::Cell;
use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use ade_host::local_page::{LocalPages, mcp_app_document, mcp_app_page, mcp_app_release, random_id};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, EventEmitter, FocusHandle, Hsla, KeyDownEvent, Pixels, Role, SharedString, Size, Subscription, Task, WeakEntity, Window, canvas, deferred, div, px};
use gpui_webview::WebView;
use serde_json::{Value, json};

use super::controls;
use super::inert;
use super::mcp_app::{self, McpApp};
use super::mcp_app_host::{Ask, Bridge, Contents, DECLINED, Download, Out, Refusal};
use super::transcript::{Act, LANE, Transcript};
use crate::host;
use crate::look::{ChatWidth, look, radius, shadow, text};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size as ButtonSize, Variant};
use crate::ui::kit::dialog::{self, Dialog, Handle, Header};
use crate::ui::kit::spinner::spinner;
use crate::ui::kit::tooltip::tip;
use crate::ui::nav::{self, Go, Insert};

/// The width of the chat's wide pages, `max-w-[68rem]`.
const WIDE: Pixels = px(1088.);
/// How high an HTML answer stands in the thread.
const ROOM: Pixels = px(360.);
/// How long an app has to prove that its page is the served one.
const HANDSHAKE: Duration = Duration::from_secs(5);
/// How long an app may take to wrap up when it closes.
const GOODBYE: Duration = Duration::from_secs(2);
/// T3 Code's limit on a file an app saves.
const MAX_DOWNLOAD: usize = 25 * 1024 * 1024;
const TOO_LARGE: &str = "This app's page is larger than 5 MB, so Agent does not show it.";
const CLOSED: &str = "The app was closed.";

/// The pages of one transcript, by their rows. A page whose row is not drawn is hidden; an app goes on running there.
#[derive(Default)]
pub struct Frames {
    visuals: HashMap<(i64, bool), Entity<Visual>>,
    apps: HashMap<i64, (Entity<AppFrame>, Subscription)>,
    /// The pages drawn since the last `settle`.
    drawn: Vec<gpui_kit::EntityId>,
    hidden: bool,
    /// Something of the window lies over the thread.
    pub(super) covered: bool,
}

impl Frames {
    /// The transcript came to the front or went behind another tab.
    pub fn show(&mut self, visible: bool, cx: &mut App) {
        self.hidden = !visible;
        if !visible {
            self.settle(cx);
        }
    }

    /// Hides what the last frame did not draw: a native view stays where it was until it is told.
    pub fn settle(&mut self, cx: &mut App) {
        let drawn = std::mem::take(&mut self.drawn);
        let shown = |id| !self.hidden && drawn.contains(&id);
        // An answer's page has no state worth keeping.
        self.visuals.retain(|_, visual| shown(visual.entity_id()) || visual.read(cx).expanded.is_some());
        for (app, _) in self.apps.values() {
            let shows = shown(app.entity_id()) || app.read(cx).full && !self.hidden;
            app.update(cx, |app, cx| app.show(shows, cx));
        }
    }
}

impl Transcript {
    /// An HTML answer; `mini` is the shown index of the row it goes back to from the corner.
    pub(super) fn draw_visual(&mut self, id: i64, html: &Rc<str>, mini: Option<usize>, _: &mut Window, cx: &mut Context<Transcript>) -> AnyElement {
        if self.frames.covered {
            return div().when(mini.is_none(), |place| place.w_full().h(ROOM)).into_any_element();
        }
        let key = (id, mini.is_some());
        let (session, me) = (self.session.clone(), cx.weak_entity());
        let local = self.can.local_images;
        let visual = self
            .frames
            .visuals
            .entry(key)
            .or_insert_with(|| cx.new(|_| Visual { session, transcript: me, row: id, back: None, local, html: "".into(), dark: None, images: None, page: None, expanded: None }))
            .clone();
        visual.update(cx, |visual, _| {
            visual.back = mini;
            if visual.html != *html || visual.local != local {
                (visual.html, visual.local) = (html.clone(), local);
                (visual.page, visual.images) = (None, None);
            }
        });
        self.frames.drawn.push(visual.entity_id());
        visual.into_any_element()
    }

    pub(super) fn draw_app(&mut self, id: i64, app: &Rc<McpApp>, window: &mut Window, cx: &mut Context<Transcript>) -> AnyElement {
        let session = self.session.clone();
        let frame = match self.frames.apps.get(&id) {
            Some((frame, _)) => frame.clone(),
            None => {
                let frame = cx.new(|cx| AppFrame::new(app.clone(), session, window, cx));
                let links = cx.subscribe(&frame, |_, _, link: &OpenLink, cx| cx.emit(Act::Link { url: link.0.clone(), modified: false }));
                self.frames.apps.insert(id, (frame.clone(), links));
                frame
            }
        };
        frame.update(cx, |frame, cx| frame.told(app, cx));
        if !self.frames.covered {
            self.frames.drawn.push(frame.entity_id());
        }
        frame.into_any_element()
    }
}

/// Builds a page over this window. A test has no window a page could stand in.
fn page(_name: SharedString, builder: wry::WebViewBuilder, window: &mut Window, cx: &mut App) -> Result<Entity<WebView>, String> {
    if cfg!(test) {
        return Err("There is no web view in a test.".into());
    }
    let builder = builder
        .with_devtools(false)
        .with_incognito(true)
        .with_clipboard(false)
        .with_transparent(true)
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        .with_download_started_handler(|_, _| false);
    let view = WebView::build(builder, window, cx).map_err(|error| error.to_string())?;
    let _ = view.set_theme(if look(cx).dark { wry::Theme::Dark } else { wry::Theme::Light });
    let view = crate::pages::part(view, cx);
    #[cfg(all(feature = "driver", target_os = "macos"))]
    super::probe::keep(_name, &view, cx);
    Ok(view)
}

struct Visual {
    session: SharedString,
    transcript: WeakEntity<Transcript>,
    row: i64,
    /// The shown index of the row, for the small one in the corner.
    back: Option<usize>,
    /// The page may show pictures of the session's folder.
    local: bool,
    html: Rc<str>,
    /// The mode `page` was made in.
    dark: Option<bool>,
    /// Its local pictures: asked for, and there.
    images: Option<Result<HashMap<String, String>, Task<()>>>,
    page: Option<Result<Entity<WebView>, String>>,
    expanded: Option<Handle>,
}

impl Visual {
    /// The page, once its pictures are there; None while they are not.
    fn ready(&mut self, window: &mut Window, cx: &mut Context<Visual>) -> Option<Result<Entity<WebView>, String>> {
        let dark = look(cx).dark;
        if self.dark != Some(dark) {
            (self.dark, self.page) = (Some(dark), None);
        }
        if self.images.is_none() {
            let paths = if self.local { inert::local_images(&self.html) } else { Vec::new() };
            self.images = Some(if paths.is_empty() {
                Ok(HashMap::new())
            } else {
                let session = self.session.to_string();
                let read = host::call(move |app| async move { ade_host::ipc::visual::visual_images(app, session, paths).await }, cx);
                Err(cx.spawn(async move |this, cx| {
                    let images = read.await.unwrap_or_default();
                    let _ = this.update(cx, |this, cx| {
                        this.images = Some(Ok(images));
                        cx.notify();
                    });
                }))
            });
        }
        let Some(Ok(images)) = &self.images else { return None };
        if self.page.is_none() {
            let document = inert::framed(&inert::document(&self.html, Some(dark), images));
            // Only the page itself and the frame in it load; a link has nowhere to go. No script runs: see `framed`.
            let loads = |url: String| url.starts_with("about:") || url.starts_with("data:text/html");
            let (rolled, rolls) = async_channel::unbounded::<String>();
            let builder = wry::WebViewBuilder::new()
                .with_html(document)
                .with_navigation_handler(loads)
                .with_initialization_script(inert::ROLLS)
                .with_ipc_handler(move |request| drop(rolled.try_send(request.into_body())));
            self.page = Some(page(self.name().into(), builder, window, cx));
            // It ends with the page, which holds the other side.
            cx.spawn(async move |this, cx| {
                while let Ok(by) = rolls.recv().await {
                    let Ok(by) = by.parse::<f32>() else { continue };
                    let told = this.update(cx, |this: &mut Visual, cx| {
                        // The small one and the dialog do not stand in the thread.
                        if this.back.is_none() && this.expanded.is_none() {
                            let _ = this.transcript.update(cx, |transcript, cx| transcript.roll(px(by), cx));
                        }
                    });
                    if told.is_err() {
                        return;
                    }
                }
            })
            .detach();
        }
        self.page.clone()
    }

    fn name(&self) -> &'static str {
        if self.back.is_some() { "Mini preview" } else { "Agent frame" }
    }

    fn body(&mut self, window: &mut Window, cx: &mut Context<Visual>) -> AnyElement {
        let frame = div().id("frame").data("tag", "iframe").role(Role::Document).aria_label(self.name()).min_h_0().w_full().flex_1();
        match self.ready(window, cx) {
            None => frame.into_any_element(),
            Some(Ok(page)) => frame.child(page).into_any_element(),
            Some(Err(_)) => frame.role(Role::Alert).child("Could not display this preview.").into_any_element(),
        }
    }

    fn expand(&mut self, window: &mut Window, cx: &mut Context<Visual>) {
        let me = cx.entity();
        let (shown, closed) = (me.clone(), me);
        let area = window.viewport_size();
        let handle = Dialog::new(move |handle, window, cx| {
            let _ = shown.read(cx);
            let body = handle.is_open(cx).then(|| shown.update(cx, |this, cx| this.body(window, cx)));
            div().flex().flex_col().size_full().child(Header::new(handle).title("HTML preview")).children(body)
        })
        .fades()
        .w(area.width * 0.94)
        .h(area.height * 0.9)
        .on_close(move |_, cx| {
            closed.update(cx, |this, cx| {
                this.expanded = None;
                cx.notify();
            })
        })
        .open(window, cx);
        self.expanded = Some(handle);
        cx.notify();
    }
}

impl Render for Visual {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Visual>) -> impl IntoElement {
        let body = self.expanded.is_none().then(|| self.body(window, cx));
        let expand = controls::icon_button("expand", "Expand preview", "maximize", cx, cx.listener(|this, _, window, cx| this.expand(window, cx)));
        let look = look(cx);
        let bar = div().flex().flex_none().items_center().justify_end().gap(px(4.)).bg(look.surface_muted).p(px(4.));
        let face = div().id("visual").flex().flex_col().overflow_hidden().rounded(radius::LG).border_1().border_color(look.border);
        let Some(at) = self.back else {
            let width = match look.choice.html_preview_width {
                ChatWidth::Comfortable => Some(LANE),
                ChatWidth::Wide => Some(WIDE),
                ChatWidth::Full => None,
            };
            let shown = match look.choice.html_preview_width {
                ChatWidth::Comfortable => "chat",
                ChatWidth::Wide => "wide",
                ChatWidth::Full => "full",
            };
            let face = face.data("visual-reply", shown).w_full().h(ROOM).when_some(width, |face, width| face.max_w(width));
            return div().w_full().flex().justify_center().child(face.child(bar.child(expand)).children(body)).into_any_element();
        };
        let (transcript, row) = (self.transcript.clone(), self.row);
        let back = controls::icon_button("back", "Scroll to preview", "arrow-up", cx, {
            let transcript = transcript.clone();
            move |_, _, cx| drop(transcript.update(cx, |transcript, cx| transcript.scroll_to_row(at, cx)))
        });
        let close = controls::icon_button("close", "Close mini preview", "close", cx, move |_, _, cx| {
            let _ = transcript.update(cx, |transcript, cx| {
                transcript.closed_visual = Some(row);
                cx.notify();
            });
        });
        let face = face
            .data("visual-reply", "mini")
            .absolute()
            .right(px(16.))
            .bottom(px(16.))
            .h(px(192.))
            .w(px(320.))
            .max_w(gpui_kit::relative(0.9))
            .bg(look.background)
            .shadow(vec![shadow(0.1, 10., 15., -3.), shadow(0.1, 4., 6., -4.)]);
        face.occlude().child(bar.child(back).child(expand).child(close)).children(body).into_any_element()
    }
}

/// An app asks to open an address the user agreed to.
pub struct OpenLink(String);

impl EventEmitter<OpenLink> for AppFrame {}

/// Why an app stopped by itself.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Stop {
    /// Its page never proved that it is the served one.
    Missing,
    /// It left its page.
    Navigated,
    Failed(String),
}

impl Stop {
    fn words(&self) -> String {
        match self {
            Stop::Missing => "The app's page did not start.".into(),
            Stop::Navigated => "The app left its page.".into(),
            Stop::Failed(detail) if detail == TOO_LARGE => TOO_LARGE.into(),
            Stop::Failed(detail) if detail.is_empty() => "The app could not start.".into(),
            Stop::Failed(detail) => format!("The app could not start: {detail}"),
        }
    }
}

enum Phase {
    Starting,
    Running,
    Stopped(Stop),
    Closed,
}

/// What an app waits for the user to allow.
struct Question {
    title: String,
    description: &'static str,
    text: String,
    yes: &'static str,
    no: &'static str,
}

impl Question {
    fn link(server: &str, url: &str) -> Question {
        Question { title: format!("Open this link from {server}?"), description: "Check the address before opening it.", text: url.into(), yes: "Open link", no: "Don't open" }
    }

    /// Nothing here sends by itself: the message goes to the field.
    fn message(server: &str, text: &str) -> Question {
        Question {
            title: format!("Send this message from {server}?"),
            description: "The app wrote it. It goes to the chat as your message only if you send it.",
            text: text.into(),
            yes: "Attach to the message",
            no: "Don't send",
        }
    }

    fn tool(server: &str, tool: &str, arguments: &Value) -> Question {
        Question {
            title: format!("Allow {server} to run {tool}?"),
            description: "The app asks its MCP server to run this tool, which may change something.",
            text: serde_json::to_string_pretty(arguments).unwrap_or_default(),
            yes: "Run tool",
            no: "Don't run",
        }
    }

    fn save(server: &str, files: &[Download]) -> Question {
        Question {
            title: format!("Save {} from {server}?", if files.len() == 1 { "this file" } else { "these files" }),
            description: "Save only files you expect from this app.",
            text: files.iter().map(|file| file.name.as_str()).collect::<Vec<_>>().join("\n"),
            yes: "Save",
            no: "Don't save",
        }
    }
}

/// One document of an app: it ends with a reload, a close or the app's own end.
struct Run {
    id: u64,
    bridge: Bridge,
    view: Entity<WebView>,
    _heard: Task<()>,
    _late: Task<()>,
}

pub struct AppFrame {
    app: Rc<McpApp>,
    session: SharedString,
    phase: Phase,
    /// The document that shows, and those that still say goodbye.
    run: Option<Run>,
    leaving: Vec<Run>,
    count: u64,
    height: f64,
    full: bool,
    visible: bool,
    asking: Option<Handle>,
    /// The app's own tool as its server lists it, once the agent told.
    definition: Option<Value>,
    /// The result that came with a saved page.
    saved: Option<Value>,
    /// The size of the frame and its bar.
    size: Rc<Cell<Size<Pixels>>>,
    told: Value,
    /// The whole-window frame: Escape ends it from its bar too, not only from inside the app.
    face: FocusHandle,
    _starting: Option<Task<()>>,
}

impl AppFrame {
    fn new(app: Rc<McpApp>, session: SharedString, window: &mut Window, cx: &mut Context<AppFrame>) -> AppFrame {
        let mut this = AppFrame {
            app,
            session,
            phase: Phase::Starting,
            run: None,
            leaving: Vec::new(),
            count: 0,
            height: mcp_app::DEFAULT_HEIGHT,
            full: false,
            visible: true,
            asking: None,
            definition: None,
            saved: None,
            size: Rc::default(),
            told: Value::Null,
            face: cx.focus_handle(),
            _starting: None,
        };
        this.start(window, cx);
        this
    }

    fn connected(&self) -> bool {
        self.app.call.is_some()
    }

    fn show(&mut self, visible: bool, cx: &mut Context<AppFrame>) {
        if self.visible != visible {
            self.visible = visible;
            if let Some(run) = &self.run {
                run.view.update(cx, |view, _| if visible { view.show() } else { view.hide() });
            }
            cx.notify();
        }
    }

    /// The call as the thread knows it now: its result comes while the app runs.
    fn told(&mut self, app: &Rc<McpApp>, cx: &mut Context<AppFrame>) {
        if Rc::ptr_eq(&self.app, app) {
            return;
        }
        self.app = app.clone();
        // A saved page's result came with the page.
        if app.document.is_none()
            && let Some(run) = &mut self.run
        {
            let out = run.bridge.set_call(app.input.clone(), app.result.clone());
            let id = run.id;
            self.act_posts(id, out, cx);
        }
    }

    // The document.

    /// Serves the document, again for a reload, and shows it in our page.
    fn start(&mut self, window: &mut Window, cx: &mut Context<AppFrame>) {
        self.end(cx);
        self.count += 1;
        self.phase = Phase::Starting;
        let (app, id) = (self.app.clone(), self.count);
        let (html, document, csp) = (app.html.clone(), app.document.clone(), app.csp.clone());
        let caller = host::caller(window, cx);
        let (name, dark) = (app.server.clone(), look(cx).dark);
        let served = host::call(
            move |host| async move {
                let mut saved = match &document {
                    Some(document) => ade_host::mcp_apps::mcp_app_stored(host.state(), document.clone()).await?,
                    None => Value::Null,
                };
                let (proof, token) = (random_id()?, random_id()?);
                let page = mcp_app::document(saved["html"].as_str().unwrap_or(&html), csp.as_ref(), &proof);
                if page.len() > mcp_app::MAX_HTML_BYTES {
                    return Err(TOO_LARGE.to_string());
                }
                let served = mcp_app_document(caller.clone(), host.state::<LocalPages>(), page, csp).await?.url;
                let around = around(&format!("{served}?{}={}", mcp_app::COLOR_SCHEME_PARAM, if dark { "dark" } else { "light" }), &name, &proof, &token);
                let outer = mcp_app_page(caller, host.state::<LocalPages>(), around).await?.url;
                Ok((Served { urls: vec![served, outer.clone()] }, outer, token, saved["result"].take()))
            },
            cx,
        );
        self._starting = Some(cx.spawn_in(window, async move |this, cx| {
            let served = served.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let begun = served.and_then(|(served, url, token, result)| {
                    this.saved = Some(result).filter(|result| !result.is_null());
                    this.begin(id, served, url, token, window, cx)
                });
                if let Err(detail) = begun {
                    this.phase = Phase::Stopped(Stop::Failed(detail));
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn begin(&mut self, id: u64, served: Served, url: String, token: String, window: &mut Window, cx: &mut Context<AppFrame>) -> Result<(), String> {
        let (posted, posts) = async_channel::bounded::<String>(512);
        let builder = wry::WebViewBuilder::new().with_url(url).with_ipc_handler(move |request| drop(posted.try_send(request.into_body())));
        let view = page(self.title(), builder, window, cx)?;
        let release = (host::app(cx), host::caller(window, cx));
        let heard = cx.spawn_in(window, async move |this, cx| {
            // Its addresses are served for as long as the document runs.
            let _served = served.until_dropped(release);
            while let Ok(post) = posts.recv().await {
                let Ok(post) = serde_json::from_str::<Value>(&post) else { continue };
                // The app can post too, but it does not know the token.
                if post["token"] != token.as_str() {
                    continue;
                }
                if this.update_in(cx, |this, window, cx| this.heard(id, &post, window, cx)).is_err() {
                    return;
                }
            }
        });
        let late = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HANDSHAKE * 2).await;
            let _ = this.update(cx, |this, cx| {
                // The page around the app says so itself after five seconds; this covers a page that never came.
                if this.told.is_null() && this.run.as_ref().is_some_and(|run| run.id == id) {
                    this.stop(Stop::Missing, cx);
                }
            });
        });
        let mut bridge = Bridge::new(self.app.csp.clone(), ade_host::version().into(), self.connected());
        bridge.set_call(self.app.input.clone(), self.app.result.clone().or_else(|| self.saved.clone()));
        self.told = Value::Null;
        self.run = Some(Run { id, bridge, view, _heard: heard, _late: late });
        self.phase = Phase::Running;
        self.learn(id, cx);
        Ok(())
    }

    fn title(&self) -> SharedString {
        format!("{} app", self.app.server).into()
    }

    /// Asks the agent what the app's own tool is. The app may run while its thread's agent does not, and then goes
    /// without its definition.
    fn learn(&mut self, id: u64, cx: &mut Context<AppFrame>) {
        if !self.connected() {
            return;
        }
        let (session, server, tool) = (self.session.to_string(), self.app.server.clone(), self.app.tool.clone());
        let asked = host::call(move |app| async move { ade_host::mcp_apps::mcp_app_tool(app, session, server, tool).await }, cx);
        cx.spawn(async move |this, cx| {
            let Ok(mut answer) = asked.await else { return };
            let _ = this.update(cx, |this, cx| {
                if this.run.as_ref().is_some_and(|run| run.id == id) {
                    this.definition = Some(answer["tool"].take());
                    this.context_changed(cx);
                }
            });
        })
        .detach();
    }

    /// Lets the document go: hidden at once, and gone once the app wrapped up or two seconds later.
    fn end(&mut self, cx: &mut Context<AppFrame>) {
        self.full = false;
        self._starting = None;
        if let Some(handle) = self.asking.take() {
            // The question belongs to the app that asked it.
            cx.defer(move |cx| {
                if let Some(window) = cx.active_window() {
                    let _ = window.update(cx, |_, window, cx| handle.close(window, cx));
                }
            });
        }
        let Some(mut run) = self.run.take() else { return };
        run.view.update(cx, |view, _| view.hide());
        let Some(Out::Post(goodbye)) = run.bridge.teardown() else { return };
        post(&run, &goodbye, cx);
        let id = run.id;
        self.leaving.push(run);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(GOODBYE).await;
            let _ = this.update(cx, |this, _| this.leaving.retain(|run| run.id != id));
        })
        .detach();
    }

    fn close(&mut self, cx: &mut Context<AppFrame>) {
        self.end(cx);
        self.phase = Phase::Closed;
        cx.notify();
    }

    fn stop(&mut self, why: Stop, cx: &mut Context<AppFrame>) {
        if let Some(run) = &mut self.run {
            run.bridge.dispose();
        }
        self.end(cx);
        self.phase = Phase::Stopped(why);
        cx.notify();
    }

    fn set_full(&mut self, full: bool, cx: &mut Context<AppFrame>) {
        self.full = full;
        self.context_changed(cx);
        cx.notify();
    }

    // The bridge.

    /// What the app is told about where it shows.
    fn context(&self, cx: &App) -> Value {
        let look = look(cx);
        let size = self.size.get();
        let whole = |side: Pixels| f32::from(side).max(0.).round() as i64;
        let container = if self.full { json!({"width": whole(size.width), "height": whole(size.height)}) } else { json!({"width": whole(size.width), "maxHeight": mcp_app::MAX_HEIGHT}) };
        let mut context = json!({
            "theme": if look.dark { "dark" } else { "light" },
            "styles": {"variables": mcp_app::style_variables(|name| theme(name, cx))},
            "displayMode": if self.full { "fullscreen" } else { "inline" },
            "availableDisplayModes": ["inline", "fullscreen"],
            "containerDimensions": container,
            "platform": "desktop",
            "deviceCapabilities": {"touch": false, "hover": true},
        });
        if let Some(zone) = jiff::tz::TimeZone::system().iana_name() {
            context["timeZone"] = zone.into();
        }
        if let Some(locale) = crate::i18n::system_languages().into_iter().next() {
            context["locale"] = locale.into();
        }
        if let Some(tool) = &self.definition {
            context["toolInfo"] = json!({ "tool": tool });
        }
        context
    }

    fn context_changed(&mut self, cx: &mut Context<AppFrame>) {
        let context = self.context(cx);
        if context == self.told {
            return;
        }
        let Some(run) = &mut self.run else { return };
        let (id, out) = (run.id, run.bridge.context_changed(&context));
        if !out.is_empty() {
            self.told = context;
        }
        self.act_posts(id, out, cx);
    }

    /// One thing the page around the app says.
    fn heard(&mut self, id: u64, said: &Value, window: &mut Window, cx: &mut Context<AppFrame>) {
        if let Some(at) = self.leaving.iter().position(|run| run.id == id) {
            let down = said["kind"] == "message" && self.leaving[at].bridge.receive(&said["data"], &Value::Null).contains(&Out::Down);
            if down || said["kind"] == "stop" {
                self.leaving.remove(at);
            }
            return;
        }
        let context = self.context(cx);
        let Some(run) = self.run.as_mut().filter(|run| run.id == id) else { return };
        match said["kind"].as_str() {
            Some("stop") => self.stop(if said["reason"] == "navigated" { Stop::Navigated } else { Stop::Missing }, cx),
            Some("escape") if self.asking.is_none() => self.set_full(false, cx),
            Some("ready") => self.told = context,
            Some("message") => {
                let out = run.bridge.receive(&said["data"], &context);
                self.act(id, out, said["clicked"] == true, window, cx);
            }
            _ => {}
        }
    }

    /// Does the answers that need no window.
    fn act_posts(&mut self, id: u64, out: Vec<Out>, cx: &mut Context<AppFrame>) {
        let Some(run) = self.run.as_ref().filter(|run| run.id == id) else { return };
        for out in out {
            if let Out::Post(message) = out {
                post(run, &message, cx);
            }
        }
    }

    fn act(&mut self, id: u64, out: Vec<Out>, clicked: bool, window: &mut Window, cx: &mut Context<AppFrame>) {
        for out in out {
            match out {
                Out::Post(_) => self.act_posts(id, vec![out], cx),
                Out::Height(height) => {
                    self.height = mcp_app::clamp_height(height);
                    cx.notify();
                }
                Out::Close => self.close(cx),
                Out::Down => {}
                Out::Do(request, ask) => {
                    let answer = self.perform(id, ask, clicked, window, cx);
                    cx.spawn(async move |this, cx| {
                        let answer = answer.await;
                        let _ = this.update(cx, |this, cx| {
                            let Some(run) = this.run.as_mut().filter(|run| run.id == id) else { return };
                            let out = run.bridge.settle(&request, answer);
                            this.act_posts(id, out, cx);
                        });
                    })
                    .detach();
                }
            }
        }
    }

    /// The user's yes to `question`, while the app that asked is still the one shown.
    fn allow(&mut self, id: u64, question: Question, window: &mut Window, cx: &mut Context<AppFrame>) -> Task<Result<(), Refusal>> {
        // One question at a time: what comes while the user decides on another is declined.
        if self.asking.is_some() {
            return Task::ready(Err(Refusal::Refused(DECLINED.into())));
        }
        let (answered, answer) = async_channel::bounded::<bool>(1);
        let question = Rc::new(question);
        let (no, me) = (answered.clone(), cx.weak_entity());
        let handle = Dialog::new(move |handle, _, cx| {
            let choose = |yes: bool| {
                let (answered, handle) = (answered.clone(), handle.clone());
                move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
                    let _ = answered.try_send(yes);
                    handle.close(window, cx);
                }
            };
            // The page forgets the question as the dialog closes.
            let open = handle.is_open(cx);
            let said = |text: &'static str| if open { text } else { "" };
            let look = look(cx);
            let words = text(div(), 400, 12., 16.)
                .id("asked")
                .max_h(px(240.))
                .overflow_scroll()
                .rounded(radius::MD)
                .bg(look.surface_muted)
                .p(px(8.))
                .font_family(look.mono.family.clone())
                .when(open, |words| words.child(question.text.clone()));
            let buttons = div()
                .flex()
                .justify_end()
                .gap(px(8.))
                .child(Button::new("no").variant(Variant::Ghost).label(said(question.no)).on_click(choose(false)))
                .child(Button::new("yes").variant(Variant::Primary).label(said(question.yes)).on_click(choose(true)));
            div()
                .child(Header::new(handle).title(if open { question.title.clone() } else { Default::default() }).description(said(question.description)))
                .child(dialog::body().child(div().flex().flex_col().gap(px(12.)).child(words).child(buttons)))
        })
        .fades()
        .on_close(move |_, cx| {
            let _ = no.try_send(false);
            let _ = me.update(cx, |this, _| this.asking = None);
        })
        .open(window, cx);
        self.asking = Some(handle);
        cx.spawn(async move |this, cx| {
            if answer.recv().await != Ok(true) {
                return Err(Refusal::Refused(DECLINED.into()));
            }
            let still = this.update(cx, |this, _| this.run.as_ref().is_some_and(|run| run.id == id)).unwrap_or_default();
            if still { Ok(()) } else { Err(Refusal::Refused(CLOSED.into())) }
        })
    }

    fn perform(&mut self, id: u64, ask: Ask, clicked: bool, window: &mut Window, cx: &mut Context<AppFrame>) -> Task<Result<Value, Refusal>> {
        let (session, server) = (self.session.to_string(), self.app.server.clone());
        match ask {
            Ask::Link(_) if !clicked => Task::ready(Err(Refusal::Refused("Links open only from a click in the app.".into()))),
            Ask::Link(url) => {
                let allowed = self.allow(id, Question::link(&server, &url), window, cx);
                cx.spawn(async move |this, cx| {
                    allowed.await?;
                    let _ = this.update(cx, |_, cx| cx.emit(OpenLink(url)));
                    Ok(json!({}))
                })
            }
            Ask::Message(words) => {
                let allowed = self.allow(id, Question::message(&server, &words), window, cx);
                cx.spawn_in(window, async move |_, cx| {
                    allowed.await?;
                    let _ = cx.update(|window, cx| nav::go(Go::Insert { session, insert: Insert::Text(words) }, window, cx));
                    Ok(json!({}))
                })
            }
            Ask::Mode(mode) => {
                let full = mode == "fullscreen";
                // Full screen only follows a click.
                if !full || clicked {
                    self.set_full(full, cx);
                    if full {
                        window.focus(&self.face, cx);
                    }
                }
                Task::ready(Ok(json!({"mode": if self.full { "fullscreen" } else { "inline" }})))
            }
            Ask::Save(files) => {
                let allowed = self.allow(id, Question::save(&server, &files), window, cx);
                let connected = self.connected();
                cx.spawn(async move |this, cx| {
                    allowed.await?;
                    for file in files {
                        let bytes = match file.contents {
                            Contents::Bytes(bytes) => Some(bytes),
                            Contents::Uri(_) if !connected => return Err(Refusal::Refused("This agent does not connect apps to their MCP server.".into())),
                            Contents::Uri(uri) => {
                                let (session, server) = (session.clone(), server.clone());
                                let read = this.update(cx, |_, cx| host::call(move |app| async move { ade_host::mcp_apps::mcp_app_read(app, session, server, uri).await }, cx));
                                let read = read.map_err(|_| Refusal::Refused(CLOSED.into()))?.await.map_err(Refusal::Failed)?;
                                mcp_app::resource_bytes(&read["contents"][0])
                            }
                        };
                        let Some(bytes) = bytes else { return Err(Refusal::Refused(format!("{} has no contents.", file.name))) };
                        if bytes.len() > MAX_DOWNLOAD {
                            return Err(Refusal::Refused(format!("{} is too large to save.", file.name)));
                        }
                        cx.background_spawn(async move { save(&ade_host::media::download_folder()?, &file.name, &bytes) }).await.map_err(Refusal::Failed)?;
                    }
                    Ok(json!({}))
                })
            }
            Ask::Read(uri) => {
                let read = host::call(move |app| async move { ade_host::mcp_apps::mcp_app_read(app, session, server, uri).await }, cx);
                cx.spawn(async move |_, _| read.await.map_err(Refusal::Failed))
            }
            Ask::Context(words) => {
                let call = self.app.call.clone().unwrap_or_default();
                let set = host::call(move |app| async move { ade_host::mcp_apps::mcp_app_context(app, session, call, words).await }, cx);
                cx.spawn(async move |_, _| set.await.map(|()| json!({})).map_err(Refusal::Failed))
            }
            Ask::Tool { name, arguments } => {
                let known = {
                    let (session, server, name) = (session.clone(), server.clone(), name.clone());
                    host::call(move |app| async move { ade_host::mcp_apps::mcp_app_tool(app, session, server, name).await }, cx)
                };
                cx.spawn_in(window, async move |this, cx| {
                    let tool = known.await.map_err(Refusal::Failed)?;
                    let gone = |_| Refusal::Refused(CLOSED.into());
                    let reads = tool["readOnly"] == true;
                    if !reads {
                        let title = tool["title"].as_str().unwrap_or(&name);
                        let question = Question::tool(&server, title, &arguments);
                        this.update_in(cx, |this, window, cx| this.allow(id, question, window, cx)).map_err(gone)?.await?;
                    }
                    let call = this.update(cx, |_, cx| host::call(move |app| async move { ade_host::mcp_apps::mcp_app_call(app, session, server, name, arguments, !reads).await }, cx));
                    call.map_err(gone)?.await.map_err(Refusal::Failed)
                })
            }
        }
    }

    fn notice(&self, cx: &mut Context<AppFrame>) -> AnyElement {
        let secondary = look(cx).text_secondary;
        let line = text(div(), 400, 12., 16.).id("notice").flex().items_center().gap(px(8.)).p(px(12.)).text_color(secondary);
        let (glyph, words, again, role) = match &self.phase {
            Phase::Stopped(why) => ("triangle-alert", why.words(), "Reload app", Role::Alert),
            Phase::Closed => ("info", "The app is closed.".into(), "Show app", Role::Status),
            _ => return line.role(Role::Status).child(spinner(px(14.), secondary)).child(format!("Starting {}…", self.app.server)).into_any_element(),
        };
        let start = cx.listener(|this, _, window, cx| this.start(window, cx));
        line.role(role)
            .child(icon(glyph, 14.))
            .child(div().min_w_0().flex_1().child(words))
            .child(Button::new("again").variant(Variant::Secondary).size_of(ButtonSize::Sm).label(again).on_click(start))
            .into_any_element()
    }
}

fn post(run: &Run, message: &Value, cx: &App) {
    let _ = run.view.read(cx).evaluate_script(&format!("agentPost({message})"));
}

impl Render for AppFrame {
    fn render(&mut self, _: &mut Window, cx: &mut Context<AppFrame>) -> impl IntoElement {
        let title: SharedString = format!("{} · {}", self.app.server, self.app.tool).into();
        let running = matches!(self.phase, Phase::Running);
        let full = self.full && running;
        let body = match &self.run {
            Some(run) if running => {
                let frame = div().id("app").data("tag", "iframe").role(Role::Document).aria_label(self.title()).w_full().child(run.view.clone());
                if full { frame.min_h_0().flex_1() } else { frame.h(px(self.height as f32)) }.into_any_element()
            }
            _ => self.notice(cx),
        };
        let button = |id: &'static str, label: &'static str, glyph: &'static str, act: fn(&mut AppFrame, &mut Window, &mut Context<AppFrame>), cx: &mut Context<AppFrame>| {
            controls::icon_button(id, label, glyph, cx, cx.listener(move |this, _, window, cx| act(this, window, cx)))
        };
        let buttons = match (full, running) {
            (true, _) => vec![button("exit", "Exit full screen", "minimize", |this, _, cx| this.set_full(false, cx), cx)],
            (_, true) => vec![button("close", "Close app", "close", |this, _, cx| this.close(cx), cx), button("reload", "Reload app", "rotate-cw", |this, window, cx| this.start(window, cx), cx)],
            _ => Vec::new(),
        };
        // The theme is part of what the app is told; the comparison there is cheap.
        let me = cx.weak_entity();
        cx.defer(move |cx| drop(me.update(cx, |this, cx| this.context_changed(cx))));
        let look = look(cx);
        let name = tip(div().id("title").min_w_0().flex_1().truncate().child(title.clone()), self.app.uri.clone().into());
        let head = text(div(), 400, 12., 16.)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .border_b_1()
            .border_color(look.border_subtle)
            .px(px(8.))
            .py(px(4.))
            .text_color(look.text_secondary)
            .child(icon("layers", 14.))
            .child(name)
            .children(buttons);
        let (size, me) = (self.size.clone(), cx.weak_entity());
        let measured = canvas(
            move |bounds, window, cx| {
                if size.replace(bounds.size) != bounds.size {
                    let me = me.clone();
                    window.defer(cx, move |_, cx| drop(me.update(cx, |this, cx| this.context_changed(cx))));
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0();
        let face = div().id("mcp-app").relative().flex().flex_col().child(measured).child(head).child(body);
        if !full {
            let bordered = self.app.prefers_border != Some(false);
            return face.my(px(8.)).overflow_hidden().rounded(radius::LG).when(bordered, |face| face.border_1().border_color(look.border)).into_any_element();
        }
        let keys = cx.listener(|this, event: &KeyDownEvent, _, cx| {
            if event.keystroke.key == "escape" {
                cx.stop_propagation();
                this.set_full(false, cx);
            }
        });
        let face = face.role(Role::Dialog).aria_label(title).size_full().occlude().bg(look.background).track_focus(&self.face).on_key_down(keys);
        deferred(gpui_kit::anchored().position(gpui_kit::point(px(0.), px(0.))).child(FullWindow(face.into_any_element()))).with_priority(2).into_any_element()
    }
}

/// Its child over the whole window.
#[derive(IntoElement)]
struct FullWindow(AnyElement);

impl gpui_kit::RenderOnce for FullWindow {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let area = window.viewport_size();
        div().w(area.width).h(area.height).child(self.0)
    }
}

/// The addresses a document is served at.
struct Served {
    urls: Vec<String>,
}

struct Release(Vec<String>, ade_host::shell::AppHandle, ade_host::shell::Window);

impl Served {
    fn until_dropped(self, (app, window): (ade_host::shell::AppHandle, ade_host::shell::Window)) -> Release {
        Release(self.urls, app, window)
    }
}

impl Drop for Release {
    fn drop(&mut self) {
        for url in std::mem::take(&mut self.0) {
            let (app, window) = (self.1.clone(), self.2.clone());
            ade_host::shell::task::spawn(async move { drop(mcp_app_release(window, app.state::<LocalPages>(), url).await) });
        }
    }
}

/// The page around an app's frame: `attachMcpAppLink`. It says `ready`, `message` with whether the user just clicked in
/// the app, `escape` and `stop`; `agentPost` sends the app a message.
fn around(url: &str, server: &str, proof: &str, token: &str) -> String {
    let given = json!({"url": url, "title": format!("{server} app"), "proof": proof, "token": token, "wait": HANDSHAKE.as_millis() as u64}).to_string().replace('<', "\\u003c");
    AROUND.replace("GIVEN", &given)
}

const AROUND: &str = r#"<!doctype html><meta charset="utf-8"><style>html,body{margin:0;height:100%;overflow:hidden;background:transparent}iframe{display:block;border:0;width:100%;height:100%}</style><script>
(() => {
  const given = GIVEN, frame = document.createElement("iframe"), unconfirmed = new Map();
  let port, disposed = false, loaded = false, handshake, next = 0;
  const ipc = window.ipc;
  const tell = (said) => ipc.postMessage(JSON.stringify({ ...said, token: given.token }));
  const stop = (reason) => {
    if (disposed) return;
    disposed = true;
    clearTimeout(handshake);
    if (port) { port.onmessage = null; port.close(); port = undefined; }
    unconfirmed.clear();
    tell({ kind: "stop", reason });
  };
  window.addEventListener("message", (event) => {
    if (disposed || event.source === null || event.source !== frame.contentWindow) return;
    if (port === undefined) {
      const candidate = event.ports[0];
      if (event.data?.ade !== "ade-mcp-app-document" || event.data.proof !== given.proof || event.ports.length !== 1 || !candidate) {
        for (const transferred of event.ports) transferred.close();
        stop("missing");
        return;
      }
      clearTimeout(handshake);
      port = candidate;
      port.onmessage = ({ data }) => {
        if (disposed) return;
        if (data?.closed === true) return stop("navigated");
        if (data?.escape === true) return tell({ kind: "escape" });
        if (typeof data?.alive !== "number" || !unconfirmed.has(data.alive)) return;
        const message = unconfirmed.get(data.alive);
        unconfirmed.delete(data.alive);
        const clicked = document.activeElement === frame && navigator.userActivation?.isActive === true;
        tell({ kind: "message", data: message, clicked });
      };
      tell({ kind: "ready" });
      return;
    }
    if (unconfirmed.size >= 256) return;
    unconfirmed.set(next, event.data);
    port.postMessage({ alive: next++ });
  });
  frame.addEventListener("load", () => {
    if (loaded) stop(port === undefined ? "missing" : "navigated");
    else if (port === undefined) handshake = setTimeout(() => stop("missing"), given.wait);
    loaded = true;
  });
  window.agentPost = (message) => port?.postMessage({ message, origin: location.origin });
  frame.title = given.title;
  frame.setAttribute("sandbox", "allow-scripts allow-forms");
  frame.referrerPolicy = "no-referrer";
  frame.src = given.url;
  document.currentScript.remove();
  document.documentElement.append(frame);
})();
</script>"#;

/// The value of one of Agent's own variables, as CSS writes it.
fn theme(name: &str, cx: &App) -> Option<String> {
    let look = look(cx);
    let color = match name {
        "--background" => look.background,
        "--surface" => look.surface,
        "--surface-muted" => look.surface_muted,
        "--foreground" => look.foreground,
        "--text-secondary" => look.text_secondary,
        "--text-muted" => look.text_muted,
        "--info" => look.info,
        "--danger" => look.danger,
        "--success" => look.success,
        "--warning" => look.warning,
        "--border" => look.border,
        "--border-subtle" => look.border_subtle,
        "--accent" => look.accent,
        "--font-sans" => return Some(families(&look.sans)),
        "--font-mono" => return Some(families(&look.mono)),
        "--radius-md" => return Some(format!("{}px", f32::from(gpui_kit::Pixels::from(radius::MD)))),
        _ => return None,
    };
    Some(css(color))
}

fn css(color: Hsla) -> String {
    let color = color.to_rgb();
    let byte = |part: f32| (part.clamp(0., 1.) * 255.).round() as u8;
    format!("rgba({}, {}, {}, {})", byte(color.r), byte(color.g), byte(color.b), (color.a * 1000.).round() / 1000.)
}

/// A page knows the system's font by another name.
fn families(font: &gpui_kit::Font) -> String {
    let named = |family: &str| {
        if family == ".SystemUIFont" {
            "system-ui".to_string()
        } else if family.contains(' ') {
            format!("\"{family}\"")
        } else {
            family.to_string()
        }
    };
    let fallbacks = font.fallbacks.as_ref().map(|fallbacks| fallbacks.fallback_list().to_vec()).unwrap_or_default();
    std::iter::once(font.family.to_string()).chain(fallbacks).map(|family| named(&family)).collect::<Vec<_>>().join(", ")
}

/// Writes a new file into `folder`, `name-2.txt` when `name.txt` is there: nothing is overwritten.
fn save(folder: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    std::fs::create_dir_all(folder).map_err(|error| format!("Cannot create {}: {error}", folder.display()))?;
    let (stem, end) = name.rsplit_once('.').filter(|(stem, _)| !stem.is_empty()).map_or((name, String::new()), |(stem, end)| (stem, format!(".{end}")));
    for nth in 1..1000 {
        let path = folder.join(if nth == 1 { name.to_string() } else { format!("{stem}-{nth}{end}") });
        match std::fs::File::create_new(&path) {
            Ok(mut file) => return file.write_all(bytes).map(|()| path.clone()).map_err(|error| format!("Cannot save {}: {error}", path.display())),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(format!("Cannot save {}: {error}", path.display())),
        }
    }
    Err(format!("There are too many files named {name}."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stop_reads_in_words() {
        let failed = |detail: &str| Stop::Failed(detail.into()).words();
        assert_eq!(Stop::Missing.words(), "The app's page did not start.");
        assert_eq!(Stop::Navigated.words(), "The app left its page.");
        assert_eq!([failed(""), failed("no disk"), failed(TOO_LARGE)], ["The app could not start.", "The app could not start: no disk", TOO_LARGE]);
    }

    #[test]
    fn a_question_names_who_asks() {
        let file = |name: &str| Download { name: name.into(), contents: Contents::Bytes(Vec::new()) };
        assert_eq!(Question::save("maps", &[file("a.csv")]).title, "Save this file from maps?");
        let two = Question::save("maps", &[file("a.csv"), file("b.csv")]);
        assert_eq!((two.title.as_str(), two.text.as_str()), ("Save these files from maps?", "a.csv\nb.csv"));
        assert_eq!(Question::tool("maps", "Pin", &json!({"at": 1})).text, "{\n  \"at\": 1\n}");
    }

    #[test]
    fn the_page_around_an_app_cannot_be_broken_out_of() {
        let page = around("http://127.0.0.1:1/x", "</script><b>", "p", "t");
        assert_eq!(page.matches("</script>").count(), 1);
        assert!(page.contains("\"allow-scripts allow-forms\""));
    }

    #[test]
    fn a_saved_file_never_replaces_another() {
        let folder = tempfile::tempdir().unwrap();
        let names: Vec<String> = (0..3).map(|_| save(folder.path(), "map.csv", b"x").unwrap().file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["map.csv", "map-2.csv", "map-3.csv"]);
        assert!(save(folder.path(), ".env", b"x").unwrap().ends_with(".env"));
    }
}
